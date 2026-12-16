//! The "Save query" modal (port of `SaveQueryModal.tsx`): a name field, Enter saves, Escape closes.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::ui::hover_fade::HoverFadeExt as _;
use crate::ui::icon_names::AppIcon;
use crate::ui::{icon, r};

pub enum SaveDialogEvent {
    Saved(String),
    Cancelled,
}

impl EventEmitter<SaveDialogEvent> for SaveDialog {}

pub struct SaveDialog {
    name: Entity<InputState>,
    error: Option<&'static str>,
}

/// The trimmed name, or the validation message.
pub fn validate(name: &str) -> Result<String, &'static str> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        Err("Name is required")
    } else {
        Ok(trimmed.to_string())
    }
}

impl SaveDialog {
    pub fn new(initial: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let value = initial.to_string();
        let name = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("My query");
            s.set_value(value, window, cx);
            s
        });
        cx.subscribe(&name, |this, _, event: &InputEvent, cx| match event {
            InputEvent::PressEnter { .. } => this.save(cx),
            InputEvent::Change => {
                this.error = None;
                cx.notify();
            }
            _ => {}
        })
        .detach();
        name.update(cx, |s, cx| s.focus(window, cx));
        Self { name, error: None }
    }

    pub fn set_name(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_string();
        self.name.update(cx, |s, cx| s.set_value(text, window, cx));
    }

    pub fn save(&mut self, cx: &mut Context<Self>) {
        let value = self.name.read(cx).value().to_string();
        match validate(&value) {
            Ok(name) => cx.emit(SaveDialogEvent::Saved(name)),
            Err(message) => {
                self.error = Some(message);
                cx.notify();
            }
        }
    }

    pub fn error(&self) -> Option<&'static str> {
        self.error
    }
}

impl Render for SaveDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let accent = hsla(t.accent_primary);
        let hover = hsla(t.accent_hover);
        let border = hsla(t.border_color);
        v_flex()
            .id("save-query")
            .w(r(400.0))
            .p(r(24.0))
            .rounded(r(8.0))
            .border_1()
            .border_color(border)
            .bg(hsla(t.bg_secondary))
            .text_color(hsla(t.text_primary))
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(SaveDialogEvent::Cancelled);
                }
            }))
            .child(
                h_flex()
                    .mb(r(24.0))
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(r(17.6))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Save query"),
                    )
                    .child(
                        div()
                            .id("save-close")
                            .p(r(4.0))
                            .rounded(r(4.0))
                            .cursor_pointer()
                            .hover_fade(
                                crate::ui::hover_fade::TR_200,
                                crate::ui::easing::ease,
                                move |h, d| {
                                    crate::ui::hover_fade::bg_towards(d, hsla(t.bg_tertiary), h)
                                },
                            )
                            .child(icon(AppIcon::RiCloseLine, 18.0, hsla(t.text_secondary)))
                            .on_click(
                                cx.listener(|_, _, _, cx| cx.emit(SaveDialogEvent::Cancelled)),
                            ),
                    ),
            )
            .child(
                div()
                    .mb(r(8.0))
                    .text_size(r(14.4))
                    .text_color(hsla(t.text_secondary))
                    .child("Name"),
            )
            .child(
                div()
                    .px(r(12.0))
                    .py(r(12.0))
                    .rounded(r(6.0))
                    .border_1()
                    .border_color(border)
                    .bg(hsla(t.bg_primary))
                    .text_size(r(16.0))
                    .child(Input::new(&self.name).appearance(false).bordered(false)),
            )
            .children(self.error.map(|e| {
                div()
                    .mt(r(8.0))
                    .text_size(r(13.6))
                    .text_color(gpui_kit::rgb(0xef4444))
                    .child(e)
            }))
            .child(
                h_flex()
                    .mt(r(24.0))
                    .gap(r(12.0))
                    .justify_end()
                    .child(
                        div()
                            .id("save-cancel")
                            .px(r(16.0))
                            .py(r(8.0))
                            .rounded(r(6.0))
                            .border_1()
                            .border_color(border)
                            .text_size(r(14.4))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(hsla(t.text_secondary))
                            .cursor_pointer()
                            .hover_fade(
                                crate::ui::hover_fade::TR_200,
                                crate::ui::easing::ease,
                                move |h, d| {
                                    let d = crate::ui::hover_fade::bg_towards(
                                        d,
                                        hsla(t.bg_tertiary),
                                        h,
                                    );
                                    crate::ui::hover_fade::border_towards(
                                        d,
                                        hsla(t.text_secondary),
                                        h,
                                    )
                                },
                            )
                            .child("Cancel")
                            .on_click(
                                cx.listener(|_, _, _, cx| cx.emit(SaveDialogEvent::Cancelled)),
                            ),
                    )
                    .child(
                        h_flex()
                            .id("save-confirm")
                            .items_center()
                            .gap(r(9.6))
                            .px(r(20.0))
                            .py(r(8.0))
                            .rounded(r(6.0))
                            .bg(accent)
                            .text_color(gpui_kit::white())
                            .text_size(r(14.4))
                            .font_weight(FontWeight::SEMIBOLD)
                            .cursor_pointer()
                            .hover_fade(
                                crate::ui::hover_fade::TR_200,
                                crate::ui::easing::ease,
                                move |h, d| crate::ui::hover_fade::bg_towards(d, hover, h),
                            )
                            .child(icon(AppIcon::RiSaveLine, 16.0, gpui_kit::white()))
                            .child("Save")
                            .on_click(cx.listener(|this, _, _, cx| this.save(cx))),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::validate;

    #[test]
    fn a_name_is_trimmed_and_required() {
        assert_eq!(
            validate("  Orders by day "),
            Ok("Orders by day".to_string())
        );
        assert_eq!(validate("   "), Err("Name is required"));
    }
}
