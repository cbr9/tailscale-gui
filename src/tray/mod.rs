pub mod icons;

use crate::controller::AppController;
use crate::desktop;
use crate::tailscale::types::{AppState, PrefsPatch};
use crate::tray::icons::{render_tray_icon, TrayIconState};
use ksni::menu::{CheckmarkItem, StandardItem, SubMenu};
use ksni::{MenuItem, ToolTip, Tray};

pub struct TailscaleTray {
    ctrl: AppController,
    state: AppState,
}

impl TailscaleTray {
    pub fn new(ctrl: AppController) -> Self {
        let state = ctrl.current_state();
        Self { ctrl, state }
    }

    pub fn update_state(&mut self, state: AppState) {
        self.state = state;
    }

    fn icon_state(&self) -> TrayIconState {
        if !self.state.daemon_reachable
            || self.state.operator_error.is_some()
            || self.state.backend_state == "NeedsLogin"
            || self.state.backend_state == "NeedsMachineAuth"
        {
            TrayIconState::Warning
        } else if !self.state.connected {
            TrayIconState::Disconnected
        } else if self.state.active_exit_node.is_some() {
            TrayIconState::ExitNode
        } else {
            TrayIconState::Connected
        }
    }
}

impl Tray for TailscaleTray {
    fn id(&self) -> String {
        "io.github.cbr9.TailscaleGui".to_string()
    }

    fn title(&self) -> String {
        "Tailscale".to_string()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        render_tray_icon(self.icon_state())
    }

    fn tool_tip(&self) -> ToolTip {
        let status = if !self.state.daemon_reachable {
            "Daemon unavailable".to_string()
        } else if !self.state.connected {
            format!("Tailscale: {}", self.state.backend_state)
        } else if let Some(ref exit) = self.state.active_exit_node {
            format!("Connected • Exit Node: {}", exit.name)
        } else {
            "Tailscale: Connected".to_string()
        };

        let desc = self
            .state
            .self_node
            .as_ref()
            .map(|s| format!("{} ({})", s.display_name, s.ipv4))
            .unwrap_or_default();

        ToolTip {
            icon_name: String::new(),
            icon_pixmap: vec![],
            title: status,
            description: desc,
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.ctrl.show_window(None);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let mut items: Vec<MenuItem<Self>> = Vec::new();

        // 1. Connection status & toggle
        let connect_label = if self.state.connected {
            "Disconnect"
        } else if self.state.backend_state == "NeedsLogin" {
            "Log in…"
        } else {
            "Connect"
        };

        let is_connected = self.state.connected;
        let needs_login = self.state.backend_state == "NeedsLogin";
        items.push(
            StandardItem {
                label: connect_label.into(),
                enabled: self.state.daemon_reachable,
                activate: Box::new(move |tray: &mut Self| {
                    if needs_login {
                        tray.ctrl.login_interactive();
                    } else {
                        tray.ctrl.set_connected(!is_connected);
                    }
                }),
                ..Default::default()
            }
            .into(),
        );

        items.push(MenuItem::Separator);

        // 2. This Device (click to copy IPv4 / MagicDNS)
        if let Some(ref self_node) = self.state.self_node {
            let ip = self_node.ipv4.clone();
            let ip_label = format!("This device: {} ({})", self_node.display_name, ip);
            items.push(
                StandardItem {
                    label: ip_label,
                    activate: Box::new(move |tray: &mut Self| {
                        if !ip.is_empty()
                            && desktop::copy_to_clipboard(&ip).is_ok() {
                                desktop::notify("Copied IP", &ip);
                                tray.ctrl.toast_info(format!("Copied {ip}"));
                            }
                    }),
                    ..Default::default()
                }
                .into(),
            );
        }

        // 3. Network Devices submenu (My Devices + Shared)
        let mut device_items: Vec<MenuItem<Self>> = Vec::new();
        let my_devices: Vec<_> = self
            .state
            .peers
            .iter()
            .filter(|p| p.is_mine && !p.is_mullvad)
            .collect();
        let other_devices: Vec<_> = self
            .state
            .peers
            .iter()
            .filter(|p| !p.is_mine && !p.is_mullvad)
            .collect();

        if !my_devices.is_empty() {
            device_items.push(
                StandardItem {
                    label: "My Devices".into(),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
            for peer in my_devices.iter().take(20) {
                let dot = if peer.online { "●" } else { "○" };
                let ip = peer.ipv4.clone();
                let label = format!("{dot} {} ({})", peer.display_name, ip);
                device_items.push(
                    StandardItem {
                        label,
                        activate: Box::new(move |tray: &mut Self| {
                            if desktop::copy_to_clipboard(&ip).is_ok() {
                                desktop::notify("Copied Peer IP", &ip);
                                tray.ctrl.toast_info(format!("Copied {ip}"));
                            }
                        }),
                        ..Default::default()
                    }
                    .into(),
                );
            }
        }

        if !other_devices.is_empty() {
            device_items.push(MenuItem::Separator);
            device_items.push(
                StandardItem {
                    label: "Other Devices".into(),
                    enabled: false,
                    ..Default::default()
                }
                .into(),
            );
            for peer in other_devices.iter().take(15) {
                let dot = if peer.online { "●" } else { "○" };
                let ip = peer.ipv4.clone();
                let label = format!("{dot} {} ({})", peer.display_name, ip);
                device_items.push(
                    StandardItem {
                        label,
                        activate: Box::new(move |tray: &mut Self| {
                            if desktop::copy_to_clipboard(&ip).is_ok() {
                                desktop::notify("Copied Peer IP", &ip);
                                tray.ctrl.toast_info(format!("Copied {ip}"));
                            }
                        }),
                        ..Default::default()
                    }
                    .into(),
                );
            }
        }

        if !device_items.is_empty() {
            items.push(
                SubMenu {
                    label: "Network Devices".into(),
                    submenu: device_items,
                    ..Default::default()
                }
                .into(),
            );
        }

        // 4. Exit Nodes submenu (None, LAN access, Run as Exit Node, Personal, Mullvad -> Country -> City)
        let mut exit_items: Vec<MenuItem<Self>> = Vec::new();
        let has_exit = self.state.active_exit_node.is_some();

        exit_items.push(
            CheckmarkItem {
                label: "None".into(),
                checked: !has_exit,
                activate: Box::new(|tray: &mut Self| {
                    tray.ctrl.set_exit_node(String::new(), None);
                }),
                ..Default::default()
            }
            .into(),
        );

        let cfg = self.ctrl.current_config();
        if !has_exit && !cfg.last_exit_node_id.is_empty() {
            let last_label = if cfg.last_exit_node_name.is_empty() {
                cfg.last_exit_node_id.clone()
            } else {
                cfg.last_exit_node_name.clone()
            };
            exit_items.push(
                StandardItem {
                    label: format!("Reconnect Last ({last_label})"),
                    activate: Box::new(|tray: &mut Self| {
                        tray.ctrl.toggle_quick_exit_node();
                    }),
                    ..Default::default()
                }
                .into(),
            );
        }

        exit_items.push(
            StandardItem {
                label: "Use Suggested Exit Node".into(),
                activate: Box::new(|tray: &mut Self| {
                    tray.ctrl.suggest_and_use_exit_node();
                }),
                ..Default::default()
            }
            .into(),
        );

        exit_items.push(MenuItem::Separator);

        let allow_lan = self.state.prefs.exit_node_allow_lan;
        exit_items.push(
            CheckmarkItem {
                label: "Allow Local Network Access".into(),
                checked: allow_lan,
                activate: Box::new(move |tray: &mut Self| {
                    tray.ctrl.patch_prefs(
                        PrefsPatch {
                            exit_node_allow_lan: Some(!allow_lan),
                            ..Default::default()
                        },
                        if !allow_lan {
                            "Local network access enabled"
                        } else {
                            "Local network access disabled"
                        },
                    );
                }),
                ..Default::default()
            }
            .into(),
        );

        let run_as_exit = self.state.prefs.run_as_exit_node;
        exit_items.push(
            CheckmarkItem {
                label: "Run as Exit Node".into(),
                checked: run_as_exit,
                activate: Box::new(move |tray: &mut Self| {
                    tray.ctrl.patch_prefs(
                        PrefsPatch {
                            run_as_exit_node: Some(!run_as_exit),
                            ..Default::default()
                        },
                        if !run_as_exit {
                            "Advertising as exit node"
                        } else {
                            "Stopped advertising as exit node"
                        },
                    );
                }),
                ..Default::default()
            }
            .into(),
        );

        if !self.state.personal_exits.is_empty() {
            exit_items.push(MenuItem::Separator);
            for exit in &self.state.personal_exits {
                let id = exit.id.clone();
                let name = exit.name.clone();
                let dot = if exit.online { "●" } else { "○" };
                exit_items.push(
                    CheckmarkItem {
                        label: format!("{dot} {name}"),
                        checked: exit.active,
                        enabled: exit.online || exit.active,
                        activate: Box::new(move |tray: &mut Self| {
                            tray.ctrl.set_exit_node(id.clone(), Some(name.clone()));
                        }),
                        ..Default::default()
                    }
                    .into(),
                );
            }
        }

        if !self.state.mullvad_groups.is_empty() {
            exit_items.push(MenuItem::Separator);
            // D-Bus tray menus cannot host a search box; when a tailnet has many Mullvad
            // countries (> 15), jump straight to the searchable GTK4 Exit Nodes picker instead
            // of spawning an unwieldy 40+ item submenu.
            if self.state.mullvad_groups.len() > 15 {
                exit_items.push(
                    StandardItem {
                        label: format!(
                            "Search Mullvad Exit Nodes ({} countries)…",
                            self.state.mullvad_groups.len()
                        ),
                        activate: Box::new(|tray: &mut Self| {
                            tray.ctrl.show_window(Some("exit_nodes"));
                        }),
                        ..Default::default()
                    }
                    .into(),
                );
            } else {
                let is_gnome = std::env::var("XDG_CURRENT_DESKTOP")
                    .map(|v| v.to_ascii_uppercase().contains("GNOME"))
                    .unwrap_or(false);
                let mut country_menus: Vec<MenuItem<Self>> = Vec::new();
                country_menus.push(
                    StandardItem {
                        label: "Search Locations…".into(),
                        activate: Box::new(|tray: &mut Self| {
                            tray.ctrl.show_window(Some("exit_nodes"));
                        }),
                        ..Default::default()
                    }
                    .into(),
                );
                country_menus.push(MenuItem::Separator);

                for country in &self.state.mullvad_groups {
                    let best_country_id = country.best_node_id.clone();
                    let best_country_label = format!("{} (Best Available)", country.country);

                    if is_gnome {
                        country_menus.push(
                            CheckmarkItem {
                                label: format!("{} {}", country.flag, country.country),
                                checked: country.active,
                                activate: Box::new(move |tray: &mut Self| {
                                    tray.ctrl.set_exit_node(
                                        best_country_id.clone(),
                                        Some(best_country_label.clone()),
                                    );
                                }),
                                ..Default::default()
                            }
                            .into(),
                        );
                    } else {
                        let mut city_items: Vec<MenuItem<Self>> = Vec::new();
                        city_items.push(
                            StandardItem {
                                label: "Best Available".into(),
                                activate: Box::new(move |tray: &mut Self| {
                                    tray.ctrl.set_exit_node(
                                        best_country_id.clone(),
                                        Some(best_country_label.clone()),
                                    );
                                }),
                                ..Default::default()
                            }
                            .into(),
                        );
                        city_items.push(MenuItem::Separator);

                        for city in &country.cities {
                            let best_city_id = city.best_node_id.clone();
                            let label = format!("{}, {}", city.city, country.country);
                            city_items.push(
                                CheckmarkItem {
                                    label: format!("{} ({} servers)", city.city, city.nodes.len()),
                                    checked: city.active,
                                    activate: Box::new(move |tray: &mut Self| {
                                        tray.ctrl
                                            .set_exit_node(best_city_id.clone(), Some(label.clone()));
                                    }),
                                    ..Default::default()
                                }
                                .into(),
                            );
                        }

                        let country_label = if country.active {
                            format!("{} {} ✓", country.flag, country.country)
                        } else {
                            format!("{} {}", country.flag, country.country)
                        };
                        country_menus.push(
                            SubMenu {
                                label: country_label,
                                submenu: city_items,
                                ..Default::default()
                            }
                            .into(),
                        );
                    }
                }

                exit_items.push(
                    SubMenu {
                        label: "Mullvad VPN".into(),
                        submenu: country_menus,
                        ..Default::default()
                    }
                    .into(),
                );
            }
        }

        let exit_menu_label = match &self.state.active_exit_node {
            Some(e) => format!("Exit Nodes ({})", e.name),
            None => "Exit Nodes".to_string(),
        };
        items.push(
            SubMenu {
                label: exit_menu_label,
                submenu: exit_items,
                ..Default::default()
            }
            .into(),
        );

        items.push(MenuItem::Separator);

        // 5. Taildrop shortcuts (with one-click Save / Save All when incoming files are waiting)
        if self.state.waiting_files.is_empty() {
            items.push(
                StandardItem {
                    label: "Send File (Taildrop)…".to_string(),
                    activate: Box::new(|tray: &mut Self| {
                        tray.ctrl.show_window(Some("taildrop"));
                    }),
                    ..Default::default()
                }
                .into(),
            );
        } else {
            let mut td_items: Vec<MenuItem<Self>> = Vec::new();
            td_items.push(
                StandardItem {
                    label: format!(
                        "Save All ({}) to Downloads",
                        self.state.waiting_files.len()
                    ),
                    activate: Box::new(|tray: &mut Self| {
                        tray.ctrl.receive_all_waiting_files();
                    }),
                    ..Default::default()
                }
                .into(),
            );
            td_items.push(MenuItem::Separator);

            for file in self.state.waiting_files.iter().take(15) {
                let fname = file.name.clone();
                let label = format!(
                    "Save {} ({})",
                    file.name,
                    crate::tailscale::types::format_bytes(file.size)
                );
                td_items.push(
                    StandardItem {
                        label,
                        activate: Box::new(move |tray: &mut Self| {
                            let dest =
                                std::path::PathBuf::from(tray.ctrl.current_config().download_dir);
                            tray.ctrl.receive_waiting_file(fname.clone(), dest);
                        }),
                        ..Default::default()
                    }
                    .into(),
                );
            }

            td_items.push(MenuItem::Separator);
            td_items.push(
                StandardItem {
                    label: "Send File / Manage Taildrop…".into(),
                    activate: Box::new(|tray: &mut Self| {
                        tray.ctrl.show_window(Some("taildrop"));
                    }),
                    ..Default::default()
                }
                .into(),
            );

            items.push(
                SubMenu {
                    label: format!("Taildrop ({} incoming)", self.state.waiting_files.len()),
                    submenu: td_items,
                    ..Default::default()
                }
                .into(),
            );
        }

        // 6. Accounts submenu
        if !self.state.profiles.is_empty() {
            let mut acct_items: Vec<MenuItem<Self>> = Vec::new();
            for prof in &self.state.profiles {
                let id = prof.id.clone();
                let label = if !prof.network_domain.is_empty() {
                    format!("{} ({})", prof.login_name, prof.network_domain)
                } else {
                    prof.login_name.clone()
                };
                acct_items.push(
                    CheckmarkItem {
                        label,
                        checked: prof.active,
                        activate: Box::new(move |tray: &mut Self| {
                            tray.ctrl.switch_profile(id.clone());
                        }),
                        ..Default::default()
                    }
                    .into(),
                );
            }
            acct_items.push(MenuItem::Separator);
            acct_items.push(
                StandardItem {
                    label: "Add Account…".into(),
                    activate: Box::new(|tray: &mut Self| {
                        tray.ctrl.add_account();
                    }),
                    ..Default::default()
                }
                .into(),
            );
            items.push(
                SubMenu {
                    label: "Accounts".into(),
                    submenu: acct_items,
                    ..Default::default()
                }
                .into(),
            );
        }

        // 7. Quick Preferences submenu
        let corp_dns = self.state.prefs.corp_dns;
        let route_all = self.state.prefs.route_all;
        let allow_incoming = self.state.prefs.allow_incoming;
        items.push(
            SubMenu {
                label: "Preferences".into(),
                submenu: vec![
                    CheckmarkItem {
                        label: "Use Tailscale DNS".into(),
                        checked: corp_dns,
                        activate: Box::new(move |tray: &mut Self| {
                            tray.ctrl.patch_prefs(
                                PrefsPatch {
                                    corp_dns: Some(!corp_dns),
                                    ..Default::default()
                                },
                                if !corp_dns {
                                    "Tailscale DNS enabled"
                                } else {
                                    "Tailscale DNS disabled"
                                },
                            );
                        }),
                        ..Default::default()
                    }
                    .into(),
                    CheckmarkItem {
                        label: "Use Tailscale Subnets".into(),
                        checked: route_all,
                        activate: Box::new(move |tray: &mut Self| {
                            tray.ctrl.patch_prefs(
                                PrefsPatch {
                                    route_all: Some(!route_all),
                                    ..Default::default()
                                },
                                if !route_all {
                                    "Accepting subnet routes"
                                } else {
                                    "Stopped accepting subnet routes"
                                },
                            );
                        }),
                        ..Default::default()
                    }
                    .into(),
                    CheckmarkItem {
                        label: "Allow Incoming Connections".into(),
                        checked: allow_incoming,
                        activate: Box::new(move |tray: &mut Self| {
                            tray.ctrl.patch_prefs(
                                PrefsPatch {
                                    allow_incoming: Some(!allow_incoming),
                                    ..Default::default()
                                },
                                if !allow_incoming {
                                    "Allowing incoming connections"
                                } else {
                                    "Shields Up: blocking incoming connections"
                                },
                            );
                        }),
                        ..Default::default()
                    }
                    .into(),
                    MenuItem::Separator,
                    StandardItem {
                        label: "All Preferences…".into(),
                        activate: Box::new(|tray: &mut Self| {
                            tray.ctrl.show_window(Some("preferences"));
                        }),
                        ..Default::default()
                    }
                    .into(),
                ],
                ..Default::default()
            }
            .into(),
        );

        items.push(MenuItem::Separator);

        // 8. Open App, Admin Console, Quit
        items.push(
            StandardItem {
                label: "Open Tailscale".into(),
                activate: Box::new(|tray: &mut Self| {
                    tray.ctrl.show_window(None);
                }),
                ..Default::default()
            }
            .into(),
        );

        items.push(
            StandardItem {
                label: "Admin Console…".into(),
                activate: Box::new(|_| {
                    let _ = desktop::open_url("https://login.tailscale.com/admin");
                }),
                ..Default::default()
            }
            .into(),
        );

        items.push(MenuItem::Separator);

        items.push(
            StandardItem {
                label: "Quit".into(),
                activate: Box::new(|tray: &mut Self| {
                    tray.ctrl.quit();
                }),
                ..Default::default()
            }
            .into(),
        );

        items
    }
}
