//! The Display section's live preview (port of `AppPreview.tsx`) and slider maths. The preview is
//! a static miniature of the workspace: it is laid out at `1/zoom` of a 1280×760 window and scaled
//! up, so it shows how much of the workspace really fits at the chosen scale. GPUI has no scale
//! transform, so every size is multiplied by `zoom × fit` instead.

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::gpui_theme::hsla;
use crate::theme::Tokens;
use crate::ui::icon_names::AppIcon;
use crate::ui::{icon, r};

pub const WINDOW_WIDTH: f32 = 1280.0;
pub const WINDOW_HEIGHT: f32 = 760.0;
const SLIDER_STEP: f64 = 0.05;

const TABLES: [&str; 8] = [
    "audit_log",
    "categories",
    "customers",
    "invoices",
    "order_items",
    "orders",
    "payments",
    "products",
];
const COLUMNS: [&str; 7] = [
    "id",
    "name",
    "email",
    "country",
    "plan",
    "created_at",
    "status",
];
const NAMES: [&str; 6] = [
    "Ada Lovelace",
    "Alan Turing",
    "Grace Hopper",
    "Edsger Dijkstra",
    "Barbara Liskov",
    "Ken Thompson",
];
const COUNTRIES: [&str; 6] = ["GB", "US", "NL", "IN", "DE", "JP"];
const PLANS: [&str; 3] = ["free", "pro", "team"];

/// The slider's value for a pointer `fraction` (0…1) along the track: snapped to 0.05 and clamped.
pub fn slider_value(fraction: f32, min: f64, max: f64) -> f64 {
    let raw = min + f64::from(fraction.clamp(0.0, 1.0)) * (max - min);
    let snapped = (raw / SLIDER_STEP).round() * SLIDER_STEP;
    (snapped.clamp(min, max) * 100.0).round() / 100.0
}

pub fn rows(count: usize) -> Vec<[String; 7]> {
    (0..count)
        .map(|i| {
            let name = NAMES[i % NAMES.len()];
            [
                (1001 + i).to_string(),
                name.to_string(),
                format!(
                    "{}{}@example.com",
                    name.split(' ').next().unwrap_or("").to_lowercase(),
                    i
                ),
                COUNTRIES[i % COUNTRIES.len()].to_string(),
                PLANS[(i * 7) % PLANS.len()].to_string(),
                format!("2026-0{}-1{} 09:{:02}", (i % 9) + 1, i % 10, (i * 13) % 60),
                if i % 5 == 3 { "inactive" } else { "active" }.to_string(),
            ]
        })
        .collect()
}

/// The miniature window for `zoom`, drawn `width` css px wide (the measured width of its box).
pub fn preview(t: &Tokens, zoom: f64, width: f32) -> AnyElement {
    let fit = (width / WINDOW_WIDTH).max(0.05);
    let k = zoom as f32 * fit;
    let s = move |v: f32| r(v * k);
    let border = hsla(t.border_color);
    let badge = format!("{}%", (zoom * 100.0).round() as i64);
    let title_bar = h_flex()
        .h(r(30.0))
        .px(r(12.0))
        .gap(r(10.0))
        .items_center()
        .relative()
        .bg(hsla(t.bg_secondary))
        .border_b_1()
        .border_color(border)
        .child(h_flex().gap(r(6.0)).children((0..3).map(|_| {
            div()
                .size(r(9.0))
                .rounded_full()
                .bg(hsla(t.bg_tertiary))
                .border_1()
                .border_color(border)
        })))
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .text_size(r(11.84))
                .text_color(hsla(t.text_secondary))
                .child("DB+ SQL Manager"),
        )
        .child(
            div()
                .ml_auto()
                .px(r(8.0))
                .py(r(1.0))
                .rounded_full()
                .bg(hsla(t.accent_primary.with_alpha(0.12)))
                .text_color(hsla(t.accent_primary))
                .text_size(r(11.2))
                .font_weight(FontWeight::SEMIBOLD)
                .child(badge),
        );

    let sidebar = v_flex()
        .w(s(275.0))
        .h_full()
        .overflow_hidden()
        .flex_none()
        .gap(s(2.0))
        .p(s(12.0))
        .bg(hsla(t.bg_secondary))
        .border_r_1()
        .border_color(border)
        .child(
            h_flex()
                .items_center()
                .gap(s(8.0))
                .px(s(10.0))
                .py(s(8.0))
                .mb(s(8.0))
                .rounded(s(6.0))
                .bg(hsla(t.bg_tertiary))
                .border_1()
                .border_color(border)
                .text_size(s(14.4))
                .font_weight(FontWeight::SEMIBOLD)
                .child(icon(
                    AppIcon::RiDatabase2Line,
                    16.0 * k,
                    hsla(t.text_primary),
                ))
                .child("app_production")
                .child(div().ml_auto().child(icon(
                    AppIcon::RiArrowDownSLine,
                    16.0 * k,
                    hsla(t.text_primary),
                ))),
        )
        .child(
            h_flex()
                .items_center()
                .gap(s(8.0))
                .px(s(10.0))
                .py(s(7.0))
                .mb(s(12.0))
                .rounded(s(6.0))
                .bg(hsla(t.input_bg))
                .border_1()
                .border_color(border)
                .text_size(s(13.6))
                .text_color(hsla(t.text_muted))
                .child(icon(AppIcon::RiSearchLine, 14.0 * k, hsla(t.text_muted)))
                .child("Search tables..."),
        )
        .child(
            div()
                .px(s(12.0))
                .pb(s(6.0))
                .text_size(s(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(hsla(t.text_secondary))
                .child(format!("TABLES · {}", TABLES.len())),
        )
        .children(TABLES.iter().map(|table| {
            let active = *table == "customers";
            h_flex()
                .items_center()
                .gap(s(8.0))
                .px(s(12.0))
                .py(s(6.0))
                .rounded(s(4.0))
                .text_size(s(14.4))
                .text_color(if active {
                    hsla(t.text_primary)
                } else {
                    hsla(t.text_secondary)
                })
                .when(active, |el| el.bg(hsla(t.bg_tertiary)))
                .child(icon(
                    AppIcon::RiTableLine,
                    15.0 * k,
                    if active {
                        hsla(t.accent_primary)
                    } else {
                        hsla(t.text_secondary)
                    },
                ))
                .child(*table)
        }));

    let tab = |label: &'static str, glyph: AppIcon, active: bool, close: bool| {
        h_flex()
            .h(s(32.0))
            .px(s(16.0))
            .gap(s(7.0))
            .items_center()
            .rounded_t(s(4.0))
            .border_1()
            .border_color(if active {
                border
            } else {
                gpui_kit::transparent_black()
            })
            .text_size(s(13.6))
            .text_color(if active {
                hsla(t.text_primary)
            } else {
                hsla(t.text_secondary)
            })
            .when(active, |el| el.bg(hsla(t.bg_tertiary)))
            .child(icon(glyph, 14.0 * k, hsla(t.text_secondary)))
            .child(label)
            .when(close, |el| {
                el.child(icon(AppIcon::RiCloseLine, 14.0 * k, hsla(t.text_secondary)))
            })
    };
    let tool = |label: &'static str, glyph: AppIcon, primary: bool| {
        let (fg, bg, bd) = if primary {
            (
                gpui_kit::white(),
                hsla(t.accent_primary),
                hsla(t.accent_primary),
            )
        } else {
            (hsla(t.text_primary), hsla(t.bg_secondary), border)
        };
        h_flex()
            .items_center()
            .gap(s(6.0))
            .px(s(10.0))
            .py(s(5.0))
            .rounded(s(5.0))
            .border_1()
            .border_color(bd)
            .bg(bg)
            .text_size(s(13.12))
            .text_color(fg)
            .child(icon(glyph, 15.0 * k, fg))
            .child(label)
    };
    let cell = |text: String, header: bool, muted: bool, selected: bool| {
        div()
            .w(s(150.0))
            .flex_none()
            .px(s(12.0))
            .py(s(7.0))
            .border_r_1()
            .border_b_1()
            .border_color(border)
            .whitespace_nowrap()
            .overflow_hidden()
            .text_size(s(if header { 13.12 } else { 14.4 }))
            .font_weight(if header {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            })
            .text_color(if header {
                hsla(t.text_secondary)
            } else if muted {
                hsla(t.text_muted)
            } else {
                hsla(t.text_primary)
            })
            .bg(if header {
                hsla(t.bg_secondary)
            } else if selected {
                hsla(t.accent_primary.with_alpha(0.12))
            } else {
                gpui_kit::transparent_black()
            })
            .child(text)
    };
    let grid = v_flex()
        .flex_1()
        .min_h_0()
        .overflow_hidden()
        .child(
            h_flex().children(
                COLUMNS
                    .iter()
                    .map(|c| cell(c.to_string(), true, false, false)),
            ),
        )
        .children(rows(40).into_iter().enumerate().map(|(i, row)| {
            h_flex().children(row.into_iter().map(move |v| {
                let muted = v == "inactive";
                cell(v, false, muted, i == 2)
            }))
        }));
    let main = v_flex()
        .flex_1()
        .h_full()
        .overflow_hidden()
        .min_w_0()
        .child(
            h_flex()
                .h(s(40.0))
                .px(s(8.0))
                .gap(s(2.0))
                .items_end()
                .border_b_1()
                .border_color(border)
                .child(tab("customers", AppIcon::RiTableLine, true, true))
                .child(tab("orders", AppIcon::RiTableLine, false, false))
                .child(tab("Query 1", AppIcon::RiCodeSSlashLine, false, false)),
        )
        .child(
            h_flex()
                .px(s(12.0))
                .py(s(8.0))
                .gap(s(8.0))
                .items_center()
                .bg(hsla(t.bg_tertiary))
                .border_b_1()
                .border_color(border)
                .child(tool("Add row", AppIcon::RiAddLine, true))
                .child(tool("Refresh", AppIcon::RiRefreshLine, false))
                .child(tool("Filter", AppIcon::RiFilter3Line, false))
                .child(
                    h_flex()
                        .ml_auto()
                        .items_center()
                        .gap(s(6.0))
                        .text_size(s(13.12))
                        .text_color(hsla(t.text_secondary))
                        .child(icon(
                            AppIcon::RiArrowLeftSLine,
                            16.0 * k,
                            hsla(t.text_secondary),
                        ))
                        .child("1–100 of 2,481")
                        .child(icon(
                            AppIcon::RiArrowRightSLine,
                            16.0 * k,
                            hsla(t.text_secondary),
                        )),
                ),
        )
        .child(grid);

    v_flex()
        .overflow_hidden()
        .rounded(r(10.0))
        .border_1()
        .border_color(border)
        .bg(hsla(t.bg_primary))
        .child(title_bar)
        .child(
            h_flex()
                .h(r(WINDOW_HEIGHT * fit))
                .overflow_hidden()
                .text_color(hsla(t.text_primary))
                .child(sidebar)
                .child(main),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::{rows, slider_value};

    #[test]
    fn the_slider_snaps_to_steps_and_stays_in_range() {
        assert_eq!(slider_value(0.0, 0.5, 2.0), 0.5);
        assert_eq!(slider_value(1.0, 0.5, 2.0), 2.0);
        assert_eq!(slider_value(2.0, 0.5, 2.0), 2.0);
        assert_eq!(slider_value(-1.0, 0.5, 2.0), 0.5);
        // One third of the way is 1.0 exactly.
        assert_eq!(slider_value(1.0 / 3.0, 0.5, 2.0), 1.0);
        assert_eq!(slider_value(0.34, 0.5, 2.0), 1.0);
    }

    #[test]
    fn sample_rows_follow_the_react_data() {
        let r = rows(40);
        assert_eq!(r[0][0], "1001");
        assert_eq!(r[0][2], "ada0@example.com");
        assert_eq!(r[3][6], "inactive");
        assert_eq!(r[1][4], "pro");
    }
}
