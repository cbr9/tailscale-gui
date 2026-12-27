use crate::tailscale::mullvad::{build_exit_nodes, is_mullvad_peer};
use crate::tailscale::types::*;
use anyhow::{anyhow, Context, Result};
use bytes::Bytes;
use chrono::Utc;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::{Method, Request, StatusCode};
use hyper_util::rt::TokioIo;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

pub const DEFAULT_SOCKET_PATH: &str = "/run/tailscale/tailscaled.sock";

/// Direct HTTP-over-Unix-socket client for `tailscaled`'s LocalAPI (`/localapi/v0/...`).
#[derive(Debug, Clone)]
pub struct LocalApiClient {
    socket_path: PathBuf,
}

impl LocalApiClient {
    pub fn new(socket_path: impl Into<PathBuf>) -> Self {
        Self {
            socket_path: socket_path.into(),
        }
    }

    async fn send_request(
        &self,
        method: Method,
        path: &str,
        body: Option<Bytes>,
        content_type: Option<&str>,
    ) -> Result<(StatusCode, Bytes)> {
        let stream = UnixStream::connect(&self.socket_path).await.with_context(|| {
            format!(
                "Unable to connect to tailscaled socket at {}",
                self.socket_path.display()
            )
        })?;

        let io = TokioIo::new(stream);
        let (mut sender, conn) = hyper::client::conn::http1::handshake(io)
            .await
            .context("LocalAPI HTTP handshake failed")?;

        tokio::spawn(async move {
            let _ = conn.await;
        });

        let mut builder = Request::builder()
            .method(method)
            .uri(format!("http://local-tailscaled.sock{path}"))
            .header("Host", "local-tailscaled.sock");

        if let Some(ct) = content_type {
            builder = builder.header("Content-Type", ct);
        }

        let req = builder.body(Full::new(body.unwrap_or_default()))?;
        let resp: hyper::Response<Incoming> = sender.send_request(req).await?;
        let status = resp.status();
        let bytes = resp.into_body().collect().await?.to_bytes();
        Ok((status, bytes))
    }

    async fn get_json<T: for<'de> Deserialize<'de>>(&self, path: &str) -> Result<T> {
        let (status, bytes) = self.send_request(Method::GET, path, None, None).await?;
        if !status.is_success() {
            let msg = String::from_utf8_lossy(&bytes).trim().to_string();
            return Err(anyhow!("LocalAPI GET {path} failed ({status}): {msg}"));
        }
        serde_json::from_slice(&bytes).with_context(|| format!("Failed to parse JSON from {path}"))
    }

    /// Fetch the complete unified `AppState` snapshot from `tailscaled`.
    pub async fn fetch_state(&self) -> AppState {
        let mut state = AppState {
            updated_at: Utc::now(),
            ..Default::default()
        };

        let raw_status: RawStatus = match self.get_json("/localapi/v0/status").await {
            Ok(s) => s,
            Err(err) => {
                let msg = err.to_string();
                state.daemon_reachable = false;
                state.backend_state = "Stopped".to_string();
                if msg.contains("Permission denied") || msg.contains("403") {
                    state.operator_error = Some(format!(
                        "Permission denied accessing {}. Run: sudo tailscale set --operator=$USER",
                        self.socket_path.display()
                    ));
                } else {
                    state.health.push(msg);
                }
                return state;
            }
        };

        state.daemon_reachable = true;
        state.backend_state = raw_status.backend_state.clone();
        state.connected = raw_status.backend_state == "Running";
        state.version = raw_status.version.clone();
        state.auth_url = raw_status.auth_url.filter(|s| !s.is_empty());
        state.magic_dns_suffix = raw_status.magic_dns_suffix.clone();
        state.tailnet_name = raw_status
            .current_tailnet
            .as_ref()
            .map(|t| t.name.clone())
            .unwrap_or_default();
        state.health = raw_status.health.unwrap_or_default();

        let users = raw_status.user.unwrap_or_default();
        let self_user_id = raw_status.self_node.as_ref().map(|s| s.user_id).unwrap_or(0);

        if let Some(raw_self) = raw_status.self_node {
            state.self_node = Some(convert_peer(&raw_self, &users, self_user_id, true));
        }

        let mut peers: Vec<PeerInfo> = raw_status
            .peer
            .unwrap_or_default()
            .into_values()
            .map(|p| convert_peer(&p, &users, self_user_id, false))
            .collect();

        peers.sort_by(|a, b| {
            b.is_mine
                .cmp(&a.is_mine)
                .then_with(|| b.online.cmp(&a.online))
                .then_with(|| a.display_name.to_lowercase().cmp(&b.display_name.to_lowercase()))
        });

        // Fetch prefs (may fail with 403 if operator is not set)
        match self.get_json::<RawPrefs>("/localapi/v0/prefs").await {
            Ok(raw_prefs) => {
                state.prefs = convert_prefs(&raw_prefs);
            }
            Err(err) => {
                let msg = err.to_string();
                if msg.contains("403") || msg.contains("Permission denied") || msg.contains("access denied") {
                    state.operator_error = Some(
                        "Operator permission required to modify settings. Run: sudo tailscale set --operator=$USER"
                            .to_string(),
                    );
                }
            }
        }

        let (active_exit, personal_exits, mullvad_groups) =
            build_exit_nodes(&peers, &state.prefs.exit_node_id);
        state.active_exit_node = active_exit;
        state.personal_exits = personal_exits;
        state.mullvad_groups = mullvad_groups;
        state.peers = peers;

        // Fetch profiles (best-effort)
        if let Ok(raw_profiles) = self.get_json::<Vec<RawProfile>>("/localapi/v0/profiles/").await {
            let current_id = self
                .get_json::<RawProfile>("/localapi/v0/profiles/current")
                .await
                .map(|p| p.id)
                .unwrap_or_default();

            let profiles: Vec<ProfileInfo> = raw_profiles
                .into_iter()
                .map(|p| {
                    let active = !current_id.is_empty() && p.id == current_id;
                    let login = p
                        .user_profile
                        .as_ref()
                        .map(|u| u.login_name.clone())
                        .unwrap_or_default();
                    let display = p
                        .user_profile
                        .as_ref()
                        .map(|u| u.display_name.clone())
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| {
                            if !p.name.is_empty() {
                                p.name.clone()
                            } else {
                                login.clone()
                            }
                        });
                    let pic = p
                        .user_profile
                        .as_ref()
                        .and_then(|u| u.profile_pic_url.clone())
                        .filter(|s| !s.is_empty());

                    ProfileInfo {
                        id: p.id,
                        name: p.name,
                        network_domain: p.network_profile.map(|n| n.domain_name).unwrap_or_default(),
                        login_name: login,
                        display_name: display,
                        profile_pic_url: pic,
                        active,
                    }
                })
                .collect();

            state.current_profile = profiles.iter().find(|p| p.active).cloned();
            state.profiles = profiles;
        }

        // Fetch Taildrop waiting files (best-effort)
        if let Ok(files) = self.get_json::<Vec<RawWaitingFile>>("/localapi/v0/files/").await {
            state.waiting_files = files
                .into_iter()
                .map(|f| WaitingFile {
                    name: f.name,
                    size: f.size,
                })
                .collect();
        }

        // Fetch Taildrop targets (best-effort)
        if let Ok(targets) = self
            .get_json::<Vec<RawFileTarget>>("/localapi/v0/file-targets")
            .await
        {
            state.file_targets = targets
                .into_iter()
                .map(|t| {
                    let ipv4 = t
                        .node
                        .addresses
                        .iter()
                        .find(|a| !a.contains(':'))
                        .map(|a| a.split('/').next().unwrap_or(a).to_string())
                        .unwrap_or_default();
                    let name = t
                        .node
                        .computed_name
                        .filter(|s| !s.is_empty())
                        .unwrap_or_else(|| t.node.name.trim_end_matches('.').to_string());
                    FileTarget {
                        id: t.node.stable_id,
                        name,
                        dns_name: t.node.name.trim_end_matches('.').to_string(),
                        ip: ipv4,
                        os: t
                            .node
                            .hostinfo
                            .and_then(|h| h.os)
                            .unwrap_or_else(|| "unknown".to_string()),
                        online: t.node.online.unwrap_or(true),
                    }
                })
                .collect();
        }

        // Fetch Serve & Funnel config (best-effort)
        if let Ok(raw_serve) = self
            .get_json::<RawServeConfig>("/localapi/v0/serve-config")
            .await
        {
            state.serve_entries = parse_serve_config(&raw_serve);
        }

        state
    }

    pub async fn edit_prefs(&self, patch: &PrefsPatch) -> Result<()> {
        let mut obj = serde_json::Map::new();

        if let Some(v) = patch.want_running {
            obj.insert("WantRunningSet".into(), json!(true));
            obj.insert("WantRunning".into(), json!(v));
        }
        if let Some(v) = patch.corp_dns {
            obj.insert("CorpDNSSet".into(), json!(true));
            obj.insert("CorpDNS".into(), json!(v));
        }
        if let Some(v) = patch.route_all {
            obj.insert("RouteAllSet".into(), json!(true));
            obj.insert("RouteAll".into(), json!(v));
        }
        if let Some(allow_incoming) = patch.allow_incoming {
            obj.insert("ShieldsUpSet".into(), json!(true));
            obj.insert("ShieldsUp".into(), json!(!allow_incoming));
        }
        if let Some(ref exit_id) = patch.exit_node_id {
            obj.insert("ExitNodeIDSet".into(), json!(true));
            obj.insert("ExitNodeID".into(), json!(exit_id));
            // Also clear ExitNodeIP so ID takes precedence
            obj.insert("ExitNodeIPSet".into(), json!(true));
            obj.insert("ExitNodeIP".into(), json!(""));
        }
        if let Some(v) = patch.exit_node_allow_lan {
            obj.insert("ExitNodeAllowLANAccessSet".into(), json!(true));
            obj.insert("ExitNodeAllowLANAccess".into(), json!(v));
        }
        if let Some(v) = patch.run_ssh {
            obj.insert("RunSSHSet".into(), json!(true));
            obj.insert("RunSSH".into(), json!(v));
        }
        if let Some(v) = patch.auto_update_apply {
            obj.insert("AutoUpdateSet".into(), json!({ "ApplySet": true }));
            obj.insert("AutoUpdate".into(), json!({ "Apply": v }));
        }

        // Handle RunAsExitNode or explicit AdvertiseRoutes
        if patch.run_as_exit_node.is_some() || patch.advertise_routes.is_some() {
            let mut routes = if let Some(ref custom) = patch.advertise_routes {
                custom.clone()
            } else {
                let current: RawPrefs = self.get_json("/localapi/v0/prefs").await?;
                current.advertise_routes.unwrap_or_default()
            };

            if let Some(run_exit) = patch.run_as_exit_node {
                routes.retain(|r| r != "0.0.0.0/0" && r != "::/0");
                if run_exit {
                    routes.push("0.0.0.0/0".to_string());
                    routes.push("::/0".to_string());
                }
            }

            obj.insert("AdvertiseRoutesSet".into(), json!(true));
            obj.insert("AdvertiseRoutes".into(), json!(routes));
        }

        let payload = serde_json::to_vec(&Value::Object(obj))?;
        let (status, bytes) = self
            .send_request(
                Method::PATCH,
                "/localapi/v0/prefs",
                Some(Bytes::from(payload)),
                Some("application/json"),
            )
            .await?;

        if !status.is_success() {
            let msg = String::from_utf8_lossy(&bytes).trim().to_string();
            return Err(anyhow!("Failed to update preferences ({status}): {msg}"));
        }
        Ok(())
    }

    pub async fn login_interactive(&self) -> Result<()> {
        let (status, bytes) = self
            .send_request(Method::POST, "/localapi/v0/login-interactive", None, None)
            .await?;
        if !status.is_success() {
            let msg = String::from_utf8_lossy(&bytes).trim().to_string();
            return Err(anyhow!("Interactive login failed ({status}): {msg}"));
        }
        Ok(())
    }

    /// Log in with an optional custom ControlURL (e.g. Headscale) and/or pre-auth key.
    pub async fn login_with_options(
        &self,
        control_url: Option<&str>,
        auth_key: Option<&str>,
    ) -> Result<()> {
        if let Some(url) = control_url.map(str::trim).filter(|s| !s.is_empty()) {
            let payload = serde_json::to_vec(&json!({
                "ControlURLSet": true,
                "ControlURL": url,
                "WantRunningSet": true,
                "WantRunning": true
            }))?;
            let (status, bytes) = self
                .send_request(
                    Method::PATCH,
                    "/localapi/v0/prefs",
                    Some(Bytes::from(payload)),
                    Some("application/json"),
                )
                .await?;
            if !status.is_success() {
                let msg = String::from_utf8_lossy(&bytes).trim().to_string();
                return Err(anyhow!("Failed to set ControlURL ({status}): {msg}"));
            }
        }

        if let Some(key) = auth_key.map(str::trim).filter(|s| !s.is_empty()) {
            let payload = serde_json::to_vec(&json!({
                "AuthKey": key
            }))?;
            let (status, bytes) = self
                .send_request(
                    Method::POST,
                    "/localapi/v0/start",
                    Some(Bytes::from(payload)),
                    Some("application/json"),
                )
                .await?;
            if !status.is_success() {
                let msg = String::from_utf8_lossy(&bytes).trim().to_string();
                return Err(anyhow!("Auth-key login failed ({status}): {msg}"));
            }
            return Ok(());
        }

        self.login_interactive().await
    }

    /// Generate a Tailscale bugreport identifier (`POST /localapi/v0/bugreport`).
    pub async fn bugreport(&self) -> Result<String> {
        let (status, bytes) = self
            .send_request(Method::POST, "/localapi/v0/bugreport", None, None)
            .await?;
        if !status.is_success() {
            let msg = String::from_utf8_lossy(&bytes).trim().to_string();
            return Err(anyhow!("Bugreport failed ({status}): {msg}"));
        }
        Ok(String::from_utf8_lossy(&bytes).trim().to_string())
    }

    pub async fn logout(&self) -> Result<()> {
        let (status, bytes) = self
            .send_request(Method::POST, "/localapi/v0/logout", None, None)
            .await?;
        if !status.is_success() {
            let msg = String::from_utf8_lossy(&bytes).trim().to_string();
            return Err(anyhow!("Logout failed ({status}): {msg}"));
        }
        Ok(())
    }

    pub async fn switch_profile(&self, profile_id: &str) -> Result<()> {
        let path = format!("/localapi/v0/profiles/{}", urlencoding::encode(profile_id));
        let (status, bytes) = self.send_request(Method::POST, &path, None, None).await?;
        if !status.is_success() {
            let msg = String::from_utf8_lossy(&bytes).trim().to_string();
            return Err(anyhow!("Switch profile failed ({status}): {msg}"));
        }
        Ok(())
    }

    pub async fn add_account(&self) -> Result<()> {
        // Switching to empty profile ID starts a new profile login flow in tailscaled
        let (status, bytes) = self
            .send_request(Method::POST, "/localapi/v0/profiles/", None, None)
            .await?;
        if !status.is_success() {
            let msg = String::from_utf8_lossy(&bytes).trim().to_string();
            return Err(anyhow!("Create new profile failed ({status}): {msg}"));
        }
        self.login_interactive().await
    }

    pub async fn delete_profile(&self, profile_id: &str) -> Result<()> {
        let path = format!("/localapi/v0/profiles/{}", urlencoding::encode(profile_id));
        let (status, bytes) = self.send_request(Method::DELETE, &path, None, None).await?;
        if !status.is_success() {
            let msg = String::from_utf8_lossy(&bytes).trim().to_string();
            return Err(anyhow!("Delete profile failed ({status}): {msg}"));
        }
        Ok(())
    }

    pub async fn suggest_exit_node(&self) -> Result<SuggestedExitNode> {
        let (status, bytes) = self
            .send_request(Method::POST, "/localapi/v0/suggest-exit-node", None, None)
            .await?;
        if !status.is_success() {
            let msg = String::from_utf8_lossy(&bytes).trim().to_string();
            return Err(anyhow!("Suggest exit node failed ({status}): {msg}"));
        }
        let raw: RawSuggestExitNode = serde_json::from_slice(&bytes)?;
        Ok(SuggestedExitNode {
            id: raw.id,
            name: raw.name,
        })
    }

    pub async fn ping(&self, ip: &str) -> Result<PingResult> {
        let path = format!(
            "/localapi/v0/ping?ip={}&type=disco",
            urlencoding::encode(ip)
        );
        let (status, bytes) = self.send_request(Method::POST, &path, None, None).await?;
        if !status.is_success() {
            let msg = String::from_utf8_lossy(&bytes).trim().to_string();
            return Err(anyhow!("Ping failed ({status}): {msg}"));
        }
        let raw: RawPingResult = serde_json::from_slice(&bytes)?;
        let is_direct = raw
            .endpoint
            .as_ref()
            .map(|e| !e.is_empty())
            .unwrap_or(false);
        Ok(PingResult {
            ip: raw.ip,
            node_name: raw.node_name.unwrap_or_default(),
            latency_ms: raw.latency_seconds * 1000.0,
            endpoint: raw.endpoint.filter(|s| !s.is_empty()),
            derp_region_code: raw.derp_region_code.filter(|s| !s.is_empty()),
            derp_region_id: raw.derp_region_id.filter(|&id| id > 0),
            is_direct,
            error: raw.err.filter(|s| !s.is_empty()),
        })
    }

    pub async fn netcheck(&self) -> Result<NetCheckReport> {
        let raw: RawNetCheckReport = self.get_json("/localapi/v0/netcheck").await?;
        let derp_names: HashMap<i32, String> = self
            .get_json::<RawDerpMap>("/localapi/v0/derpmap")
            .await
            .map(|dm| {
                dm.regions
                    .into_iter()
                    .filter_map(|(k, v)| {
                        let id = k.parse::<i32>().ok()?;
                        let name = if !v.region_name.is_empty() {
                            v.region_name
                        } else {
                            v.region_code
                        };
                        Some((id, name))
                    })
                    .collect()
            })
            .unwrap_or_default();

        let mut latencies: Vec<DerpLatency> = raw
            .region_latency
            .unwrap_or_default()
            .into_iter()
            .filter_map(|(k, nanos)| {
                let id = k.parse::<i32>().ok()?;
                let name = derp_names
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| format!("Region {id}"));
                Some(DerpLatency {
                    region_id: id,
                    region_name: name,
                    latency_ms: (nanos as f64) / 1_000_000.0,
                })
            })
            .collect();
        latencies.sort_by(|a, b| {
            a.latency_ms
                .partial_cmp(&b.latency_ms)
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        let preferred_derp_name = derp_names
            .get(&raw.preferred_derp)
            .cloned()
            .unwrap_or_else(|| {
                if raw.preferred_derp > 0 {
                    format!("Region {}", raw.preferred_derp)
                } else {
                    "None".to_string()
                }
            });

        Ok(NetCheckReport {
            udp: raw.udp,
            ipv4: raw.ipv4,
            ipv6: raw.ipv6,
            global_v4: raw.global_v4.filter(|s| !s.is_empty()),
            global_v6: raw.global_v6.filter(|s| !s.is_empty()),
            upnp: raw.upnp,
            pmp: raw.pmp,
            pcp: raw.pcp,
            captive_portal: raw.captive_portal,
            preferred_derp: raw.preferred_derp,
            preferred_derp_name,
            derp_latencies: latencies,
        })
    }

    /// Send a file via Taildrop (`PUT /localapi/v0/file-put/{stable_id}/{filename}`) with cancellation.
    pub async fn send_file<F>(
        &self,
        peer_stable_id: &str,
        file_path: &Path,
        cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
        mut on_progress: F,
    ) -> Result<()>
    where
        F: FnMut(u64, u64) + Send,
    {
        let file_name = file_path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| anyhow!("Invalid filename"))?;
        let meta = tokio::fs::metadata(file_path).await?;
        let total_size = meta.len();

        let encoded_peer = urlencoding::encode(peer_stable_id);
        let encoded_name = urlencoding::encode(file_name);
        let path = format!("/localapi/v0/file-put/{encoded_peer}/{encoded_name}");

        let mut stream = UnixStream::connect(&self.socket_path).await?;
        let header = format!(
            "PUT {path} HTTP/1.1\r\n\
             Host: local-tailscaled.sock\r\n\
             Content-Length: {total_size}\r\n\
             Connection: close\r\n\r\n"
        );
        stream.write_all(header.as_bytes()).await?;

        let mut file = tokio::fs::File::open(file_path).await?;
        let mut buf = vec![0u8; 64 * 1024];
        let mut sent: u64 = 0;

        loop {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(anyhow!("Transfer cancelled"));
            }
            let n = file.read(&mut buf).await?;
            if n == 0 {
                break;
            }
            stream.write_all(&buf[..n]).await?;
            sent += n as u64;
            on_progress(sent, total_size);
        }
        stream.flush().await?;

        let mut reader = BufReader::new(stream);
        let mut status_line = String::new();
        reader.read_line(&mut status_line).await?;
        if !status_line.contains(" 200 ") && !status_line.contains(" 204 ") {
            let mut rest = String::new();
            let _ = reader.read_to_string(&mut rest).await;
            return Err(anyhow!(
                "Taildrop upload failed: {} {}",
                status_line.trim(),
                rest.trim()
            ));
        }

        Ok(())
    }

    /// Stream a waiting Taildrop file directly to disk in chunks (safe for multi-GB files)
    /// with live progress and cancellation support.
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
        let encoded = urlencoding::encode(name);
        let path = format!("/localapi/v0/files/{encoded}");

        let stream = UnixStream::connect(&self.socket_path).await.with_context(|| {
            format!(
                "Unable to connect to tailscaled socket at {}",
                self.socket_path.display()
            )
        })?;
        let io = TokioIo::new(stream);
        let (mut sender, conn) = hyper::client::conn::http1::handshake(io)
            .await
            .context("LocalAPI HTTP handshake failed")?;
        tokio::spawn(async move {
            let _ = conn.await;
        });

        let req = Request::builder()
            .method(Method::GET)
            .uri(format!("http://local-tailscaled.sock{path}"))
            .header("Host", "local-tailscaled.sock")
            .body(Full::new(Bytes::new()))?;

        let mut resp: hyper::Response<Incoming> = sender.send_request(req).await?;
        let status = resp.status();
        if !status.is_success() {
            let err_bytes = resp.into_body().collect().await?.to_bytes();
            let msg = String::from_utf8_lossy(&err_bytes).trim().to_string();
            return Err(anyhow!("Failed to download waiting file ({status}): {msg}"));
        }

        let total_bytes = resp
            .headers()
            .get(hyper::header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);

        tokio::fs::create_dir_all(dest_dir).await?;
        let safe_name = Path::new(name)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("taildrop-file");
        let dest_path = unique_dest_path(dest_dir, safe_name);
        let mut out_file = tokio::fs::File::create(&dest_path).await?;

        let mut received: u64 = 0;
        let body = resp.body_mut();
        while let Some(frame_res) = body.frame().await {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                drop(out_file);
                let _ = tokio::fs::remove_file(&dest_path).await;
                return Err(anyhow!("Transfer cancelled"));
            }
            let frame = frame_res?;
            if let Some(chunk) = frame.data_ref() {
                out_file.write_all(chunk).await?;
                received += chunk.len() as u64;
                on_progress(received, total_bytes.max(received));
            }
        }
        out_file.flush().await?;
        drop(out_file);

        // Remove from tailscaled inbox once written safely to disk
        let _ = self.delete_waiting_file(name).await;
        Ok(dest_path)
    }

    pub async fn delete_waiting_file(&self, name: &str) -> Result<()> {
        let encoded = urlencoding::encode(name);
        let path = format!("/localapi/v0/files/{encoded}");
        let (status, bytes) = self.send_request(Method::DELETE, &path, None, None).await?;
        if !status.is_success() {
            let msg = String::from_utf8_lossy(&bytes).trim().to_string();
            return Err(anyhow!("Failed to delete waiting file ({status}): {msg}"));
        }
        Ok(())
    }

    /// Read a small waiting Taildrop file (e.g. `.txt`, `.url`, `.inetloc`) without deleting it.
    pub async fn read_waiting_file_bytes(&self, name: &str, max_bytes: usize) -> Result<Vec<u8>> {
        let encoded = urlencoding::encode(name);
        let path = format!("/localapi/v0/files/{encoded}");
        let (status, bytes) = self.send_request(Method::GET, &path, None, None).await?;
        if !status.is_success() {
            let msg = String::from_utf8_lossy(&bytes).trim().to_string();
            return Err(anyhow!("Failed to read waiting file ({status}): {msg}"));
        }
        if bytes.len() > max_bytes {
            return Err(anyhow!("File exceeds snippet preview limit"));
        }
        Ok(bytes.to_vec())
    }

    /// Streams real-time IPN bus events from `tailscaled`, invoking `on_event` whenever state changes.
    pub async fn watch_ipn_bus<F>(&self, mut on_event: F) -> Result<()>
    where
        F: FnMut(IpnBusEvent) + Send,
    {
        let mut stream = UnixStream::connect(&self.socket_path).await?;
        let req = "GET /localapi/v0/watch-ipn-bus?mask=1 HTTP/1.1\r\n\
                   Host: local-tailscaled.sock\r\n\
                   Connection: keep-alive\r\n\r\n";
        stream.write_all(req.as_bytes()).await?;

        let mut reader = BufReader::new(stream);
        // Read HTTP headers
        let mut line = String::new();
        loop {
            line.clear();
            let n = reader.read_line(&mut line).await?;
            if n == 0 {
                return Err(anyhow!("IPN bus stream closed during headers"));
            }
            if line == "\r\n" || line == "\n" {
                break;
            }
        }

        // Stream NDJSON lines (handles both plain NDJSON and chunked framing gracefully)
        loop {
            line.clear();
            let n = reader.read_line(&mut line).await?;
            if n == 0 {
                break;
            }
            let trimmed = line.trim();
            if !trimmed.starts_with('{') {
                continue;
            }
            if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                let files_waiting = val.get("FilesWaiting").is_some_and(|v| !v.is_null());
                let browse_to_url = val
                    .get("BrowseToURL")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string());
                on_event(IpnBusEvent {
                    files_waiting,
                    browse_to_url,
                });
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct IpnBusEvent {
    pub files_waiting: bool,
    pub browse_to_url: Option<String>,
}

pub fn unique_dest_path(dir: &Path, filename: &str) -> PathBuf {
    let candidate = dir.join(filename);
    if !candidate.exists() {
        return candidate;
    }
    let stem = Path::new(filename)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(filename);
    let ext = Path::new(filename)
        .extension()
        .and_then(|e| e.to_str());

    for i in 1..10_000 {
        let next_name = match ext {
            Some(e) => format!("{stem} ({i}).{e}"),
            None => format!("{stem} ({i})"),
        };
        let next = dir.join(next_name);
        if !next.exists() {
            return next;
        }
    }
    candidate
}

// --- Raw LocalAPI JSON wire types ---

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawStatus {
    #[serde(default)]
    version: String,
    #[serde(default)]
    backend_state: String,
    #[serde(rename = "AuthURL")]
    auth_url: Option<String>,
    #[serde(rename = "MagicDNSSuffix", default)]
    magic_dns_suffix: String,
    current_tailnet: Option<RawTailnet>,
    health: Option<Vec<String>>,
    #[serde(rename = "Self")]
    self_node: Option<RawPeer>,
    peer: Option<HashMap<String, RawPeer>>,
    user: Option<HashMap<String, RawUserProfile>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawTailnet {
    #[serde(default)]
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawUserProfile {
    #[serde(default)]
    login_name: String,
    #[serde(default)]
    display_name: String,
    #[serde(rename = "ProfilePicURL")]
    profile_pic_url: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawLocation {
    country: Option<String>,
    country_code: Option<String>,
    city: Option<String>,
    city_code: Option<String>,
    #[serde(default)]
    priority: i32,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawPeer {
    #[serde(rename = "ID", default)]
    id: String,
    #[serde(default)]
    public_key: String,
    #[serde(default)]
    host_name: String,
    #[serde(rename = "DNSName", default)]
    dns_name: String,
    #[serde(rename = "OS", default)]
    os: String,
    #[serde(rename = "UserID", default)]
    user_id: i64,
    #[serde(rename = "TailscaleIPs", default)]
    tailscale_ips: Vec<String>,
    #[serde(default)]
    online: bool,
    #[serde(default)]
    active: bool,
    #[serde(default)]
    exit_node: bool,
    #[serde(default)]
    exit_node_option: bool,
    #[serde(default)]
    sharee_node: bool,
    cur_addr: Option<String>,
    relay: Option<String>,
    #[serde(default)]
    rx_bytes: u64,
    #[serde(default)]
    tx_bytes: u64,
    last_seen: Option<String>,
    key_expiry: Option<String>,
    #[serde(default)]
    expired: bool,
    tags: Option<Vec<String>>,
    primary_routes: Option<Vec<String>>,
    #[serde(rename = "sshHostKeys")]
    ssh_host_keys: Option<Vec<String>>,
    location: Option<RawLocation>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawPrefs {
    #[serde(default)]
    want_running: bool,
    #[serde(rename = "CorpDNS", default)]
    corp_dns: bool,
    #[serde(default)]
    route_all: bool,
    #[serde(default)]
    shields_up: bool,
    #[serde(rename = "ExitNodeID", default)]
    exit_node_id: String,
    #[serde(rename = "ExitNodeAllowLANAccess", default)]
    exit_node_allow_lan_access: bool,
    #[serde(rename = "RunSSH", default)]
    run_ssh: bool,
    advertise_routes: Option<Vec<String>>,
    #[serde(default)]
    hostname: String,
    #[serde(rename = "ControlURL", default)]
    control_url: String,
    #[serde(default)]
    operator_user: String,
    #[serde(default)]
    logged_out: bool,
    auto_update: Option<RawAutoUpdate>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawAutoUpdate {
    check: Option<bool>,
    apply: Option<bool>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawProfile {
    #[serde(rename = "ID", default)]
    id: String,
    #[serde(default)]
    name: String,
    network_profile: Option<RawNetworkProfile>,
    user_profile: Option<RawUserProfile>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawNetworkProfile {
    #[serde(default)]
    domain_name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawWaitingFile {
    name: String,
    size: u64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawFileTarget {
    node: RawFileTargetNode,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawFileTargetNode {
    #[serde(rename = "StableID", default)]
    stable_id: String,
    #[serde(default)]
    name: String,
    computed_name: Option<String>,
    #[serde(default)]
    addresses: Vec<String>,
    online: Option<bool>,
    hostinfo: Option<RawHostinfo>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawHostinfo {
    #[serde(rename = "OS")]
    os: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawSuggestExitNode {
    #[serde(rename = "ID", default)]
    id: String,
    #[serde(default)]
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawPingResult {
    #[serde(rename = "IP", default)]
    ip: String,
    node_name: Option<String>,
    #[serde(default)]
    latency_seconds: f64,
    endpoint: Option<String>,
    #[serde(rename = "DERPRegionCode")]
    derp_region_code: Option<String>,
    #[serde(rename = "DERPRegionID")]
    derp_region_id: Option<i32>,
    err: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawNetCheckReport {
    #[serde(rename = "UDP", default)]
    udp: bool,
    #[serde(rename = "IPv4", default)]
    ipv4: bool,
    #[serde(rename = "IPv6", default)]
    ipv6: bool,
    global_v4: Option<String>,
    global_v6: Option<String>,
    #[serde(rename = "UPnP")]
    upnp: Option<bool>,
    #[serde(rename = "PMP")]
    pmp: Option<bool>,
    #[serde(rename = "PCP")]
    pcp: Option<bool>,
    captive_portal: Option<bool>,
    #[serde(rename = "PreferredDERP", default)]
    preferred_derp: i32,
    region_latency: Option<HashMap<String, i64>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawDerpMap {
    #[serde(default)]
    regions: HashMap<String, RawDerpRegion>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawDerpRegion {
    #[serde(default)]
    region_code: String,
    #[serde(default)]
    region_name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawServeConfig {
    #[serde(rename = "TCP")]
    tcp: Option<HashMap<String, RawTcpPortHandler>>,
    web: Option<HashMap<String, RawWebServerConfig>>,
    allow_funnel: Option<HashMap<String, bool>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawTcpPortHandler {
    #[serde(rename = "HTTPS", default)]
    https: bool,
    #[serde(rename = "HTTP", default)]
    http: bool,
    #[serde(rename = "TCPForward")]
    tcp_forward: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawWebServerConfig {
    handlers: Option<HashMap<String, RawHttpHandler>>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct RawHttpHandler {
    proxy: Option<String>,
    path: Option<String>,
    text: Option<String>,
}

fn parse_serve_config(raw: &RawServeConfig) -> Vec<ServeEntry> {
    let mut entries = Vec::new();
    let funnel_map = raw.allow_funnel.as_ref();

    if let Some(ref web) = raw.web {
        for (host_port, cfg) in web {
            let is_funnel = funnel_map
                .and_then(|m| m.get(host_port))
                .copied()
                .unwrap_or(false);
            let scheme = raw
                .tcp
                .as_ref()
                .and_then(|t| {
                    let port = host_port.rsplit(':').next().unwrap_or("443");
                    t.get(port)
                })
                .map(|h| if h.http && !h.https { "http" } else { "https" })
                .unwrap_or("https");

            if let Some(ref handlers) = cfg.handlers {
                for (mount, h) in handlers {
                    let (kind, target) = if let Some(ref p) = h.proxy {
                        ("Proxy".to_string(), p.clone())
                    } else if let Some(ref p) = h.path {
                        ("Files".to_string(), p.clone())
                    } else if let Some(ref t) = h.text {
                        ("Text".to_string(), format!("\"{t}\""))
                    } else {
                        ("HTTP".to_string(), String::new())
                    };
                    let clean_host = host_port
                        .strip_suffix(":443")
                        .or_else(|| host_port.strip_suffix(":80"))
                        .unwrap_or(host_port);
                    let mount_suffix = if mount == "/" { "" } else { mount.as_str() };
                    entries.push(ServeEntry {
                        url: format!("{scheme}://{clean_host}{mount_suffix}"),
                        mount_path: mount.clone(),
                        target,
                        kind,
                        is_funnel,
                    });
                }
            }
        }
    }

    if let Some(ref tcp) = raw.tcp {
        for (port, h) in tcp {
            if let Some(ref fwd) = h.tcp_forward {
                entries.push(ServeEntry {
                    url: format!("tcp://:{port}"),
                    mount_path: format!(":{port}"),
                    target: fwd.clone(),
                    kind: "TCP".to_string(),
                    is_funnel: false,
                });
            }
        }
    }

    entries.sort_by(|a, b| b.is_funnel.cmp(&a.is_funnel).then_with(|| a.url.cmp(&b.url)));
    entries
}

fn convert_peer(
    raw: &RawPeer,
    users: &HashMap<String, RawUserProfile>,
    self_user_id: i64,
    is_self: bool,
) -> PeerInfo {
    let ipv4 = raw
        .tailscale_ips
        .iter()
        .find(|ip| !ip.contains(':'))
        .cloned()
        .unwrap_or_default();
    let ipv6 = raw
        .tailscale_ips
        .iter()
        .find(|ip| ip.contains(':'))
        .cloned()
        .unwrap_or_default();

    let display_name = if !raw.dns_name.is_empty() {
        raw.dns_name
            .split('.')
            .next()
            .unwrap_or(&raw.host_name)
            .to_string()
    } else {
        raw.host_name.clone()
    };

    let user = users.get(&raw.user_id.to_string());
    let tags = raw.tags.clone().unwrap_or_default();
    let loc = raw.location.as_ref();
    let cur_addr = raw.cur_addr.clone().filter(|s| !s.is_empty());
    let relay = raw.relay.clone().filter(|s| !s.is_empty());
    let (connection_path, is_direct_lan) =
        classify_connection_path(cur_addr.as_deref(), relay.as_deref(), raw.active);

    let mut peer = PeerInfo {
        id: raw.public_key.clone(),
        stable_id: raw.id.clone(),
        host_name: raw.host_name.clone(),
        dns_name: raw.dns_name.clone(),
        display_name,
        os: raw.os.clone(),
        tailscale_ips: raw.tailscale_ips.clone(),
        ipv4,
        ipv6,
        online: raw.online,
        active: raw.active,
        exit_node: raw.exit_node,
        exit_node_option: raw.exit_node_option,
        is_self,
        is_mine: is_self || (self_user_id != 0 && raw.user_id == self_user_id && !raw.sharee_node),
        is_mullvad: false,
        sharee_node: raw.sharee_node,
        user_id: raw.user_id,
        user_login_name: user.map(|u| u.login_name.clone()).unwrap_or_default(),
        user_display_name: user.map(|u| u.display_name.clone()).unwrap_or_default(),
        cur_addr,
        relay,
        connection_path,
        is_direct_lan,
        rx_bytes: raw.rx_bytes,
        tx_bytes: raw.tx_bytes,
        last_seen: raw.last_seen.clone().filter(|s| !s.starts_with("0001-")),
        key_expiry: raw.key_expiry.clone().filter(|s| !s.starts_with("0001-")),
        expired: raw.expired,
        tags,
        primary_routes: raw.primary_routes.clone().unwrap_or_default(),
        ssh_host_keys: raw.ssh_host_keys.as_ref().is_some_and(|k| !k.is_empty()),
        country: loc.and_then(|l| l.country.clone()),
        country_code: loc.and_then(|l| l.country_code.clone()),
        city: loc.and_then(|l| l.city.clone()),
        city_code: loc.and_then(|l| l.city_code.clone()),
        priority: loc.map(|l| l.priority).unwrap_or(0),
    };
    peer.is_mullvad = is_mullvad_peer(&peer);
    peer
}

fn convert_prefs(raw: &RawPrefs) -> PrefsInfo {
    let routes = raw.advertise_routes.clone().unwrap_or_default();
    let run_as_exit = routes.iter().any(|r| r == "0.0.0.0/0" || r == "::/0");
    let custom_routes: Vec<String> = routes
        .into_iter()
        .filter(|r| r != "0.0.0.0/0" && r != "::/0")
        .collect();

    PrefsInfo {
        want_running: raw.want_running,
        corp_dns: raw.corp_dns,
        route_all: raw.route_all,
        allow_incoming: !raw.shields_up,
        exit_node_id: raw.exit_node_id.clone(),
        exit_node_allow_lan: raw.exit_node_allow_lan_access,
        run_as_exit_node: run_as_exit,
        run_ssh: raw.run_ssh,
        auto_update_apply: raw.auto_update.as_ref().and_then(|a| a.apply).unwrap_or(false),
        auto_update_check: raw.auto_update.as_ref().and_then(|a| a.check).unwrap_or(true),
        advertise_routes: custom_routes,
        hostname: raw.hostname.clone(),
        control_url: raw.control_url.clone(),
        operator_user: raw.operator_user.clone(),
        logged_out: raw.logged_out,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;
    use tokio::net::UnixListener;

    #[tokio::test]
    async fn localapi_fetches_status_prefs_and_files_over_unix_socket() {
        let dir = tempdir().unwrap();
        let sock_path = dir.path().join("tailscaled.sock");
        let listener = UnixListener::bind(&sock_path).unwrap();

        let server = tokio::spawn(async move {
            for _ in 0..5 {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut reader = BufReader::new(&mut stream);
                    let mut req_line = String::new();
                    let _ = reader.read_line(&mut req_line).await;
                    // Drain headers
                    loop {
                        let mut h = String::new();
                        let _ = reader.read_line(&mut h).await;
                        if h == "\r\n" || h == "\n" || h.is_empty() {
                            break;
                        }
                    }

                    let body = if req_line.contains("/localapi/v0/status") {
                        r#"{
                            "Version": "1.82.0",
                            "BackendState": "Running",
                            "MagicDNSSuffix": "test.ts.net",
                            "CurrentTailnet": {"Name": "test.ts.net"},
                            "Self": {
                                "ID": "self-1",
                                "HostName": "linux-box",
                                "DNSName": "linux-box.test.ts.net.",
                                "OS": "linux",
                                "UserID": 1,
                                "TailscaleIPs": ["100.64.0.1"],
                                "Online": true
                            },
                            "Peer": {
                                "nodekey:mv1": {
                                    "ID": "mv-1",
                                    "HostName": "de-fra-wg-001",
                                    "DNSName": "de-fra-wg-001.mullvad.ts.net.",
                                    "OS": "linux",
                                    "TailscaleIPs": ["100.64.99.1"],
                                    "Online": true,
                                    "ExitNodeOption": true,
                                    "Tags": ["tag:mullvad-exit-node"],
                                    "Location": {
                                        "Country": "Germany",
                                        "CountryCode": "DE",
                                        "City": "Frankfurt",
                                        "CityCode": "fra",
                                        "Priority": 100
                                    }
                                }
                            }
                        }"#
                    } else if req_line.contains("/localapi/v0/prefs") {
                        r#"{
                            "WantRunning": true,
                            "CorpDNS": true,
                            "RouteAll": true,
                            "ShieldsUp": false,
                            "ExitNodeID": "",
                            "ExitNodeAllowLANAccess": true,
                            "OperatorUser": "alice"
                        }"#
                    } else if req_line.contains("/localapi/v0/files/") {
                        r#"[{"Name": "report.pdf", "Size": 2048}]"#
                    } else {
                        r#"[]"#
                    };

                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(resp.as_bytes()).await;
                });
            }
        });

        let client = LocalApiClient::new(&sock_path);
        let state = client.fetch_state().await;

        assert!(state.daemon_reachable);
        assert!(state.connected);
        assert_eq!(state.version, "1.82.0");
        assert_eq!(state.self_node.as_ref().unwrap().ipv4, "100.64.0.1");
        assert_eq!(state.mullvad_groups.len(), 1);
        assert_eq!(state.mullvad_groups[0].country, "Germany");
        assert_eq!(state.mullvad_groups[0].cities[0].city, "Frankfurt");
        assert_eq!(state.waiting_files.len(), 1);
        assert_eq!(state.waiting_files[0].name, "report.pdf");
        assert!(state.prefs.allow_incoming);
        assert_eq!(state.prefs.operator_user, "alice");

        server.abort();
    }
}
