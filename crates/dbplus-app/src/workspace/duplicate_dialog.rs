//! "Duplicate Table" (port of `DuplicateTableModal.tsx`): new name plus schema-only or everything.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::ui::hover_fade::HoverFadeExt as _;
use crate::ui::icon_names::AppIcon;
use crate::ui::{icon, r};

pub enum DuplicateEvent {
    Confirm { name: String, include_data: bool },
    Cancel,
}

impl EventEmitter<DuplicateEvent> for DuplicateDialog {}

pub struct DuplicateDialog {
    source: String,
    existing: Vec<String>,
    name: Entity<InputState>,
    include_data: bool,
    error: Option<String>,
}

/// The trimmed new name, or the message to show.
pub fn validate(name: &str, existing: &[String]) -> Result<Option<String>, String> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(None);
    }
    if existing.iter().any(|t| t == name) {
        return Err(format!("Table \"{name}\" already exists."));
    }
    Ok(Some(name.to_string()))
}

impl DuplicateDialog {
    pub fn new(
        source: &str,
        existing: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial = format!("{source}_copy");
        let name = cx.new(|cx| {
            let mut s = InputState::new(window, cx);
            s.set_value(initial, window, cx);
            s
        });
        cx.subscribe(&name, |this, _, event: &InputEvent, cx| match event {
            InputEvent::PressEnter { .. } => this.submit(cx),
            InputEvent::Change => {
                this.error = None;
                cx.notify();
            }
            _ => {}
        })
        .detach();
        name.update(cx, |s, cx| s.focus(window, cx));
        Self {
            source: source.to_string(),
            existing,
            name,
            include_data: true,
            error: None,
        }
    }

    pub fn set_name(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_string();
        self.name.update(cx, |s, cx| s.set_value(text, window, cx));
    }

    pub fn set_include_data(&mut self, include: bool, cx: &mut Context<Self>) {
        self.include_data = include;
        cx.notify();
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn submit(&mut self, cx: &mut Context<Self>) {
        let value = self.name.read(cx).value().to_string();
        match validate(&value, &self.existing) {
            Ok(Some(name)) => cx.emit(DuplicateEvent::Confirm {
                name,
                include_data: self.include_data,
            }),
            Ok(None) => {}
            Err(message) => {
                self.error = Some(message);
                cx.notify();
            }
        }
    }
}

impl Render for DuplicateDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let accent = hsla(t.accent_primary);
        let border = hsla(t.border_color);
        let label = |text: &'static str, mb: f32| {
            div()
                .mb(r(mb))
                .text_size(r(14.4))
                .text_color(hsla(t.text_secondary))
                .child(text)
        };
        let option = |id: &'static str, title: &'static str, hint: &'static str, on: bool| {
            h_flex()
                .id(id)
                .flex_1()
                .items_center()
                .gap(r(8.0))
                .px(r(16.0))
                .py(r(12.0))
                .rounded(r(6.0))
                .border_2()
                .border_color(if on { accent } else { border })
                .when(on, |el| el.bg(hsla(t.accent_primary.with_alpha(0.1))))
                .cursor_pointer()
                .child(
                    div()
                        .size(r(14.0))
                        .rounded_full()
                        .border_1()
                        .border_color(if on { accent } else { hsla(t.text_muted) })
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(on, |el| {
                            el.child(div().size(r(8.0)).rounded_full().bg(accent))
                        }),
                )
                .child(
                    v_flex()
                        .child(
                            div()
                                .text_size(r(14.4))
                                .font_weight(FontWeight::MEDIUM)
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(r(12.0))
                                .text_color(hsla(t.text_muted))
                                .child(hint),
                        ),
                )
        };
        v_flex()
            .id("duplicate-table")
            .w(r(480.0))
            .p(r(24.0))
            .rounded(r(8.0))
            .border_1()
            .border_color(border)
            .bg(hsla(t.bg_secondary))
            .text_color(hsla(t.text_primary))
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(DuplicateEvent::Cancel);
                }
            }))
            .child(
                h_flex()
                    .mb(r(24.0))
                    .items_center()
                    .justify_between()
                    .child(
                        h_flex()
                            .gap(r(10.0))
                            .items_center()
                            .child(icon(AppIcon::RiFileCopyLine, 24.0, accent))
                            .child(
                                div()
                                    .text_size(r(17.6))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Duplicate Table"),
                            ),
                    )
                    .child(
                        div()
                            .id("duplicate-close")
                            .p(r(4.0))
                            .rounded(r(4.0))
                            .cursor_pointer()
                            .child(icon(AppIcon::RiCloseLine, 18.0, hsla(t.text_secondary)))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(DuplicateEvent::Cancel))),
                    ),
            )
            .child(label("Source Table", 8.0))
            .child(
                div()
                    .mb(r(16.0))
                    .p(r(12.0))
                    .rounded(r(6.0))
                    .bg(hsla(t.bg_tertiary))
                    .font_family(crate::ui::fonts::code(cx))
                    .child(self.source.clone()),
            )
            .child(label("New Table Name", 8.0))
            .child(
                div()
                    .px(r(12.0))
                    .py(r(10.0))
                    .rounded(r(6.0))
                    .border_1()
                    .border_color(border)
                    .bg(hsla(t.bg_primary))
                    .child(Input::new(&self.name).appearance(false).bordered(false)),
            )
            .children(self.error.clone().map(|e| {
                div()
                    .mt(r(8.0))
                    .text_size(r(13.6))
                    .text_color(gpui_kit::rgb(0xef4444))
                    .child(format!("⚠️ {e}"))
            }))
            .child(div().mt(r(16.0)).child(label("Duplicate Options", 12.0)))
            .child(
                h_flex()
                    .gap(r(12.0))
                    .child(
                        option(
                            "dup-schema",
                            "Only Schema",
                            "Structure only, no data",
                            !self.include_data,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.set_include_data(false, cx))),
                    )
                    .child(
                        option(
                            "dup-all",
                            "Everything",
                            "Schema + all data",
                            self.include_data,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.set_include_data(true, cx))),
                    ),
            )
            .child(
                h_flex()
                    .mt(r(24.0))
                    .gap(r(12.0))
                    .justify_end()
                    .child(
                        div()
                            .id("dup-cancel")
                            .px(r(16.0))
                            .py(r(8.0))
                            .rounded(r(6.0))
                            .border_1()
                            .border_color(border)
                            .text_size(r(14.4))
                            .cursor_pointer()
                            .child("Cancel")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(DuplicateEvent::Cancel))),
                    )
                    .child(
                        div()
                            .id("dup-confirm")
                            .px(r(16.0))
                            .py(r(8.0))
                            .rounded(r(6.0))
                            .bg(accent)
                            .text_color(gpui_kit::white())
                            .text_size(r(14.4))
                            .font_weight(FontWeight::SEMIBOLD)
                            .cursor_pointer()
                            // TR-12: `.addButton` background 0.2 s.
                            .hover_fade(
                                crate::ui::hover_fade::TR_200,
                                crate::ui::easing::ease,
                                move |h, d| {
                                    crate::ui::hover_fade::bg_towards(d, hsla(t.accent_hover), h)
                                },
                            )
                            .child("Duplicate")
                            .on_click(cx.listener(|this, _, _, cx| this.submit(cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::validate;

    #[test]
    fn names_are_trimmed_required_and_unique() {
        let existing = vec!["users".to_string()];
        assert_eq!(validate("  ", &existing), Ok(None));
        assert_eq!(
            validate(" users_copy ", &existing),
            Ok(Some("users_copy".into()))
        );
        assert_eq!(
            validate("users", &existing),
            Err("Table \"users\" already exists.".into())
        );
    }
}
