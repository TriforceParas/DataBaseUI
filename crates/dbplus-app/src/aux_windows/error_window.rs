//! The error window (port of `ErrorWindow.tsx`): fixed light colours, red header, OK button.
//! In the Tauri build the message travelled through a store keyed by window label; here the
//! window is created with its title and message.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::*;

use crate::theme::gpui_theme::hsla;
use crate::theme::Color;
use crate::ui::icon_names::AppIcon;
use crate::ui::{icon, r};
use crate::windows::WindowKind;

fn c(hex: &str) -> Hsla {
    hsla(Color::parse(hex).expect("valid colour constant"))
}

pub struct ErrorWindow {
    title: SharedString,
    message: SharedString,
}

impl ErrorWindow {
    pub fn new(title: impl Into<SharedString>, message: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
        }
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn message(&self) -> &str {
        &self.message
    }
}

impl Render for ErrorWindow {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .size_full()
            .bg(c("#ffffff"))
            .text_color(c("#333333"))
            .text_size(r(14.0))
            .child(
                h_flex()
                    .items_center()
                    .gap(r(12.0))
                    .p(r(16.0))
                    .bg(c("#fee2e2"))
                    .border_b_1()
                    .border_color(c("#fecaca"))
                    .child(icon(AppIcon::RiErrorWarningLine, 48.0, c("#f56565")))
                    .child(
                        div()
                            .text_size(r(17.6))
                            .font_weight(FontWeight::BOLD)
                            .text_color(c("#991b1b"))
                            .child(self.title.clone()),
                    ),
            )
            .child(
                div()
                    .id("error-message")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p(r(24.0))
                    .child(
                        div()
                            .line_height(relative(1.5))
                            .text_size(r(15.2))
                            .child(self.message.clone()),
                    ),
            )
            .child(
                h_flex()
                    .justify_end()
                    .p(r(16.0))
                    .bg(c("#f9fafb"))
                    .border_t_1()
                    .border_color(c("#e5e7eb"))
                    .child(
                        div()
                            .id("error-ok")
                            .px(r(24.0))
                            .py(r(8.0))
                            .rounded(r(6.0))
                            .bg(c("#dc2626"))
                            .text_color(c("#ffffff"))
                            .text_size(r(14.4))
                            .font_weight(FontWeight::SEMIBOLD)
                            .cursor_pointer()
                            .child("OK")
                            .on_click(|_, window, _| window.remove_window()),
                    ),
            )
    }
}

/// Opens an error window (`openErrorWindow`). Always on top, as in the React build.
pub fn open_error_window(
    cx: &mut App,
    title: impl Into<SharedString>,
    message: impl Into<SharedString>,
) {
    let (title, message) = (title.into(), message.into());
    let options = WindowKind::Error.options(Some(title.as_ref()), cx);
    gpui_kit::open_window(options, cx, move |_, cx| {
        cx.new(|_| ErrorWindow::new(title, message))
    })
    .detach_and_log_err(cx);
}
