use crate::controller::AppController;
use crate::desktop;
use crate::tailscale::types::{format_bytes, AppState, FileTarget, TransferProgress};
use gtk4::gdk;
use gtk4::gio;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;

#[derive(Clone)]
pub struct TaildropPage {
    pub root: gtk4::Widget,
    ctrl: AppController,
    target_combo: adw::ComboRow,
    targets: Rc<RefCell<Vec<FileTarget>>>,
    queued_group: adw::PreferencesGroup,
    queued_rows: Rc<RefCell<Vec<gtk4::Widget>>>,
    queued_files: Rc<RefCell<Vec<PathBuf>>>,
    incoming_group: adw::PreferencesGroup,
    incoming_rows: Rc<RefCell<Vec<gtk4::Widget>>>,
    transfers_group: adw::PreferencesGroup,
    transfer_rows: Rc<RefCell<Vec<gtk4::Widget>>>,
    transfers: Rc<RefCell<VecDeque<TransferProgress>>>,
    download_dir_row: adw::ActionRow,
    auto_accept_row: adw::SwitchRow,
    syncing: Rc<Cell<bool>>,
}

impl TaildropPage {
    pub fn new(ctrl: AppController) -> Self {
        let page = adw::PreferencesPage::new();
        let targets: Rc<RefCell<Vec<FileTarget>>> = Rc::new(RefCell::new(Vec::new()));
        let queued_files: Rc<RefCell<Vec<PathBuf>>> = Rc::new(RefCell::new(Vec::new()));

        // 0. Queued Files from file manager / CLI --send (hidden when empty)
        let queued_group = adw::PreferencesGroup::builder()
            .title("Ready to Send")
            .description("Select a recipient device below and click Send Now")
            .visible(false)
            .build();

        let queued_header_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        let clear_queue_btn = gtk4::Button::builder()
            .label("Clear")
            .valign(gtk4::Align::Center)
            .build();
        clear_queue_btn.add_css_class("flat");
        let send_queue_btn = gtk4::Button::builder()
            .label("Send Now")
            .valign(gtk4::Align::Center)
            .build();
        send_queue_btn.add_css_class("suggested-action");
        queued_header_box.append(&clear_queue_btn);
        queued_header_box.append(&send_queue_btn);
        queued_group.set_header_suffix(Some(&queued_header_box));
        page.add(&queued_group);

        // 1. Send Files group
        let send_group = adw::PreferencesGroup::builder()
            .title("Send Files (Taildrop)")
            .description("Send files directly to your other Tailscale devices over WireGuard")
            .build();

        let target_combo = adw::ComboRow::builder()
            .title("Recipient Device")
            .subtitle("Choose one of your devices to send files to")
            .build();
        send_group.add(&target_combo);

        // Drag-and-drop zone + Choose Files button
        let drop_box = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
        drop_box.add_css_class("drop-zone");
        drop_box.set_margin_top(10);
        drop_box.set_halign(gtk4::Align::Fill);

        let drop_icon = gtk4::Image::from_icon_name("document-send-symbolic");
        drop_icon.set_pixel_size(32);
        drop_box.append(&drop_icon);

        let drop_title = gtk4::Label::new(Some("Drop files here to send via Taildrop"));
        drop_title.add_css_class("heading");
        drop_box.append(&drop_title);

        let drop_sub = gtk4::Label::new(Some(
            "Or pick files from your computer, or share your clipboard (links & text)",
        ));
        drop_sub.add_css_class("dim-caption");
        drop_box.append(&drop_sub);

        let drop_actions = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        drop_actions.set_halign(gtk4::Align::Center);
        drop_actions.set_margin_top(4);

        let pick_btn = gtk4::Button::builder().label("Choose Files…").build();
        pick_btn.add_css_class("suggested-action");
        pick_btn.add_css_class("pill");
        drop_actions.append(&pick_btn);

        let send_clip_btn = gtk4::Button::builder()
            .label("Send Clipboard")
            .tooltip_text("Send clipboard URL (.url) or text (.txt) to the selected device")
            .build();
        send_clip_btn.add_css_class("pill");
        drop_actions.append(&send_clip_btn);

        drop_box.append(&drop_actions);

        send_group.add(&drop_box);
        page.add(&send_group);

        // 2. Incoming Files (Waiting Inbox)
        let incoming_group = adw::PreferencesGroup::builder()
            .title("Incoming Files")
            .description("Files sent to this Linux device via Taildrop")
            .build();
        page.add(&incoming_group);

        // 3. Taildrop Settings
        let settings_group = adw::PreferencesGroup::builder()
            .title("Taildrop Settings")
            .build();

        let cfg = ctrl.current_config();
        let download_dir_row = adw::ActionRow::builder()
            .title("Download Folder")
            .subtitle(&cfg.download_dir)
            .build();

        let open_folder_btn = gtk4::Button::builder()
            .icon_name("folder-open-symbolic")
            .valign(gtk4::Align::Center)
            .tooltip_text("Open download folder")
            .build();
        open_folder_btn.add_css_class("flat");
        {
            let ctrl_c = ctrl.clone();
            open_folder_btn.connect_clicked(move |_| {
                let dir = ctrl_c.current_config().download_dir;
                let _ = desktop::open_url(&dir);
            });
        }
        download_dir_row.add_suffix(&open_folder_btn);

        let choose_dir_btn = gtk4::Button::builder()
            .label("Change…")
            .valign(gtk4::Align::Center)
            .build();
        choose_dir_btn.add_css_class("flat");
        download_dir_row.add_suffix(&choose_dir_btn);
        settings_group.add(&download_dir_row);

        let auto_accept_row = adw::SwitchRow::builder()
            .title("Auto-Accept Incoming Files")
            .subtitle("Automatically save incoming Taildrop files to your download folder")
            .active(cfg.auto_accept_taildrop)
            .build();
        settings_group.add(&auto_accept_row);
        page.add(&settings_group);

        // 4. Recent & Active Transfers
        let transfers_group = adw::PreferencesGroup::builder()
            .title("Transfers")
            .build();
        page.add(&transfers_group);

        let syncing = Rc::new(Cell::new(false));

        let this = Self {
            root: page.upcast(),
            ctrl: ctrl.clone(),
            target_combo: target_combo.clone(),
            targets: targets.clone(),
            queued_group,
            queued_rows: Rc::new(RefCell::new(Vec::new())),
            queued_files,
            incoming_group,
            incoming_rows: Rc::new(RefCell::new(Vec::new())),
            transfers_group,
            transfer_rows: Rc::new(RefCell::new(Vec::new())),
            transfers: Rc::new(RefCell::new(VecDeque::new())),
            download_dir_row: download_dir_row.clone(),
            auto_accept_row: auto_accept_row.clone(),
            syncing: syncing.clone(),
        };

        // Wire Send Now and Clear buttons for queued CLI/file-manager files
        {
            let this_c = this.clone();
            clear_queue_btn.connect_clicked(move |_| {
                this_c.queued_files.borrow_mut().clear();
                this_c.rebuild_queued_files();
            });
        }
        {
            let this_c = this.clone();
            send_queue_btn.connect_clicked(move |_| {
                let Some((peer_id, peer_name)) = this_c.selected_target() else {
                    this_c
                        .ctrl
                        .toast_error("Select a recipient device before sending files");
                    return;
                };
                let paths: Vec<PathBuf> = this_c.queued_files.borrow_mut().drain(..).collect();
                this_c.rebuild_queued_files();
                if !paths.is_empty() {
                    this_c.ctrl.send_files(peer_id, peer_name, paths);
                }
            });
        }

        // Wire Choose Files button
        {
            let this_c = this.clone();
            pick_btn.connect_clicked(move |btn| {
                let Some((peer_id, peer_name)) = this_c.selected_target() else {
                    this_c
                        .ctrl
                        .toast_error("Select a recipient device before sending files");
                    return;
                };
                let dialog = gtk4::FileDialog::builder()
                    .title(format!("Send files to {peer_name}"))
                    .build();
                let parent = btn.root().and_downcast::<gtk4::Window>();
                let ctrl_c = this_c.ctrl.clone();
                dialog.open_multiple(parent.as_ref(), gio::Cancellable::NONE, move |res| {
                    if let Ok(list) = res {
                        let mut paths = Vec::new();
                        for idx in 0..list.n_items() {
                            if let Some(obj) = list.item(idx) {
                                if let Ok(file) = obj.downcast::<gio::File>() {
                                    if let Some(p) = file.path() {
                                        paths.push(p);
                                    }
                                }
                            }
                        }
                        if !paths.is_empty() {
                            ctrl_c.send_files(peer_id, peer_name, paths);
                        }
                    }
                });
            });
        }

        // Wire Drag-and-Drop onto drop_box
        // Wire Send Clipboard button
        {
            let this_c = this.clone();
            send_clip_btn.connect_clicked(move |_| {
                let Some((peer_id, peer_name)) = this_c.selected_target() else {
                    this_c
                        .ctrl
                        .toast_error("Select a recipient device before sending clipboard");
                    return;
                };
                this_c.ctrl.send_clipboard_to_peer(peer_id, peer_name);
            });
        }

        // Wire GTK4 Drag-and-Drop onto drop_box
        {
            let drop_target =
                gtk4::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
            let drop_box_enter = drop_box.clone();
            drop_target.connect_enter(move |_, _, _| {
                drop_box_enter.add_css_class("drop-zone-hover");
                gdk::DragAction::COPY
            });
            let drop_box_leave = drop_box.clone();
            drop_target.connect_leave(move |_| {
                drop_box_leave.remove_css_class("drop-zone-hover");
            });

            let this_c = this.clone();
            let drop_box_drop = drop_box.clone();
            drop_target.connect_drop(move |_, value, _, _| {
                drop_box_drop.remove_css_class("drop-zone-hover");
                let Ok(file_list) = value.get::<gdk::FileList>() else {
                    return false;
                };
                let Some((peer_id, peer_name)) = this_c.selected_target() else {
                    this_c
                        .ctrl
                        .toast_error("Select a recipient device before dropping files");
                    return false;
                };
                let paths: Vec<PathBuf> = file_list
                    .files()
                    .into_iter()
                    .filter_map(|f| f.path())
                    .collect();
                if paths.is_empty() {
                    return false;
                }
                this_c.ctrl.send_files(peer_id, peer_name, paths);
                true
            });
            drop_box.add_controller(drop_target);
        }

        // Wire Download Folder picker
        {
            let ctrl_c = ctrl.clone();
            let dir_row_c = download_dir_row.clone();
            choose_dir_btn.connect_clicked(move |btn| {
                let dialog = gtk4::FileDialog::builder()
                    .title("Choose Taildrop Download Folder")
                    .build();
                let parent = btn.root().and_downcast::<gtk4::Window>();
                let ctrl_inner = ctrl_c.clone();
                let row_inner = dir_row_c.clone();
                dialog.select_folder(parent.as_ref(), gio::Cancellable::NONE, move |res| {
                    if let Ok(folder) = res {
                        if let Some(path) = folder.path() {
                            let path_str = path.to_string_lossy().to_string();
                            let mut next = ctrl_inner.current_config();
                            next.download_dir = path_str.clone();
                            ctrl_inner.update_config(next);
                            row_inner.set_subtitle(&path_str);
                        }
                    }
                });
            });
        }

        // Wire Auto-accept switch
        {
            let ctrl_c = ctrl.clone();
            let syncing_c = syncing.clone();
            auto_accept_row.connect_active_notify(move |sw| {
                if syncing_c.get() {
                    return;
                }
                let mut next = ctrl_c.current_config();
                next.auto_accept_taildrop = sw.is_active();
                ctrl_c.update_config(next);
            });
        }

        this.rebuild_transfers();
        this
    }

    fn selected_target(&self) -> Option<(String, String)> {
        let idx = self.target_combo.selected() as usize;
        let targets = self.targets.borrow();
        targets.get(idx).map(|t| (t.id.clone(), t.name.clone()))
    }

    pub fn queue_files(&self, paths: Vec<PathBuf>) {
        {
            let mut q = self.queued_files.borrow_mut();
            for p in paths {
                if !q.contains(&p) {
                    q.push(p);
                }
            }
        }
        self.rebuild_queued_files();
    }

    fn rebuild_queued_files(&self) {
        for w in self.queued_rows.borrow_mut().drain(..) {
            self.queued_group.remove(&w);
        }

        let files = self.queued_files.borrow().clone();
        self.queued_group.set_visible(!files.is_empty());

        for path in files {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("file")
                .to_string();
            let size_str = std::fs::metadata(&path)
                .map(|m| format_bytes(m.len()))
                .unwrap_or_else(|_| "Missing file".to_string());
            let row = adw::ActionRow::builder()
                .title(&name)
                .subtitle(format!("{} • {}", size_str, path.display()))
                .build();

            let remove_btn = gtk4::Button::builder()
                .icon_name("list-remove-symbolic")
                .valign(gtk4::Align::Center)
                .tooltip_text("Remove from queue")
                .build();
            remove_btn.add_css_class("flat");
            {
                let this_c = self.clone();
                let path_c = path.clone();
                remove_btn.connect_clicked(move |_| {
                    this_c.queued_files.borrow_mut().retain(|p| *p != path_c);
                    this_c.rebuild_queued_files();
                });
            }
            row.add_suffix(&remove_btn);
            self.queued_group.add(&row);
            self.queued_rows.borrow_mut().push(row.upcast());
        }
    }

    pub fn update(&self, state: &AppState) {
        // Preserve currently selected target ID across refreshes
        let prev_id = self.selected_target().map(|(id, _)| id);

        *self.targets.borrow_mut() = state.file_targets.clone();
        let labels: Vec<String> = state
            .file_targets
            .iter()
            .map(|t| {
                let dot = if t.online { "●" } else { "○" };
                format!("{dot} {} ({} • {})", t.name, t.os, t.ip)
            })
            .collect();
        let str_refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
        let model = gtk4::StringList::new(&str_refs);
        self.target_combo.set_model(Some(&model));

        if let Some(prev) = prev_id {
            if let Some(pos) = state.file_targets.iter().position(|t| t.id == prev) {
                self.target_combo.set_selected(pos as u32);
            }
        }

        // Sync download config display
        let cfg = self.ctrl.current_config();
        self.download_dir_row.set_subtitle(&cfg.download_dir);
        self.syncing.set(true);
        self.auto_accept_row.set_active(cfg.auto_accept_taildrop);
        self.syncing.set(false);

        // Rebuild incoming waiting files
        for w in self.incoming_rows.borrow_mut().drain(..) {
            self.incoming_group.remove(&w);
        }

        if state.waiting_files.is_empty() {
            let empty = adw::ActionRow::builder()
                .title("No incoming files waiting")
                .subtitle("Files sent to this device from your other Tailscale devices will appear here")
                .sensitive(false)
                .build();
            self.incoming_group.add(&empty);
            self.incoming_rows.borrow_mut().push(empty.upcast());
        } else {
            for file in &state.waiting_files {
                let row = adw::ActionRow::builder()
                    .title(&file.name)
                    .subtitle(format_bytes(file.size))
                    .build();

                if desktop::is_snippet_candidate(&file.name, file.size) {
                    if desktop::is_link_shortcut(&file.name) {
                        let open_btn = gtk4::Button::builder()
                            .icon_name("adw-external-link-symbolic")
                            .valign(gtk4::Align::Center)
                            .tooltip_text("Open link in browser")
                            .build();
                        open_btn.add_css_class("flat");
                        let ctrl = self.ctrl.clone();
                        let name = file.name.clone();
                        open_btn.connect_clicked(move |_| {
                            ctrl.open_waiting_link(name.clone());
                        });
                        row.add_suffix(&open_btn);
                    }

                    let copy_btn = gtk4::Button::builder()
                        .icon_name("edit-copy-symbolic")
                        .valign(gtk4::Align::Center)
                        .tooltip_text("Copy text or link to clipboard")
                        .build();
                    copy_btn.add_css_class("flat");
                    let ctrl = self.ctrl.clone();
                    let name = file.name.clone();
                    copy_btn.connect_clicked(move |_| {
                        ctrl.copy_waiting_snippet(name.clone());
                    });
                    row.add_suffix(&copy_btn);
                }

                let save_btn = gtk4::Button::builder()
                    .label("Save")
                    .valign(gtk4::Align::Center)
                    .build();
                save_btn.add_css_class("suggested-action");
                {
                    let ctrl = self.ctrl.clone();
                    let name = file.name.clone();
                    save_btn.connect_clicked(move |_| {
                        let dest = PathBuf::from(ctrl.current_config().download_dir);
                        ctrl.receive_waiting_file(name.clone(), dest);
                    });
                }
                row.add_suffix(&save_btn);

                let save_as_btn = gtk4::Button::builder()
                    .label("Save As…")
                    .valign(gtk4::Align::Center)
                    .build();
                save_as_btn.add_css_class("flat");
                {
                    let ctrl = self.ctrl.clone();
                    let name = file.name.clone();
                    save_as_btn.connect_clicked(move |btn| {
                        let dialog = gtk4::FileDialog::builder()
                            .title(format!("Save {name} to folder"))
                            .build();
                        let parent = btn.root().and_downcast::<gtk4::Window>();
                        let ctrl_c = ctrl.clone();
                        let name_c = name.clone();
                        dialog.select_folder(parent.as_ref(), gio::Cancellable::NONE, move |res| {
                            if let Ok(folder) = res {
                                if let Some(path) = folder.path() {
                                    ctrl_c.receive_waiting_file(name_c, path);
                                }
                            }
                        });
                    });
                }
                row.add_suffix(&save_as_btn);

                let del_btn = gtk4::Button::builder()
                    .icon_name("user-trash-symbolic")
                    .valign(gtk4::Align::Center)
                    .tooltip_text("Dismiss file")
                    .build();
                del_btn.add_css_class("flat");
                {
                    let ctrl = self.ctrl.clone();
                    let name = file.name.clone();
                    del_btn.connect_clicked(move |_| {
                        ctrl.delete_waiting_file(name.clone());
                    });
                }
                row.add_suffix(&del_btn);

                self.incoming_group.add(&row);
                self.incoming_rows.borrow_mut().push(row.upcast());
            }
        }
    }

    pub fn update_transfer(&self, progress: TransferProgress) {
        {
            let mut list = self.transfers.borrow_mut();
            if let Some(existing) = list.iter_mut().find(|t| t.id == progress.id) {
                *existing = progress;
            } else {
                list.push_front(progress);
                while list.len() > 20 {
                    list.pop_back();
                }
            }
        }
        self.rebuild_transfers();
    }

    fn rebuild_transfers(&self) {
        for w in self.transfer_rows.borrow_mut().drain(..) {
            self.transfers_group.remove(&w);
        }

        let list = self.transfers.borrow();
        if list.is_empty() {
            let empty = adw::ActionRow::builder()
                .title("No recent transfers")
                .sensitive(false)
                .build();
            self.transfers_group.add(&empty);
            self.transfer_rows.borrow_mut().push(empty.upcast());
            return;
        }

        for t in list.iter() {
            let arrow = if t.direction == "send" { "↑" } else { "↓" };
            let subtitle = match t.status.as_str() {
                "transferring" => format!(
                    "{} {} / {} ({:.0}%)",
                    t.peer_name,
                    format_bytes(t.transferred_bytes),
                    format_bytes(t.total_bytes),
                    t.fraction() * 100.0
                ),
                "completed" => {
                    if let Some(ref saved) = t.saved_path {
                        format!("Saved to {saved} ({})", format_bytes(t.total_bytes))
                    } else {
                        format!("Sent to {} ({})", t.peer_name, format_bytes(t.total_bytes))
                    }
                }
                _ => format!(
                    "Failed: {}",
                    t.error.as_deref().unwrap_or("Unknown error")
                ),
            };

            let row = adw::ActionRow::builder()
                .title(format!("{arrow} {}", t.file_name))
                .subtitle(&subtitle)
                .build();

            if t.status == "transferring" {
                let bar = gtk4::ProgressBar::new();
                bar.set_fraction(t.fraction());
                bar.set_valign(gtk4::Align::Center);
                bar.set_width_request(120);
                row.add_suffix(&bar);

                let cancel_btn = gtk4::Button::builder()
                    .icon_name("process-stop-symbolic")
                    .valign(gtk4::Align::Center)
                    .tooltip_text("Cancel transfer")
                    .build();
                cancel_btn.add_css_class("flat");
                let ctrl = self.ctrl.clone();
                let tid = t.id.clone();
                cancel_btn.connect_clicked(move |_| {
                    ctrl.cancel_transfer(&tid);
                });
                row.add_suffix(&cancel_btn);
            } else if t.status == "completed" {
                let badge = gtk4::Label::new(Some("Done"));
                badge.add_css_class("badge-mullvad");
                badge.set_valign(gtk4::Align::Center);
                row.add_suffix(&badge);
            }

            self.transfers_group.add(&row);
            self.transfer_rows.borrow_mut().push(row.upcast());
        }
    }
}
