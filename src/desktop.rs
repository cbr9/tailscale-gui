use std::collections::HashMap;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

type ActionCallback = Box<dyn FnOnce(String) + Send + 'static>;

static NOTIFICATION_ACTIONS: OnceLock<Mutex<HashMap<u32, ActionCallback>>> = OnceLock::new();
static LISTENER_STARTED: OnceLock<()> = OnceLock::new();

fn action_registry() -> &'static Mutex<HashMap<u32, ActionCallback>> {
    NOTIFICATION_ACTIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn ensure_notification_listener() {
    LISTENER_STARTED.get_or_init(|| {
        std::thread::spawn(|| {
            let Ok(conn) = dbus::blocking::Connection::new_session() else {
                return;
            };
            let rule_action = dbus::message::MatchRule::new_signal(
                "org.freedesktop.Notifications",
                "ActionInvoked",
            );
            let _ = conn.add_match(rule_action, |_: (), _conn, msg| {
                if let (Some(id), Some(action_key)) = msg.get2::<u32, String>() {
                    let cb = action_registry()
                        .lock()
                        .ok()
                        .and_then(|mut map| map.remove(&id));
                    if let Some(cb) = cb {
                        std::thread::spawn(move || cb(action_key));
                    }
                }
                true
            });

            let rule_closed = dbus::message::MatchRule::new_signal(
                "org.freedesktop.Notifications",
                "NotificationClosed",
            );
            let _ = conn.add_match(rule_closed, |_: (), _conn, msg| {
                if let Some(id) = msg.get1::<u32>() {
                    if let Ok(mut map) = action_registry().lock() {
                        map.remove(&id);
                    }
                }
                true
            });

            loop {
                if conn.process(Duration::from_secs(60)).is_err() {
                    std::thread::sleep(Duration::from_secs(2));
                }
            }
        });
    });
}

/// Send a simple desktop notification (D-Bus first, `notify-send` fallback).
pub fn notify(title: &str, body: &str) {
    notify_with_actions(title, body, &[], |_| {});
}

/// Send an interactive desktop notification via `org.freedesktop.Notifications` with clickable
/// action buttons (e.g. `Copy to Clipboard`, `Open Link`, `Save File`). Falls back to
/// `notify-send` if the session D-Bus notification daemon is unavailable.
pub fn notify_with_actions<F>(title: &str, body: &str, actions: &[(&str, &str)], on_action: F)
where
    F: FnOnce(String) + Send + 'static,
{
    let title = title.to_string();
    let body = body.to_string();
    let flat_actions: Vec<String> = actions
        .iter()
        .flat_map(|(k, label)| [(*k).to_string(), (*label).to_string()])
        .collect();
    let has_actions = !flat_actions.is_empty();

    if has_actions {
        ensure_notification_listener();
    }

    std::thread::spawn(move || {
        if let Ok(conn) = dbus::blocking::Connection::new_session() {
            let proxy = conn.with_proxy(
                "org.freedesktop.Notifications",
                "/org/freedesktop/Notifications",
                Duration::from_secs(3),
            );
            let action_refs: Vec<&str> = flat_actions.iter().map(String::as_str).collect();
            let hints: HashMap<&str, dbus::arg::Variant<Box<dyn dbus::arg::RefArg>>> =
                HashMap::new();
            let res: Result<(u32,), dbus::Error> = proxy.method_call(
                "org.freedesktop.Notifications",
                "Notify",
                (
                    "Tailscale",
                    0u32,
                    "network-vpn",
                    title.as_str(),
                    body.as_str(),
                    action_refs,
                    hints,
                    -1i32,
                ),
            );
            if let Ok((id,)) = res {
                if has_actions && id != 0 {
                    if let Ok(mut map) = action_registry().lock() {
                        map.insert(id, Box::new(on_action));
                    }
                }
                return;
            }
        }

        // Fallback to notify-send when D-Bus session bus is unavailable
        let _ = Command::new("notify-send")
            .args(["-a", "Tailscale", "-i", "network-vpn", &title, &body])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    });
}

/// Copy text to the Linux clipboard (supports Wayland `wl-copy`, X11 `xclip`/`xsel`).
pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
    let candidates: &[(&str, &[&str])] = &[
        ("wl-copy", &[]),
        ("xclip", &["-selection", "clipboard"]),
        ("xsel", &["--clipboard", "--input"]),
    ];

    for (bin, args) in candidates {
        if let Ok(mut child) = Command::new(bin)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(text.as_bytes());
            }
            if let Ok(status) = child.wait() {
                if status.success() {
                    return Ok(());
                }
            }
        }
    }

    Err("No clipboard utility available (install wl-clipboard, xclip, or xsel)".to_string())
}

/// Read text from the Linux clipboard (supports Wayland `wl-paste`, X11 `xclip`/`xsel`).
pub fn read_clipboard() -> Result<String, String> {
    let candidates: &[(&str, &[&str])] = &[
        ("wl-paste", &["--no-newline"]),
        ("xclip", &["-o", "-selection", "clipboard"]),
        ("xsel", &["--clipboard", "--output"]),
    ];

    for (bin, args) in candidates {
        if let Ok(out) = Command::new(bin)
            .args(*args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
        {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout).to_string();
                if !text.trim().is_empty() {
                    return Ok(text);
                }
                return Err("Clipboard is empty".to_string());
            }
        }
    }

    Err("No clipboard utility available (install wl-clipboard, xclip, or xsel)".to_string())
}

/// Open a URL or local folder via `xdg-open`.
pub fn open_url(target: &str) -> Result<(), String> {
    Command::new("xdg-open")
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("failed to launch xdg-open: {e}"))
}

/// Launch an interactive SSH session to `target` in the user's preferred Linux terminal emulator.
pub fn launch_ssh_terminal(target: &str) -> Result<(), String> {
    let ssh_target = target.trim().trim_end_matches('.');
    if ssh_target.is_empty() {
        return Err("Empty SSH target".to_string());
    }

    let candidates: &[(&str, &[&str])] = &[
        ("xdg-terminal-exec", &["ssh", ssh_target]),
        ("ptyxis", &["--", "ssh", ssh_target]),
        ("ghostty", &["-e", "ssh", ssh_target]),
        ("kitty", &["ssh", ssh_target]),
        ("alacritty", &["-e", "ssh", ssh_target]),
        ("wezterm", &["start", "--", "ssh", ssh_target]),
        ("konsole", &["-e", "ssh", ssh_target]),
        ("gnome-terminal", &["--", "ssh", ssh_target]),
        ("xfce4-terminal", &["-x", "ssh", ssh_target]),
        ("foot", &["ssh", ssh_target]),
        ("xterm", &["-e", "ssh", ssh_target]),
    ];

    for (bin, args) in candidates {
        if Command::new(bin)
            .args(*args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_ok()
        {
            return Ok(());
        }
    }

    Err(format!(
        "No supported terminal emulator found to run `ssh {ssh_target}`"
    ))
}

/// Maximum byte size (64 KiB) for treating an incoming Taildrop file as an inline text/URL snippet.
pub const MAX_SNIPPET_BYTES: u64 = 64 * 1024;

/// Parsed content of an incoming Taildrop text or link share (tailscale/tailscale#4996).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaildropSnippet {
    Link { url: String },
    Text { text: String },
}

/// Returns true if a waiting Taildrop file is a candidate text/URL share (`.txt`, `.url`, `.inetloc`, `.webloc`).
pub fn is_snippet_candidate(filename: &str, size: u64) -> bool {
    if size > MAX_SNIPPET_BYTES {
        return false;
    }
    let lower = filename.to_ascii_lowercase();
    lower.ends_with(".txt")
        || lower.ends_with(".url")
        || lower.ends_with(".inetloc")
        || lower.ends_with(".webloc")
}

/// Returns true if a filename is a link-shortcut format (`.url`, `.inetloc`, `.webloc`).
pub fn is_link_shortcut(filename: &str) -> bool {
    let lower = filename.to_ascii_lowercase();
    lower.ends_with(".url") || lower.ends_with(".inetloc") || lower.ends_with(".webloc")
}

/// Parse an incoming Taildrop `.url`, `.inetloc`, `.webloc`, or `.txt` file into a shareable Link or Text snippet.
pub fn parse_taildrop_snippet(filename: &str, bytes: &[u8]) -> Option<TaildropSnippet> {
    if bytes.is_empty() || bytes.len() as u64 > MAX_SNIPPET_BYTES {
        return None;
    }
    let content = std::str::from_utf8(bytes).ok()?;
    let lower = filename.to_ascii_lowercase();

    if lower.ends_with(".url") {
        // Windows InternetShortcut format:
        // [InternetShortcut]
        // URL=https://example.com
        for line in content.lines() {
            let trimmed = line.trim();
            if let Some(rest) = trimmed
                .strip_prefix("URL=")
                .or_else(|| trimmed.strip_prefix("url="))
            {
                let url = rest.trim();
                if is_http_url(url) {
                    return Some(TaildropSnippet::Link {
                        url: url.to_string(),
                    });
                }
            }
        }
    }

    if lower.ends_with(".inetloc") || lower.ends_with(".webloc") {
        // Apple plist XML format: <key>URL</key><string>https://example.com</string>
        if let Some(url) = extract_plist_url(content) {
            return Some(TaildropSnippet::Link { url });
        }
    }

    let trimmed = content.trim();
    if trimmed.is_empty() {
        return None;
    }

    // If a `.txt` (or fallback) contains a single HTTP(S) URL, treat it as a Link too
    if !trimmed.contains(char::is_whitespace) && is_http_url(trimmed) {
        return Some(TaildropSnippet::Link {
            url: trimmed.to_string(),
        });
    }

    if lower.ends_with(".txt") {
        return Some(TaildropSnippet::Text {
            text: trimmed.to_string(),
        });
    }

    None
}

/// Format clipboard text into a Taildrop-compatible filename + content (`.url` for links, `.txt` for plain text).
pub fn format_clipboard_for_taildrop(raw: &str) -> (&'static str, String) {
    let trimmed = raw.trim();
    if !trimmed.contains(char::is_whitespace) && is_http_url(trimmed) {
        (
            "link.url",
            format!("[InternetShortcut]\nURL={trimmed}\n"),
        )
    } else {
        ("clipboard.txt", raw.to_string())
    }
}

/// Truncate a multi-line text or URL into a clean single-line notification preview.
pub fn truncate_preview(text: &str, max_chars: usize) -> String {
    let single_line: String = text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let mut chars = single_line.chars();
    let preview: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{preview}…")
    } else {
        preview
    }
}

fn is_http_url(s: &str) -> bool {
    s.starts_with("https://") || s.starts_with("http://")
}

fn extract_plist_url(xml: &str) -> Option<String> {
    let after_key = xml.split("<key>URL</key>").nth(1)?;
    let start = after_key.find("<string>")? + "<string>".len();
    let rest = &after_key[start..];
    let end = rest.find("</string>")?;
    let raw = rest[..end].trim();
    let unescaped = raw
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'");
    if is_http_url(&unescaped) {
        Some(unescaped)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_windows_url_file() {
        let data = b"[InternetShortcut]\r\nURL=https://tailscale.com/kb/1106/taildrop\r\n";
        assert_eq!(
            parse_taildrop_snippet("Taildrop.url", data),
            Some(TaildropSnippet::Link {
                url: "https://tailscale.com/kb/1106/taildrop".to_string()
            })
        );
    }

    #[test]
    fn parses_apple_inetloc_file() {
        let data = br#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
  <key>URL</key>
  <string>https://github.com/tailscale/tailscale/issues/4996?a=1&amp;b=2</string>
</dict></plist>"#;
        assert_eq!(
            parse_taildrop_snippet("issue.inetloc", data),
            Some(TaildropSnippet::Link {
                url: "https://github.com/tailscale/tailscale/issues/4996?a=1&b=2".to_string()
            })
        );
    }

    #[test]
    fn parses_txt_link_and_plain_text() {
        assert_eq!(
            parse_taildrop_snippet("shared.txt", b"  https://example.org/docs  \n"),
            Some(TaildropSnippet::Link {
                url: "https://example.org/docs".to_string()
            })
        );
        assert_eq!(
            parse_taildrop_snippet("note.txt", b"Hello from iPhone!\nSecond line."),
            Some(TaildropSnippet::Text {
                text: "Hello from iPhone!\nSecond line.".to_string()
            })
        );
        assert_eq!(parse_taildrop_snippet("photo.png", b"\x89PNG\r\n"), None);
    }

    #[test]
    fn formats_clipboard_for_taildrop() {
        let (name, body) = format_clipboard_for_taildrop("https://tailscale.com");
        assert_eq!(name, "link.url");
        assert!(body.contains("URL=https://tailscale.com"));

        let (name2, body2) = format_clipboard_for_taildrop("some plain text");
        assert_eq!(name2, "clipboard.txt");
        assert_eq!(body2, "some plain text");
    }
}
