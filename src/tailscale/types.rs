use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Complete snapshot of Tailscale daemon state pushed to the GTK4 UI and system tray.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct AppState {
    pub backend_state: String,
    pub connected: bool,
    pub version: String,
    pub auth_url: Option<String>,
    pub magic_dns_suffix: String,
    pub tailnet_name: String,
    pub health: Vec<String>,
    pub operator_error: Option<String>,
    pub daemon_reachable: bool,
    pub demo_mode: bool,
    pub self_node: Option<PeerInfo>,
    pub peers: Vec<PeerInfo>,
    pub active_exit_node: Option<ActiveExitNode>,
    pub personal_exits: Vec<ExitNodeInfo>,
    pub mullvad_groups: Vec<MullvadCountryGroup>,
    pub prefs: PrefsInfo,
    pub current_profile: Option<ProfileInfo>,
    pub profiles: Vec<ProfileInfo>,
    pub waiting_files: Vec<WaitingFile>,
    pub file_targets: Vec<FileTarget>,
    pub serve_entries: Vec<ServeEntry>,
    pub updated_at: DateTime<Utc>,
}

impl AppState {
    /// Returns true if two snapshots have identical visible content (ignoring `updated_at`).
    pub fn content_eq(&self, other: &Self) -> bool {
        let mut a = self.clone();
        let b = other.clone();
        a.updated_at = b.updated_at;
        a == b
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PeerInfo {
    pub id: String,
    pub stable_id: String,
    pub host_name: String,
    pub dns_name: String,
    pub display_name: String,
    pub os: String,
    pub tailscale_ips: Vec<String>,
    pub ipv4: String,
    pub ipv6: String,
    pub online: bool,
    pub active: bool,
    pub exit_node: bool,
    pub exit_node_option: bool,
    pub is_self: bool,
    pub is_mine: bool,
    pub is_mullvad: bool,
    pub sharee_node: bool,
    pub user_id: i64,
    pub user_login_name: String,
    pub user_display_name: String,
    pub cur_addr: Option<String>,
    pub relay: Option<String>,
    pub connection_path: String, // "Direct LAN", "Direct", "DERP <region>", or ""
    pub is_direct_lan: bool,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
    pub last_seen: Option<String>,
    pub key_expiry: Option<String>,
    pub expired: bool,
    pub tags: Vec<String>,
    pub primary_routes: Vec<String>,
    pub ssh_host_keys: bool,
    pub country: Option<String>,
    pub country_code: Option<String>,
    pub city: Option<String>,
    pub city_code: Option<String>,
    pub priority: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ActiveExitNode {
    pub id: String,
    pub name: String,
    pub ip: String,
    pub is_mullvad: bool,
    pub country: Option<String>,
    pub country_code: Option<String>,
    pub city: Option<String>,
    pub online: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ExitNodeInfo {
    pub id: String,
    pub name: String,
    pub dns_name: String,
    pub ip: String,
    pub os: String,
    pub online: bool,
    pub active: bool,
    pub is_mullvad: bool,
    pub country: Option<String>,
    pub country_code: Option<String>,
    pub city: Option<String>,
    pub city_code: Option<String>,
    pub priority: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MullvadCityGroup {
    pub city: String,
    pub city_code: String,
    pub country: String,
    pub country_code: String,
    pub best_node_id: String,
    pub active: bool,
    pub online_count: usize,
    pub nodes: Vec<ExitNodeInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MullvadCountryGroup {
    pub country: String,
    pub country_code: String,
    pub flag: String,
    pub active: bool,
    pub best_node_id: String,
    pub server_count: usize,
    pub cities: Vec<MullvadCityGroup>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PrefsInfo {
    pub want_running: bool,
    pub corp_dns: bool,
    pub route_all: bool,
    pub allow_incoming: bool, // Inverted ShieldsUp for macOS/Windows UX parity
    pub exit_node_id: String,
    pub exit_node_allow_lan: bool,
    pub run_as_exit_node: bool,
    pub run_ssh: bool,
    pub auto_update_apply: bool,
    pub auto_update_check: bool,
    pub advertise_routes: Vec<String>,
    pub hostname: String,
    pub control_url: String,
    pub operator_user: String,
    pub logged_out: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PrefsPatch {
    pub want_running: Option<bool>,
    pub corp_dns: Option<bool>,
    pub route_all: Option<bool>,
    pub allow_incoming: Option<bool>,
    pub exit_node_id: Option<String>,
    pub exit_node_allow_lan: Option<bool>,
    pub run_as_exit_node: Option<bool>,
    pub run_ssh: Option<bool>,
    pub auto_update_apply: Option<bool>,
    pub advertise_routes: Option<Vec<String>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ProfileInfo {
    pub id: String,
    pub name: String,
    pub network_domain: String,
    pub login_name: String,
    pub display_name: String,
    pub profile_pic_url: Option<String>,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WaitingFile {
    pub name: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FileTarget {
    pub id: String,
    pub name: String,
    pub dns_name: String,
    pub ip: String,
    pub os: String,
    pub online: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct TransferProgress {
    pub id: String,
    pub direction: String, // "send" or "receive"
    pub file_name: String,
    pub peer_name: String,
    pub total_bytes: u64,
    pub transferred_bytes: u64,
    pub status: String, // "transferring", "completed", "failed"
    pub error: Option<String>,
    pub saved_path: Option<String>,
    pub timestamp: DateTime<Utc>,
}

impl TransferProgress {
    pub fn fraction(&self) -> f64 {
        if self.total_bytes == 0 {
            if self.status == "completed" {
                1.0
            } else {
                0.0
            }
        } else {
            (self.transferred_bytes as f64 / self.total_bytes as f64).clamp(0.0, 1.0)
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PingResult {
    pub ip: String,
    pub node_name: String,
    pub latency_ms: f64,
    pub endpoint: Option<String>,
    pub derp_region_code: Option<String>,
    pub derp_region_id: Option<i32>,
    pub is_direct: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SuggestedExitNode {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DerpLatency {
    pub region_id: i32,
    pub region_name: String,
    pub latency_ms: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct NetCheckReport {
    pub udp: bool,
    pub ipv4: bool,
    pub ipv6: bool,
    pub global_v4: Option<String>,
    pub global_v6: Option<String>,
    pub upnp: Option<bool>,
    pub pmp: Option<bool>,
    pub pcp: Option<bool>,
    pub captive_portal: Option<bool>,
    pub preferred_derp: i32,
    pub preferred_derp_name: String,
    pub derp_latencies: Vec<DerpLatency>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ServeEntry {
    pub url: String,
    pub mount_path: String,
    pub target: String,
    pub kind: String, // "Proxy", "Files", "Text", "TCP"
    pub is_funnel: bool,
}

/// Classifies a peer's active connection path into `(label, is_direct_lan)` from `cur_addr` and `relay`.
pub fn classify_connection_path(
    cur_addr: Option<&str>,
    relay: Option<&str>,
    active: bool,
) -> (String, bool) {
    if let Some(addr) = cur_addr.filter(|s| !s.is_empty()) {
        if let Ok(sock) = addr.parse::<std::net::SocketAddr>() {
            let is_lan = match sock.ip() {
                std::net::IpAddr::V4(v4) => {
                    v4.is_private() || v4.is_link_local() || v4.is_loopback()
                }
                std::net::IpAddr::V6(v6) => {
                    v6.is_unique_local() || v6.is_unicast_link_local() || v6.is_loopback()
                }
            };
            if is_lan {
                return ("Direct LAN".to_string(), true);
            }
            return ("Direct".to_string(), false);
        }
        return ("Direct".to_string(), false);
    }
    if active {
        if let Some(r) = relay.filter(|s| !s.is_empty()) {
            return (format!("DERP {r}"), false);
        }
    }
    (String::new(), false)
}

pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{size:.1} {}", UNITS[unit])
    }
}
