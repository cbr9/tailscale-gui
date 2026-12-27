use crate::controller::AppController;
use crate::tailscale::types::{AppState, PrefsPatch};
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

#[derive(Clone)]
pub struct ExitNodesPage {
    pub root: gtk4::Widget,
    ctrl: AppController,
    active_group: adw::PreferencesGroup,
    favorites_group: adw::PreferencesGroup,
    personal_group: adw::PreferencesGroup,
    mullvad_search_group: adw::PreferencesGroup,
    mullvad_group: adw::PreferencesGroup,
    allow_lan_row: adw::SwitchRow,
    run_as_exit_row: adw::SwitchRow,
    mullvad_search: gtk4::SearchEntry,
    syncing: Rc<Cell<bool>>,
    last_state: Rc<RefCell<AppState>>,
    active_rows: Rc<RefCell<Vec<gtk4::Widget>>>,
    favorite_rows: Rc<RefCell<Vec<gtk4::Widget>>>,
    personal_rows: Rc<RefCell<Vec<gtk4::Widget>>>,
    mullvad_rows: Rc<RefCell<Vec<gtk4::Widget>>>,
}

impl ExitNodesPage {
    pub fn new(ctrl: AppController) -> Self {
        let page = adw::PreferencesPage::new();

        // 1. Active Exit Node status group
        let active_group = adw::PreferencesGroup::builder()
            .title("Active Exit Node")
            .build();
        page.add(&active_group);

        // 1b. Pinned Tray Favorites group (shown when user has starred exit nodes)
        let favorites_group = adw::PreferencesGroup::builder()
            .title("Favorite Exit Nodes")
            .description("Pinned favorites appear directly in the system tray menu")
            .visible(false)
            .build();
        page.add(&favorites_group);

        // 2. Exit Node options (parity with macOS/Windows)
        let options_group = adw::PreferencesGroup::builder()
            .title("Exit Node Options")
            .build();

        let allow_lan_row = adw::SwitchRow::builder()
            .title("Allow Local Network Access")
            .subtitle("Keep access to local LAN printers, NAS, and routers while using an exit node")
            .build();
        options_group.add(&allow_lan_row);

        let run_as_exit_row = adw::SwitchRow::builder()
            .title("Run as Exit Node")
            .subtitle("Allow other devices on your tailnet to route internet traffic through this Linux machine")
            .build();
        options_group.add(&run_as_exit_row);
        page.add(&options_group);

        // 3. Personal / Tailnet Exit Nodes
        let personal_group = adw::PreferencesGroup::builder()
            .title("Your Tailnet Exit Nodes")
            .build();
        page.add(&personal_group);

        // 4. Mullvad VPN Exit Nodes (hidden automatically when user doesn't have the add-on)
        let mullvad_search_group = adw::PreferencesGroup::builder()
            .title("Mullvad VPN")
            .description("Route your internet traffic through Mullvad WireGuard exit nodes")
            .visible(false)
            .build();

        let mullvad_search = gtk4::SearchEntry::builder()
            .placeholder_text("Filter Mullvad by country, city, or server…")
            .hexpand(true)
            .build();
        mullvad_search_group.add(&mullvad_search);
        page.add(&mullvad_search_group);

        let mullvad_group = adw::PreferencesGroup::builder().visible(false).build();
        page.add(&mullvad_group);

        let syncing = Rc::new(Cell::new(false));

        // Wire option switches
        {
            let ctrl_c = ctrl.clone();
            let syncing_c = syncing.clone();
            allow_lan_row.connect_active_notify(move |sw| {
                if syncing_c.get() {
                    return;
                }
                let active = sw.is_active();
                ctrl_c.patch_prefs(
                    PrefsPatch {
                        exit_node_allow_lan: Some(active),
                        ..Default::default()
                    },
                    if active {
                        "Local network access enabled"
                    } else {
                        "Local network access disabled"
                    },
                );
            });
        }
        {
            let ctrl_c = ctrl.clone();
            let syncing_c = syncing.clone();
            run_as_exit_row.connect_active_notify(move |sw| {
                if syncing_c.get() {
                    return;
                }
                let active = sw.is_active();
                ctrl_c.patch_prefs(
                    PrefsPatch {
                        run_as_exit_node: Some(active),
                        ..Default::default()
                    },
                    if active {
                        "Advertising as exit node"
                    } else {
                        "Stopped advertising as exit node"
                    },
                );
            });
        }

        let this = Self {
            root: page.upcast(),
            ctrl,
            active_group,
            favorites_group,
            personal_group,
            mullvad_search_group,
            mullvad_group,
            allow_lan_row,
            run_as_exit_row,
            mullvad_search: mullvad_search.clone(),
            syncing,
            last_state: Rc::new(RefCell::new(AppState::default())),
            active_rows: Rc::new(RefCell::new(Vec::new())),
            favorite_rows: Rc::new(RefCell::new(Vec::new())),
            personal_rows: Rc::new(RefCell::new(Vec::new())),
            mullvad_rows: Rc::new(RefCell::new(Vec::new())),
        };

        {
            let this_c = this.clone();
            mullvad_search.connect_search_changed(move |_| {
                this_c.rebuild_mullvad();
            });
        }

        this
    }

    pub fn focus_search(&self) {
        if self.mullvad_search_group.is_visible() {
            self.mullvad_search.grab_focus();
        }
    }

    pub fn update(&self, state: &AppState) {
        *self.last_state.borrow_mut() = state.clone();

        self.syncing.set(true);
        self.allow_lan_row
            .set_active(state.prefs.exit_node_allow_lan);
        self.run_as_exit_row
            .set_active(state.prefs.run_as_exit_node);
        self.syncing.set(false);

        self.rebuild_active(state);
        self.rebuild_favorites(state);
        self.rebuild_personal(state);
        self.rebuild_mullvad();
    }

    fn clear(group: &adw::PreferencesGroup, rows: &Rc<RefCell<Vec<gtk4::Widget>>>) {
        for w in rows.borrow_mut().drain(..) {
            group.remove(&w);
        }
    }

    fn make_star_button(&self, id: String, label: String) -> gtk4::Button {
        let is_fav = self.ctrl.is_favorite_exit_node(&id);
        let btn = gtk4::Button::builder()
            .icon_name(if is_fav {
                "starred-symbolic"
            } else {
                "non-starred-symbolic"
            })
            .valign(gtk4::Align::Center)
            .tooltip_text(if is_fav {
                "Remove from tray favorites"
            } else {
                "Pin to tray favorites"
            })
            .build();
        btn.add_css_class("flat");
        if is_fav {
            btn.add_css_class("star-active");
        }
        let ctrl = self.ctrl.clone();
        btn.connect_clicked(move |_| {
            ctrl.toggle_favorite_exit_node(id.clone(), label.clone());
        });
        btn
    }

    fn rebuild_favorites(&self, state: &AppState) {
        Self::clear(&self.favorites_group, &self.favorite_rows);
        let favorites = self.ctrl.current_config().favorite_exit_nodes;
        self.favorites_group.set_visible(!favorites.is_empty());
        if favorites.is_empty() {
            return;
        }

        let active_id = state
            .active_exit_node
            .as_ref()
            .map(|e| e.id.as_str())
            .unwrap_or("");

        for fav in favorites {
            let is_active = fav.id == active_id;
            let row = adw::ActionRow::builder().title(&fav.label).build();

            let star_btn = self.make_star_button(fav.id.clone(), fav.label.clone());
            row.add_suffix(&star_btn);

            let btn = gtk4::Button::builder()
                .label(if is_active { "Disconnect" } else { "Use" })
                .valign(gtk4::Align::Center)
                .build();
            if is_active {
                btn.add_css_class("destructive-action");
            } else {
                btn.add_css_class("suggested-action");
            }
            let ctrl = self.ctrl.clone();
            let id = fav.id.clone();
            let label = fav.label.clone();
            btn.connect_clicked(move |_| {
                if is_active {
                    ctrl.set_exit_node(String::new(), None);
                } else {
                    ctrl.set_exit_node(id.clone(), Some(label.clone()));
                }
            });
            row.add_suffix(&btn);

            self.favorites_group.add(&row);
            self.favorite_rows.borrow_mut().push(row.upcast());
        }
    }

    fn rebuild_active(&self, state: &AppState) {
        Self::clear(&self.active_group, &self.active_rows);

        if let Some(ref exit) = state.active_exit_node {
            let subtitle = if exit.is_mullvad {
                format!("Mullvad VPN • {}", exit.ip)
            } else {
                format!("Tailnet Exit Node • {}", exit.ip)
            };
            let row = adw::ActionRow::builder()
                .title(&exit.name)
                .subtitle(&subtitle)
                .build();

            let badge = gtk4::Label::new(Some(if exit.is_mullvad { "Mullvad" } else { "Active" }));
            badge.add_css_class("badge-mullvad");
            badge.set_valign(gtk4::Align::Center);
            row.add_suffix(&badge);

            let stop_btn = gtk4::Button::builder()
                .label("Disconnect")
                .valign(gtk4::Align::Center)
                .build();
            stop_btn.add_css_class("destructive-action");
            let ctrl = self.ctrl.clone();
            stop_btn.connect_clicked(move |_| {
                ctrl.set_exit_node(String::new(), None);
            });
            row.add_suffix(&stop_btn);

            self.active_group.add(&row);
            self.active_rows.borrow_mut().push(row.upcast());
        } else {
            let row = adw::ActionRow::builder()
                .title("No Exit Node Active")
                .subtitle("Internet traffic is routed directly through your local ISP")
                .build();

            let cfg = self.ctrl.current_config();
            if !cfg.last_exit_node_id.is_empty() {
                let last_name = if cfg.last_exit_node_name.is_empty() {
                    cfg.last_exit_node_id.clone()
                } else {
                    cfg.last_exit_node_name.clone()
                };
                let last_btn = gtk4::Button::builder()
                    .label(format!("Reconnect: {last_name}"))
                    .valign(gtk4::Align::Center)
                    .build();
                last_btn.add_css_class("flat");
                let ctrl = self.ctrl.clone();
                let id = cfg.last_exit_node_id.clone();
                last_btn.connect_clicked(move |_| {
                    ctrl.set_exit_node(id.clone(), Some(last_name.clone()));
                });
                row.add_suffix(&last_btn);
            }

            let suggest_btn = gtk4::Button::builder()
                .label("Use Suggested")
                .valign(gtk4::Align::Center)
                .build();
            suggest_btn.add_css_class("suggested-action");
            let ctrl = self.ctrl.clone();
            suggest_btn.connect_clicked(move |_| {
                ctrl.suggest_and_use_exit_node();
            });
            row.add_suffix(&suggest_btn);

            self.active_group.add(&row);
            self.active_rows.borrow_mut().push(row.upcast());
        }
    }

    fn rebuild_personal(&self, state: &AppState) {
        Self::clear(&self.personal_group, &self.personal_rows);

        if state.personal_exits.is_empty() {
            let row = adw::ActionRow::builder()
                .title("No personal exit nodes advertised")
                .subtitle("Enable 'Run as Exit Node' on any Tailscale device to see it here")
                .sensitive(false)
                .build();
            self.personal_group.add(&row);
            self.personal_rows.borrow_mut().push(row.upcast());
            return;
        }

        for exit in &state.personal_exits {
            let row = adw::ActionRow::builder()
                .title(&exit.name)
                .subtitle(format!("{} • {}", exit.os, exit.ip))
                .build();

            let dot = gtk4::Label::new(Some("●"));
            dot.add_css_class(if exit.online {
                "dot-online"
            } else {
                "dot-offline"
            });
            row.add_prefix(&dot);

            let star_btn = self.make_star_button(exit.id.clone(), exit.name.clone());
            row.add_suffix(&star_btn);

            let btn = gtk4::Button::builder()
                .label(if exit.active { "Active" } else { "Use" })
                .valign(gtk4::Align::Center)
                .sensitive(exit.online || exit.active)
                .build();
            if exit.active {
                btn.add_css_class("flat");
            } else {
                btn.add_css_class("suggested-action");
            }
            let ctrl = self.ctrl.clone();
            let id = exit.id.clone();
            let name = exit.name.clone();
            let is_active = exit.active;
            btn.connect_clicked(move |_| {
                if is_active {
                    ctrl.set_exit_node(String::new(), None);
                } else {
                    ctrl.set_exit_node(id.clone(), Some(name.clone()));
                }
            });
            row.add_suffix(&btn);

            self.personal_group.add(&row);
            self.personal_rows.borrow_mut().push(row.upcast());
        }
    }

    fn rebuild_mullvad(&self) {
        Self::clear(&self.mullvad_group, &self.mullvad_rows);
        let state = self.last_state.borrow();
        let query = self.mullvad_search.text().to_string().to_lowercase();

        let has_mullvad = !state.mullvad_groups.is_empty();
        self.mullvad_search_group.set_visible(has_mullvad);
        self.mullvad_group.set_visible(has_mullvad);
        if !has_mullvad {
            return;
        }

        let mut shown = 0usize;
        for country in &state.mullvad_groups {
            let country_matches = query.is_empty()
                || country.country.to_lowercase().contains(&query)
                || country.country_code.to_lowercase().contains(&query);

            let filtered_cities: Vec<_> = country
                .cities
                .iter()
                .filter(|c| {
                    country_matches
                        || c.city.to_lowercase().contains(&query)
                        || c.nodes
                            .iter()
                            .any(|n| n.name.to_lowercase().contains(&query))
                })
                .collect();

            if filtered_cities.is_empty() {
                continue;
            }
            shown += 1;

            let exp = adw::ExpanderRow::builder()
                .title(format!("{}  {}", country.flag, country.country))
                .subtitle(format!(
                    "{} cities • {} servers",
                    country.cities.len(),
                    country.server_count
                ))
                .expanded(country.active || !query.is_empty())
                .build();

            let best_btn = gtk4::Button::builder()
                .label(if country.active { "Active" } else { "Best" })
                .valign(gtk4::Align::Center)
                .build();
            best_btn.add_css_class(if country.active { "badge-mullvad" } else { "flat" });
            {
                let ctrl = self.ctrl.clone();
                let id = country.best_node_id.clone();
                let name = format!("{} (Best)", country.country);
                best_btn.connect_clicked(move |_| {
                    ctrl.set_exit_node(id.clone(), Some(name.clone()));
                });
            }
            exp.add_suffix(&best_btn);

            for city in filtered_cities {
                let city_row = adw::ActionRow::builder()
                    .title(&city.city)
                    .subtitle(format!(
                        "{} servers available ({} online)",
                        city.nodes.len(),
                        city.online_count
                    ))
                    .build();

                let fav_label = format!("{} {}, {}", country.flag, city.city, country.country);
                let star_btn = self.make_star_button(city.best_node_id.clone(), fav_label);
                city_row.add_suffix(&star_btn);

                let connect_btn = gtk4::Button::builder()
                    .label(if city.active { "Disconnect" } else { "Connect" })
                    .valign(gtk4::Align::Center)
                    .build();
                if city.active {
                    connect_btn.add_css_class("destructive-action");
                } else {
                    connect_btn.add_css_class("flat");
                }

                let ctrl = self.ctrl.clone();
                let id = city.best_node_id.clone();
                let label = format!("{}, {}", city.city, country.country);
                let active = city.active;
                connect_btn.connect_clicked(move |_| {
                    if active {
                        ctrl.set_exit_node(String::new(), None);
                    } else {
                        ctrl.set_exit_node(id.clone(), Some(label.clone()));
                    }
                });
                city_row.add_suffix(&connect_btn);
                exp.add_row(&city_row);
            }

            self.mullvad_group.add(&exp);
            self.mullvad_rows.borrow_mut().push(exp.upcast());
        }

        if shown == 0 {
            let empty = adw::ActionRow::builder()
                .title("No Mullvad locations match your filter")
                .sensitive(false)
                .build();
            self.mullvad_group.add(&empty);
            self.mullvad_rows.borrow_mut().push(empty.upcast());
        }
    }
}
