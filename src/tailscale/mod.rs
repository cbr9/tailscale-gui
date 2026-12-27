pub mod localapi;
pub mod mock;
pub mod mullvad;
pub mod types;

use crate::tailscale::localapi::{IpnBusEvent, LocalApiClient};
use crate::tailscale::mock::MockBackend;
use crate::tailscale::types::*;
use anyhow::Result;
use std::path::{Path, PathBuf};

/// Unified Tailscale backend supporting both live `tailscaled` LocalAPI and `--demo` mode.
#[derive(Clone)]
pub enum Backend {
    Live(LocalApiClient),
    Mock(MockBackend),
}

impl Backend {
    pub fn live(socket_path: impl Into<PathBuf>) -> Self {
        Self::Live(LocalApiClient::new(socket_path))
    }

    pub fn mock() -> Self {
        Self::Mock(MockBackend::new())
    }

    pub async fn fetch_state(&self) -> AppState {
        match self {
            Self::Live(c) => c.fetch_state().await,
            Self::Mock(m) => m.fetch_state().await,
        }
    }

    pub async fn edit_prefs(&self, patch: &PrefsPatch) -> Result<()> {
        match self {
            Self::Live(c) => c.edit_prefs(patch).await,
            Self::Mock(m) => m.edit_prefs(patch).await,
        }
    }

    pub async fn login_interactive(&self) -> Result<()> {
        match self {
            Self::Live(c) => c.login_interactive().await,
            Self::Mock(_) => Ok(()),
        }
    }

    pub async fn login_with_options(
        &self,
        control_url: Option<&str>,
        auth_key: Option<&str>,
    ) -> Result<()> {
        match self {
            Self::Live(c) => c.login_with_options(control_url, auth_key).await,
            Self::Mock(_) => Ok(()),
        }
    }

    pub async fn bugreport(&self) -> Result<String> {
        match self {
            Self::Live(c) => c.bugreport().await,
            Self::Mock(m) => m.bugreport().await,
        }
    }

    pub async fn logout(&self) -> Result<()> {
        match self {
            Self::Live(c) => c.logout().await,
            Self::Mock(m) => {
                m.edit_prefs(&PrefsPatch {
                    want_running: Some(false),
                    ..Default::default()
                })
                .await
            }
        }
    }

    pub async fn switch_profile(&self, profile_id: &str) -> Result<()> {
        match self {
            Self::Live(c) => c.switch_profile(profile_id).await,
            Self::Mock(m) => m.switch_profile(profile_id).await,
        }
    }

    pub async fn add_account(&self) -> Result<()> {
        match self {
            Self::Live(c) => c.add_account().await,
            Self::Mock(_) => Ok(()),
        }
    }

    pub async fn delete_profile(&self, profile_id: &str) -> Result<()> {
        match self {
            Self::Live(c) => c.delete_profile(profile_id).await,
            Self::Mock(m) => m.delete_profile(profile_id).await,
        }
    }

    pub async fn suggest_exit_node(&self) -> Result<SuggestedExitNode> {
        match self {
            Self::Live(c) => c.suggest_exit_node().await,
            Self::Mock(m) => m.suggest_exit_node().await,
        }
    }

    pub async fn ping(&self, ip: &str) -> Result<PingResult> {
        match self {
            Self::Live(c) => c.ping(ip).await,
            Self::Mock(m) => m.ping(ip).await,
        }
    }

    pub async fn netcheck(&self) -> Result<NetCheckReport> {
        match self {
            Self::Live(c) => c.netcheck().await,
            Self::Mock(m) => m.netcheck().await,
        }
    }

    pub async fn send_file<F>(
        &self,
        peer_id: &str,
        file_path: &Path,
        cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
        on_progress: F,
    ) -> Result<()>
    where
        F: FnMut(u64, u64) + Send,
    {
        match self {
            Self::Live(c) => c.send_file(peer_id, file_path, cancel, on_progress).await,
            Self::Mock(m) => m.send_file(peer_id, file_path, cancel, on_progress).await,
        }
    }

    pub async fn receive_waiting_file<F>(
        &self,
        name: &str,
        dest_dir: &Path,
        cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
        on_progress: F,
    ) -> Result<PathBuf>
    where
        F: FnMut(u64, u64) + Send,
    {
        match self {
            Self::Live(c) => c
                .receive_waiting_file(name, dest_dir, cancel, on_progress)
                .await,
            Self::Mock(m) => m
                .receive_waiting_file(name, dest_dir, cancel, on_progress)
                .await,
        }
    }

    pub async fn delete_waiting_file(&self, name: &str) -> Result<()> {
        match self {
            Self::Live(c) => c.delete_waiting_file(name).await,
            Self::Mock(m) => m.delete_waiting_file(name).await,
        }
    }

    pub async fn read_waiting_file_bytes(&self, name: &str, max_bytes: usize) -> Result<Vec<u8>> {
        match self {
            Self::Live(c) => c.read_waiting_file_bytes(name, max_bytes).await,
            Self::Mock(m) => m.read_waiting_file_bytes(name, max_bytes).await,
        }
    }

    pub async fn watch_ipn_bus<F>(&self, on_event: F) -> Result<()>
    where
        F: FnMut(IpnBusEvent) + Send,
    {
        match self {
            Self::Live(c) => c.watch_ipn_bus(on_event).await,
            Self::Mock(_) => {
                // Demo mode doesn't need a socket watcher; stay idle.
                futures_pending().await;
                Ok(())
            }
        }
    }
}

async fn futures_pending() {
    std::future::pending::<()>().await;
}
