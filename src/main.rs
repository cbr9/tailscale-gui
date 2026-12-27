mod avatar;
mod config;
mod controller;
mod desktop;
mod tailscale;
mod tray;
mod ui;

use crate::config::AppConfig;
use crate::controller::{AppController, UiEvent};
use crate::tailscale::localapi::DEFAULT_SOCKET_PATH;
use crate::tailscale::Backend;
use crate::tray::TailscaleTray;
use clap::Parser;
use gtk4::gio;
use gtk4::prelude::*;
use ksni::TrayService;
use libadwaita as adw;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

#[derive(Debug, Parser)]
#[command(
    name = "tailscale-gui",
    version,
    about = "Native Linux GTK4 + Libadwaita GUI and system tray for Tailscale"
)]
struct Cli {
    /// Start minimized to the system tray without showing the main window
    #[arg(long)]
    minimized: bool,

    /// Run with a realistic simulated tailnet (Mullvad exit nodes, Taildrop, multiple profiles)
    #[arg(long)]
    demo: bool,

    /// Custom path to tailscaled Unix domain socket
    #[arg(long, default_value = DEFAULT_SOCKET_PATH)]
    socket: PathBuf,

    /// Queue one or more files to send via Taildrop (opens Taildrop tab)
    #[arg(long = "send", value_name = "FILE", num_args = 1..)]
    send_files: Vec<PathBuf>,

    /// Positional file paths or file:// URIs (used by Linux file managers via %F)
    #[arg(value_name = "FILES")]
    files: Vec<PathBuf>,
}

fn resolve_cli_files(cli: &Cli, cwd: Option<&Path>) -> Vec<PathBuf> {
    cli.send_files
        .iter()
        .chain(cli.files.iter())
        .filter_map(|raw| {
            let s = raw.to_string_lossy();
            let path = if s.starts_with("file://") {
                gio::File::for_uri(&s).path()?
            } else if raw.is_absolute() {
                raw.clone()
            } else if let Some(base) = cwd {
                base.join(raw)
            } else {
                std::env::current_dir().ok()?.join(raw)
            };
            Some(path)
        })
        .collect()
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    // Validate flags upfront so `--help` and `--version` exit cleanly before GTK starts
    let initial_cli = Cli::parse();
    let cfg = AppConfig::load();
    let initial_files = resolve_cli_files(&initial_cli, std::env::current_dir().ok().as_deref());
    let start_minimized =
        (initial_cli.minimized || cfg.start_minimized) && initial_files.is_empty();

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Failed to create Tokio runtime");

    let backend = if initial_cli.demo {
        tracing::info!("Starting Tailscale GUI in --demo mode");
        Backend::mock()
    } else {
        Backend::live(initial_cli.socket.clone())
    };

    let (ui_tx, ui_rx) = async_channel::unbounded::<UiEvent>();
    let controller = AppController::new(rt.handle().clone(), backend, cfg, ui_tx);

    let app_id = if initial_cli.demo {
        "io.github.cbr9.TailscaleGui.Demo"
    } else {
        "io.github.cbr9.TailscaleGui"
    };

    // Single-instance GTK4/Libadwaita app supporting remote CLI forwarding (`--send` / file manager `%F`)
    let app = adw::Application::builder()
        .application_id(app_id)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();

    let window_slot: Rc<RefCell<Option<adw::ApplicationWindow>>> = Rc::new(RefCell::new(None));
    let ui_rx_slot = Rc::new(RefCell::new(Some(ui_rx)));
    let hold_guard: Rc<RefCell<Option<gio::ApplicationHoldGuard>>> = Rc::new(RefCell::new(None));
    let started_services = Rc::new(RefCell::new(false));
    let ctrl_cmd = controller.clone();

    app.connect_command_line(move |app, cmdline| {
        // Start tray & background LocalAPI tasks only in the primary instance
        if !*started_services.borrow() {
            *started_services.borrow_mut() = true;

            let tray_service = TrayService::new(TailscaleTray::new(ctrl_cmd.clone()));
            let tray_handle = tray_service.handle();
            ctrl_cmd.set_tray_handle(tray_handle);
            tray_service.spawn();

            ctrl_cmd.start_background_tasks();
        }

        if hold_guard.borrow().is_none() {
            *hold_guard.borrow_mut() = Some(app.hold());
        }

        let is_first_launch = window_slot.borrow().is_none();
        if is_first_launch {
            if let Some(rx) = ui_rx_slot.borrow_mut().take() {
                let win = ui::build_main_window(app, ctrl_cmd.clone(), rx, start_minimized);
                *window_slot.borrow_mut() = Some(win);
            }
        }

        // Parse forwarded arguments (supports both initial launch and remote invocations)
        let args: Vec<std::ffi::OsString> = cmdline.arguments();
        let forwarded_files = match Cli::try_parse_from(&args) {
            Ok(parsed) => resolve_cli_files(&parsed, cmdline.cwd().as_deref()),
            Err(_) => Vec::new(),
        };

        if !forwarded_files.is_empty() {
            ctrl_cmd.queue_files_to_send(forwarded_files);
        } else if !is_first_launch {
            ctrl_cmd.show_window(None);
        }

        gtk4::glib::ExitCode::SUCCESS
    });

    app.run();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_send_flag_and_positional_files() {
        let cli = Cli::try_parse_from([
            "tailscale-gui",
            "--send",
            "/tmp/a.pdf",
            "/tmp/b.png",
            "relative.txt",
        ])
        .unwrap();
        let resolved = resolve_cli_files(&cli, Some(Path::new("/home/user")));
        assert_eq!(
            resolved,
            vec![
                PathBuf::from("/tmp/a.pdf"),
                PathBuf::from("/tmp/b.png"),
                PathBuf::from("/home/user/relative.txt"),
            ]
        );
    }
}
