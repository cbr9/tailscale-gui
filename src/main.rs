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
use std::path::PathBuf;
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
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .init();

    let cli = Cli::parse();
    let cfg = AppConfig::load();
    let start_minimized = cli.minimized || cfg.start_minimized;

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Failed to create Tokio runtime");

    let backend = if cli.demo {
        tracing::info!("Starting Tailscale GUI in --demo mode");
        Backend::mock()
    } else {
        Backend::live(cli.socket)
    };

    let (ui_tx, ui_rx) = async_channel::unbounded::<UiEvent>();
    let controller = AppController::new(rt.handle().clone(), backend, cfg, ui_tx);

    // Spawn native Linux StatusNotifierItem system tray on a dedicated thread
    let tray_service = TrayService::new(TailscaleTray::new(controller.clone()));
    let tray_handle = tray_service.handle();
    controller.set_tray_handle(tray_handle);
    tray_service.spawn();

    // Start LocalAPI state sync & IPN bus watcher
    controller.start_background_tasks();

    // Build and run GTK4 + Libadwaita application
    let app = adw::Application::builder()
        .application_id("io.github.cbr9.TailscaleGui")
        .flags(gio::ApplicationFlags::NON_UNIQUE)
        .build();

    let window_slot: Rc<RefCell<Option<adw::ApplicationWindow>>> = Rc::new(RefCell::new(None));
    let ui_rx_slot = Rc::new(RefCell::new(Some(ui_rx)));
    let ctrl_activate = controller.clone();

    // Keep the GTK application alive even when the window is hidden to tray
    let hold_guard: Rc<RefCell<Option<gio::ApplicationHoldGuard>>> = Rc::new(RefCell::new(None));

    app.connect_activate(move |app| {
        if hold_guard.borrow().is_none() {
            *hold_guard.borrow_mut() = Some(app.hold());
        }

        if let Some(win) = window_slot.borrow().as_ref() {
            win.present();
            return;
        }

        if let Some(rx) = ui_rx_slot.borrow_mut().take() {
            let win = ui::build_main_window(app, ctrl_activate.clone(), rx, start_minimized);
            *window_slot.borrow_mut() = Some(win);
        }
    });

    // Pass empty args to GTK so clap owns CLI flag parsing
    let empty_args: [&str; 0] = [];
    app.run_with_args(&empty_args);
}
