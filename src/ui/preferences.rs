use crate::controller::AppController;
use crate::desktop;
use crate::tailscale::types::{AppState, NetCheckReport, PrefsPatch};
use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Clone)]
pub struct PreferencesPage {
    pub root: gtk4::Widget,
    ctrl: AppController,
    corp_dns_row: adw::SwitchRow,
    route_all_row: adw::SwitchRow,
    allow_incoming_row: adw::SwitchRow,
    run_ssh_row: adw::SwitchRow,
    auto_update_row: adw::SwitchRow,
    start_on_login_row: adw::SwitchRow,
    start_minimized_row: adw::SwitchRow,
    notifications_row: adw::SwitchRow,
    theme_combo: adw::ComboRow,
    exit_mode_combo: adw::ComboRow,
    routes_group: adw::PreferencesGroup,
    route_rows: Rc<RefCell<Vec<gtk4::Widget>>>,
    current_routes: Rc<RefCell<Vec<String>>>,
    operator_row: adw::ActionRow,
    version_row: adw::ActionRow,
    syncing: Rc<Cell<bool>>,
}

impl PreferencesPage {
    pub fn new(ctrl: AppController) -> Self {
        let page = adw::PreferencesPage::new();
        let syncing = Rc::new(Cell::new(false));
        let current_routes: Rc<RefCell<Vec<String>>> = Rc::new(RefCell::new(Vec::new()));

        // 1. Tailscale Network Preferences (macOS/Windows parity)
        let net_group = adw::PreferencesGroup::builder()
            .title("Tailscale Network")
            .build();

        let corp_dns_row = adw::SwitchRow::builder()
            .title("Use Tailscale DNS")
            .subtitle("Resolve MagicDNS names and tailnet split-DNS settings")
            .build();
        net_group.add(&corp_dns_row);

        let route_all_row = adw::SwitchRow::builder()
            .title("Use Tailscale Subnets")
            .subtitle("Accept subnet routes advertised by other devices on your tailnet")
            .build();
        net_group.add(&route_all_row);

        let allow_incoming_row = adw::SwitchRow::builder()
            .title("Allow Incoming Connections")
            .subtitle("When disabled (Shields Up), all incoming connections from your tailnet are blocked")
            .build();
        net_group.add(&allow_incoming_row);

        let run_ssh_row = adw::SwitchRow::builder()
            .title("Tailscale SSH")
            .subtitle("Allow authorized tailnet users to SSH into this machine via Tailscale")
            .build();
        net_group.add(&run_ssh_row);

        let auto_update_row = adw::SwitchRow::builder()
            .title("Auto-Apply Tailscale Updates")
            .subtitle("Automatically install Tailscale daemon updates when available")
            .build();
        net_group.add(&auto_update_row);

        page.add(&net_group);

        // 2. Advertise Custom Subnet Routes
        let routes_group = adw::PreferencesGroup::builder()
            .title("Advertised Subnet Routes")
            .description("Expose local CIDR subnets (e.g. 192.168.1.0/24) to your tailnet")
            .build();

        let add_route_row = adw::EntryRow::builder()
            .title("Add CIDR route (e.g. 192.168.1.0/24)")
            .show_apply_button(true)
            .build();
        {
            let ctrl_c = ctrl.clone();
            let routes_ref = current_routes.clone();
            add_route_row.connect_apply(move |entry| {
                let cidr = entry.text().trim().to_string();
                if cidr.is_empty() || !cidr.contains('/') {
                    ctrl_c.toast_error("Enter a valid CIDR route such as 192.168.1.0/24");
                    return;
                }
                let mut routes = routes_ref.borrow().clone();
                if !routes.contains(&cidr) {
                    routes.push(cidr.clone());
                }
                entry.set_text("");
                ctrl_c.patch_prefs(
                    PrefsPatch {
                        advertise_routes: Some(routes),
                        ..Default::default()
                    },
                    &format!("Advertising route {cidr}"),
                );
            });
        }
        routes_group.add(&add_route_row);
        page.add(&routes_group);

        // 3. Desktop & System Tray Preferences
        let cfg = ctrl.current_config();
        let app_group = adw::PreferencesGroup::builder()
            .title("Desktop &amp; System Tray")
            .build();

        let start_on_login_row = adw::SwitchRow::builder()
            .title("Start on Login")
            .subtitle("Automatically launch Tailscale GUI when you sign into your Linux desktop")
            .active(cfg.start_on_login)
            .build();
        app_group.add(&start_on_login_row);

        let start_minimized_row = adw::SwitchRow::builder()
            .title("Start Minimized to Tray")
            .subtitle("Launch directly into the system tray without opening the main window")
            .active(cfg.start_minimized)
            .build();
        app_group.add(&start_minimized_row);

        let notifications_row = adw::SwitchRow::builder()
            .title("Desktop Notifications")
            .subtitle("Show notifications for incoming Taildrop files and clipboard copies")
            .active(cfg.notifications)
            .build();
        app_group.add(&notifications_row);

        let theme_model = gtk4::StringList::new(&["System", "Light", "Dark"]);
        let theme_combo = adw::ComboRow::builder()
            .title("Appearance")
            .subtitle("Choose Light, Dark, or follow your desktop theme")
            .model(&theme_model)
            .selected(match cfg.color_scheme.as_str() {
                "light" => 1,
                "dark" => 2,
                _ => 0,
            })
            .build();
        app_group.add(&theme_combo);

        let exit_mode_model =
            gtk4::StringList::new(&["Previous exit node", "Recommended exit node"]);
        let exit_mode_combo = adw::ComboRow::builder()
            .title("Quick Exit Node Reconnect")
            .subtitle("How an exit node is chosen when re-enabling from the system tray")
            .model(&exit_mode_model)
            .selected(if cfg.exit_node_quick_mode == "recommended" {
                1
            } else {
                0
            })
            .build();
        app_group.add(&exit_mode_combo);
        page.add(&app_group);

        // 4. Built-in Network Check (NetCheck Diagnostics)
        let netcheck_group = adw::PreferencesGroup::builder()
            .title("Network Check")
            .description("Inspect NAT traversal, UDP/IPv6 reachability, captive portals, and DERP relay latencies")
            .build();

        let run_netcheck_btn = gtk4::Button::builder()
            .label("Run Check")
            .valign(gtk4::Align::Center)
            .build();
        run_netcheck_btn.add_css_class("flat");
        netcheck_group.set_header_suffix(Some(&run_netcheck_btn));

        let netcheck_summary_row = adw::ActionRow::builder()
            .title("Status")
            .subtitle("Click Run Check to test connectivity and DERP latencies")
            .build();
        netcheck_group.add(&netcheck_summary_row);

        let netcheck_results_rows: Rc<RefCell<Vec<gtk4::Widget>>> =
            Rc::new(RefCell::new(Vec::new()));
        {
            let ctrl_c = ctrl.clone();
            let group_c = netcheck_group.clone();
            let summary_c = netcheck_summary_row.clone();
            let rows_c = netcheck_results_rows.clone();
            run_netcheck_btn.connect_clicked(move |btn| {
                btn.set_sensitive(false);
                summary_c.set_subtitle("Running network check…");
                let (tx, rx) = async_channel::bounded(1);
                ctrl_c.run_netcheck(move |res| {
                    let _ = tx.try_send(res);
                });
                let btn_inner = btn.clone();
                let group_inner = group_c.clone();
                let summary_inner = summary_c.clone();
                let rows_inner = rows_c.clone();
                glib::spawn_future_local(async move {
                    if let Ok(res) = rx.recv().await {
                        for w in rows_inner.borrow_mut().drain(..) {
                            group_inner.remove(&w);
                        }
                        match res {
                            Ok(report) => {
                                render_netcheck_report(
                                    &group_inner,
                                    &summary_inner,
                                    &rows_inner,
                                    &report,
                                );
                            }
                            Err(err) => {
                                summary_inner.set_subtitle(&format!("NetCheck failed: {err}"));
                            }
                        }
                    }
                    btn_inner.set_sensitive(true);
                });
            });
        }
        page.add(&netcheck_group);

        // 5. Operator Setup & About
        let diag_group = adw::PreferencesGroup::builder()
            .title("Linux Operator &amp; Daemon Info")
            .build();

        let operator_row = adw::ActionRow::builder()
            .title("Tailscale Operator")
            .subtitle("Checking…")
            .build();
        let copy_op_btn = gtk4::Button::builder()
            .label("Copy Setup Command")
            .valign(gtk4::Align::Center)
            .build();
        copy_op_btn.add_css_class("flat");
        {
            let ctrl_c = ctrl.clone();
            copy_op_btn.connect_clicked(move |_| {
                let user = std::env::var("USER").unwrap_or_else(|_| "$USER".into());
                let cmd = format!("sudo tailscale set --operator={user}");
                if let Some(d) = gtk4::gdk::Display::default() {
                    d.clipboard().set_text(&cmd);
                }
                let _ = desktop::copy_to_clipboard(&cmd);
                ctrl_c.toast_info(format!("Copied: {cmd}"));
            });
        }
        operator_row.add_suffix(&copy_op_btn);
        diag_group.add(&operator_row);

        let version_row = adw::ActionRow::builder()
            .title("Tailscale Daemon Version")
            .subtitle("Unknown")
            .build();
        diag_group.add(&version_row);

        let bugreport_row = adw::ActionRow::builder()
            .title("Bugreport Identifier")
            .subtitle("Generate a diagnostic ID to share with Tailscale support")
            .build();
        let bug_btn = gtk4::Button::builder()
            .label("Generate")
            .valign(gtk4::Align::Center)
            .build();
        bug_btn.add_css_class("flat");
        {
            let ctrl_c = ctrl.clone();
            let row_c = bugreport_row.clone();
            bug_btn.connect_clicked(move |btn| {
                btn.set_sensitive(false);
                row_c.set_subtitle("Generating bugreport ID…");
                let (tx, rx) = async_channel::bounded(1);
                ctrl_c.generate_bugreport(move |res| {
                    let _ = tx.try_send(res);
                });
                let btn_inner = btn.clone();
                let row_inner = row_c.clone();
                let ctrl_inner = ctrl_c.clone();
                glib::spawn_future_local(async move {
                    if let Ok(res) = rx.recv().await {
                        match res {
                            Ok(id) => {
                                row_inner.set_subtitle(&id);
                                if let Some(d) = gtk4::gdk::Display::default() {
                                    d.clipboard().set_text(&id);
                                }
                                let _ = desktop::copy_to_clipboard(&id);
                                ctrl_inner.toast_info(format!("Copied bugreport ID: {id}"));
                            }
                            Err(err) => row_inner.set_subtitle(&format!("Failed: {err}")),
                        }
                    }
                    btn_inner.set_sensitive(true);
                });
            });
        }
        bugreport_row.add_suffix(&bug_btn);
        diag_group.add(&bugreport_row);
        page.add(&diag_group);

        // Wire Tailscale network switches
        {
            let ctrl_c = ctrl.clone();
            let s = syncing.clone();
            corp_dns_row.connect_active_notify(move |sw| {
                if s.get() {
                    return;
                }
                let v = sw.is_active();
                ctrl_c.patch_prefs(
                    PrefsPatch {
                        corp_dns: Some(v),
                        ..Default::default()
                    },
                    if v {
                        "Tailscale DNS enabled"
                    } else {
                        "Tailscale DNS disabled"
                    },
                );
            });
        }
        {
            let ctrl_c = ctrl.clone();
            let s = syncing.clone();
            route_all_row.connect_active_notify(move |sw| {
                if s.get() {
                    return;
                }
                let v = sw.is_active();
                ctrl_c.patch_prefs(
                    PrefsPatch {
                        route_all: Some(v),
                        ..Default::default()
                    },
                    if v {
                        "Accepting subnet routes"
                    } else {
                        "Stopped accepting subnet routes"
                    },
                );
            });
        }
        {
            let ctrl_c = ctrl.clone();
            let s = syncing.clone();
            allow_incoming_row.connect_active_notify(move |sw| {
                if s.get() {
                    return;
                }
                let v = sw.is_active();
                ctrl_c.patch_prefs(
                    PrefsPatch {
                        allow_incoming: Some(v),
                        ..Default::default()
                    },
                    if v {
                        "Allowing incoming connections"
                    } else {
                        "Shields Up enabled"
                    },
                );
            });
        }
        {
            let ctrl_c = ctrl.clone();
            let s = syncing.clone();
            run_ssh_row.connect_active_notify(move |sw| {
                if s.get() {
                    return;
                }
                let v = sw.is_active();
                ctrl_c.patch_prefs(
                    PrefsPatch {
                        run_ssh: Some(v),
                        ..Default::default()
                    },
                    if v {
                        "Tailscale SSH enabled"
                    } else {
                        "Tailscale SSH disabled"
                    },
                );
            });
        }
        {
            let ctrl_c = ctrl.clone();
            let s = syncing.clone();
            auto_update_row.connect_active_notify(move |sw| {
                if s.get() {
                    return;
                }
                let v = sw.is_active();
                ctrl_c.patch_prefs(
                    PrefsPatch {
                        auto_update_apply: Some(v),
                        ..Default::default()
                    },
                    if v {
                        "Auto-updates enabled"
                    } else {
                        "Auto-updates disabled"
                    },
                );
            });
        }

        // Wire local desktop config switches
        {
            let ctrl_c = ctrl.clone();
            let s = syncing.clone();
            start_on_login_row.connect_active_notify(move |sw| {
                if s.get() {
                    return;
                }
                let mut next = ctrl_c.current_config();
                next.start_on_login = sw.is_active();
                ctrl_c.update_config(next);
            });
        }
        {
            let ctrl_c = ctrl.clone();
            let s = syncing.clone();
            start_minimized_row.connect_active_notify(move |sw| {
                if s.get() {
                    return;
                }
                let mut next = ctrl_c.current_config();
                next.start_minimized = sw.is_active();
                ctrl_c.update_config(next);
            });
        }
        {
            let ctrl_c = ctrl.clone();
            let s = syncing.clone();
            notifications_row.connect_active_notify(move |sw| {
                if s.get() {
                    return;
                }
                let mut next = ctrl_c.current_config();
                next.notifications = sw.is_active();
                ctrl_c.update_config(next);
            });
        }
        {
            let ctrl_c = ctrl.clone();
            let s = syncing.clone();
            theme_combo.connect_selected_notify(move |combo| {
                if s.get() {
                    return;
                }
                let scheme = match combo.selected() {
                    1 => "light",
                    2 => "dark",
                    _ => "system",
                };
                apply_color_scheme(scheme);
                let mut next = ctrl_c.current_config();
                next.color_scheme = scheme.to_string();
                ctrl_c.update_config(next);
            });
        }

        {
            let ctrl_c = ctrl.clone();
            let s = syncing.clone();
            exit_mode_combo.connect_selected_notify(move |combo| {
                if s.get() {
                    return;
                }
                let mut next = ctrl_c.current_config();
                next.exit_node_quick_mode = if combo.selected() == 1 {
                    "recommended".to_string()
                } else {
                    "previous".to_string()
                };
                ctrl_c.update_config(next);
            });
        }

        Self {
            root: page.upcast(),
            ctrl,
            corp_dns_row,
            route_all_row,
            allow_incoming_row,
            run_ssh_row,
            auto_update_row,
            start_on_login_row,
            start_minimized_row,
            notifications_row,
            theme_combo,
            exit_mode_combo,
            routes_group,
            route_rows: Rc::new(RefCell::new(Vec::new())),
            current_routes,
            operator_row,
            version_row,
            syncing,
        }
    }

    pub fn update(&self, state: &AppState) {
        self.syncing.set(true);
        self.corp_dns_row.set_active(state.prefs.corp_dns);
        self.route_all_row.set_active(state.prefs.route_all);
        self.allow_incoming_row
            .set_active(state.prefs.allow_incoming);
        self.run_ssh_row.set_active(state.prefs.run_ssh);
        self.auto_update_row
            .set_active(state.prefs.auto_update_apply);

        let cfg = self.ctrl.current_config();
        self.start_on_login_row.set_active(cfg.start_on_login);
        self.start_minimized_row.set_active(cfg.start_minimized);
        self.notifications_row.set_active(cfg.notifications);
        self.theme_combo.set_selected(match cfg.color_scheme.as_str() {
            "light" => 1,
            "dark" => 2,
            _ => 0,
        });
        self.exit_mode_combo
            .set_selected(if cfg.exit_node_quick_mode == "recommended" {
                1
            } else {
                0
            });
        self.syncing.set(false);

        let op_text = if state.prefs.operator_user.is_empty() {
            "Not configured (run sudo tailscale set --operator=$USER)".to_string()
        } else {
            format!("Configured for user: {}", state.prefs.operator_user)
        };
        self.operator_row.set_subtitle(&op_text);

        let ver_text = if state.version.is_empty() {
            "Not reachable".to_string()
        } else {
            format!(
                "{} • Control: {}",
                state.version,
                if state.prefs.control_url.is_empty() {
                    "https://controlplane.tailscale.com"
                } else {
                    &state.prefs.control_url
                }
            )
        };
        self.version_row.set_subtitle(&ver_text);

        // Rebuild advertised custom subnet routes
        *self.current_routes.borrow_mut() = state.prefs.advertise_routes.clone();
        for w in self.route_rows.borrow_mut().drain(..) {
            self.routes_group.remove(&w);
        }

        for route in &state.prefs.advertise_routes {
            let row = adw::ActionRow::builder().title(route).build();
            let del_btn = gtk4::Button::builder()
                .icon_name("list-remove-symbolic")
                .valign(gtk4::Align::Center)
                .tooltip_text("Stop advertising route")
                .build();
            del_btn.add_css_class("flat");
            let ctrl = self.ctrl.clone();
            let routes_ref = self.current_routes.clone();
            let r_to_remove = route.clone();
            del_btn.connect_clicked(move |_| {
                let mut next: Vec<String> = routes_ref
                    .borrow()
                    .iter()
                    .filter(|r| **r != r_to_remove)
                    .cloned()
                    .collect();
                next.sort();
                ctrl.patch_prefs(
                    PrefsPatch {
                        advertise_routes: Some(next),
                        ..Default::default()
                    },
                    &format!("Removed route {r_to_remove}"),
                );
            });
            row.add_suffix(&del_btn);
            self.routes_group.add(&row);
            self.route_rows.borrow_mut().push(row.upcast());
        }
    }
}

pub fn apply_color_scheme(scheme: &str) {
    let style = adw::StyleManager::default();
    match scheme {
        "light" => style.set_color_scheme(adw::ColorScheme::ForceLight),
        "dark" => style.set_color_scheme(adw::ColorScheme::ForceDark),
        _ => style.set_color_scheme(adw::ColorScheme::Default),
    }
}

fn render_netcheck_report(
    group: &adw::PreferencesGroup,
    summary_row: &adw::ActionRow,
    rows: &Rc<RefCell<Vec<gtk4::Widget>>>,
    report: &NetCheckReport,
) {
    summary_row.set_subtitle(&format!(
        "UDP: {} • Preferred DERP: {}",
        if report.udp { "Available" } else { "Blocked" },
        report.preferred_derp_name
    ));

    let add_kv = |title: &str, subtitle: String| {
        let row = adw::ActionRow::builder()
            .title(title)
            .subtitle(subtitle)
            .build();
        group.add(&row);
        rows.borrow_mut().push(row.upcast());
    };

    add_kv(
        "IPv4",
        if report.ipv4 {
            report
                .global_v4
                .clone()
                .unwrap_or_else(|| "Available".to_string())
        } else {
            "Unavailable".to_string()
        },
    );
    add_kv(
        "IPv6",
        if report.ipv6 {
            report
                .global_v6
                .clone()
                .unwrap_or_else(|| "Available".to_string())
        } else {
            "Unavailable".to_string()
        },
    );

    let yes_no = |v: Option<bool>| match v {
        Some(true) => "Yes",
        Some(false) => "No",
        None => "Unknown",
    };
    add_kv(
        "Port Mapping",
        format!(
            "UPnP: {} • NAT-PMP: {} • PCP: {}",
            yes_no(report.upnp),
            yes_no(report.pmp),
            yes_no(report.pcp)
        ),
    );
    if let Some(cp) = report.captive_portal {
        add_kv(
            "Captive Portal",
            if cp { "Detected" } else { "None" }.to_string(),
        );
    }

    if !report.derp_latencies.is_empty() {
        let exp = adw::ExpanderRow::builder()
            .title("DERP Latencies")
            .subtitle(format!("{} regions measured", report.derp_latencies.len()))
            .build();
        for d in report.derp_latencies.iter().take(15) {
            let r = adw::ActionRow::builder()
                .title(&d.region_name)
                .subtitle(format!("Region {} • {:.1} ms", d.region_id, d.latency_ms))
                .build();
            exp.add_row(&r);
        }
        group.add(&exp);
        rows.borrow_mut().push(exp.upcast());
    }
}
