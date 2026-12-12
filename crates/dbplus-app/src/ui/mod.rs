//! Shared look-and-feel helpers used by every window.

pub mod easing;

use gpui_kit::{rems, Rems};

/// CSS pixels as rems. The React app is laid out in px against a 16 px root, and the window
/// rem size is `16 * zoom`, so sizing in `r(px)` makes every view scale with Ctrl +/-.
pub fn r(px: f32) -> Rems {
    rems(px / 16.0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn sixteen_px_is_one_rem() {
        assert_eq!(super::r(16.0), gpui_kit::rems(1.0));
        assert_eq!(super::r(8.0), gpui_kit::rems(0.5));
    }
}
