//! Small form building blocks shared by the editor windows (the `.field`, `.input`, `.button`
//! rules of `ConnectionWindow.module.css`).

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::r;
use crate::theme::gpui_theme::hsla;
use crate::theme::Tokens;

/// A labelled field (`.field` + `.label`).
pub fn field(t: &Tokens, label: impl Into<SharedString>, content: impl IntoElement) -> Div {
    v_flex()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .mb(r(5.0))
                .text_size(r(12.8))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(hsla(t.text_secondary))
                .child(label.into()),
        )
        .child(content)
}

/// A single-line text input styled as `.input` (padding .68rem .75rem, tertiary background).
pub fn text_input(t: &Tokens, state: &Entity<InputState>, focused: bool) -> Div {
    div()
        .w_full()
        .px(r(12.0))
        .py(r(6.0))
        .rounded(r(6.0))
        .border_1()
        .border_color(hsla(if focused {
            t.accent_primary
        } else {
            t.border_color
        }))
        .bg(hsla(t.bg_tertiary))
        .text_color(hsla(t.text_primary))
        .text_size(r(14.0))
        .child(Input::new(state).appearance(false).bordered(false))
}

/// A plain button (`.button`): bordered, tertiary background.
pub fn button(t: &Tokens, id: impl Into<ElementId>, label: impl IntoElement) -> Stateful<Div> {
    let (border, hover) = (t.border_color, t.bg_secondary);
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(r(6.0))
        .px(r(12.0))
        .py(r(10.88))
        .rounded(r(6.0))
        .border_1()
        .border_color(hsla(border))
        .bg(hsla(t.bg_tertiary))
        .text_color(hsla(t.text_primary))
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(move |s| s.bg(hsla(hover)))
        .child(label)
}

/// A checkbox box: accent when checked, with a white tick.
pub fn checkbox_box(t: &Tokens, checked: bool) -> Div {
    div()
        .size(r(16.0))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(r(3.0))
        .border_1()
        .border_color(hsla(if checked {
            t.accent_primary
        } else {
            t.text_secondary
        }))
        .bg(hsla(if checked {
            t.accent_primary
        } else {
            t.bg_primary
        }))
        .when(checked, |el| {
            el.child(
                svg()
                    .path("app-art/menu-check.svg")
                    .size(r(12.0))
                    .text_color(gpui_kit::white()),
            )
        })
}
