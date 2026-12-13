//! "Run with relaxed limits?" (port of `RelaxedLimitsModal.tsx`): the one-run budget increase must
//! be acknowledged before it can be confirmed.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::ui::icon_names::AppIcon;
use crate::ui::{icon, r};

pub enum RelaxedEvent {
    Confirmed,
    Cancelled,
}

impl EventEmitter<RelaxedEvent> for RelaxedDialog {}

#[derive(Default)]
pub struct RelaxedDialog {
    acknowledged: bool,
}

impl RelaxedDialog {
    pub fn acknowledged(&self) -> bool {
        self.acknowledged
    }

    pub fn set_acknowledged(&mut self, value: bool, cx: &mut Context<Self>) {
        self.acknowledged = value;
        cx.notify();
    }

    /// Confirms only after the checkbox is ticked.
    pub fn confirm(&mut self, cx: &mut Context<Self>) {
        if self.acknowledged {
            cx.emit(RelaxedEvent::Confirmed);
        }
    }
}

impl Render for RelaxedDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let amber = gpui_kit::rgb(0xd97706);
        let border = hsla(t.border_color);
        let on = self.acknowledged;
        v_flex()
            .id("relaxed-limits")
            .w(r(440.0))
            .p(r(24.0))
            .rounded(r(8.0))
            .border_1()
            .border_color(border)
            .bg(hsla(t.bg_secondary))
            .text_color(hsla(t.text_primary))
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(RelaxedEvent::Cancelled);
                }
            }))
            .child(
                h_flex()
                    .mb(r(16.0))
                    .items_center()
                    .gap(r(10.0))
                    .child(icon(AppIcon::RiErrorWarningLine, 24.0, amber.into()))
                    .child(
                        div()
                            .text_size(r(17.6))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Run with relaxed limits?"),
                    ),
            )
            .child(
                div()
                    .mb(r(16.0))
                    .text_size(r(14.4))
                    .line_height(relative(1.55))
                    .text_color(hsla(t.text_secondary))
                    .child("This query can use significantly more database time and application memory. The relaxed budget applies only to this run and still has these hard limits:"),
            )
            .child(
                v_flex()
                    .mb(r(16.0))
                    .pl(r(22.0))
                    .gap(r(2.0))
                    .text_size(r(14.4))
                    .children(["15-minute timeout", "100,000 result rows", "100 MiB result size"].map(|line| {
                        h_flex().gap(r(8.0)).child("•").child(line)
                    })),
            )
            .child(
                h_flex()
                    .id("relaxed-ack")
                    .items_start()
                    .gap(r(10.4))
                    .p(r(12.0))
                    .rounded(r(4.0))
                    .border_1()
                    .border_color(border)
                    .text_size(r(13.76))
                    .cursor_pointer()
                    .child(
                        div()
                            .mt(px(2.0))
                            .size(r(14.0))
                            .flex_none()
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(r(3.0))
                            .border_1()
                            .border_color(if on { hsla(t.accent_primary) } else { border })
                            .when(on, |el| {
                                el.bg(hsla(t.accent_primary))
                                    .child(icon(AppIcon::RiCheckLine, 11.0, gpui_kit::white()))
                            }),
                    )
                    .child("I understand that this query may put additional load on the database and this application.")
                    .on_click(cx.listener(|this, _, _, cx| this.set_acknowledged(!this.acknowledged, cx))),
            )
            .child(
                h_flex()
                    .mt(r(24.0))
                    .gap(r(12.0))
                    .justify_end()
                    .child(
                        div()
                            .id("relaxed-cancel")
                            .h(r(36.0))
                            .px(r(16.0))
                            .flex()
                            .items_center()
                            .rounded(r(4.0))
                            .border_1()
                            .border_color(border)
                            .text_size(r(14.4))
                            .cursor_pointer()
                            .child("Cancel")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(RelaxedEvent::Cancelled))),
                    )
                    .child(
                        div()
                            .id("relaxed-confirm")
                            .h(r(36.0))
                            .px(r(16.0))
                            .flex()
                            .items_center()
                            .rounded(r(4.0))
                            .bg(amber)
                            .text_color(gpui_kit::white())
                            .text_size(r(14.4))
                            .font_weight(FontWeight::SEMIBOLD)
                            .opacity(if on { 1.0 } else { 0.45 })
                            .when(on, |el| el.cursor_pointer())
                            .when(!on, |el| el.cursor_not_allowed())
                            .child("Confirm and run")
                            .on_click(cx.listener(|this, _, _, cx| this.confirm(cx))),
                    ),
            )
    }
}
