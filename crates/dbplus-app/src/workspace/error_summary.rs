//! "Change Application Errors" (port of `ErrorSummaryModal.tsx`): what failed and why, split into
//! foreign-key and general errors, with the MySQL-only retry that disables integrity checks.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::theme::Color;
use crate::ui::icon_names::AppIcon;
use crate::ui::{icon, r};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ErrorRow {
    pub description: String,
    pub error: String,
    pub foreign_key: bool,
}

pub enum ErrorSummaryEvent {
    Close,
    /// Retry the foreign-key failures (indices into the rows) with integrity checks disabled.
    RetryForeignKeys(Vec<usize>),
}

impl EventEmitter<ErrorSummaryEvent> for ErrorSummary {}

pub struct ErrorSummary {
    rows: Vec<ErrorRow>,
    /// Foreign-key bypass is only offered on MySQL.
    can_retry: bool,
}

impl ErrorSummary {
    pub fn new(rows: Vec<ErrorRow>, can_retry: bool) -> Self {
        Self { rows, can_retry }
    }

    /// Whether "Retry without FK checks" is offered (MySQL only).
    pub fn can_retry(&self) -> bool {
        self.can_retry
    }

    pub fn rows(&self) -> &[ErrorRow] {
        &self.rows
    }

    pub fn foreign_key_rows(&self) -> Vec<usize> {
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, r)| r.foreign_key)
            .map(|(i, _)| i)
            .collect()
    }
}

fn item(
    t: &crate::theme::Tokens,
    row: &ErrorRow,
    border: Color,
    code: SharedString,
) -> impl IntoElement {
    // No per-side border colour in GPUI: the 4 px accent is its own strip.
    h_flex()
        .mb(r(8.0))
        .rounded(r(4.0))
        .overflow_hidden()
        .bg(hsla(t.bg_primary))
        .border_1()
        .border_color(hsla(t.border_color))
        .child(div().w(r(4.0)).flex_none().self_stretch().bg(hsla(border)))
        .child(
            v_flex()
                .flex_1()
                .p(r(12.0))
                .child(
                    div()
                        .mb(r(4.0))
                        .text_size(r(14.4))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(hsla(t.text_primary))
                        .opacity(0.8)
                        .child(row.description.clone()),
                )
                .child(
                    div()
                        .mt(r(4.0))
                        .pt(r(4.0))
                        .border_t_1()
                        .border_color(hsla(t.border_color))
                        .font_family(code)
                        .text_size(r(12.8))
                        .text_color(hsla(t.text_secondary))
                        .child(row.error.clone()),
                ),
        )
}

impl Render for ErrorSummary {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let code = crate::ui::fonts::code(cx);
        let red = Color {
            r: 239,
            g: 68,
            b: 68,
            a: 255,
        };
        let amber = Color {
            r: 245,
            g: 158,
            b: 11,
            a: 255,
        };
        let fk: Vec<&ErrorRow> = self.rows.iter().filter(|r| r.foreign_key).collect();
        let other: Vec<&ErrorRow> = self.rows.iter().filter(|r| !r.foreign_key).collect();
        let count = self.rows.len();
        let heading = |color: Color, text: String| {
            h_flex()
                .mb(r(10.0))
                .items_center()
                .gap(r(8.0))
                .text_size(r(14.4))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(hsla(t.text_primary))
                .child(div().size(r(8.0)).rounded_full().bg(hsla(color)))
                .child(text)
        };
        v_flex()
            .id("error-summary")
            .w(r(600.0))
            .p(r(24.0))
            .rounded(r(8.0))
            .border_1()
            .border_color(hsla(t.border_color))
            .bg(hsla(t.bg_secondary))
            .text_color(hsla(t.text_primary))
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(ErrorSummaryEvent::Close);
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
                            .child("Change Application Errors"),
                    )
                    .child(
                        div()
                            .id("error-close")
                            .p(r(4.0))
                            .cursor_pointer()
                            .child(icon(AppIcon::RiCloseLine, 18.0, hsla(t.text_secondary)))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(ErrorSummaryEvent::Close))),
                    ),
            )
            .child(
                v_flex()
                    .id("error-body")
                    .gap(r(24.0))
                    .max_h(r(520.0))
                    .overflow_y_scroll()
                    .child(
                        h_flex()
                            .items_start()
                            .gap(r(12.0))
                            .p(r(12.0))
                            .rounded(r(6.0))
                            .bg(hsla(t.bg_tertiary))
                            .child(
                                div()
                                    .mt(r(2.0))
                                    .child(icon(AppIcon::RiErrorWarningLine, 20.0, hsla(red))),
                            )
                            .child(
                                v_flex()
                                    .child(
                                        div()
                                            .mb(r(4.0))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(format!(
                                                "{count} {} failed",
                                                if count == 1 { "change" } else { "changes" }
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(r(13.6))
                                            .text_color(hsla(t.text_secondary))
                                            .child("Some changes could not be applied to the database. Successful changes have been saved. Review the errors below."),
                                    ),
                            ),
                    )
                    .when(!fk.is_empty(), |el| {
                        el.child(
                            v_flex()
                                .child(heading(
                                    red,
                                    format!("Foreign Key Constraints ({})", fk.len()),
                                ))
                                .children(fk.iter().map(|row| item(&t, row, red, code.clone())))
                                .when(self.can_retry, |el| {
                                    el.child(
                                        h_flex()
                                            .id("retry-fk")
                                            .mt(r(12.0))
                                            .w_full()
                                            .h(r(28.0))
                                            .items_center()
                                            .justify_center()
                                            .gap(r(6.0))
                                            .rounded(r(6.0))
                                            .border_1()
                                            .border_color(hsla(red))
                                            .text_color(hsla(red))
                                            .text_size(r(12.8))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .cursor_pointer()
                                            .child(icon(AppIcon::RiRefreshLine, 16.0, hsla(red)))
                                            .child("Retry Selection with Integrity Checks Disabled")
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                let rows = this.foreign_key_rows();
                                                cx.emit(ErrorSummaryEvent::RetryForeignKeys(rows));
                                            })),
                                    )
                                }),
                        )
                    })
                    .when(!other.is_empty(), |el| {
                        el.child(
                            v_flex()
                                .child(heading(
                                    amber,
                                    format!("General Errors ({})", other.len()),
                                ))
                                .children(other.iter().map(|row| item(&t, row, amber, code.clone()))),
                        )
                    }),
            )
            .child(
                h_flex()
                    .mt(r(24.0))
                    .pt(r(16.0))
                    .border_t_1()
                    .border_color(hsla(t.border_color))
                    .child(
                        div()
                            .id("error-close-button")
                            .ml_auto()
                            .h(r(28.0))
                            .px(r(10.0))
                            .flex()
                            .items_center()
                            .rounded(r(6.0))
                            .border_1()
                            .border_color(hsla(t.border_color))
                            .bg(hsla(t.bg_primary))
                            .text_size(r(12.8))
                            .font_weight(FontWeight::MEDIUM)
                            .cursor_pointer()
                            .child("Close")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(ErrorSummaryEvent::Close))),
                    ),
            )
    }
}
