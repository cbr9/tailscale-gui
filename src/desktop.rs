use std::io::Write;
use std::process::{Command, Stdio};

/// Send a desktop notification via `notify-send` if available.
pub fn notify(title: &str, body: &str) {
    let _ = Command::new("notify-send")
        .args(["-a", "Tailscale", "-i", "network-vpn", title, body])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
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
