//! Small shared buttons of the workspace chrome (`iconBtn`, `outlineBtn`, vertical divider).

use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::*;

use crate::theme::gpui_theme::hsla;
use crate::theme::Tokens;
use crate::ui::icon_names::AppIcon;
use crate::ui::{icon, r};

pub(crate) fn tip(text: &'static str) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |window, cx| Tooltip::new(text).build(window, cx)
}

/// `.iconBtn`: 26 px square, 4 px radius, tertiary background on hover.
pub fn icon_button(
    t: &Tokens,
    id: impl Into<ElementId>,
    glyph: AppIcon,
    size: f32,
    tooltip: &'static str,
) -> Stateful<Div> {
    icon_button_with(t, id, icon(glyph, size, hsla(t.text_primary)), tooltip)
}

/// An icon button around any content (rotating refresh icon, custom glyphs).
pub fn icon_button_with(
    t: &Tokens,
    id: impl Into<ElementId>,
    content: impl IntoElement,
    tooltip: &'static str,
) -> Stateful<Div> {
    let hover = hsla(t.bg_tertiary);
    div()
        .id(id)
        .size(r(26.0))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(r(4.0))
        .text_color(hsla(t.text_primary))
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .hover(move |s| s.bg(hover))
        .tooltip(tip(tooltip))
        .child(content)
}

/// `.outlineBtn`: 28 px tall, 1 px border, 4 px radius.
pub fn outline_button(
    t: &Tokens,
    id: impl Into<ElementId>,
    tooltip: &'static str,
) -> Stateful<Div> {
    let hover = hsla(t.bg_tertiary);
    div()
        .id(id)
        .h(r(28.0))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .px(r(12.0))
        .rounded(r(4.0))
        .border_1()
        .border_color(hsla(t.border_color))
        .text_color(hsla(t.text_primary))
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .hover(move |s| s.bg(hover))
        .tooltip(tip(tooltip))
}

/// `.verticalDivider`: 1 × 20 px.
pub fn vertical_divider(t: &Tokens, margin_x: f32) -> Div {
    div()
        .w(px(1.0))
        .h(r(20.0))
        .flex_none()
        .mx(r(margin_x))
        .bg(hsla(t.border_color))
}
