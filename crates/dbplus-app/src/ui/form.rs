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

/// What a checkbox shows (`<input type="checkbox">`, with `indeterminate` for "some").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Check {
    Off,
    On,
    Mixed,
}

impl Check {
    pub fn from(on: bool) -> Self {
        if on {
            Check::On
        } else {
            Check::Off
        }
    }
}

/// NAT-01: every checkbox in the app (`accent-color: var(--accent-primary)`): a `size` px box
/// with a 3 px radius; checked or mixed fills with the accent and draws a white tick or dash.
pub fn native_checkbox(t: &Tokens, state: Check, size: f32) -> Div {
    let accent = hsla(t.accent_primary);
    let filled = state != Check::Off;
    div()
        .size(r(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(r(3.0))
        .border_1()
        .border_color(if filled {
            accent
        } else {
            hsla(t.text_secondary.mix(60.0, t.border_color))
        })
        .bg(if filled { accent } else { hsla(t.bg_primary) })
        .when(state == Check::On, |el| {
            el.child(
                svg()
                    .path("app-art/menu-check.svg")
                    .size(r(size * 0.75))
                    .text_color(gpui_kit::white()),
            )
        })
        .when(state == Check::Mixed, |el| {
            el.child(
                div()
                    .w(r(size * 0.57))
                    .h(r(2.0))
                    .rounded(r(1.0))
                    .bg(gpui_kit::white()),
            )
        })
}

/// The connection editor's 16 px checkbox.
pub fn checkbox_box(t: &Tokens, checked: bool) -> Div {
    native_checkbox(t, Check::from(checked), 16.0)
}
