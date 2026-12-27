pub mod accounts;
pub mod devices;
pub mod exit_nodes;
pub mod preferences;
pub mod taildrop;

use crate::controller::{AppController, UiEvent};
use crate::desktop;
use crate::tailscale::types::AppState;
use crate::ui::accounts::AccountsPage;
use crate::ui::devices::DevicesPage;
use crate::ui::exit_nodes::ExitNodesPage;
use crate::ui::preferences::{apply_color_scheme, PreferencesPage};
use crate::ui::taildrop::TaildropPage;
use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

const CSS: &str = include_str!("style.css");

pub fn build_main_window(
    app: &adw::Application,
    ctrl: AppController,
    ui_rx: async_channel::Receiver<UiEvent>,
    start_minimized: bool,
) -> adw::ApplicationWindow {
    // Load custom CSS using modern Libadwaita CSS custom properties
    if let Some(display) = gdk::Display::default() {
        let provider = gtk4::CssProvider::new();
        provider.load_from_string(CSS);
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    // Apply saved appearance preference
    apply_color_scheme(&ctrl.current_config().color_scheme);

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Tailscale")
        .default_width(920)
        .default_height(660)
        .build();

    // Hide to system tray when user closes the window
    {
        let win_c = window.clone();
        window.connect_close_request(move |_| {
            win_c.set_visible(false);
            glib::Propagation::Stop
        });
    }

    // View stack with all 5 feature-parity sections
    let view_stack = adw::ViewStack::new();
    let devices_page = DevicesPage::new(ctrl.clone());
    let exit_nodes_page = ExitNodesPage::new(ctrl.clone());
    let taildrop_page = TaildropPage::new(ctrl.clone());
    let accounts_page = AccountsPage::new(ctrl.clone());
    let prefs_page = PreferencesPage::new(ctrl.clone());

    let _p_dev = view_stack.add_titled_with_icon(
        &devices_page.root,
        Some("devices"),
        "Devices",
        "network-workgroup-symbolic",
    );
    let _p_exit = view_stack.add_titled_with_icon(
        &exit_nodes_page.root,
        Some("exit_nodes"),
        "Exit Nodes",
        "network-vpn-symbolic",
    );
    let p_taildrop = view_stack.add_titled_with_icon(
        &taildrop_page.root,
        Some("taildrop"),
        "Taildrop",
        "document-send-symbolic",
    );
    let _p_accts = view_stack.add_titled_with_icon(
        &accounts_page.root,
        Some("accounts"),
        "Accounts",
        "system-users-symbolic",
    );
    let _p_prefs = view_stack.add_titled_with_icon(
        &prefs_page.root,
        Some("preferences"),
        "Preferences",
        "emblem-system-symbolic",
    );

    // Libadwaita 1.9 ViewSwitcherSidebar inside NavigationSplitView
    let sidebar_switcher = adw::ViewSwitcherSidebar::builder()
        .stack(&view_stack)
        .build();

    let sidebar_header = adw::HeaderBar::new();
    let connect_switch = gtk4::Switch::builder()
        .valign(gtk4::Align::Center)
        .tooltip_text("Connect or disconnect Tailscale")
        .build();
    sidebar_header.pack_start(&connect_switch);

    // Menu button (Admin Console, Keyboard Shortcuts, About, Quit)
    let menu = gio::Menu::new();
    menu.append(Some("Open Admin Console"), Some("app.admin-console"));
    let help_section = gio::Menu::new();
    help_section.append(Some("Keyboard Shortcuts"), Some("app.shortcuts"));
    help_section.append(Some("About Tailscale GUI"), Some("app.about"));
    menu.append_section(None, &help_section);
    let quit_section = gio::Menu::new();
    quit_section.append(Some("Quit Tailscale GUI"), Some("app.quit"));
    menu.append_section(None, &quit_section);

    let menu_btn = gtk4::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .menu_model(&menu)
        .tooltip_text("Main Menu")
        .build();
    sidebar_header.pack_end(&menu_btn);

    let sidebar_toolbar = adw::ToolbarView::new();
    sidebar_toolbar.add_top_bar(&sidebar_header);
    sidebar_toolbar.set_content(Some(&sidebar_switcher));

    let sidebar_page = adw::NavigationPage::builder()
        .title("Tailscale")
        .child(&sidebar_toolbar)
        .build();

    // Content header bar
    let content_header = adw::HeaderBar::new();
    let status_pill = gtk4::Label::new(Some("Connecting…"));
    status_pill.add_css_class("status-pill");
    status_pill.add_css_class("status-disconnected");
    status_pill.set_valign(gtk4::Align::Center);
    content_header.set_title_widget(Some(&status_pill));

    let refresh_btn = gtk4::Button::builder()
        .icon_name("view-refresh-symbolic")
        .tooltip_text("Refresh Tailscale status (Ctrl+R)")
        .build();
    {
        let ctrl_c = ctrl.clone();
        refresh_btn.connect_clicked(move |_| {
            ctrl_c.trigger_refresh();
        });
    }
    content_header.pack_end(&refresh_btn);

    // Register app actions & keyboard shortcuts
    {
        let action_admin = gio::SimpleAction::new("admin-console", None);
        action_admin.connect_activate(|_, _| {
            let _ = desktop::open_url("https://login.tailscale.com/admin");
        });
        app.add_action(&action_admin);

        let ctrl_r = ctrl.clone();
        let action_refresh = gio::SimpleAction::new("refresh", None);
        action_refresh.connect_activate(move |_, _| {
            ctrl_r.trigger_refresh();
        });
        app.add_action(&action_refresh);
        app.set_accels_for_action("app.refresh", &["<Primary>r"]);

        let win_shortcuts = window.clone();
        let action_shortcuts = gio::SimpleAction::new("shortcuts", None);
        action_shortcuts.connect_activate(move |_, _| {
            show_shortcuts_dialog(&win_shortcuts);
        });
        app.add_action(&action_shortcuts);
        app.set_accels_for_action("app.shortcuts", &["<Primary>question"]);

        let win_about = window.clone();
        let action_about = gio::SimpleAction::new("about", None);
        action_about.connect_activate(move |_, _| {
            show_about_dialog(&win_about);
        });
        app.add_action(&action_about);

        let app_c = app.clone();
        let action_quit = gio::SimpleAction::new("quit", None);
        action_quit.connect_activate(move |_, _| {
            app_c.quit();
        });
        app.add_action(&action_quit);
        app.set_accels_for_action("app.quit", &["<Primary>q"]);
    }

    // Banner for operator errors / daemon unreachable / health warnings / demo mode
    let banner = adw::Banner::new("");
    banner.set_revealed(false);
    {
        let ctrl_c = ctrl.clone();
        banner.connect_button_clicked(move |_| {
            let state = ctrl_c.current_state();
            if state.operator_error.is_some() {
                let user = std::env::var("USER").unwrap_or_else(|_| "$USER".into());
                let cmd = format!("sudo tailscale set --operator={user}");
                if let Some(d) = gdk::Display::default() {
                    d.clipboard().set_text(&cmd);
                }
                let _ = desktop::copy_to_clipboard(&cmd);
                ctrl_c.toast_info(format!("Copied: {cmd}"));
            } else if state.backend_state == "NeedsLogin" {
                ctrl_c.login_interactive();
            } else {
                ctrl_c.trigger_refresh();
            }
        });
    }

    let content_box = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    content_box.append(&banner);
    content_box.append(&view_stack);
    view_stack.set_vexpand(true);

    let toast_overlay = adw::ToastOverlay::new();
    toast_overlay.set_child(Some(&content_box));

    let content_toolbar = adw::ToolbarView::new();
    content_toolbar.add_top_bar(&content_header);
    content_toolbar.set_content(Some(&toast_overlay));

    let content_page = adw::NavigationPage::builder()
        .title("Tailscale")
        .child(&content_toolbar)
        .build();

    let split_view = adw::NavigationSplitView::builder()
        .sidebar(&sidebar_page)
        .content(&content_page)
        .min_sidebar_width(210.0)
        .max_sidebar_width(260.0)
        .show_content(true)
        .build();

    // When a sidebar item is activated on a collapsed narrow window, reveal content
    {
        let split_c = split_view.clone();
        sidebar_switcher.connect_activated(move |_| {
            split_c.set_show_content(true);
        });
    }

    // Collapse split view automatically on narrow windows (< 620sp)
    let breakpoint = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
        adw::BreakpointConditionLengthType::MaxWidth,
        620.0,
        adw::LengthUnit::Sp,
    ));
    breakpoint.add_setter(&split_view, "collapsed", Some(&true.to_value()));
    window.add_breakpoint(breakpoint);

    window.set_content(Some(&split_view));

    // Wire connect switch with guard to prevent feedback loops
    let syncing_connect = Rc::new(Cell::new(false));
    {
        let ctrl_c = ctrl.clone();
        let syncing_c = syncing_connect.clone();
        connect_switch.connect_state_set(move |_, active| {
            if syncing_c.get() {
                return glib::Propagation::Proceed;
            }
            ctrl_c.set_connected(active);
            glib::Propagation::Proceed
        });
    }

    // Event pump: receive background events on the GTK main loop
    {
        let win_c = window.clone();
        let app_c = app.clone();
        let view_stack_c = view_stack.clone();
        let split_view_c = split_view.clone();
        let toast_overlay_c = toast_overlay.clone();
        let connect_switch_c = connect_switch.clone();
        let status_pill_c = status_pill.clone();
        let banner_c = banner.clone();
        let syncing_c = syncing_connect.clone();
        let p_taildrop_c = p_taildrop.clone();

        glib::spawn_future_local(async move {
            while let Ok(event) = ui_rx.recv().await {
                match event {
                    UiEvent::StateUpdated(state) => {
                        update_header_and_banner(
                            &state,
                            &connect_switch_c,
                            &status_pill_c,
                            &banner_c,
                            &syncing_c,
                        );
                        p_taildrop_c.set_badge_number(state.waiting_files.len() as u32);
                        devices_page.update(&state);
                        exit_nodes_page.update(&state);
                        taildrop_page.update(&state);
                        accounts_page.update(&state);
                        prefs_page.update(&state);
                    }
                    UiEvent::TransferUpdated(progress) => {
                        taildrop_page.update_transfer(progress);
                    }
                    UiEvent::QueueFilesToSend(paths) => {
                        taildrop_page.queue_files(paths);
                    }
                    UiEvent::Toast { message, is_error } => {
                        let toast = adw::Toast::new(&message);
                        toast.set_timeout(if is_error { 5 } else { 3 });
                        toast_overlay_c.add_toast(toast);
                    }
                    UiEvent::ShowWindow(page_opt) => {
                        if let Some(page_name) = page_opt {
                            view_stack_c.set_visible_child_name(&page_name);
                            split_view_c.set_show_content(true);
                        }
                        win_c.present();
                    }
                    UiEvent::Quit => {
                        app_c.quit();
                    }
                }
            }
        });
    }

    if !start_minimized {
        window.present();
    }

    window
}

fn show_shortcuts_dialog(parent: &adw::ApplicationWindow) {
    let dialog = adw::ShortcutsDialog::new();

    let general = adw::ShortcutsSection::new(Some("General"));
    general.add(adw::ShortcutsItem::new("Refresh Tailscale Status", "<Primary>r"));
    general.add(adw::ShortcutsItem::new("Keyboard Shortcuts", "<Primary>question"));
    general.add(adw::ShortcutsItem::new("Quit Tailscale GUI", "<Primary>q"));
    dialog.add(general);

    dialog.present(Some(parent));
}

fn show_about_dialog(parent: &adw::ApplicationWindow) {
    let about = adw::AboutDialog::builder()
        .application_name("Tailscale GUI")
        .application_icon("io.github.cbr9.TailscaleGui")
        .version(env!("CARGO_PKG_VERSION"))
        .website("https://github.com/cbr9/tailscale-gui")
        .issue_url("https://github.com/cbr9/tailscale-gui/issues")
        .license_type(gtk4::License::MitX11)
        .comments("Native Linux GTK4 + Libadwaita GUI and system tray for Tailscale with Mullvad exit nodes and Taildrop.")
        .build();
    about.present(Some(parent));
}

fn update_header_and_banner(
    state: &AppState,
    connect_switch: &gtk4::Switch,
    status_pill: &gtk4::Label,
    banner: &adw::Banner,
    syncing: &Cell<bool>,
) {
    syncing.set(true);
    connect_switch.set_active(state.connected);
    connect_switch.set_state(state.connected);
    connect_switch.set_sensitive(state.daemon_reachable && state.operator_error.is_none());
    syncing.set(false);

    for cls in [
        "status-connected",
        "status-exit-node",
        "status-disconnected",
        "status-warning",
    ] {
        status_pill.remove_css_class(cls);
    }

    if !state.daemon_reachable {
        status_pill.set_text("Daemon Offline");
        status_pill.add_css_class("status-warning");
    } else if state.backend_state == "NeedsLogin" {
        status_pill.set_text("Needs Login");
        status_pill.add_css_class("status-warning");
    } else if !state.connected {
        status_pill.set_text(&state.backend_state);
        status_pill.add_css_class("status-disconnected");
    } else if let Some(ref exit) = state.active_exit_node {
        status_pill.set_text(&format!("Exit: {}", exit.name));
        status_pill.add_css_class("status-exit-node");
    } else {
        status_pill.set_text("Connected");
        status_pill.add_css_class("status-connected");
    }

    // Banner priority: Operator error > Daemon unreachable > NeedsLogin > Health > Demo Mode
    if let Some(ref op_err) = state.operator_error {
        banner.set_title(op_err);
        banner.set_button_label(Some("Copy Command"));
        banner.set_revealed(true);
    } else if !state.daemon_reachable {
        banner.set_title("Cannot reach tailscaled. Start it with: sudo systemctl start tailscaled");
        banner.set_button_label(Some("Retry"));
        banner.set_revealed(true);
    } else if state.backend_state == "NeedsLogin" {
        banner.set_title("This machine needs to be authenticated with Tailscale.");
        banner.set_button_label(Some("Log In"));
        banner.set_revealed(true);
    } else if let Some(first_health) = state.health.first() {
        banner.set_title(first_health);
        banner.set_button_label(Some("Refresh"));
        banner.set_revealed(true);
    } else if state.demo_mode {
        banner.set_title("Demo Mode active — interacting with simulated peers, Mullvad exit nodes, and Taildrop");
        banner.set_button_label(None);
        banner.set_revealed(true);
    } else {
        banner.set_revealed(false);
    }
}
