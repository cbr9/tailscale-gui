use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FavoriteExitNode {
    pub id: String,
    pub label: String,
}

/// Local GUI-only settings persisted in `~/.config/tailscale-gui/config.json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub download_dir: String,
    pub auto_accept_taildrop: bool,
    pub start_minimized: bool,
    pub start_on_login: bool,
    pub notifications: bool,
    pub color_scheme: String, // "system", "dark", "light"
    #[serde(default)]
    pub last_exit_node_id: String,
    #[serde(default)]
    pub last_exit_node_name: String,
    #[serde(default = "default_exit_mode")]
    pub exit_node_quick_mode: String, // "previous" or "recommended"
    #[serde(default)]
    pub favorite_exit_nodes: Vec<FavoriteExitNode>,
}

fn default_exit_mode() -> String {
    "previous".to_string()
}

impl Default for AppConfig {
    fn default() -> Self {
        let download_dir = dirs::download_dir()
            .or_else(|| dirs::home_dir().map(|h| h.join("Downloads")))
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .to_string_lossy()
            .to_string();

        Self {
            download_dir,
            auto_accept_taildrop: false,
            start_minimized: false,
            start_on_login: false,
            notifications: true,
            color_scheme: "system".to_string(),
            last_exit_node_id: String::new(),
            last_exit_node_name: String::new(),
            exit_node_quick_mode: default_exit_mode(),
            favorite_exit_nodes: Vec::new(),
        }
    }
}

pub fn default_config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from(".config"))
        .join("tailscale-gui")
        .join("config.json")
}

pub fn autostart_desktop_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from(".config"))
        .join("autostart")
        .join("io.github.cbr9.TailscaleGui.desktop")
}

impl AppConfig {
    pub fn load() -> Self {
        Self::load_from(&default_config_path())
    }

    pub fn load_from(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(raw) => serde_json::from_str::<AppConfig>(&raw).unwrap_or_default(),
            Err(_) => Self::default(),
        }
    }

    pub fn save(&self) -> Result<()> {
        self.save_to(&default_config_path())?;
        let _ = sync_autostart(self.start_on_login, self.start_minimized);
        Ok(())
    }

    pub fn save_to(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create config dir {}", parent.display()))?;
        }
        let json = serde_json::to_string_pretty(self)?;
        fs::write(path, json)
            .with_context(|| format!("failed to write config {}", path.display()))?;
        Ok(())
    }
}

pub fn sync_autostart(enabled: bool, minimized: bool) -> Result<()> {
    let path = autostart_desktop_path();
    if !enabled {
        if path.exists() {
            fs::remove_file(&path)?;
        }
        return Ok(());
    }

    let exe = std::env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| "tailscale-gui".to_string());

    let exec_line = if minimized {
        format!("{exe} --minimized")
    } else {
        exe
    };

    let content = format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name=Tailscale\n\
         Comment=Tailscale VPN GUI and system tray\n\
         Exec={exec_line}\n\
         Icon=io.github.cbr9.TailscaleGui\n\
         Terminal=false\n\
         Categories=Network;VPN;\n\
         StartupNotify=false\n\
         X-GNOME-Autostart-enabled=true\n"
    );

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&path, content)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn round_trip_config() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("config.json");
        let cfg = AppConfig {
            download_dir: "/home/user/Taildrop".into(),
            auto_accept_taildrop: true,
            start_minimized: true,
            start_on_login: false,
            notifications: true,
            color_scheme: "dark".into(),
            last_exit_node_id: "mv-de-fra-1".into(),
            last_exit_node_name: "Frankfurt, Germany".into(),
            exit_node_quick_mode: "previous".into(),
            favorite_exit_nodes: vec![FavoriteExitNode {
                id: "mv-de-fra-1".into(),
                label: "🇩🇪 Frankfurt, Germany".into(),
            }],
        };
        cfg.save_to(&file).unwrap();
        let loaded = AppConfig::load_from(&file);
        assert_eq!(cfg, loaded);
    }
}
