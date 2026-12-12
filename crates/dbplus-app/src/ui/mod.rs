//! Shared look-and-feel helpers used by every window.

pub mod assets;
pub mod db_icon;
pub mod easing;
#[rustfmt::skip]
pub mod icon_names;
pub mod loader;
pub mod per_window;
pub mod refresh_spin;
pub mod spinner;
pub mod transition;

use gpui_kit::{rems, svg, Hsla, IntoElement, Rems, Styled as _};

use icon_names::AppIcon;

/// CSS pixels as rems. The React app is laid out in px against a 16 px root, and the window
/// rem size is `16 * zoom`, so sizing in `r(px)` makes every view scale with Ctrl +/-.
pub fn r(px: f32) -> Rems {
    rems(px / 16.0)
}

/// A glyph drawn at `size` CSS px in `color` (the React icons take their colour from `currentColor`).
pub fn icon(icon: AppIcon, size: f32, color: Hsla) -> impl IntoElement {
    svg()
        .path(icon.path())
        .size(r(size))
        .flex_none()
        .text_color(color)
}

#[cfg(test)]
mod tests {
    #[test]
    fn sixteen_px_is_one_rem() {
        assert_eq!(super::r(16.0), gpui_kit::rems(1.0));
        assert_eq!(super::r(8.0), gpui_kit::rems(0.5));
    }
}
