use crate::tailscale::localapi::unique_dest_path;
use crate::tailscale::mullvad::build_exit_nodes;
use crate::tailscale::types::*;
use anyhow::{anyhow, Result};
use chrono::Utc;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::sync::Mutex;

/// Interactive mock backend (`--demo`) for testing every feature without a live `tailscaled`.
#[derive(Clone)]
pub struct MockBackend {
    inner: Arc<Mutex<MockState>>,
}

struct MockState {
    connected: bool,
    prefs: PrefsInfo,
    self_node: PeerInfo,
    peers: Vec<PeerInfo>,
    profiles: Vec<ProfileInfo>,
    waiting_files: Vec<WaitingFile>,
}

impl MockBackend {
    pub fn new() -> Self {
        let self_node = PeerInfo {
            id: "nodekey:self-demo".into(),
            stable_id: "self-linux-01".into(),
            host_name: "thinkpad-linux".into(),
            dns_name: "thinkpad-linux.tail9a2c1.ts.net.".into(),
            display_name: "thinkpad-linux".into(),
            os: "linux".into(),
            tailscale_ips: vec!["100.64.0.1".into(), "fd7a:115c:a1e0::1".into()],
            ipv4: "100.64.0.1".into(),
            ipv6: "fd7a:115c:a1e0::1".into(),
            online: true,
            active: true,
            is_self: true,
            is_mine: true,
            user_id: 1001,
            user_login_name: "alex@example.com".into(),
            user_display_name: "Alex Rivera".into(),
            relay: Some("fra".into()),
            key_expiry: Some("2027-06-20T12:00:00Z".into()),
            ..Default::default()
        };

        let peers = vec![
            PeerInfo {
                id: "nodekey:macbook".into(),
                stable_id: "peer-macbook".into(),
                host_name: "macbook-pro".into(),
                dns_name: "macbook-pro.tail9a2c1.ts.net.".into(),
                display_name: "macbook-pro".into(),
                os: "macOS".into(),
                tailscale_ips: vec!["100.64.0.2".into(), "fd7a:115c:a1e0::2".into()],
                ipv4: "100.64.0.2".into(),
                ipv6: "fd7a:115c:a1e0::2".into(),
                online: true,
                active: true,
                is_mine: true,
                user_id: 1001,
                user_login_name: "alex@example.com".into(),
                user_display_name: "Alex Rivera".into(),
                cur_addr: Some("192.168.1.42:41641".into()),
                relay: Some("fra".into()),
                rx_bytes: 18_420_000,
                tx_bytes: 5_210_000,
                ssh_host_keys: true,
                ..Default::default()
            },
            PeerInfo {
                id: "nodekey:iphone".into(),
                stable_id: "peer-iphone".into(),
                host_name: "iphone-16".into(),
                dns_name: "iphone-16.tail9a2c1.ts.net.".into(),
                display_name: "iphone-16".into(),
                os: "iOS".into(),
                tailscale_ips: vec!["100.64.0.3".into()],
                ipv4: "100.64.0.3".into(),
                online: true,
                is_mine: true,
                user_id: 1001,
                user_login_name: "alex@example.com".into(),
                user_display_name: "Alex Rivera".into(),
                relay: Some("fra".into()),
                ..Default::default()
            },
            PeerInfo {
                id: "nodekey:homelab".into(),
                stable_id: "peer-homelab".into(),
                host_name: "homelab-nas".into(),
                dns_name: "homelab-nas.tail9a2c1.ts.net.".into(),
                display_name: "homelab-nas".into(),
                os: "linux".into(),
                tailscale_ips: vec!["100.64.0.10".into(), "fd7a:115c:a1e0::10".into()],
                ipv4: "100.64.0.10".into(),
                ipv6: "fd7a:115c:a1e0::10".into(),
                online: true,
                active: true,
                exit_node_option: true,
                is_mine: true,
                user_id: 1001,
                user_login_name: "alex@example.com".into(),
                user_display_name: "Alex Rivera".into(),
                cur_addr: Some("203.0.113.15:41641".into()),
                primary_routes: vec!["192.168.10.0/24".into()],
                ssh_host_keys: true,
                ..Default::default()
            },
            PeerInfo {
                id: "nodekey:colleague".into(),
                stable_id: "peer-shared".into(),
                host_name: "build-runner".into(),
                dns_name: "build-runner.tail9a2c1.ts.net.".into(),
                display_name: "build-runner".into(),
                os: "linux".into(),
                tailscale_ips: vec!["100.64.0.55".into()],
                ipv4: "100.64.0.55".into(),
                online: false,
                is_mine: false,
                sharee_node: true,
                user_id: 2002,
                user_login_name: "sam@acme.dev".into(),
                user_display_name: "Sam Chen".into(),
                last_seen: Some("2026-12-26T18:10:00Z".into()),
                ..Default::default()
            },
            // Mullvad Exit Nodes across several countries and cities
            mullvad_peer("mv-de-fra-1", "de-fra-wg-001", "100.64.100.1", "Germany", "DE", "Frankfurt", "fra", 100),
            mullvad_peer("mv-de-fra-2", "de-fra-wg-002", "100.64.100.2", "Germany", "DE", "Frankfurt", "fra", 90),
            mullvad_peer("mv-de-ber-1", "de-ber-wg-001", "100.64.100.3", "Germany", "DE", "Berlin", "ber", 85),
            mullvad_peer("mv-se-sto-1", "se-sto-wg-001", "100.64.100.4", "Sweden", "SE", "Stockholm", "sto", 95),
            mullvad_peer("mv-se-got-1", "se-got-wg-001", "100.64.100.5", "Sweden", "SE", "Gothenburg", "got", 80),
            mullvad_peer("mv-ch-zrh-1", "ch-zrh-wg-001", "100.64.100.6", "Switzerland", "CH", "Zurich", "zrh", 98),
            mullvad_peer("mv-us-nyc-1", "us-nyc-wg-001", "100.64.100.7", "United States", "US", "New York", "nyc", 92),
            mullvad_peer("mv-us-sjc-1", "us-sjc-wg-001", "100.64.100.8", "United States", "US", "San Jose", "sjc", 88),
            mullvad_peer("mv-jp-tyo-1", "jp-tyo-wg-001", "100.64.100.9", "Japan", "JP", "Tokyo", "tyo", 86),
        ];

        let profiles = vec![
            ProfileInfo {
                id: "prof-personal".into(),
                name: "alex@example.com".into(),
                network_domain: "tail9a2c1.ts.net".into(),
                login_name: "alex@example.com".into(),
                display_name: "Alex Rivera".into(),
                profile_pic_url: None,
                active: true,
            },
            ProfileInfo {
                id: "prof-work".into(),
                name: "alex@acme.dev".into(),
                network_domain: "acme.ts.net".into(),
                login_name: "alex@acme.dev".into(),
                display_name: "Alex (Work)".into(),
                profile_pic_url: None,
                active: false,
            },
        ];

        let waiting_files = vec![
            WaitingFile {
                name: "architecture-notes.pdf".into(),
                size: 1_482_910,
            },
            WaitingFile {
                name: "screenshot-2026.png".into(),
                size: 412_300,
            },
        ];

        let prefs = PrefsInfo {
            want_running: true,
            corp_dns: true,
            route_all: true,
            allow_incoming: true,
            exit_node_id: String::new(),
            exit_node_allow_lan: true,
            run_as_exit_node: false,
            run_ssh: false,
            auto_update_apply: true,
            auto_update_check: true,
            advertise_routes: vec![],
            hostname: "thinkpad-linux".into(),
            control_url: "https://controlplane.tailscale.com".into(),
            operator_user: std::env::var("USER").unwrap_or_else(|_| "user".into()),
            logged_out: false,
        };

        Self {
            inner: Arc::new(Mutex::new(MockState {
                connected: true,
                prefs,
                self_node,
                peers,
                profiles,
                waiting_files,
            })),
        }
    }

    pub async fn fetch_state(&self) -> AppState {
        let guard = self.inner.lock().await;
        let (active_exit, personal_exits, mullvad_groups) =
            build_exit_nodes(&guard.peers, &guard.prefs.exit_node_id);

        let file_targets = guard
            .peers
            .iter()
            .filter(|p| p.is_mine && !p.is_mullvad)
            .map(|p| FileTarget {
                id: p.stable_id.clone(),
                name: p.display_name.clone(),
                dns_name: p.dns_name.trim_end_matches('.').to_string(),
                ip: p.ipv4.clone(),
                os: p.os.clone(),
                online: p.online,
            })
            .collect();

        let current_profile = guard.profiles.iter().find(|p| p.active).cloned();
        let tailnet_name = current_profile
            .as_ref()
            .map(|p| p.network_domain.clone())
            .unwrap_or_else(|| "tail9a2c1.ts.net".into());

        let peers: Vec<PeerInfo> = guard
            .peers
            .iter()
            .cloned()
            .map(|mut p| {
                let (path, is_lan) = classify_connection_path(
                    p.cur_addr.as_deref(),
                    p.relay.as_deref(),
                    p.active,
                );
                p.connection_path = path;
                p.is_direct_lan = is_lan;
                p
            })
            .collect();

        let serve_entries = vec![
            ServeEntry {
                url: format!("https://thinkpad-linux.{tailnet_name}"),
                mount_path: "/".into(),
                target: "http://127.0.0.1:3000".into(),
                kind: "Proxy".into(),
                is_funnel: true,
            },
            ServeEntry {
                url: format!("https://thinkpad-linux.{tailnet_name}/docs"),
                mount_path: "/docs".into(),
                target: "/home/alex/docs".into(),
                kind: "Files".into(),
                is_funnel: false,
            },
        ];

        AppState {
            backend_state: if guard.connected {
                "Running".into()
            } else {
                "Stopped".into()
            },
            connected: guard.connected,
            version: "1.82.0-demo".into(),
            auth_url: None,
            magic_dns_suffix: tailnet_name.clone(),
            tailnet_name,
            health: vec![],
            operator_error: None,
            daemon_reachable: true,
            demo_mode: true,
            self_node: Some(guard.self_node.clone()),
            peers,
            active_exit_node: active_exit,
            personal_exits,
            mullvad_groups,
            prefs: guard.prefs.clone(),
            current_profile,
            profiles: guard.profiles.clone(),
            waiting_files: guard.waiting_files.clone(),
            file_targets,
            serve_entries,
            updated_at: Utc::now(),
        }
    }

    pub async fn edit_prefs(&self, patch: &PrefsPatch) -> Result<()> {
        let mut guard = self.inner.lock().await;
        if let Some(v) = patch.want_running {
            guard.prefs.want_running = v;
            guard.connected = v;
        }
        if let Some(v) = patch.corp_dns {
            guard.prefs.corp_dns = v;
        }
        if let Some(v) = patch.route_all {
            guard.prefs.route_all = v;
        }
        if let Some(v) = patch.allow_incoming {
            guard.prefs.allow_incoming = v;
        }
        if let Some(ref exit_id) = patch.exit_node_id {
            guard.prefs.exit_node_id = exit_id.clone();
            for p in &mut guard.peers {
                p.exit_node = !exit_id.is_empty() && p.stable_id == *exit_id;
            }
        }
        if let Some(v) = patch.exit_node_allow_lan {
            guard.prefs.exit_node_allow_lan = v;
        }
        if let Some(v) = patch.run_as_exit_node {
            guard.prefs.run_as_exit_node = v;
        }
        if let Some(v) = patch.run_ssh {
            guard.prefs.run_ssh = v;
        }
        if let Some(v) = patch.auto_update_apply {
            guard.prefs.auto_update_apply = v;
        }
        if let Some(ref routes) = patch.advertise_routes {
            guard.prefs.advertise_routes = routes.clone();
        }
        Ok(())
    }

    pub async fn switch_profile(&self, profile_id: &str) -> Result<()> {
        let mut guard = self.inner.lock().await;
        if !guard.profiles.iter().any(|p| p.id == profile_id) {
            return Err(anyhow!("Profile not found: {profile_id}"));
        }
        for p in &mut guard.profiles {
            p.active = p.id == profile_id;
        }
        Ok(())
    }

    pub async fn delete_profile(&self, profile_id: &str) -> Result<()> {
        let mut guard = self.inner.lock().await;
        guard.profiles.retain(|p| p.id != profile_id);
        Ok(())
    }

    pub async fn suggest_exit_node(&self) -> Result<SuggestedExitNode> {
        Ok(SuggestedExitNode {
            id: "mv-de-fra-1".into(),
            name: "de-fra-wg-001.mullvad.ts.net".into(),
        })
    }

    pub async fn ping(&self, ip: &str) -> Result<PingResult> {
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
        Ok(PingResult {
            ip: ip.to_string(),
            node_name: "demo-peer".into(),
            latency_ms: 14.3,
            endpoint: Some("192.168.1.42:41641".into()),
            derp_region_code: Some("fra".into()),
            derp_region_id: Some(7),
            is_direct: true,
            error: None,
        })
    }

    pub async fn netcheck(&self) -> Result<NetCheckReport> {
        tokio::time::sleep(std::time::Duration::from_millis(220)).await;
        Ok(NetCheckReport {
            udp: true,
            ipv4: true,
            ipv6: true,
            global_v4: Some("203.0.113.42:41641".into()),
            global_v6: Some("[2001:db8::42]:41641".into()),
            upnp: Some(true),
            pmp: Some(false),
            pcp: Some(false),
            captive_portal: Some(false),
            preferred_derp: 7,
            preferred_derp_name: "Frankfurt".into(),
            derp_latencies: vec![
                DerpLatency {
                    region_id: 7,
                    region_name: "Frankfurt".into(),
                    latency_ms: 11.4,
                },
                DerpLatency {
                    region_id: 4,
                    region_name: "London".into(),
                    latency_ms: 21.8,
                },
                DerpLatency {
                    region_id: 12,
                    region_name: "Amsterdam".into(),
                    latency_ms: 18.2,
                },
                DerpLatency {
                    region_id: 1,
                    region_name: "New York City".into(),
                    latency_ms: 88.6,
                },
            ],
        })
    }

    pub async fn bugreport(&self) -> Result<String> {
        Ok("BUG-demo-20261227000000Z-a1b2c3d4e5f6".to_string())
    }

    pub async fn send_file<F>(
        &self,
        _peer_id: &str,
        file_path: &Path,
        cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
        mut on_progress: F,
    ) -> Result<()>
    where
        F: FnMut(u64, u64) + Send,
    {
        let total = tokio::fs::metadata(file_path)
            .await
            .map(|m| m.len())
            .unwrap_or(1024 * 256);
        let steps = 8u64;
        for i in 1..=steps {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(anyhow!("Transfer cancelled"));
            }
            tokio::time::sleep(std::time::Duration::from_millis(70)).await;
            on_progress(total * i / steps, total);
        }
        Ok(())
    }

    pub async fn receive_waiting_file<F>(
        &self,
        name: &str,
        dest_dir: &Path,
        cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
        mut on_progress: F,
    ) -> Result<PathBuf>
    where
        F: FnMut(u64, u64) + Send,
    {
        let total = 1024u64 * 128;
        for i in 1..=4u64 {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(anyhow!("Transfer cancelled"));
            }
            tokio::time::sleep(std::time::Duration::from_millis(40)).await;
            on_progress(total * i / 4, total);
        }
        tokio::fs::create_dir_all(dest_dir).await?;
        let dest = unique_dest_path(dest_dir, name);
        tokio::fs::write(&dest, format!("Demo Taildrop content for {name}\n")).await?;
        let mut guard = self.inner.lock().await;
        guard.waiting_files.retain(|f| f.name != name);
        Ok(dest)
    }

    pub async fn delete_waiting_file(&self, name: &str) -> Result<()> {
        let mut guard = self.inner.lock().await;
        guard.waiting_files.retain(|f| f.name != name);
        Ok(())
    }

    pub async fn read_waiting_file_bytes(&self, name: &str, max_bytes: usize) -> Result<Vec<u8>> {
        let lower = name.to_ascii_lowercase();
        let data = if lower.ends_with(".url") {
            b"[InternetShortcut]\nURL=https://tailscale.com/kb/1106/taildrop\n".to_vec()
        } else if lower.ends_with(".inetloc") || lower.ends_with(".webloc") {
            br#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>URL</key><string>https://tailscale.com/kb/1106/taildrop</string></dict></plist>"#.to_vec()
        } else {
            format!("Demo Taildrop text snippet from {name}\n").into_bytes()
        };
        if data.len() > max_bytes {
            return Err(anyhow!("File exceeds snippet preview limit"));
        }
        Ok(data)
    }
}

#[allow(clippy::too_many_arguments)]
fn mullvad_peer(
    stable_id: &str,
    name: &str,
    ip: &str,
    country: &str,
    country_code: &str,
    city: &str,
    city_code: &str,
    priority: i32,
) -> PeerInfo {
    PeerInfo {
        id: format!("nodekey:{stable_id}"),
        stable_id: stable_id.into(),
        host_name: name.into(),
        dns_name: format!("{name}.mullvad.ts.net."),
        display_name: name.into(),
        os: "linux".into(),
        tailscale_ips: vec![ip.into()],
        ipv4: ip.into(),
        online: true,
        exit_node_option: true,
        is_mullvad: true,
        tags: vec!["tag:mullvad-exit-node".into()],
        country: Some(country.into()),
        country_code: Some(country_code.into()),
        city: Some(city.into()),
        city_code: Some(city_code.into()),
        priority,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    use tempfile::tempdir;

    #[tokio::test]
    async fn mock_backend_exit_node_and_taildrop() {
        let mock = MockBackend::new();
        let initial = mock.fetch_state().await;
        assert!(initial.connected);
        assert!(initial.active_exit_node.is_none());
        assert_eq!(initial.waiting_files.len(), 2);
        assert!(initial.mullvad_groups.len() >= 4);
        assert_eq!(initial.serve_entries.len(), 2);
        assert!(initial
            .peers
            .iter()
            .any(|p| p.display_name == "macbook-pro" && p.is_direct_lan));

        // Select Mullvad exit node
        mock.edit_prefs(&PrefsPatch {
            exit_node_id: Some("mv-de-fra-1".into()),
            ..Default::default()
        })
        .await
        .unwrap();
        let after = mock.fetch_state().await;
        let active = after.active_exit_node.expect("mullvad active");
        assert!(active.is_mullvad);
        assert_eq!(active.name, "Frankfurt, Germany");

        // Receive waiting Taildrop file with streaming progress
        let dir = tempdir().unwrap();
        let saved = mock
            .receive_waiting_file(
                "architecture-notes.pdf",
                dir.path(),
                Arc::new(AtomicBool::new(false)),
                |_, _| {},
            )
            .await
            .unwrap();
        assert!(saved.exists());
        let after_recv = mock.fetch_state().await;
        assert_eq!(after_recv.waiting_files.len(), 1);
    }
}
