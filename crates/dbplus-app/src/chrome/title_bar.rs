//! The 44 px title bar of the workspace window (`.navBar` in `MainLayout.module.css`): content on
//! the left and centre, window controls flush right, and the whole bar drags the window.

use gpui_kit::component::h_flex;
use gpui_kit::*;

use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::ui::r;

pub const HEIGHT: f32 = 44.0;

/// Wraps `content` in the title bar chrome. `controls` is the `WindowControls` entity.
pub fn title_bar(
    content: impl IntoElement,
    controls: impl IntoElement,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let _ = window;
    let t = *cx.global::<AppTheme>().tokens();
    h_flex()
        .id("title-bar")
        .relative()
        .h(r(HEIGHT))
        .flex_shrink_0()
        .items_center()
        .justify_between()
        .gap(r(8.0))
        .pl(r(16.0))
        .bg(hsla(t.bg_secondary))
        .border_b_1()
        .border_color(hsla(t.border_color))
        .window_control_area(WindowControlArea::Drag)
        // The window manager takes over the pointer when a move starts, so a click would never
        // finish. Start the move only once the pointer is dragged with the button held; plain
        // presses stay clicks on the buttons.
        .on_mouse_down(MouseButton::Left, |event, window, _| {
            if event.click_count >= 2 {
                window.zoom_window();
            }
        })
        .on_mouse_move(|event, window, _| {
            if event.dragging() {
                window.start_window_move();
            }
        })
        .child(div().flex_1().min_w_0().overflow_hidden().child(content))
        .child(controls)
}
