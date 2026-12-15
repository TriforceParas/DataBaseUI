//! The update-available window (port of `UpdateNotificationWindow.tsx`). The window owns the
//! presentation and its state machine; the updater itself (check, download, verify, install)
//! drives it through `set_ready`, `set_progress`, `set_installing`, `set_restarting` and
//! `set_error` in Phase 9, and listens for `UpdateEvent`.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::update_model::{note_lines, progress_label, NoteLine, Phase};
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::ui::icon_names::AppIcon;
use crate::ui::{icon, r};

pub const RELEASES_URL: &str = "https://github.com/TriforceParas/DataBaseUI/releases";

pub enum UpdateEvent {
    /// "Update and restart".
    Install,
    /// "Skip this version" (the version is saved in preferences by the window).
    Skipped(String),
    Later,
}

impl EventEmitter<UpdateEvent> for UpdateWindow {}

pub struct UpdateWindow {
    current: String,
    new: String,
    notes: Vec<NoteLine>,
    phase: Phase,
    progress: u8,
    error: String,
}

impl UpdateWindow {
    pub fn new(current: impl Into<String>, new: impl Into<String>) -> Self {
        Self {
            current: current.into(),
            new: new.into(),
            notes: Vec::new(),
            phase: Phase::Loading,
            progress: 0,
            error: String::new(),
        }
    }

    pub fn phase(&self) -> Phase {
        self.phase
    }

    pub fn set_ready(&mut self, current: &str, new: &str, body: &str, cx: &mut Context<Self>) {
        self.current = current.into();
        self.new = new.into();
        self.notes = note_lines(body);
        self.phase = Phase::Ready;
        cx.notify();
    }

    pub fn set_progress(&mut self, percent: u8, cx: &mut Context<Self>) {
        self.phase = Phase::Downloading;
        self.progress = percent.min(100);
        cx.notify();
    }

    pub fn set_installing(&mut self, cx: &mut Context<Self>) {
        self.progress = 100;
        self.phase = Phase::Installing;
        cx.notify();
    }

    pub fn set_restarting(&mut self, cx: &mut Context<Self>) {
        self.phase = Phase::Restarting;
        cx.notify();
    }

    pub fn set_error(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.error = message.into();
        self.phase = Phase::Error;
        cx.notify();
    }

    fn busy(&self) -> bool {
        matches!(
            self.phase,
            Phase::Downloading | Phase::Installing | Phase::Restarting
        )
    }

    fn start_install(&mut self, cx: &mut Context<Self>) {
        if self.phase == Phase::Ready {
            self.phase = Phase::Downloading;
            self.progress = 0;
            cx.emit(UpdateEvent::Install);
            cx.notify();
        }
    }

    fn skip(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.new.is_empty() {
            return;
        }
        let version = self.new.clone();
        let services = cx.global_mut::<crate::services::Services>();
        services.prefs.skipped_update_version = Some(version.clone());
        services.save_prefs();
        cx.emit(UpdateEvent::Skipped(version));
        window.remove_window();
    }
}

fn button(
    id: &'static str,
    label: &'static str,
    primary: bool,
    enabled: bool,
    t: &crate::theme::Tokens,
) -> Stateful<Div> {
    let (bg, fg, border) = if primary {
        (
            hsla(t.accent_primary),
            gpui_kit::white(),
            hsla(t.accent_primary),
        )
    } else {
        (
            hsla(t.bg_secondary),
            hsla(t.text_primary),
            hsla(t.border_color),
        )
    };
    div()
        .id(id)
        .h(r(32.0))
        .px(r(14.0))
        .flex()
        .items_center()
        .rounded(r(6.0))
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_color(fg)
        .text_size(r(13.44))
        .font_weight(FontWeight::SEMIBOLD)
        .when(!enabled, |el| el.opacity(0.5).cursor_not_allowed())
        .when(enabled, |el| el.cursor_pointer())
        .child(label)
}

impl Render for UpdateWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let accent = hsla(t.accent_primary);
        let busy = self.busy();
        let error = self.phase == Phase::Error;
        let muted = hsla(t.text_secondary);
        let notes: Vec<AnyElement> = self
            .notes
            .iter()
            .enumerate()
            .map(|(i, l)| {
                if l.heading {
                    div()
                        .mt(r(if i == 0 { 0.0 } else { 10.0 }))
                        .mb(r(4.0))
                        .text_size(r(14.4))
                        .font_weight(FontWeight::BOLD)
                        .child(l.text.clone())
                        .into_any_element()
                } else {
                    div().my(r(2.0)).child(l.text.clone()).into_any_element()
                }
            })
            .collect();
        v_flex()
            .size_full()
            .gap(r(14.0))
            .px(r(22.0))
            .py(r(20.0))
            .bg(hsla(t.bg_primary))
            .text_color(hsla(t.text_primary))
            .text_size(r(16.0))
            .child(
                h_flex()
                    .items_center()
                    .gap(r(12.0))
                    .child(
                        div()
                            .size(r(40.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(r(10.0))
                            .bg(hsla(t.accent_primary.with_alpha(0.14)))
                            .child(icon(AppIcon::RiDownloadCloud2Line, 22.0, accent)),
                    )
                    .child(
                        v_flex()
                            .child(div().text_size(r(16.8)).font_weight(FontWeight::SEMIBOLD).child("A new version of DB+ is available"))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(r(6.0))
                                    .mt(r(4.0))
                                    .font_family(crate::ui::fonts::code(cx))
                                    .text_size(r(12.8))
                                    .text_color(muted)
                                    .child(if self.current.is_empty() { "current".to_string() } else { self.current.clone() })
                                    .child(icon(AppIcon::RiArrowRightLine, 13.0, muted))
                                    .child(div().font_weight(FontWeight::BOLD).text_color(accent).child(if self.new.is_empty() { "new".to_string() } else { self.new.clone() })),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .id("notes")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px(r(14.0))
                    .py(r(10.0))
                    .text_size(r(13.6))
                    .line_height(relative(1.5))
                    .bg(hsla(t.bg_secondary))
                    .border_1()
                    .border_color(hsla(t.border_color))
                    .rounded(r(8.0))
                    .when(self.phase == Phase::Loading, |el| el.child(div().text_color(muted).child("Loading release notes…")))
                    .when(self.phase != Phase::Loading && self.notes.is_empty(), |el| {
                        el.child(div().text_color(muted).child("No release notes were published for this version."))
                    })
                    .children(notes),
            )
            .when(error, |el| {
                el.child(
                    div()
                        .px(r(10.0))
                        .py(r(8.0))
                        .text_size(r(13.12))
                        .bg(hsla(t.error.with_alpha(0.12)))
                        .border_1()
                        .border_color(hsla(t.error.mix(45.0, t.border_color)))
                        .rounded(r(6.0))
                        .child(format!("The update could not be installed: {}", self.error)),
                )
            })
            .when(cfg!(target_os = "linux") && !busy && !error, |el| {
                el.child(div().text_size(r(12.48)).text_color(muted).child(
                    "If you installed DB+ from a .deb or .rpm package, your system will ask for your password to install the update.",
                ))
            })
            .child(if let Some(label) = progress_label(self.phase, self.progress) {
                v_flex()
                    .w_full()
                    .gap(r(6.0))
                    .text_size(r(13.12))
                    .child(label)
                    .child(
                        div().h(r(6.0)).rounded(r(3.0)).overflow_hidden().bg(hsla(t.bg_tertiary)).child(
                            div().h_full().w(relative(self.progress as f32 / 100.0)).bg(accent),
                        ),
                    )
                    .into_any_element()
            } else {
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap(r(12.0))
                    .child(
                        h_flex()
                            .id("releases")
                            .items_center()
                            .gap(r(4.0))
                            .text_size(r(13.12))
                            .text_color(accent)
                            .cursor_pointer()
                            .on_click(|_, _, cx| cx.open_url(RELEASES_URL))
                            .child("All releases")
                            .child(icon(AppIcon::RiExternalLinkLine, 13.0, accent)),
                    )
                    .child(
                        h_flex()
                            .gap(r(8.0))
                            .child(
                                button("skip", "Skip this version", false, !self.new.is_empty(), &t)
                                    .when(!self.new.is_empty(), |b| b.on_click(cx.listener(|this, _, window, cx| this.skip(window, cx)))),
                            )
                            .child(button("later", "Later", false, true, &t).on_click(cx.listener(|_, _, window, cx| {
                                cx.emit(UpdateEvent::Later);
                                window.remove_window();
                            })))
                            .child(
                                button("install", if error { "Unavailable" } else { "Update and restart" }, true, self.phase == Phase::Ready, &t)
                                    .when(self.phase == Phase::Ready, |b| b.on_click(cx.listener(|this, _, _, cx| this.start_install(cx)))),
                            ),
                    )
                    .into_any_element()
            })
    }
}
