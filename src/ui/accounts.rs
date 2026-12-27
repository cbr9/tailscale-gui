use crate::avatar::load_avatar_image;
use crate::controller::AppController;
use crate::desktop;
use crate::tailscale::types::AppState;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone)]
pub struct AccountsPage {
    pub root: gtk4::Widget,
    ctrl: AppController,
    current_group: adw::PreferencesGroup,
    profiles_group: adw::PreferencesGroup,
    current_rows: Rc<RefCell<Vec<gtk4::Widget>>>,
    profile_rows: Rc<RefCell<Vec<gtk4::Widget>>>,
}

impl AccountsPage {
    pub fn new(ctrl: AppController) -> Self {
        let page = adw::PreferencesPage::new();

        let current_group = adw::PreferencesGroup::builder()
            .title("Current Account")
            .build();
        page.add(&current_group);

        let profiles_group = adw::PreferencesGroup::builder()
            .title("Fast User Switching")
            .description("Switch between multiple Tailscale accounts and tailnets without losing your session")
            .build();
        page.add(&profiles_group);

        let actions_group = adw::PreferencesGroup::new();
        let add_row = adw::ButtonRow::builder()
            .title("Add Account…")
            .start_icon_name("list-add-symbolic")
            .build();
        {
            let ctrl_c = ctrl.clone();
            add_row.connect_activated(move |_| {
                ctrl_c.add_account();
            });
        }
        actions_group.add(&add_row);
        page.add(&actions_group);

        Self {
            root: page.upcast(),
            ctrl,
            current_group,
            profiles_group,
            current_rows: Rc::new(RefCell::new(Vec::new())),
            profile_rows: Rc::new(RefCell::new(Vec::new())),
        }
    }

    pub fn update(&self, state: &AppState) {
        for w in self.current_rows.borrow_mut().drain(..) {
            self.current_group.remove(&w);
        }
        for w in self.profile_rows.borrow_mut().drain(..) {
            self.profiles_group.remove(&w);
        }

        // Current Account card with AdwAvatar
        if let Some(ref prof) = state.current_profile {
            let row = adw::ActionRow::builder()
                .title(&prof.display_name)
                .subtitle(format!("{} • {}", prof.login_name, prof.network_domain))
                .build();

            let av = adw::Avatar::builder()
                .size(36)
                .show_initials(true)
                .text(&prof.display_name)
                .build();
            load_avatar_image(
                &av,
                &prof.display_name,
                prof.profile_pic_url.as_deref(),
                self.ctrl.runtime_handle(),
            );
            row.add_prefix(&av);

            let admin_btn = gtk4::Button::builder()
                .label("Admin Console")
                .valign(gtk4::Align::Center)
                .build();
            admin_btn.add_css_class("flat");
            admin_btn.connect_clicked(|_| {
                let _ = desktop::open_url("https://login.tailscale.com/admin");
            });
            row.add_suffix(&admin_btn);

            let logout_btn = gtk4::Button::builder()
                .label("Log Out")
                .valign(gtk4::Align::Center)
                .build();
            logout_btn.add_css_class("destructive-action");
            {
                let ctrl = self.ctrl.clone();
                logout_btn.connect_clicked(move |_| {
                    ctrl.logout();
                });
            }
            row.add_suffix(&logout_btn);

            self.current_group.add(&row);
            self.current_rows.borrow_mut().push(row.upcast());
        } else {
            let row = adw::ActionRow::builder()
                .title(if state.backend_state == "NeedsLogin" {
                    "Sign in required"
                } else {
                    "No active account"
                })
                .subtitle(format!("Backend state: {}", state.backend_state))
                .build();

            let login_btn = gtk4::Button::builder()
                .label("Log In…")
                .valign(gtk4::Align::Center)
                .build();
            login_btn.add_css_class("suggested-action");
            {
                let ctrl = self.ctrl.clone();
                login_btn.connect_clicked(move |_| {
                    ctrl.login_interactive();
                });
            }
            row.add_suffix(&login_btn);

            self.current_group.add(&row);
            self.current_rows.borrow_mut().push(row.upcast());
        }

        // Profiles list with AdwAvatar
        if state.profiles.is_empty() {
            let empty = adw::ActionRow::builder()
                .title("No saved profiles")
                .sensitive(false)
                .build();
            self.profiles_group.add(&empty);
            self.profile_rows.borrow_mut().push(empty.upcast());
        } else {
            for prof in &state.profiles {
                let row = adw::ActionRow::builder()
                    .title(&prof.display_name)
                    .subtitle(format!("{} • {}", prof.login_name, prof.network_domain))
                    .build();

                let av = adw::Avatar::builder()
                    .size(32)
                    .show_initials(true)
                    .text(&prof.display_name)
                    .build();
                load_avatar_image(
                    &av,
                    &prof.display_name,
                    prof.profile_pic_url.as_deref(),
                    self.ctrl.runtime_handle(),
                );
                row.add_prefix(&av);

                if prof.active {
                    let badge = gtk4::Label::new(Some("Active"));
                    badge.add_css_class("badge-mullvad");
                    badge.set_valign(gtk4::Align::Center);
                    row.add_suffix(&badge);
                } else {
                    let switch_btn = gtk4::Button::builder()
                        .label("Switch")
                        .valign(gtk4::Align::Center)
                        .build();
                    switch_btn.add_css_class("suggested-action");
                    {
                        let ctrl = self.ctrl.clone();
                        let id = prof.id.clone();
                        switch_btn.connect_clicked(move |_| {
                            ctrl.switch_profile(id.clone());
                        });
                    }
                    row.add_suffix(&switch_btn);

                    let del_btn = gtk4::Button::builder()
                        .icon_name("user-trash-symbolic")
                        .valign(gtk4::Align::Center)
                        .tooltip_text("Remove profile")
                        .build();
                    del_btn.add_css_class("flat");
                    {
                        let ctrl = self.ctrl.clone();
                        let id = prof.id.clone();
                        del_btn.connect_clicked(move |_| {
                            ctrl.delete_profile(id.clone());
                        });
                    }
                    row.add_suffix(&del_btn);
                }

                self.profiles_group.add(&row);
                self.profile_rows.borrow_mut().push(row.upcast());
            }
        }
    }
}
