pub mod accounts;
pub mod devices;
pub mod exit_nodes;
pub mod preferences;
pub mod serve;
pub mod taildrop;

use crate::avatar::load_avatar_image;
use crate::controller::{AppController, UiEvent};
use crate::desktop;
use crate::tailscale::types::AppState;
use crate::ui::accounts::AccountsPage;
use crate::ui::devices::DevicesPage;
use crate::ui::exit_nodes::ExitNodesPage;
use crate::ui::preferences::{apply_color_scheme, PreferencesPage};
use crate::ui::serve::ServePage;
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
        .default_width(940)
        .default_height(680)
        .build();

    // Hide to system tray when user closes the window
    {
        let win_c = window.clone();
        window.connect_close_request(move |_| {
            win_c.set_visible(false);
            glib::Propagation::Stop
        });
    }

    // View stack with all 6 feature-parity sections
    let view_stack = adw::ViewStack::new();
    let devices_page = DevicesPage::new(ctrl.clone());
    let exit_nodes_page = ExitNodesPage::new(ctrl.clone());
    let taildrop_page = TaildropPage::new(ctrl.clone());
    let serve_page = ServePage::new(ctrl.clone());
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
    let p_serve = view_stack.add_titled_with_icon(
        &serve_page.root,
        Some("serve"),
        "Serve & Funnel",
        "network-server-symbolic",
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

    // Primary menu button at the top-left of the sidebar
    let menu = gio::Menu::new();
    menu.append(Some("Open Admin Console"), Some("app.admin-console"));
    menu.append(Some("Toggle Dark Mode"), Some("app.toggle-theme"));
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
    sidebar_header.pack_start(&menu_btn);

    // Compact Connection Status + On/Off toggle card inside the sidebar (works cleanly even with titlebars disabled)
    let status_dot = gtk4::Label::new(Some("●"));
    status_dot.add_css_class("sidebar-status-dot-disconnected");
    status_dot.set_valign(gtk4::Align::Center);

    let status_pill_label = gtk4::Label::builder()
        .label("Connecting…")
        .halign(gtk4::Align::Start)
        .hexpand(true)
        .ellipsize(gtk4::pango::EllipsizeMode::End)
        .css_classes(["sidebar-status-label"])
        .build();

    let status_pill_btn = gtk4::Button::builder()
        .valign(gtk4::Align::Center)
        .hexpand(true)
        .tooltip_text("View connection or active exit node")
        .build();
    status_pill_btn.add_css_class("flat");
    {
        let inner = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        inner.append(&status_dot);
        inner.append(&status_pill_label);
        status_pill_btn.set_child(Some(&inner));
    }
    {
        let ctrl_c = ctrl.clone();
        let stack_c = view_stack.clone();
        status_pill_btn.connect_clicked(move |_| {
            if ctrl_c.current_state().active_exit_node.is_some() {
                stack_c.set_visible_child_name("exit_nodes");
            } else {
                stack_c.set_visible_child_name("devices");
            }
        });
    }

    let connect_switch = gtk4::Switch::builder()
        .valign(gtk4::Align::Center)
        .tooltip_text("Connect or disconnect Tailscale")
        .build();

    let status_card = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    status_card.add_css_class("sidebar-status-card");
    status_card.set_margin_top(6);
    status_card.set_margin_bottom(6);
    status_card.set_margin_start(10);
    status_card.set_margin_end(10);
    status_card.append(&status_pill_btn);
    status_card.append(&connect_switch);

    let sidebar_body = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    sidebar_body.append(&status_card);
    sidebar_switcher.set_vexpand(true);
    sidebar_body.append(&sidebar_switcher);

    // Pinned Account Switcher footer at the bottom of the sidebar
    let header_avatar = adw::Avatar::builder()
        .size(30)
        .show_initials(true)
        .text("Tailscale")
        .build();
    let acct_name_label = gtk4::Label::builder()
        .label("Tailscale")
        .halign(gtk4::Align::Start)
        .ellipsize(gtk4::pango::EllipsizeMode::End)
        .css_classes(["sidebar-account-name"])
        .build();
    let acct_sub_label = gtk4::Label::builder()
        .label("Not signed in")
        .halign(gtk4::Align::Start)
        .ellipsize(gtk4::pango::EllipsizeMode::End)
        .css_classes(["sidebar-account-sub"])
        .build();
    let acct_text_box = gtk4::Box::new(gtk4::Orientation::Vertical, 1);
    acct_text_box.set_hexpand(true);
    acct_text_box.set_valign(gtk4::Align::Center);
    acct_text_box.append(&acct_name_label);
    acct_text_box.append(&acct_sub_label);

    let acct_chevron = gtk4::Image::builder()
        .icon_name("pan-up-symbolic")
        .valign(gtk4::Align::Center)
        .opacity(0.6)
        .build();

    let acct_btn_content = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
    acct_btn_content.append(&header_avatar);
    acct_btn_content.append(&acct_text_box);
    acct_btn_content.append(&acct_chevron);

    let acct_popover_box = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
    acct_popover_box.set_margin_top(6);
    acct_popover_box.set_margin_bottom(6);
    acct_popover_box.set_margin_start(6);
    acct_popover_box.set_margin_end(6);
    let acct_popover = gtk4::Popover::builder()
        .child(&acct_popover_box)
        .position(gtk4::PositionType::Top)
        .build();

    let acct_btn = gtk4::MenuButton::builder()
        .child(&acct_btn_content)
        .popover(&acct_popover)
        .hexpand(true)
        .tooltip_text("Switch Tailscale account")
        .build();
    acct_btn.add_css_class("flat");
    acct_btn.add_css_class("sidebar-account-btn");
    acct_btn.set_margin_top(6);
    acct_btn.set_margin_bottom(6);
    acct_btn.set_margin_start(6);
    acct_btn.set_margin_end(6);

    let account_footer = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    account_footer.append(&gtk4::Separator::new(gtk4::Orientation::Horizontal));
    account_footer.append(&acct_btn);

    let sidebar_toolbar = adw::ToolbarView::new();
    sidebar_toolbar.add_top_bar(&sidebar_header);
    sidebar_toolbar.set_content(Some(&sidebar_body));
    sidebar_toolbar.add_bottom_bar(&account_footer);

    let sidebar_page = adw::NavigationPage::builder()
        .title("Tailscale")
        .child(&sidebar_toolbar)
        .build();

    // Minimal content header bar: active page title + refresh/spinner only
    let content_header = adw::HeaderBar::new();
    let content_title = adw::WindowTitle::new("Devices", "");
    content_header.set_title_widget(Some(&content_title));
    {
        let title_c = content_title.clone();
        view_stack.connect_visible_child_name_notify(move |stack| {
            let title = match stack.visible_child_name().as_deref() {
                Some("exit_nodes") => "Exit Nodes",
                Some("taildrop") => "Taildrop",
                Some("serve") => "Serve & Funnel",
                Some("accounts") => "Accounts",
                Some("preferences") => "Preferences",
                _ => "Devices",
            };
            title_c.set_title(title);
        });
    }

    let work_spinner = adw::Spinner::builder()
        .visible(false)
        .tooltip_text("Working…")
        .build();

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
    content_header.pack_end(&work_spinner);

    // Register app actions & keyboard shortcuts
    {
        let action_admin = gio::SimpleAction::new("admin-console", None);
        action_admin.connect_activate(|_, _| {
            let _ = desktop::open_url("https://login.tailscale.com/admin");
        });
        app.add_action(&action_admin);

        let ctrl_t = ctrl.clone();
        let action_theme = gio::SimpleAction::new("toggle-theme", None);
        action_theme.connect_activate(move |_, _| {
            let style = adw::StyleManager::default();
            let next = if style.is_dark() { "light" } else { "dark" };
            preferences::apply_color_scheme(next);
            let mut cfg = ctrl_t.current_config();
            cfg.color_scheme = next.to_string();
            ctrl_t.update_config(cfg);
        });
        app.add_action(&action_theme);
        app.set_accels_for_action("app.toggle-theme", &["<Primary><Shift>d"]);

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
            } else if state.backend_state == "NeedsLogin"
                || state.self_node.as_ref().is_some_and(|s| s.expired)
            {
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
        .min_sidebar_width(220.0)
        .max_sidebar_width(270.0)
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
        let ctrl_c = ctrl.clone();
        let view_stack_c = view_stack.clone();
        let split_view_c = split_view.clone();
        let toast_overlay_c = toast_overlay.clone();
        let connect_switch_c = connect_switch.clone();
        let status_dot_c = status_dot.clone();
        let status_pill_label_c = status_pill_label.clone();
        let work_spinner_c = work_spinner.clone();
        let header_avatar_c = header_avatar.clone();
        let acct_name_label_c = acct_name_label.clone();
        let acct_sub_label_c = acct_sub_label.clone();
        let acct_popover_c = acct_popover.clone();
        let acct_popover_box_c = acct_popover_box.clone();
        let banner_c = banner.clone();
        let syncing_c = syncing_connect.clone();
        let p_taildrop_c = p_taildrop.clone();
        let p_serve_c = p_serve.clone();

        glib::spawn_future_local(async move {
            while let Ok(event) = ui_rx.recv().await {
                match event {
                    UiEvent::StateUpdated(state) => {
                        update_header_and_banner(
                            &state,
                            &connect_switch_c,
                            &status_dot_c,
                            &status_pill_label_c,
                            &banner_c,
                            &syncing_c,
                        );
                        update_account_switcher(
                            &state,
                            &ctrl_c,
                            &header_avatar_c,
                            &acct_name_label_c,
                            &acct_sub_label_c,
                            &acct_popover_c,
                            &acct_popover_box_c,
                        );
                        p_taildrop_c.set_badge_number(state.waiting_files.len() as u32);
                        p_serve_c.set_badge_number(state.serve_entries.len() as u32);
                        devices_page.update(&state);
                        exit_nodes_page.update(&state);
                        taildrop_page.update(&state);
                        serve_page.update(&state);
                        accounts_page.update(&state);
                        prefs_page.update(&state);
                    }
                    UiEvent::TransferUpdated(progress) => {
                        taildrop_page.update_transfer(progress);
                    }
                    UiEvent::QueueFilesToSend(paths) => {
                        taildrop_page.queue_files(paths);
                    }
                    UiEvent::Busy(busy) => {
                        work_spinner_c.set_visible(busy);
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
                            if page_name == "exit_nodes" {
                                exit_nodes_page.focus_search();
                            }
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

fn update_account_switcher(
    state: &AppState,
    ctrl: &AppController,
    header_avatar: &adw::Avatar,
    name_label: &gtk4::Label,
    sub_label: &gtk4::Label,
    popover: &gtk4::Popover,
    container: &gtk4::Box,
) {
    // Update pinned sidebar account footer (avatar, display name, login/tailnet)
    if let Some(ref current) = state.current_profile {
        load_avatar_image(
            header_avatar,
            &current.display_name,
            current.profile_pic_url.as_deref(),
            ctrl.runtime_handle(),
        );
        name_label.set_text(&current.display_name);
        let subtitle = if !current.login_name.is_empty() {
            current.login_name.as_str()
        } else if !current.network_domain.is_empty() {
            current.network_domain.as_str()
        } else {
            "Signed in"
        };
        sub_label.set_text(subtitle);
    } else if let Some(ref self_node) = state.self_node {
        load_avatar_image(
            header_avatar,
            &self_node.user_display_name,
            None,
            ctrl.runtime_handle(),
        );
        let display = if !self_node.user_display_name.is_empty() {
            self_node.user_display_name.as_str()
        } else {
            self_node.host_name.as_str()
        };
        name_label.set_text(display);
        sub_label.set_text(&self_node.user_login_name);
    } else {
        load_avatar_image(header_avatar, "Tailscale", None, ctrl.runtime_handle());
        name_label.set_text("Tailscale");
        sub_label.set_text("Not signed in");
    }

    // Rebuild compact account switcher popover
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }

    for prof in &state.profiles {
        let row_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        let av = adw::Avatar::builder()
            .size(28)
            .show_initials(true)
            .text(&prof.display_name)
            .build();
        load_avatar_image(
            &av,
            &prof.display_name,
            prof.profile_pic_url.as_deref(),
            ctrl.runtime_handle(),
        );
        row_box.append(&av);

        let text_box = gtk4::Box::new(gtk4::Orientation::Vertical, 1);
        let title = gtk4::Label::builder()
            .label(&prof.display_name)
            .halign(gtk4::Align::Start)
            .build();
        title.add_css_class("heading");
        let sub = gtk4::Label::builder()
            .label(&prof.login_name)
            .halign(gtk4::Align::Start)
            .build();
        sub.add_css_class("dim-caption");
        text_box.append(&title);
        text_box.append(&sub);
        text_box.set_hexpand(true);
        row_box.append(&text_box);

        if prof.active {
            let check = gtk4::Image::from_icon_name("emblem-ok-symbolic");
            row_box.append(&check);
        }

        let btn = gtk4::Button::builder().child(&row_box).build();
        btn.add_css_class("flat");
        let ctrl_c = ctrl.clone();
        let pop_c = popover.clone();
        let id = prof.id.clone();
        let is_active = prof.active;
        btn.connect_clicked(move |_| {
            pop_c.popdown();
            if !is_active {
                ctrl_c.switch_profile(id.clone());
            }
        });
        container.append(&btn);
    }

    let sep = gtk4::Separator::new(gtk4::Orientation::Horizontal);
    sep.set_margin_top(4);
    sep.set_margin_bottom(4);
    container.append(&sep);

    let add_btn = gtk4::Button::builder().label("Add Account…").build();
    add_btn.add_css_class("flat");
    {
        let ctrl_c = ctrl.clone();
        let pop_c = popover.clone();
        add_btn.connect_clicked(move |_| {
            pop_c.popdown();
            ctrl_c.add_account();
        });
    }
    container.append(&add_btn);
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
    status_dot: &gtk4::Label,
    status_pill_label: &gtk4::Label,
    banner: &adw::Banner,
    syncing: &Cell<bool>,
) {
    syncing.set(true);
    connect_switch.set_active(state.connected);
    connect_switch.set_state(state.connected);
    connect_switch.set_sensitive(state.daemon_reachable && state.operator_error.is_none());
    syncing.set(false);

    for cls in [
        "sidebar-status-dot-connected",
        "sidebar-status-dot-exit",
        "sidebar-status-dot-disconnected",
        "sidebar-status-dot-warning",
    ] {
        status_dot.remove_css_class(cls);
    }

    if !state.daemon_reachable {
        status_pill_label.set_text("Daemon Offline");
        status_dot.add_css_class("sidebar-status-dot-warning");
    } else if state.backend_state == "NeedsLogin" {
        status_pill_label.set_text("Needs Login");
        status_dot.add_css_class("sidebar-status-dot-warning");
    } else if !state.connected {
        status_pill_label.set_text(&state.backend_state);
        status_dot.add_css_class("sidebar-status-dot-disconnected");
    } else if let Some(ref exit) = state.active_exit_node {
        status_pill_label.set_text(&format!("Exit: {}", exit.name));
        status_dot.add_css_class("sidebar-status-dot-exit");
    } else {
        status_pill_label.set_text("Connected");
        status_dot.add_css_class("sidebar-status-dot-connected");
    }

    // Banner priority: Operator error > Daemon unreachable > NeedsLogin/Expired > Health > Demo Mode
    let key_expired = state.self_node.as_ref().is_some_and(|s| s.expired);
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
    } else if key_expired {
        banner.set_title("This machine's Tailscale node key has expired.");
        banner.set_button_label(Some("Reauthenticate"));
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
