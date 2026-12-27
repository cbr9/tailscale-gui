use crate::controller::AppController;
use crate::desktop;
use crate::tailscale::types::AppState;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone)]
pub struct ServePage {
    pub root: gtk4::Widget,
    ctrl: AppController,
    funnel_group: adw::PreferencesGroup,
    serve_group: adw::PreferencesGroup,
    empty_group: adw::PreferencesGroup,
    funnel_rows: Rc<RefCell<Vec<gtk4::Widget>>>,
    serve_rows: Rc<RefCell<Vec<gtk4::Widget>>>,
}

impl ServePage {
    pub fn new(ctrl: AppController) -> Self {
        let page = adw::PreferencesPage::new();

        let funnel_group = adw::PreferencesGroup::builder()
            .title("Tailscale Funnel (Public Internet)")
            .description("Endpoints publicly reachable from the internet via Tailscale Funnel")
            .visible(false)
            .build();
        page.add(&funnel_group);

        let serve_group = adw::PreferencesGroup::builder()
            .title("Tailscale Serve (Tailnet Only)")
            .description("Local services shared privately with devices on your tailnet")
            .visible(false)
            .build();
        page.add(&serve_group);

        let empty_group = adw::PreferencesGroup::builder()
            .title("Serve &amp; Funnel")
            .description("Share local web apps, files, or TCP ports privately on your tailnet or publicly with Funnel")
            .build();

        let empty_row = adw::ActionRow::builder()
            .title("No active Serve or Funnel endpoints")
            .subtitle("Run `tailscale serve 3000` (tailnet-only) or `tailscale funnel 3000` (public) to expose a local service")
            .sensitive(false)
            .build();
        empty_group.add(&empty_row);
        page.add(&empty_group);

        Self {
            root: page.upcast(),
            ctrl,
            funnel_group,
            serve_group,
            empty_group,
            funnel_rows: Rc::new(RefCell::new(Vec::new())),
            serve_rows: Rc::new(RefCell::new(Vec::new())),
        }
    }

    pub fn update(&self, state: &AppState) {
        for w in self.funnel_rows.borrow_mut().drain(..) {
            self.funnel_group.remove(&w);
        }
        for w in self.serve_rows.borrow_mut().drain(..) {
            self.serve_group.remove(&w);
        }

        let funnel_entries: Vec<_> = state
            .serve_entries
            .iter()
            .filter(|e| e.is_funnel)
            .collect();
        let serve_entries: Vec<_> = state
            .serve_entries
            .iter()
            .filter(|e| !e.is_funnel)
            .collect();

        let has_any = !state.serve_entries.is_empty();
        self.empty_group.set_visible(!has_any);
        self.funnel_group.set_visible(!funnel_entries.is_empty());
        self.serve_group.set_visible(!serve_entries.is_empty());

        for entry in funnel_entries {
            let row = self.build_entry_row(entry);
            self.funnel_group.add(&row);
            self.funnel_rows.borrow_mut().push(row.upcast());
        }
        for entry in serve_entries {
            let row = self.build_entry_row(entry);
            self.serve_group.add(&row);
            self.serve_rows.borrow_mut().push(row.upcast());
        }
    }

    fn build_entry_row(&self, entry: &crate::tailscale::types::ServeEntry) -> adw::ActionRow {
        let subtitle = if entry.target.is_empty() {
            entry.kind.clone()
        } else {
            format!("{} → {}", entry.kind, entry.target)
        };

        let row = adw::ActionRow::builder()
            .title(&entry.url)
            .subtitle(subtitle)
            .activatable(true)
            .build();

        let badge = gtk4::Label::new(Some(if entry.is_funnel { "Public" } else { "Tailnet" }));
        badge.add_css_class(if entry.is_funnel {
            "badge-mullvad"
        } else {
            "badge-pill"
        });
        badge.set_valign(gtk4::Align::Center);
        row.add_suffix(&badge);

        // Copy URL button
        let copy_btn = gtk4::Button::builder()
            .icon_name("edit-copy-symbolic")
            .valign(gtk4::Align::Center)
            .tooltip_text("Copy URL")
            .build();
        copy_btn.add_css_class("flat");
        {
            let url = entry.url.clone();
            let ctrl = self.ctrl.clone();
            copy_btn.connect_clicked(move |_| {
                if let Some(d) = gtk4::gdk::Display::default() {
                    d.clipboard().set_text(&url);
                }
                let _ = desktop::copy_to_clipboard(&url);
                ctrl.toast_info(format!("Copied {url}"));
            });
        }
        row.add_suffix(&copy_btn);

        if entry.url.starts_with("http://") || entry.url.starts_with("https://") {
            let open_btn = gtk4::Button::builder()
                .icon_name("adw-external-link-symbolic")
                .valign(gtk4::Align::Center)
                .tooltip_text("Open in browser")
                .build();
            open_btn.add_css_class("flat");
            let url = entry.url.clone();
            open_btn.connect_clicked(move |_| {
                let _ = desktop::open_url(&url);
            });
            row.add_suffix(&open_btn);

            let url_act = entry.url.clone();
            row.connect_activated(move |_| {
                let _ = desktop::open_url(&url_act);
            });
        }

        row
    }
}
