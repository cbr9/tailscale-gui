use crate::config::AppConfig;
use crate::desktop;
use crate::tailscale::types::*;
use crate::tailscale::Backend;
use crate::tray::TailscaleTray;
use chrono::Utc;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
use tokio::runtime::Handle;

#[derive(Debug, Clone)]
pub enum UiEvent {
    StateUpdated(Box<AppState>),
    TransferUpdated(TransferProgress),
    QueueFilesToSend(Vec<PathBuf>),
    Busy(bool),
    Toast { message: String, is_error: bool },
    ShowWindow(Option<String>),
    Quit,
}

#[derive(Clone)]
pub struct AppController {
    rt: Handle,
    backend: Backend,
    state: Arc<RwLock<AppState>>,
    has_loaded: Arc<AtomicBool>,
    config: Arc<RwLock<AppConfig>>,
    ui_tx: async_channel::Sender<UiEvent>,
    tray_handle: Arc<Mutex<Option<ksni::Handle<TailscaleTray>>>>,
    seen_waiting_files: Arc<Mutex<HashSet<String>>>,
    active_transfers: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
}

impl AppController {
    pub fn new(
        rt: Handle,
        backend: Backend,
        config: AppConfig,
        ui_tx: async_channel::Sender<UiEvent>,
    ) -> Self {
        Self {
            rt,
            backend,
            state: Arc::new(RwLock::new(AppState::default())),
            has_loaded: Arc::new(AtomicBool::new(false)),
            config: Arc::new(RwLock::new(config)),
            ui_tx,
            tray_handle: Arc::new(Mutex::new(None)),
            seen_waiting_files: Arc::new(Mutex::new(HashSet::new())),
            active_transfers: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn runtime_handle(&self) -> &Handle {
        &self.rt
    }

    pub fn set_busy(&self, busy: bool) {
        let _ = self.ui_tx.try_send(UiEvent::Busy(busy));
    }

    pub fn set_tray_handle(&self, handle: ksni::Handle<TailscaleTray>) {
        if let Ok(mut guard) = self.tray_handle.lock() {
            *guard = Some(handle);
        }
    }

    pub fn current_state(&self) -> AppState {
        self.state
            .read()
            .map(|s| s.clone())
            .unwrap_or_default()
    }

    pub fn current_config(&self) -> AppConfig {
        self.config
            .read()
            .map(|c| c.clone())
            .unwrap_or_default()
    }

    pub fn update_config(&self, next: AppConfig) {
        if let Err(err) = next.save() {
            self.toast_error(format!("Failed to save config: {err}"));
            return;
        }
        if let Ok(mut guard) = self.config.write() {
            *guard = next;
        }
        self.toast_info("Settings saved");
    }

    pub fn is_favorite_exit_node(&self, id: &str) -> bool {
        self.current_config()
            .favorite_exit_nodes
            .iter()
            .any(|f| f.id == id)
    }

    pub fn toggle_favorite_exit_node(&self, id: String, label: String) {
        let mut cfg = self.current_config();
        let added = if let Some(pos) = cfg.favorite_exit_nodes.iter().position(|f| f.id == id) {
            cfg.favorite_exit_nodes.remove(pos);
            false
        } else {
            cfg.favorite_exit_nodes
                .push(crate::config::FavoriteExitNode {
                    id,
                    label: label.clone(),
                });
            true
        };

        if let Err(err) = cfg.save() {
            self.toast_error(format!("Failed to save favorites: {err}"));
            return;
        }
        if let Ok(mut guard) = self.config.write() {
            *guard = cfg;
        }

        // Immediately refresh UI & tray menu so the favorite appears/disappears in the tray
        let state = self.current_state();
        let _ = self
            .ui_tx
            .try_send(UiEvent::StateUpdated(Box::new(state.clone())));
        if let Ok(guard) = self.tray_handle.lock() {
            if let Some(handle) = guard.as_ref() {
                handle.update(move |tray| {
                    tray.update_state(state);
                });
            }
        }

        if added {
            self.toast_info(format!("Pinned {label} to tray favorites"));
        } else {
            self.toast_info(format!("Removed {label} from tray favorites"));
        }
    }

    pub fn show_window(&self, page: Option<&str>) {
        let _ = self
            .ui_tx
            .try_send(UiEvent::ShowWindow(page.map(|s| s.to_string())));
    }

    pub fn queue_files_to_send(&self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let _ = self.ui_tx.try_send(UiEvent::QueueFilesToSend(paths));
        self.show_window(Some("taildrop"));
    }

    pub fn receive_all_waiting_files(&self) {
        let state = self.current_state();
        let dest = PathBuf::from(self.current_config().download_dir);
        for file in state.waiting_files {
            self.receive_waiting_file(file.name, dest.clone());
        }
    }

    pub fn quit(&self) {
        let _ = self.ui_tx.try_send(UiEvent::Quit);
    }

    pub fn toast_info(&self, message: impl Into<String>) {
        let _ = self.ui_tx.try_send(UiEvent::Toast {
            message: message.into(),
            is_error: false,
        });
    }

    pub fn toast_error(&self, message: impl Into<String>) {
        let _ = self.ui_tx.try_send(UiEvent::Toast {
            message: message.into(),
            is_error: true,
        });
    }

    /// Starts initial fetch, real-time IPN bus watcher, and periodic reconciliation.
    pub fn start_background_tasks(&self) {
        let ctrl = self.clone();
        self.rt.spawn(async move {
            ctrl.refresh_now().await;
        });

        // Real-time IPN bus watcher
        let ctrl_watch = self.clone();
        self.rt.spawn(async move {
            loop {
                let c_inner = ctrl_watch.clone();
                let res = ctrl_watch
                    .backend
                    .watch_ipn_bus(move |ev| {
                        if ev.files_waiting {
                            tracing::debug!("IPN bus signaled waiting Taildrop files");
                        }
                        if let Some(url) = ev.browse_to_url {
                            let _ = desktop::open_url(&url);
                        }
                        let c_ref = c_inner.clone();
                        c_inner.rt.spawn(async move {
                            c_ref.refresh_now().await;
                        });
                    })
                    .await;

                if let Err(err) = res {
                    tracing::debug!("IPN bus watch ended: {err}");
                }
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        });

        // Gentle 15s reconciliation loop (catches daemon restarts, peer latency/rx-tx changes)
        let ctrl_poll = self.clone();
        self.rt.spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(15));
            loop {
                interval.tick().await;
                ctrl_poll.refresh_now().await;
            }
        });
    }

    pub fn trigger_refresh(&self) {
        let ctrl = self.clone();
        self.rt.spawn(async move {
            ctrl.set_busy(true);
            ctrl.refresh_now().await;
            ctrl.set_busy(false);
        });
    }

    pub async fn refresh_now(&self) {
        let new_state = self.backend.fetch_state().await;

        // Remember active exit node name/id whenever one is active
        if let Some(ref active_exit) = new_state.active_exit_node {
            let mut cfg = self.current_config();
            if cfg.last_exit_node_id != active_exit.id
                || cfg.last_exit_node_name != active_exit.name
            {
                cfg.last_exit_node_id = active_exit.id.clone();
                cfg.last_exit_node_name = active_exit.name.clone();
                let _ = cfg.save();
                if let Ok(mut guard) = self.config.write() {
                    *guard = cfg;
                }
            }
        }

        // Detect newly arrived Taildrop files for notifications or auto-accept
        let newly_arrived: Vec<WaitingFile> = {
            let mut seen = self.seen_waiting_files.lock().unwrap();
            let current_names: HashSet<String> = new_state
                .waiting_files
                .iter()
                .map(|f| f.name.clone())
                .collect();
            let arrived: Vec<WaitingFile> = new_state
                .waiting_files
                .iter()
                .filter(|f| !seen.contains(&f.name))
                .cloned()
                .collect();
            *seen = current_names;
            arrived
        };

        // Skip redundant UI/tray rebuilds when nothing visible changed
        let already_loaded = self
            .has_loaded
            .swap(true, std::sync::atomic::Ordering::SeqCst);
        let unchanged = if already_loaded {
            self.state
                .read()
                .map(|prev| prev.content_eq(&new_state))
                .unwrap_or(false)
        } else {
            false
        };

        if let Ok(mut guard) = self.state.write() {
            *guard = new_state.clone();
        }

        if !unchanged {
            let _ = self
                .ui_tx
                .send(UiEvent::StateUpdated(Box::new(new_state.clone())))
                .await;

            if let Ok(guard) = self.tray_handle.lock() {
                if let Some(handle) = guard.as_ref() {
                    let state_for_tray = new_state.clone();
                    handle.update(move |tray| {
                        tray.update_state(state_for_tray);
                    });
                }
            }
        }

        // Handle newly arrived Taildrop files
        if !newly_arrived.is_empty() {
            let cfg = self.current_config();
            if cfg.auto_accept_taildrop {
                for file in newly_arrived {
                    let dest = PathBuf::from(&cfg.download_dir);
                    self.receive_waiting_file(file.name, dest);
                }
            } else if cfg.notifications {
                self.notify_incoming_taildrop(newly_arrived, cfg.download_dir)
                    .await;
            }
        }
    }

    async fn notify_incoming_taildrop(&self, newly_arrived: Vec<WaitingFile>, download_dir: String) {
        if newly_arrived.len() == 1 {
            let file = &newly_arrived[0];
            if desktop::is_snippet_candidate(&file.name, file.size) {
                if let Ok(bytes) = self
                    .backend
                    .read_waiting_file_bytes(&file.name, desktop::MAX_SNIPPET_BYTES as usize)
                    .await
                {
                    if let Some(snippet) = desktop::parse_taildrop_snippet(&file.name, &bytes) {
                        let ctrl = self.clone();
                        let name = file.name.clone();
                        let dest = PathBuf::from(download_dir);
                        match snippet {
                            desktop::TaildropSnippet::Link { url } => {
                                let preview = desktop::truncate_preview(&url, 160);
                                desktop::notify_with_actions(
                                    "Taildrop Link Received",
                                    &preview,
                                    &[
                                        ("copy", "Copy Link"),
                                        ("open", "Open Link"),
                                        ("save", "Save File"),
                                    ],
                                    move |action| match action.as_str() {
                                        "copy" => {
                                            if let Err(err) = desktop::copy_to_clipboard(&url) {
                                                ctrl.toast_error(err);
                                            } else {
                                                ctrl.toast_info("Copied Taildrop link to clipboard");
                                                ctrl.delete_waiting_file_silent(name);
                                            }
                                        }
                                        "open" => {
                                            if let Err(err) = desktop::open_url(&url) {
                                                ctrl.toast_error(err);
                                            } else {
                                                ctrl.delete_waiting_file_silent(name);
                                            }
                                        }
                                        "save" => ctrl.receive_waiting_file(name, dest),
                                        _ => {}
                                    },
                                );
                                return;
                            }
                            desktop::TaildropSnippet::Text { text } => {
                                let preview = desktop::truncate_preview(&text, 160);
                                desktop::notify_with_actions(
                                    "Taildrop Text Received",
                                    &preview,
                                    &[("copy", "Copy to Clipboard"), ("save", "Save File")],
                                    move |action| match action.as_str() {
                                        "copy" => {
                                            if let Err(err) = desktop::copy_to_clipboard(&text) {
                                                ctrl.toast_error(err);
                                            } else {
                                                ctrl.toast_info("Copied Taildrop text to clipboard");
                                                ctrl.delete_waiting_file_silent(name);
                                            }
                                        }
                                        "save" => ctrl.receive_waiting_file(name, dest),
                                        _ => {}
                                    },
                                );
                                return;
                            }
                        }
                    }
                }
            }

            let summary = format!(
                "{} ({}) is ready to save",
                file.name,
                format_bytes(file.size)
            );
            let ctrl = self.clone();
            let name = file.name.clone();
            let dest = PathBuf::from(download_dir);
            desktop::notify_with_actions(
                "Taildrop File Received",
                &summary,
                &[("save", "Save File"), ("open", "Open Taildrop")],
                move |action| match action.as_str() {
                    "save" => ctrl.receive_waiting_file(name, dest),
                    "open" => ctrl.show_window(Some("taildrop")),
                    _ => {}
                },
            );
        } else {
            let summary = format!("{} incoming Taildrop files waiting", newly_arrived.len());
            let ctrl = self.clone();
            desktop::notify_with_actions(
                "Taildrop Files Received",
                &summary,
                &[("save_all", "Save All"), ("open", "Open Taildrop")],
                move |action| match action.as_str() {
                    "save_all" => ctrl.receive_all_waiting_files(),
                    "open" => ctrl.show_window(Some("taildrop")),
                    _ => {}
                },
            );
        }
    }

    pub fn set_connected(&self, connect: bool) {
        self.patch_prefs(
            PrefsPatch {
                want_running: Some(connect),
                ..Default::default()
            },
            if connect {
                "Connected to Tailscale"
            } else {
                "Disconnected from Tailscale"
            },
        );
    }

    pub fn set_exit_node(&self, node_id: String, label: Option<String>) {
        if !node_id.is_empty() {
            let mut cfg = self.current_config();
            cfg.last_exit_node_id = node_id.clone();
            cfg.last_exit_node_name = label.clone().unwrap_or_else(|| node_id.clone());
            let _ = cfg.save();
            if let Ok(mut guard) = self.config.write() {
                *guard = cfg;
            }
        }
        let msg = if node_id.is_empty() {
            "Exit node disabled".to_string()
        } else {
            format!("Exit node set to {}", label.unwrap_or_else(|| node_id.clone()))
        };
        self.patch_prefs(
            PrefsPatch {
                exit_node_id: Some(node_id),
                ..Default::default()
            },
            &msg,
        );
    }

    pub fn toggle_quick_exit_node(&self) {
        if self.current_state().active_exit_node.is_some() {
            self.set_exit_node(String::new(), None);
            return;
        }
        let cfg = self.current_config();
        if cfg.exit_node_quick_mode == "previous" && !cfg.last_exit_node_id.is_empty() {
            self.set_exit_node(cfg.last_exit_node_id, Some(cfg.last_exit_node_name));
        } else {
            self.suggest_and_use_exit_node();
        }
    }

    pub fn run_netcheck(
        &self,
        on_result: impl FnOnce(Result<NetCheckReport, String>) + Send + 'static,
    ) {
        let ctrl = self.clone();
        self.rt.spawn(async move {
            ctrl.set_busy(true);
            let res = ctrl.backend.netcheck().await.map_err(|e| e.to_string());
            ctrl.set_busy(false);
            on_result(res);
        });
    }

    pub fn suggest_and_use_exit_node(&self) {
        let ctrl = self.clone();
        self.rt.spawn(async move {
            match ctrl.backend.suggest_exit_node().await {
                Ok(suggested) => {
                    if suggested.id.is_empty() {
                        ctrl.toast_error("No suggested exit node available");
                        return;
                    }
                    ctrl.set_exit_node(suggested.id, Some(suggested.name));
                }
                Err(err) => ctrl.toast_error(format!("Suggest exit node failed: {err}")),
            }
        });
    }

    pub fn patch_prefs(&self, patch: PrefsPatch, success_msg: &str) {
        let ctrl = self.clone();
        let msg = success_msg.to_string();
        self.rt.spawn(async move {
            match ctrl.backend.edit_prefs(&patch).await {
                Ok(()) => {
                    ctrl.refresh_now().await;
                    if !msg.is_empty() {
                        ctrl.toast_info(msg);
                    }
                }
                Err(err) => {
                    ctrl.toast_error(format!("{err}"));
                    ctrl.refresh_now().await;
                }
            }
        });
    }

    pub fn login_interactive(&self) {
        let ctrl = self.clone();
        self.rt.spawn(async move {
            ctrl.set_busy(true);
            match ctrl.backend.login_interactive().await {
                Ok(()) => {
                    ctrl.refresh_now().await;
                    if let Some(url) = ctrl.current_state().auth_url {
                        let _ = desktop::open_url(&url);
                    }
                }
                Err(err) => ctrl.toast_error(format!("Login failed: {err}")),
            }
            ctrl.set_busy(false);
        });
    }

    pub fn login_with_options(&self, control_url: Option<String>, auth_key: Option<String>) {
        let ctrl = self.clone();
        self.rt.spawn(async move {
            ctrl.set_busy(true);
            match ctrl
                .backend
                .login_with_options(control_url.as_deref(), auth_key.as_deref())
                .await
            {
                Ok(()) => {
                    ctrl.refresh_now().await;
                    if let Some(url) = ctrl.current_state().auth_url {
                        let _ = desktop::open_url(&url);
                    }
                    ctrl.toast_info("Login initiated");
                }
                Err(err) => ctrl.toast_error(format!("Login failed: {err}")),
            }
            ctrl.set_busy(false);
        });
    }

    pub fn generate_bugreport(
        &self,
        on_result: impl FnOnce(Result<String, String>) + Send + 'static,
    ) {
        let ctrl = self.clone();
        self.rt.spawn(async move {
            ctrl.set_busy(true);
            let res = ctrl.backend.bugreport().await.map_err(|e| e.to_string());
            ctrl.set_busy(false);
            on_result(res);
        });
    }

    pub fn cancel_transfer(&self, transfer_id: &str) {
        if let Ok(guard) = self.active_transfers.lock() {
            if let Some(flag) = guard.get(transfer_id) {
                flag.store(true, Ordering::Relaxed);
            }
        }
    }

    pub fn logout(&self) {
        let ctrl = self.clone();
        self.rt.spawn(async move {
            match ctrl.backend.logout().await {
                Ok(()) => {
                    ctrl.refresh_now().await;
                    ctrl.toast_info("Logged out");
                }
                Err(err) => ctrl.toast_error(format!("Logout failed: {err}")),
            }
        });
    }

    pub fn switch_profile(&self, profile_id: String) {
        let ctrl = self.clone();
        self.rt.spawn(async move {
            ctrl.set_busy(true);
            match ctrl.backend.switch_profile(&profile_id).await {
                Ok(()) => {
                    ctrl.refresh_now().await;
                    ctrl.toast_info("Switched Tailscale account");
                }
                Err(err) => ctrl.toast_error(format!("Switch account failed: {err}")),
            }
            ctrl.set_busy(false);
        });
    }

    pub fn add_account(&self) {
        let ctrl = self.clone();
        self.rt.spawn(async move {
            match ctrl.backend.add_account().await {
                Ok(()) => {
                    ctrl.refresh_now().await;
                    if let Some(url) = ctrl.current_state().auth_url {
                        let _ = desktop::open_url(&url);
                    }
                }
                Err(err) => ctrl.toast_error(format!("Add account failed: {err}")),
            }
        });
    }

    pub fn delete_profile(&self, profile_id: String) {
        let ctrl = self.clone();
        self.rt.spawn(async move {
            match ctrl.backend.delete_profile(&profile_id).await {
                Ok(()) => {
                    ctrl.refresh_now().await;
                    ctrl.toast_info("Removed account profile");
                }
                Err(err) => ctrl.toast_error(format!("Remove profile failed: {err}")),
            }
        });
    }

    pub fn ping_peer(
        &self,
        ip: String,
        on_result: impl FnOnce(Result<PingResult, String>) + Send + 'static,
    ) {
        let backend = self.backend.clone();
        self.rt.spawn(async move {
            let res = backend.ping(&ip).await.map_err(|e| e.to_string());
            on_result(res);
        });
    }

    pub fn send_files(&self, peer_id: String, peer_name: String, paths: Vec<PathBuf>) {
        let ctrl = self.clone();
        self.rt.spawn(async move {
            for path in paths {
                let file_name = path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("file")
                    .to_string();
                let total_bytes = tokio::fs::metadata(&path)
                    .await
                    .map(|m| m.len())
                    .unwrap_or(0);
                let transfer_id = format!("send-{}-{}", Utc::now().timestamp_millis(), file_name);
                let cancel_flag = Arc::new(AtomicBool::new(false));
                if let Ok(mut guard) = ctrl.active_transfers.lock() {
                    guard.insert(transfer_id.clone(), cancel_flag.clone());
                }

                let _ = ctrl
                    .ui_tx
                    .send(UiEvent::TransferUpdated(TransferProgress {
                        id: transfer_id.clone(),
                        direction: "send".into(),
                        file_name: file_name.clone(),
                        peer_name: peer_name.clone(),
                        total_bytes,
                        transferred_bytes: 0,
                        status: "transferring".into(),
                        error: None,
                        saved_path: None,
                        timestamp: Utc::now(),
                    }))
                    .await;

                let tx_prog = ctrl.ui_tx.clone();
                let tid = transfer_id.clone();
                let fname = file_name.clone();
                let pname = peer_name.clone();

                let result = ctrl
                    .backend
                    .send_file(&peer_id, &path, cancel_flag, move |sent, total| {
                        let _ = tx_prog.try_send(UiEvent::TransferUpdated(TransferProgress {
                            id: tid.clone(),
                            direction: "send".into(),
                            file_name: fname.clone(),
                            peer_name: pname.clone(),
                            total_bytes: total,
                            transferred_bytes: sent,
                            status: "transferring".into(),
                            error: None,
                            saved_path: None,
                            timestamp: Utc::now(),
                        }));
                    })
                    .await;

                if let Ok(mut guard) = ctrl.active_transfers.lock() {
                    guard.remove(&transfer_id);
                }

                match result {
                    Ok(()) => {
                        let _ = ctrl
                            .ui_tx
                            .send(UiEvent::TransferUpdated(TransferProgress {
                                id: transfer_id,
                                direction: "send".into(),
                                file_name: file_name.clone(),
                                peer_name: peer_name.clone(),
                                total_bytes,
                                transferred_bytes: total_bytes,
                                status: "completed".into(),
                                error: None,
                                saved_path: None,
                                timestamp: Utc::now(),
                            }))
                            .await;
                        ctrl.toast_info(format!("Sent {file_name} to {peer_name}"));
                        if ctrl.current_config().notifications {
                            desktop::notify(
                                "Taildrop Sent",
                                &format!("{file_name} sent to {peer_name}"),
                            );
                        }
                    }
                    Err(err) => {
                        let _ = ctrl
                            .ui_tx
                            .send(UiEvent::TransferUpdated(TransferProgress {
                                id: transfer_id,
                                direction: "send".into(),
                                file_name: file_name.clone(),
                                peer_name: peer_name.clone(),
                                total_bytes,
                                transferred_bytes: 0,
                                status: "failed".into(),
                                error: Some(err.to_string()),
                                saved_path: None,
                                timestamp: Utc::now(),
                            }))
                            .await;
                        ctrl.toast_error(format!("Send {file_name}: {err}"));
                    }
                }
            }
        });
    }

    pub fn receive_waiting_file(&self, name: String, dest_dir: PathBuf) {
        let ctrl = self.clone();
        self.rt.spawn(async move {
            let transfer_id = format!("recv-{}-{}", Utc::now().timestamp_millis(), name);
            let cancel_flag = Arc::new(AtomicBool::new(false));
            if let Ok(mut guard) = ctrl.active_transfers.lock() {
                guard.insert(transfer_id.clone(), cancel_flag.clone());
            }

            let initial_size = ctrl
                .current_state()
                .waiting_files
                .iter()
                .find(|f| f.name == name)
                .map(|f| f.size)
                .unwrap_or(0);

            let _ = ctrl
                .ui_tx
                .send(UiEvent::TransferUpdated(TransferProgress {
                    id: transfer_id.clone(),
                    direction: "receive".into(),
                    file_name: name.clone(),
                    peer_name: "Taildrop".into(),
                    total_bytes: initial_size,
                    transferred_bytes: 0,
                    status: "transferring".into(),
                    error: None,
                    saved_path: None,
                    timestamp: Utc::now(),
                }))
                .await;

            let tx_prog = ctrl.ui_tx.clone();
            let tid = transfer_id.clone();
            let fname = name.clone();
            let res = ctrl
                .backend
                .receive_waiting_file(&name, &dest_dir, cancel_flag, move |recvd, total| {
                    let _ = tx_prog.try_send(UiEvent::TransferUpdated(TransferProgress {
                        id: tid.clone(),
                        direction: "receive".into(),
                        file_name: fname.clone(),
                        peer_name: "Taildrop".into(),
                        total_bytes: total.max(initial_size),
                        transferred_bytes: recvd,
                        status: "transferring".into(),
                        error: None,
                        saved_path: None,
                        timestamp: Utc::now(),
                    }));
                })
                .await;

            if let Ok(mut guard) = ctrl.active_transfers.lock() {
                guard.remove(&transfer_id);
            }

            match res {
                Ok(saved_path) => {
                    let size = tokio::fs::metadata(&saved_path)
                        .await
                        .map(|m| m.len())
                        .unwrap_or(initial_size);
                    let _ = ctrl
                        .ui_tx
                        .send(UiEvent::TransferUpdated(TransferProgress {
                            id: transfer_id,
                            direction: "receive".into(),
                            file_name: name.clone(),
                            peer_name: "Taildrop".into(),
                            total_bytes: size,
                            transferred_bytes: size,
                            status: "completed".into(),
                            error: None,
                            saved_path: Some(saved_path.to_string_lossy().to_string()),
                            timestamp: Utc::now(),
                        }))
                        .await;
                    ctrl.refresh_now().await;
                    ctrl.toast_info(format!("Saved {name} to {}", saved_path.display()));
                    if ctrl.current_config().notifications {
                        let folder = saved_path
                            .parent()
                            .map(|p| p.to_string_lossy().to_string())
                            .unwrap_or_else(|| ctrl.current_config().download_dir);
                        let saved_str = saved_path.to_string_lossy().to_string();
                        let snippet = if desktop::is_snippet_candidate(&name, size) {
                            tokio::fs::read(&saved_path)
                                .await
                                .ok()
                                .and_then(|b| desktop::parse_taildrop_snippet(&name, &b))
                        } else {
                            None
                        };

                        match snippet {
                            Some(desktop::TaildropSnippet::Link { url }) => {
                                let preview = desktop::truncate_preview(&url, 140);
                                let ctrl_n = ctrl.clone();
                                desktop::notify_with_actions(
                                    "Taildrop Link Saved",
                                    &format!("{preview}\nSaved to {saved_str}"),
                                    &[
                                        ("copy", "Copy Link"),
                                        ("open", "Open Link"),
                                        ("folder", "Open Folder"),
                                    ],
                                    move |action| match action.as_str() {
                                        "copy" => {
                                            if let Err(err) = desktop::copy_to_clipboard(&url) {
                                                ctrl_n.toast_error(err);
                                            } else {
                                                ctrl_n.toast_info("Copied Taildrop link to clipboard");
                                            }
                                        }
                                        "open" => {
                                            if let Err(err) = desktop::open_url(&url) {
                                                ctrl_n.toast_error(err);
                                            }
                                        }
                                        "folder" => {
                                            let _ = desktop::open_url(&folder);
                                        }
                                        _ => {}
                                    },
                                );
                            }
                            Some(desktop::TaildropSnippet::Text { text }) => {
                                let preview = desktop::truncate_preview(&text, 140);
                                let ctrl_n = ctrl.clone();
                                desktop::notify_with_actions(
                                    "Taildrop Text Saved",
                                    &format!("{preview}\nSaved to {saved_str}"),
                                    &[("copy", "Copy to Clipboard"), ("folder", "Open Folder")],
                                    move |action| match action.as_str() {
                                        "copy" => {
                                            if let Err(err) = desktop::copy_to_clipboard(&text) {
                                                ctrl_n.toast_error(err);
                                            } else {
                                                ctrl_n.toast_info("Copied Taildrop text to clipboard");
                                            }
                                        }
                                        "folder" => {
                                            let _ = desktop::open_url(&folder);
                                        }
                                        _ => {}
                                    },
                                );
                            }
                            None => {
                                let ctrl_n = ctrl.clone();
                                desktop::notify_with_actions(
                                    "Taildrop Saved",
                                    &format!("Saved to {saved_str}"),
                                    &[("copy_path", "Copy Path"), ("folder", "Open Folder")],
                                    move |action| match action.as_str() {
                                        "copy_path" => {
                                            if let Err(err) = desktop::copy_to_clipboard(&saved_str)
                                            {
                                                ctrl_n.toast_error(err);
                                            } else {
                                                ctrl_n.toast_info("Copied file path to clipboard");
                                            }
                                        }
                                        "folder" => {
                                            let _ = desktop::open_url(&folder);
                                        }
                                        _ => {}
                                    },
                                );
                            }
                        }
                    }
                }
                Err(err) => {
                    let _ = ctrl
                        .ui_tx
                        .send(UiEvent::TransferUpdated(TransferProgress {
                            id: transfer_id,
                            direction: "receive".into(),
                            file_name: name.clone(),
                            peer_name: "Taildrop".into(),
                            total_bytes: initial_size,
                            transferred_bytes: 0,
                            status: "failed".into(),
                            error: Some(err.to_string()),
                            saved_path: None,
                            timestamp: Utc::now(),
                        }))
                        .await;
                    ctrl.toast_error(format!("Receive {name}: {err}"));
                }
            }
        });
    }

    pub fn delete_waiting_file(&self, name: String) {
        let ctrl = self.clone();
        self.rt.spawn(async move {
            match ctrl.backend.delete_waiting_file(&name).await {
                Ok(()) => {
                    ctrl.refresh_now().await;
                    ctrl.toast_info(format!("Dismissed {name}"));
                }
                Err(err) => ctrl.toast_error(format!("Failed to delete {name}: {err}")),
            }
        });
    }

    fn delete_waiting_file_silent(&self, name: String) {
        let ctrl = self.clone();
        self.rt.spawn(async move {
            if ctrl.backend.delete_waiting_file(&name).await.is_ok() {
                ctrl.refresh_now().await;
            }
        });
    }

    /// Copy the text or URL inside an incoming Taildrop snippet file to the system clipboard.
    pub fn copy_waiting_snippet(&self, name: String) {
        let ctrl = self.clone();
        self.rt.spawn(async move {
            match ctrl
                .backend
                .read_waiting_file_bytes(&name, desktop::MAX_SNIPPET_BYTES as usize)
                .await
            {
                Ok(bytes) => {
                    let (payload, kind) = match desktop::parse_taildrop_snippet(&name, &bytes) {
                        Some(desktop::TaildropSnippet::Link { url }) => (url, "link"),
                        Some(desktop::TaildropSnippet::Text { text }) => (text, "text"),
                        None => (String::from_utf8_lossy(&bytes).trim().to_string(), "text"),
                    };
                    if payload.is_empty() {
                        ctrl.toast_error(format!("{name} is empty"));
                        return;
                    }
                    if let Err(err) = desktop::copy_to_clipboard(&payload) {
                        ctrl.toast_error(err);
                    } else {
                        ctrl.toast_info(format!("Copied {kind} from {name} to clipboard"));
                        let _ = ctrl.backend.delete_waiting_file(&name).await;
                        ctrl.refresh_now().await;
                    }
                }
                Err(err) => ctrl.toast_error(format!("Failed to read {name}: {err}")),
            }
        });
    }

    /// Open the URL inside an incoming Taildrop link file (`.url`, `.inetloc`, `.webloc`, or `.txt`).
    pub fn open_waiting_link(&self, name: String) {
        let ctrl = self.clone();
        self.rt.spawn(async move {
            match ctrl
                .backend
                .read_waiting_file_bytes(&name, desktop::MAX_SNIPPET_BYTES as usize)
                .await
            {
                Ok(bytes) => match desktop::parse_taildrop_snippet(&name, &bytes) {
                    Some(desktop::TaildropSnippet::Link { url }) => {
                        if let Err(err) = desktop::open_url(&url) {
                            ctrl.toast_error(err);
                        } else {
                            ctrl.toast_info(format!("Opened {url}"));
                            let _ = ctrl.backend.delete_waiting_file(&name).await;
                            ctrl.refresh_now().await;
                        }
                    }
                    _ => ctrl.toast_error(format!("No URL found in {name}")),
                },
                Err(err) => ctrl.toast_error(format!("Failed to read {name}: {err}")),
            }
        });
    }

    /// Send the current clipboard text or URL to a Taildrop peer (as `.url` for links, `.txt` for text).
    pub fn send_clipboard_to_peer(&self, peer_id: String, peer_name: String) {
        let ctrl = self.clone();
        self.rt.spawn(async move {
            let text = match tokio::task::spawn_blocking(desktop::read_clipboard).await {
                Ok(Ok(t)) => t,
                Ok(Err(err)) => {
                    ctrl.toast_error(err);
                    return;
                }
                Err(err) => {
                    ctrl.toast_error(format!("Clipboard read failed: {err}"));
                    return;
                }
            };
            let (filename, content) = desktop::format_clipboard_for_taildrop(&text);
            let dir = std::env::temp_dir().join(format!(
                "tailscale-clip-{}",
                Utc::now().timestamp_millis()
            ));
            if let Err(err) = tokio::fs::create_dir_all(&dir).await {
                ctrl.toast_error(format!("Temp dir failed: {err}"));
                return;
            }
            let file_path = dir.join(filename);
            if let Err(err) = tokio::fs::write(&file_path, content.as_bytes()).await {
                ctrl.toast_error(format!("Failed to stage clipboard file: {err}"));
                return;
            }
            ctrl.send_files(peer_id, peer_name, vec![file_path]);
        });
    }
}
