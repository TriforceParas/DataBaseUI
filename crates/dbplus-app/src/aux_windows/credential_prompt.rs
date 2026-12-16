//! The credential prompt window (port of `CredentialPromptWindow.tsx`): asks for a username and
//! password for a connection that has no stored credential, verifies them, and hands them to the
//! workspace without saving them.

use dbplus_core::features::engines::Engine;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use zeroize::Zeroizing;

use crate::services::Services;
use crate::theme::gpui_theme::hsla;
use crate::theme::Color;
use crate::ui::hover_fade::HoverFadeExt as _;
use crate::ui::icon_names::AppIcon;
use crate::ui::loader::{self, LoaderSpec};
use crate::ui::{icon, r};

fn c(hex: &str) -> Hsla {
    hsla(Color::parse(hex).expect("valid colour constant"))
}

pub enum CredentialPromptEvent {
    /// The credentials were accepted by the database; open the workspace with them.
    Verified {
        connection_id: i64,
        username: String,
        password: Zeroizing<String>,
    },
}

impl EventEmitter<CredentialPromptEvent> for CredentialPrompt {}

pub struct CredentialPrompt {
    connection_id: i64,
    connection_name: String,
    username: Entity<InputState>,
    password: Entity<InputState>,
    saving: bool,
    error: Option<String>,
}

impl CredentialPrompt {
    pub fn new(
        connection_id: i64,
        connection_name: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let username = cx.new(|cx| InputState::new(window, cx).placeholder("Username"));
        let password = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("••••••••")
                .masked(true)
        });
        Self {
            connection_id,
            connection_name: connection_name
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| "Database".into()),
            username,
            password,
            saving: false,
            error: None,
        }
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn is_saving(&self) -> bool {
        self.saving
    }

    pub fn set_credentials_for_test(
        &mut self,
        username: &str,
        password: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.username
            .update(cx, |s, cx| s.set_value(username.to_string(), window, cx));
        self.password
            .update(cx, |s, cx| s.set_value(password.to_string(), window, cx));
    }

    /// Verifies the entered credentials and, if the database accepts them, reports them upwards.
    pub fn connect(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let username = self.username.read(cx).value().to_string();
        let password = Zeroizing::new(self.password.read(cx).value().to_string());
        if username.is_empty() || password.is_empty() {
            self.error = Some("Both fields are required".into());
            cx.notify();
            return;
        }
        self.saving = true;
        self.error = None;
        loader::set(
            window,
            cx,
            Some(LoaderSpec::new(format!(
                "Connecting to {}...",
                self.connection_name
            ))),
        );
        let backend = cx.global::<Services>().backend.clone();
        let id = self.connection_id;
        let (u, p) = (username.clone(), password.to_string());
        let task = backend.call(move |s| async move {
            dbplus_core::ops::connection::verify_connection_manual(&s, id, u, p).await
        });
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.saving = false;
                loader::set(window, cx, None);
                match result {
                    Ok(()) => {
                        // The password is not kept: clear the field before handing it over.
                        this.password
                            .update(cx, |s, cx| s.set_value(String::new(), window, cx));
                        cx.emit(CredentialPromptEvent::Verified {
                            connection_id: this.connection_id,
                            username,
                            password,
                        });
                    }
                    Err(message) => {
                        this.error = Some(if message.is_empty() {
                            "Connection failed".into()
                        } else {
                            message
                        })
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn labelled_input(label: &'static str, glyph: AppIcon, state: &Entity<InputState>) -> Div {
    v_flex()
        .child(
            div()
                .mb(r(8.0))
                .text_size(r(12.8))
                .text_color(c("#cbd5e0"))
                .child(label),
        )
        .child(
            div()
                .relative()
                .child(
                    div()
                        .w_full()
                        .pl(r(40.0))
                        .pr(r(12.0))
                        .py(r(8.0))
                        .rounded(r(8.0))
                        .border_1()
                        .border_color(c("#4a5568"))
                        .bg(c("#2d3748"))
                        .text_color(c("#ffffff"))
                        .child(Input::new(state).appearance(false).bordered(false)),
                )
                .child(div().absolute().left(r(12.0)).top(r(12.0)).child(icon(
                    glyph,
                    16.0,
                    c("#718096"),
                ))),
        )
}

impl Render for CredentialPrompt {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .p(r(32.0))
            .bg(c("#1a1b1e"))
            .text_color(c("#e2e8f0"))
            .text_size(r(14.0))
            .child(
                v_flex()
                    .items_center()
                    .mb(r(32.0))
                    .child(div().mb(r(16.0)).child(icon(
                        AppIcon::RiShieldKeyholeLine,
                        48.0,
                        c("#fbbf24"),
                    )))
                    .child(
                        div()
                            .mb(r(8.0))
                            .text_size(r(20.0))
                            .font_weight(FontWeight::BOLD)
                            .child("Credentials Required"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(r(4.0))
                            .text_size(r(14.4))
                            .text_color(c("#a0aec0"))
                            .child("Enter credentials for")
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .child(self.connection_name.clone()),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .gap(r(20.0))
                    .child(labelled_input(
                        "Username",
                        AppIcon::RiUserLine,
                        &self.username,
                    ))
                    .child(labelled_input(
                        "Password",
                        AppIcon::RiLockPasswordLine,
                        &self.password,
                    ))
                    .children(self.error.clone().map(|e| {
                        div()
                            .text_size(r(13.6))
                            .text_color(c("#fc8181"))
                            .text_center()
                            .child(e)
                    }))
                    .child(
                        div()
                            .id("connect")
                            .mt(r(16.0))
                            .py(r(12.8))
                            .flex()
                            .justify_center()
                            .rounded(r(8.0))
                            .bg(c("#3182ce"))
                            .hover_fade(
                                crate::ui::hover_fade::TR_200,
                                crate::ui::easing::ease,
                                |h, d| crate::ui::hover_fade::bg_towards(d, c("#2b6cb0"), h),
                            )
                            .text_color(c("#ffffff"))
                            .font_weight(FontWeight::SEMIBOLD)
                            .when(self.saving, |el| el.opacity(0.7).cursor_not_allowed())
                            .when(!self.saving, |el| {
                                el.cursor_pointer().on_click(
                                    cx.listener(|this, _, window, cx| this.connect(window, cx)),
                                )
                            })
                            .child("Connect to Database"),
                    ),
            )
            .child(
                div()
                    .mt_auto()
                    .text_size(r(12.0))
                    .text_color(c("#718096"))
                    .text_center()
                    .child("Credentials entered here are not stored."),
            )
    }
}

/// Engines for which the prompt makes sense (everything but SQLite).
pub fn needs_prompt(engine: Engine) -> bool {
    engine != Engine::Sqlite
}
