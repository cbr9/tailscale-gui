use crate::controller::AppController;
use crate::desktop;
use crate::tailscale::types::{format_bytes, AppState, PeerInfo};
use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq)]
enum DeviceFilter {
    All,
    Online,
    ExitNodes,
    Subnets,
}

#[derive(Clone)]
pub struct DevicesPage {
    pub root: gtk4::Widget,
    ctrl: AppController,
    self_group: adw::PreferencesGroup,
    my_group: adw::PreferencesGroup,
    other_group: adw::PreferencesGroup,
    search_entry: gtk4::SearchEntry,
    filter: Rc<RefCell<DeviceFilter>>,
    last_state: Rc<RefCell<AppState>>,
    self_rows: Rc<RefCell<Vec<gtk4::Widget>>>,
    my_rows: Rc<RefCell<Vec<gtk4::Widget>>>,
    other_rows: Rc<RefCell<Vec<gtk4::Widget>>>,
}

impl DevicesPage {
    pub fn new(ctrl: AppController) -> Self {
        let page = adw::PreferencesPage::new();

        // 1. This Device group
        let self_group = adw::PreferencesGroup::builder()
            .title("This Device")
            .build();
        page.add(&self_group);

        // 2. Search & Filter bar group
        let controls_group = adw::PreferencesGroup::new();
        let controls_box = gtk4::Box::new(gtk4::Orientation::Vertical, 8);

        let search_entry = gtk4::SearchEntry::builder()
            .placeholder_text("Search devices by name, IP, OS, or user…")
            .hexpand(true)
            .build();
        controls_box.append(&search_entry);

        let filter_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        let btn_all = gtk4::ToggleButton::with_label("All");
        btn_all.set_active(true);
        let btn_online = gtk4::ToggleButton::with_label("Online");
        btn_online.set_group(Some(&btn_all));
        let btn_exits = gtk4::ToggleButton::with_label("Exit Nodes");
        btn_exits.set_group(Some(&btn_all));
        let btn_subnets = gtk4::ToggleButton::with_label("Subnet Routers");
        btn_subnets.set_group(Some(&btn_all));

        for btn in [&btn_all, &btn_online, &btn_exits, &btn_subnets] {
            btn.add_css_class("pill");
            filter_box.append(btn);
        }
        controls_box.append(&filter_box);
        controls_group.add(&controls_box);
        page.add(&controls_group);

        // 3. My Devices & Other Devices groups
        let my_group = adw::PreferencesGroup::builder()
            .title("My Devices")
            .build();
        page.add(&my_group);

        let other_group = adw::PreferencesGroup::builder()
            .title("Shared & Other Devices")
            .build();
        page.add(&other_group);

        let this = Self {
            root: page.upcast(),
            ctrl,
            self_group,
            my_group,
            other_group,
            search_entry: search_entry.clone(),
            filter: Rc::new(RefCell::new(DeviceFilter::All)),
            last_state: Rc::new(RefCell::new(AppState::default())),
            self_rows: Rc::new(RefCell::new(Vec::new())),
            my_rows: Rc::new(RefCell::new(Vec::new())),
            other_rows: Rc::new(RefCell::new(Vec::new())),
        };

        // Wire search & filter callbacks
        {
            let this_c = this.clone();
            search_entry.connect_search_changed(move |_| {
                this_c.rebuild_peer_lists();
            });
        }
        for (btn, mode) in [
            (btn_all, DeviceFilter::All),
            (btn_online, DeviceFilter::Online),
            (btn_exits, DeviceFilter::ExitNodes),
            (btn_subnets, DeviceFilter::Subnets),
        ] {
            let this_c = this.clone();
            btn.connect_toggled(move |b| {
                if b.is_active() {
                    *this_c.filter.borrow_mut() = mode;
                    this_c.rebuild_peer_lists();
                }
            });
        }

        this
    }

    pub fn update(&self, state: &AppState) {
        *self.last_state.borrow_mut() = state.clone();
        self.rebuild_self_card(state);
        self.rebuild_peer_lists();
    }

    fn clear_group(group: &adw::PreferencesGroup, rows: &Rc<RefCell<Vec<gtk4::Widget>>>) {
        for w in rows.borrow_mut().drain(..) {
            group.remove(&w);
        }
    }

    fn rebuild_self_card(&self, state: &AppState) {
        Self::clear_group(&self.self_group, &self.self_rows);

        let Some(ref self_node) = state.self_node else {
            let row = adw::ActionRow::builder()
                .title("Not connected to tailscaled")
                .subtitle("Ensure tailscaled is running or launch with --demo")
                .build();
            self.self_group.add(&row);
            self.self_rows.borrow_mut().push(row.upcast());
            return;
        };

        // Primary device row
        let subtitle = format!(
            "{} • {} • Tailnet: {}",
            self_node.os,
            if self_node.ipv4.is_empty() {
                "No IP"
            } else {
                &self_node.ipv4
            },
            if state.tailnet_name.is_empty() {
                "-"
            } else {
                &state.tailnet_name
            }
        );

        let main_row = adw::ActionRow::builder()
            .title(&self_node.display_name)
            .subtitle(&subtitle)
            .build();

        let ip_copy_btn = gtk4::Button::builder()
            .label("Copy IPv4")
            .valign(gtk4::Align::Center)
            .build();
        ip_copy_btn.add_css_class("flat");
        {
            let ip = self_node.ipv4.clone();
            let ctrl = self.ctrl.clone();
            ip_copy_btn.connect_clicked(move |_| {
                copy_with_toast(&ctrl, &ip, "Tailscale IPv4");
            });
        }
        main_row.add_suffix(&ip_copy_btn);

        if !self_node.dns_name.is_empty() {
            let dns = self_node.dns_name.trim_end_matches('.').to_string();
            let dns_btn = gtk4::Button::builder()
                .label("Copy MagicDNS")
                .valign(gtk4::Align::Center)
                .build();
            dns_btn.add_css_class("flat");
            let ctrl = self.ctrl.clone();
            dns_btn.connect_clicked(move |_| {
                copy_with_toast(&ctrl, &dns, "MagicDNS name");
            });
            main_row.add_suffix(&dns_btn);
        }

        self.self_group.add(&main_row);
        self.self_rows.borrow_mut().push(main_row.upcast());

        if !self_node.ipv6.is_empty() {
            let ipv6_row = adw::ActionRow::builder()
                .title("Tailscale IPv6")
                .subtitle(&self_node.ipv6)
                .build();
            let btn = gtk4::Button::builder()
                .icon_name("edit-copy-symbolic")
                .valign(gtk4::Align::Center)
                .tooltip_text("Copy IPv6")
                .build();
            btn.add_css_class("flat");
            let ip6 = self_node.ipv6.clone();
            let ctrl = self.ctrl.clone();
            btn.connect_clicked(move |_| {
                copy_with_toast(&ctrl, &ip6, "IPv6 address");
            });
            ipv6_row.add_suffix(&btn);
            self.self_group.add(&ipv6_row);
            self.self_rows.borrow_mut().push(ipv6_row.upcast());
        }
    }

    fn rebuild_peer_lists(&self) {
        Self::clear_group(&self.my_group, &self.my_rows);
        Self::clear_group(&self.other_group, &self.other_rows);

        let state = self.last_state.borrow();
        let query = self.search_entry.text().to_string().to_lowercase();
        let filter = *self.filter.borrow();

        let matches = |p: &PeerInfo| -> bool {
            if p.is_mullvad {
                return false;
            }
            match filter {
                DeviceFilter::All => {}
                DeviceFilter::Online => {
                    if !p.online {
                        return false;
                    }
                }
                DeviceFilter::ExitNodes => {
                    if !p.exit_node_option && !p.exit_node {
                        return false;
                    }
                }
                DeviceFilter::Subnets => {
                    if p.primary_routes.is_empty() {
                        return false;
                    }
                }
            }
            if query.is_empty() {
                return true;
            }
            p.display_name.to_lowercase().contains(&query)
                || p.ipv4.to_lowercase().contains(&query)
                || p.dns_name.to_lowercase().contains(&query)
                || p.os.to_lowercase().contains(&query)
                || p.user_login_name.to_lowercase().contains(&query)
        };

        let my_peers: Vec<&PeerInfo> = state
            .peers
            .iter()
            .filter(|p| p.is_mine && matches(p))
            .collect();
        let other_peers: Vec<&PeerInfo> = state
            .peers
            .iter()
            .filter(|p| !p.is_mine && matches(p))
            .collect();

        if my_peers.is_empty() {
            let empty = adw::ActionRow::builder()
                .title("No matching devices")
                .sensitive(false)
                .build();
            self.my_group.add(&empty);
            self.my_rows.borrow_mut().push(empty.upcast());
        } else {
            for peer in my_peers {
                let row = self.build_peer_row(peer);
                self.my_group.add(&row);
                self.my_rows.borrow_mut().push(row.upcast());
            }
        }

        self.other_group.set_visible(!other_peers.is_empty());
        for peer in other_peers {
            let row = self.build_peer_row(peer);
            self.other_group.add(&row);
            self.other_rows.borrow_mut().push(row.upcast());
        }
    }

    fn build_peer_row(&self, peer: &PeerInfo) -> adw::ActionRow {
        let mut meta = vec![peer.os.clone(), peer.ipv4.clone()];
        if peer.exit_node {
            meta.push("Active Exit Node".into());
        } else if peer.exit_node_option {
            meta.push("Exit Node".into());
        }
        if !peer.primary_routes.is_empty() {
            meta.push(format!("Routes: {}", peer.primary_routes.join(", ")));
        }
        if peer.ssh_host_keys {
            meta.push("SSH".into());
        }
        if !peer.is_mine && !peer.user_login_name.is_empty() {
            meta.push(peer.user_login_name.clone());
        }

        let row = adw::ActionRow::builder()
            .title(&peer.display_name)
            .subtitle(&meta.join(" • "))
            .activatable(true)
            .build();

        // Online indicator dot
        let dot = gtk4::Label::new(Some("●"));
        dot.add_css_class(if peer.online {
            "dot-online"
        } else {
            "dot-offline"
        });
        row.add_prefix(&dot);

        // Copy IP button
        let copy_btn = gtk4::Button::builder()
            .icon_name("edit-copy-symbolic")
            .valign(gtk4::Align::Center)
            .tooltip_text("Copy Tailscale IP")
            .build();
        copy_btn.add_css_class("flat");
        {
            let ip = peer.ipv4.clone();
            let ctrl = self.ctrl.clone();
            copy_btn.connect_clicked(move |_| {
                copy_with_toast(&ctrl, &ip, "Peer IP");
            });
        }
        row.add_suffix(&copy_btn);

        // Taildrop shortcut for own devices
        if peer.is_mine {
            let send_btn = gtk4::Button::builder()
                .icon_name("document-send-symbolic")
                .valign(gtk4::Align::Center)
                .tooltip_text("Send file via Taildrop")
                .build();
            send_btn.add_css_class("flat");
            let ctrl = self.ctrl.clone();
            send_btn.connect_clicked(move |_| {
                ctrl.show_window(Some("taildrop"));
            });
            row.add_suffix(&send_btn);
        }

        // Open detail & live ping dialog on row click
        {
            let peer_c = peer.clone();
            let ctrl = self.ctrl.clone();
            row.connect_activated(move |r| {
                let parent = r.root().and_downcast::<gtk4::Window>();
                show_peer_detail_dialog(parent.as_ref(), &ctrl, &peer_c);
            });
        }

        row
    }
}

fn copy_with_toast(ctrl: &AppController, text: &str, label: &str) {
    if text.is_empty() {
        return;
    }
    if let Some(display) = gtk4::gdk::Display::default() {
        display.clipboard().set_text(text);
    }
    let _ = desktop::copy_to_clipboard(text);
    ctrl.toast_info(format!("Copied {label}: {text}"));
}

fn show_peer_detail_dialog(
    parent: Option<&gtk4::Window>,
    ctrl: &AppController,
    peer: &PeerInfo,
) {
    let dialog = adw::Window::builder()
        .title(&peer.display_name)
        .default_width(440)
        .default_height(460)
        .modal(true)
        .build();
    if let Some(p) = parent {
        dialog.set_transient_for(Some(p));
    }

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());

    let page = adw::PreferencesPage::new();

    let info_group = adw::PreferencesGroup::builder()
        .title("Device Information")
        .build();

    let add_kv = |group: &adw::PreferencesGroup, k: &str, v: &str| {
        if v.is_empty() {
            return;
        }
        let row = adw::ActionRow::builder()
            .title(k)
            .subtitle(v)
            .build();
        group.add(&row);
    };

    add_kv(
        &info_group,
        "Status",
        if peer.online { "Online" } else { "Offline" },
    );
    add_kv(&info_group, "Operating System", &peer.os);
    add_kv(&info_group, "Tailscale IPv4", &peer.ipv4);
    add_kv(&info_group, "Tailscale IPv6", &peer.ipv6);
    add_kv(
        &info_group,
        "MagicDNS",
        peer.dns_name.trim_end_matches('.'),
    );
    if let Some(ref addr) = peer.cur_addr {
        add_kv(&info_group, "Direct Endpoint", addr);
    }
    if let Some(ref relay) = peer.relay {
        add_kv(&info_group, "DERP Relay", relay);
    }
    add_kv(
        &info_group,
        "Traffic (Rx / Tx)",
        &format!(
            "{} / {}",
            format_bytes(peer.rx_bytes),
            format_bytes(peer.tx_bytes)
        ),
    );
    if !peer.primary_routes.is_empty() {
        add_kv(
            &info_group,
            "Advertised Subnets",
            &peer.primary_routes.join(", "),
        );
    }
    page.add(&info_group);

    // Live Ping group
    let ping_group = adw::PreferencesGroup::builder()
        .title("Diagnostics")
        .build();

    let ping_row = adw::ActionRow::builder()
        .title("Ping Peer")
        .subtitle("Measure direct vs DERP relay latency")
        .build();

    let ping_btn = gtk4::Button::builder()
        .label("Ping")
        .valign(gtk4::Align::Center)
        .build();
    ping_btn.add_css_class("suggested-action");

    {
        let ip = peer.ipv4.clone();
        let ctrl_c = ctrl.clone();
        let ping_row_c = ping_row.clone();
        ping_btn.connect_clicked(move |btn| {
            btn.set_sensitive(false);
            ping_row_c.set_subtitle("Pinging…");
            let (tx, rx) = async_channel::bounded(1);
            ctrl_c.ping_peer(ip.clone(), move |res| {
                let _ = tx.try_send(res);
            });
            let btn_c = btn.clone();
            let row_c = ping_row_c.clone();
            glib::spawn_future_local(async move {
                if let Ok(res) = rx.recv().await {
                    match res {
                        Ok(p) => {
                            if let Some(err) = p.error {
                                row_c.set_subtitle(&format!("Error: {err}"));
                            } else if p.is_direct {
                                row_c.set_subtitle(&format!(
                                    "Direct ({}) — {:.1} ms",
                                    p.endpoint.unwrap_or_default(),
                                    p.latency_ms
                                ));
                            } else {
                                row_c.set_subtitle(&format!(
                                    "Relayed via DERP {} — {:.1} ms",
                                    p.derp_region_code.unwrap_or_else(|| "?".into()),
                                    p.latency_ms
                                ));
                            }
                        }
                        Err(e) => row_c.set_subtitle(&format!("Ping failed: {e}")),
                    }
                }
                btn_c.set_sensitive(true);
            });
        });
    }

    ping_row.add_suffix(&ping_btn);
    ping_group.add(&ping_row);
    page.add(&ping_group);

    toolbar.set_content(Some(&page));
    dialog.set_content(Some(&toolbar));
    dialog.present();
}
