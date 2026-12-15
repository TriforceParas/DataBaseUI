//! The vault window (port of `VaultWindow.tsx`). The React window uses fixed dark colours rather
//! than the theme, so the same constants are used here.

use dbplus_core::models::{Credential, SshKey, TlsCertificate};
use gpui_kit::component::input::{Input, InputState, Textarea, TextareaState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::model::{self, Draft, Kind};
use crate::dialogs::{self, DialogOptions};
use crate::services::Services;
use crate::theme::gpui_theme::hsla;
use crate::theme::Color;
use crate::ui::icon_names::AppIcon;
use crate::ui::{icon, r};

fn c(hex: &str) -> Hsla {
    hsla(Color::parse(hex).expect("valid colour constant"))
}

/// What the vault window tells the rest of the app.
pub enum VaultEvent {
    /// A credential, key or profile was added or removed (`vault-changed`).
    Changed,
}

impl EventEmitter<VaultEvent> for VaultWindow {}

/// Which input of the add form a field belongs to.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Name,
    Username,
    Password,
    PrivateKey,
    Passphrase,
    Ca,
    ClientCert,
    ClientKey,
}

pub struct VaultWindow {
    credentials: Vec<Credential>,
    ssh_keys: Vec<SshKey>,
    tls_profiles: Vec<TlsCertificate>,
    mode: Option<Kind>,
    search: Entity<InputState>,
    search_text: String,
    error: Option<String>,
    lines: Vec<(Slot, Entity<InputState>)>,
    areas: Vec<(Slot, Entity<TextareaState>)>,
    scroll: ScrollHandle,
    /// Counts reads so a slow, older read never overwrites a newer one.
    reads: u64,
    /// A save is in flight; a second click must not store the item twice.
    storing: bool,
}

impl VaultWindow {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search vault metadata…"));
        cx.subscribe_in(
            &search,
            window,
            |this, state, event: &gpui_kit::component::input::InputEvent, _, cx| {
                if matches!(event, gpui_kit::component::input::InputEvent::Change) {
                    this.search_text = state.read(cx).value().to_string();
                    cx.notify();
                }
            },
        )
        .detach();
        let line = |cx: &mut Context<Self>,
                    window: &mut Window,
                    slot,
                    placeholder: &'static str,
                    masked: bool| {
            (
                slot,
                cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder(placeholder)
                        .masked(masked)
                }),
            )
        };
        let lines = vec![
            line(cx, window, Slot::Name, "Production access", false),
            line(cx, window, Slot::Username, "", false),
            line(cx, window, Slot::Password, "", true),
            line(cx, window, Slot::Passphrase, "", true),
        ];
        let area =
            |cx: &mut Context<Self>, window: &mut Window, slot, placeholder: &'static str| {
                (
                    slot,
                    cx.new(|cx| TextareaState::new(window, cx).placeholder(placeholder)),
                )
            };
        let areas = vec![
            area(
                cx,
                window,
                Slot::PrivateKey,
                "-----BEGIN OPENSSH PRIVATE KEY-----",
            ),
            area(cx, window, Slot::Ca, "-----BEGIN CERTIFICATE-----"),
            area(cx, window, Slot::ClientCert, "-----BEGIN CERTIFICATE-----"),
            area(cx, window, Slot::ClientKey, "-----BEGIN PRIVATE KEY-----"),
        ];
        let mut vault = Self {
            credentials: Vec::new(),
            ssh_keys: Vec::new(),
            tls_profiles: Vec::new(),
            mode: None,
            search,
            search_text: String::new(),
            error: None,
            storing: false,
            lines,
            areas,
            scroll: ScrollHandle::new(),
            reads: 0,
        };
        vault.refresh(window, cx);
        vault
    }

    fn line(&self, slot: Slot) -> &Entity<InputState> {
        &self
            .lines
            .iter()
            .find(|(s, _)| *s == slot)
            .expect("line input")
            .1
    }

    fn area(&self, slot: Slot) -> &Entity<TextareaState> {
        &self
            .areas
            .iter()
            .find(|(s, _)| *s == slot)
            .expect("area input")
            .1
    }

    /// Reads what the form holds right now.
    fn draft(&self, cx: &App) -> Draft {
        let text = |slot| self.line(slot).read(cx).value().to_string();
        let area = |slot| self.area(slot).read(cx).value().to_string();
        Draft {
            name: text(Slot::Name),
            username: text(Slot::Username),
            password: text(Slot::Password),
            private_key: area(Slot::PrivateKey),
            passphrase: text(Slot::Passphrase),
            ca_certificate: area(Slot::Ca),
            client_certificate: area(Slot::ClientCert),
            client_key: area(Slot::ClientKey),
        }
    }

    /// Closes the form and wipes every field (secrets must not linger in the editors).
    fn reset_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.mode = None;
        self.error = None;
        for (_, state) in self.lines.clone() {
            state.update(cx, |s, cx| s.set_value(String::new(), window, cx));
        }
        for (_, state) in self.areas.clone() {
            state.update(cx, |s, cx| s.set_value(String::new(), window, cx));
        }
        cx.notify();
    }

    pub fn open_form(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_form(window, cx);
        self.mode = Some(kind);
        cx.notify();
    }

    pub fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let backend = cx.global::<Services>().backend.clone();
        let credentials = backend
            .call(|s| async move { dbplus_core::ops::credential::list_credentials(&s).await });
        let keys = backend.call(|s| async move { dbplus_core::ops::ssh::list_ssh_keys(&s).await });
        let tls =
            backend.call(|s| async move { dbplus_core::ops::tls::list_tls_certificates(&s).await });
        self.reads += 1;
        let read = self.reads;
        cx.spawn_in(window, async move |this, cx| {
            let (credentials, keys, tls) = (credentials.await, keys.await, tls.await);
            let _ = this.update(cx, |this, cx| {
                if this.reads != read {
                    return;
                }
                match (credentials, keys, tls) {
                    (Ok(c), Ok(k), Ok(t)) => {
                        this.credentials = c;
                        this.ssh_keys = k;
                        this.tls_profiles = t;
                    }
                    (c, k, t) => {
                        this.error = c.err().or(k.err()).or(t.err());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn first_credential_id(&self) -> Option<String> {
        self.credentials.first().map(|c| c.id.clone())
    }

    /// Fills a form field programmatically (`name`, `username`, `password`).
    pub fn set_field_for_test(
        &mut self,
        field: &str,
        value: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let slot = match field {
            "name" => Slot::Name,
            "username" => Slot::Username,
            "password" => Slot::Password,
            other => panic!("unknown field {other}"),
        };
        self.line(slot)
            .update(cx, |s, cx| s.set_value(value.to_string(), window, cx));
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn counts(&self) -> (usize, usize, usize) {
        (
            self.credentials.len(),
            self.ssh_keys.len(),
            self.tls_profiles.len(),
        )
    }

    /// Validates the form and stores the item in the OS vault.
    pub fn store(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.mode else { return };
        if self.storing {
            return;
        }
        let draft = self.draft(cx);
        if let Some(message) = draft.validate(kind) {
            self.error = Some(message.to_string());
            cx.notify();
            return;
        }
        self.error = None;
        self.storing = true;
        let backend = cx.global::<Services>().backend.clone();
        let task = backend.call(move |s| async move {
            match kind {
                Kind::Credential => dbplus_core::ops::credential::save_credential(
                    &s,
                    draft.name.trim().to_string(),
                    draft.username,
                    draft.password,
                )
                .await
                .map(|_| ()),
                Kind::Ssh => dbplus_core::ops::ssh::save_ssh_key(
                    &s,
                    draft.name.trim().to_string(),
                    draft.private_key,
                    Some(draft.passphrase),
                )
                .await
                .map(|_| ()),
                Kind::Tls => dbplus_core::ops::tls::save_tls_certificate(
                    &s,
                    draft.name.trim().to_string(),
                    Some(draft.ca_certificate),
                    Some(draft.client_certificate),
                    Some(draft.client_key),
                )
                .await
                .map(|_| ()),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.storing = false;
                match result {
                    Ok(()) => {
                        this.reset_form(window, cx);
                        this.refresh(window, cx);
                        cx.emit(VaultEvent::Changed);
                    }
                    Err(message) => {
                        this.error = Some(message);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    pub fn remove(
        &mut self,
        kind: Kind,
        id: String,
        name: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let confirmed = dialogs::confirm(
            window,
            cx,
            DialogOptions::new(
                format!("Delete {}?", kind.label()),
                model::delete_message(&name, kind),
            )
            .confirm_label("Delete")
            .danger(),
        );
        let backend = cx.global::<Services>().backend.clone();
        cx.spawn_in(window, async move |this, cx| {
            if !confirmed.await {
                return;
            }
            let result = backend
                .call(move |s| async move {
                    match kind {
                        Kind::Credential => {
                            dbplus_core::ops::credential::delete_credential(&s, id).await
                        }
                        Kind::Ssh => dbplus_core::ops::ssh::delete_ssh_key(&s, id).await,
                        Kind::Tls => dbplus_core::ops::tls::delete_tls_certificate(&s, id).await,
                    }
                })
                .await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(()) => {
                    this.refresh(window, cx);
                    cx.emit(VaultEvent::Changed);
                }
                Err(message) => {
                    this.error = Some(message);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

fn field_box() -> Div {
    div()
        .w_full()
        .rounded(r(5.0))
        .border_1()
        .border_color(c("#4a5568"))
        .bg(c("#171923"))
        .text_color(c("#ffffff"))
}

fn labelled(label: &'static str, content: impl IntoElement) -> Div {
    v_flex()
        .child(
            div()
                .mb(r(5.0))
                .text_size(r(12.8))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c("#cbd5e0"))
                .child(label),
        )
        .child(content)
}

impl Render for VaultWindow {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (credentials, keys, tls) = model::filter(
            &self.search_text,
            &self.credentials,
            &self.ssh_keys,
            &self.tls_profiles,
        );
        let total = credentials.len() + keys.len() + tls.len();

        let card = |kind: Kind,
                    id: String,
                    name: String,
                    subtitle: String,
                    cx: &mut Context<Self>| {
            let tile = match kind {
                Kind::Tls => "#164e63",
                Kind::Ssh => "#4c1d95",
                Kind::Credential => "#1e40af",
            };
            let (delete_id, delete_name) = (id.clone(), name.clone());
            h_flex()
                .items_center()
                .gap(r(12.0))
                .px(r(16.0))
                .py(r(13.6))
                .rounded(r(8.0))
                .border_1()
                .border_color(c("#3b4352"))
                .bg(c("#252b37"))
                .child(
                    div()
                        .size(r(35.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(r(8.0))
                        .bg(c(tile))
                        .child(icon(AppIcon::RiKey2Line, 16.0, c("#edf2f7"))),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_weight(FontWeight::BOLD).child(name))
                        .child(
                            div()
                                .mt(r(3.0))
                                .text_size(r(12.16))
                                .text_color(c("#a0aec0"))
                                .child(subtitle),
                        ),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("delete-{id}")))
                        .p(r(8.0))
                        .rounded(r(6.0))
                        .bg(gpui_kit::rgba(0xef444420))
                        .cursor_pointer()
                        .child(icon(AppIcon::RiDeleteBin7Line, 16.0, c("#fc8181")))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.remove(kind, delete_id.clone(), delete_name.clone(), window, cx)
                        })),
                )
        };

        let mut cards: Vec<Div> = Vec::new();
        for item in credentials {
            cards.push(card(
                Kind::Credential,
                item.id.clone(),
                item.name.clone(),
                model::credential_subtitle(item),
                cx,
            ));
        }
        for item in keys {
            cards.push(card(
                Kind::Ssh,
                item.id.clone(),
                item.name.clone(),
                model::ssh_subtitle(item),
                cx,
            ));
        }
        for item in tls {
            cards.push(card(
                Kind::Tls,
                item.id.clone(),
                item.name.clone(),
                model::tls_subtitle(item),
                cx,
            ));
        }

        let add_button = |kind: Kind, bg: &str, cx: &mut Context<Self>| {
            h_flex()
                .id(kind.add_button())
                .items_center()
                .gap(r(5.0))
                .px(r(13.6))
                .rounded(r(6.0))
                .bg(c(bg))
                .text_color(c("#ffffff"))
                .font_weight(FontWeight::SEMIBOLD)
                .cursor_pointer()
                .child(icon(AppIcon::RiAddLine, 16.0, c("#ffffff")))
                .child(kind.add_button())
                .on_click(cx.listener(move |this, _, window, cx| this.open_form(kind, window, cx)))
        };

        let form = self.mode.map(|kind| {
            let single = |slot: Slot, label: &'static str| labelled(label, field_box().px(r(10.88)).py(r(5.0)).child(Input::new(self.line(slot)).appearance(false).bordered(false)));
            let multi = |slot: Slot, label: &'static str| {
                labelled(
                    label,
                    field_box()
                        .px(r(10.88))
                        .py(r(5.0))
                        .min_h(r(105.0))
                        .font_family(crate::ui::fonts::code(cx))
                        .text_size(r(12.16))
                        .child(Textarea::new(self.area(slot)).appearance(false).bordered(false)),
                )
            };
            let mut fields = v_flex().gap(r(11.0)).child(single(
                Slot::Name,
                "Friendly name",
            ));
            match kind {
                Kind::Credential => {
                    fields = fields.child(single(Slot::Username, "Username")).child(single(Slot::Password, "Password"));
                }
                Kind::Ssh => {
                    fields = fields
                        .child(multi(Slot::PrivateKey, "Private key"))
                        .child(single(Slot::Passphrase, "Passphrase (optional)"))
                        .child(
                            div().text_size(r(11.84)).text_color(c("#a0aec0")).child(
                                "The key and passphrase use separate vault entries. The passphrase is supplied to OpenSSH through a one-shot askpass helper, never a process argument.",
                            ),
                        );
                }
                Kind::Tls => {
                    fields = fields
                        .child(multi(Slot::Ca, "CA bundle (optional)"))
                        .child(multi(Slot::ClientCert, "Client certificate (optional; requires key)"))
                        .child(multi(Slot::ClientKey, "Client private key (optional; requires certificate)"));
                }
            }
            v_flex()
                .mb(r(16.0))
                .p(r(16.0))
                .rounded(r(9.0))
                .border_1()
                .border_color(c("#4a5568"))
                .bg(c("#252b37"))
                .child(div().mb(r(14.4)).text_size(r(15.2)).font_weight(FontWeight::BOLD).child(kind.form_title()))
                .child(
                    fields
                        .children(self.error.clone().map(|e| div().text_size(r(12.8)).text_color(c("#fc8181")).child(e)))
                        .child(
                            h_flex()
                                .justify_end()
                                .gap(r(8.0))
                                .child(
                                    field_box()
                                        .id("vault-cancel")
                                        .w_auto()
                                        .px(r(10.88))
                                        .py(r(10.88))
                                        .cursor_pointer()
                                        .child("Cancel")
                                        .on_click(cx.listener(|this, _, window, cx| this.reset_form(window, cx))),
                                )
                                .child(
                                    field_box()
                                        .id("vault-store")
                                        .w_auto()
                                        .px(r(10.88))
                                        .py(r(10.88))
                                        .border_0()
                                        .bg(c("#3182ce"))
                                        .font_weight(FontWeight::BOLD)
                                        .cursor_pointer()
                                        .child("Store securely")
                                        .on_click(cx.listener(|this, _, window, cx| this.store(window, cx))),
                                ),
                        ),
                )
        });

        v_flex()
            .size_full()
            .bg(c("#171923"))
            .text_color(c("#edf2f7"))
            .text_size(r(14.0))
            .child(
                h_flex()
                    .items_center()
                    .gap(r(12.0))
                    .px(r(22.4))
                    .py(r(16.0))
                    .border_b_1()
                    .border_color(c("#2d3748"))
                    .bg(c("#222834"))
                    .child(
                        div()
                            .p(r(8.0))
                            .rounded(r(8.0))
                            .bg(linear_gradient(
                                135.0,
                                linear_color_stop(c("#fbbf24"), 0.0),
                                linear_color_stop(c("#d97706"), 1.0),
                            ))
                            .child(icon(AppIcon::RiShieldKeyholeLine, 23.0, c("#edf2f7"))),
                    )
                    .child(
                        v_flex()
                            .child(div().text_size(r(17.6)).font_weight(FontWeight::BOLD).child("Operating-system vault"))
                            .child(
                                div()
                                    .mt(r(3.0))
                                    .text_size(r(11.68))
                                    .text_color(c("#a0aec0"))
                                    .child("Passwords, SSH keys, passphrases, and TLS material never enter profile storage."),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .items_stretch()
                    .gap(r(8.0))
                    .px(r(22.4))
                    .py(r(16.0))
                    .border_b_1()
                    .border_color(c("#2d3748"))
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .child(
                                field_box()
                                    .pl(r(34.0))
                                    .pr(r(10.88))
                                    .py(r(5.0))
                                    .child(Input::new(&self.search).appearance(false).bordered(false)),
                            )
                            .child(div().absolute().top(r(10.0)).left(r(10.0)).child(icon(AppIcon::RiSearchLine, 16.0, c("#718096")))),
                    )
                    .child(add_button(Kind::Credential, "#2b6cb0", cx))
                    .child(add_button(Kind::Ssh, "#6b46c1", cx))
                    .child(add_button(Kind::Tls, "#0e7490", cx)),
            )
            .child(
                div()
                    .id("vault-scroll")
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(r(22.4))
                    .py(r(19.2))
                    .children(form)
                    .when(self.mode.is_none() && self.error.is_some(), |el| {
                        el.child(div().mb(r(10.0)).text_color(c("#fc8181")).child(self.error.clone().unwrap_or_default()))
                    })
                    .child(v_flex().gap(r(9.0)).children(cards).when(total == 0, |el| {
                        el.child(
                            v_flex()
                                .items_center()
                                .p(r(48.0))
                                .text_color(c("#718096"))
                                .child(div().opacity(0.3).child(icon(AppIcon::RiShieldKeyholeLine, 42.0, c("#718096"))))
                                .child(div().mt(r(10.0)).child("No matching vault entries.")),
                        )
                    })),
            )
    }
}
