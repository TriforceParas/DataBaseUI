//! The changelog side panel (port of `layout/ChangelogSidebar.tsx`): pending changes grouped by
//! table in a Visual or SQL view, with per-entry select and undo, and Confirm / Discard.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::changelog_model::{action_label, selected_by_tab, Group, Item, Kind};
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::theme::Color;
use crate::ui::hover_fade::HoverFadeExt as _;
use crate::ui::icon_names::AppIcon;
use crate::ui::transition::Transition;
use crate::ui::{easing, icon, r};

pub const WIDTH: f32 = 400.0;

pub enum ChangelogEvent {
    Close,
    Confirm,
    Discard,
    ConfirmSelected(Vec<(String, Vec<usize>)>),
    DiscardSelected(Vec<(String, Vec<usize>)>),
    Revert(String, usize),
    Navigate(String, usize),
    CancelOperation,
}

impl EventEmitter<ChangelogEvent> for Changelog {}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Visual,
    Sql,
}

pub struct Changelog {
    groups: Vec<Group>,
    mode: Mode,
    selected: BTreeSet<(String, usize)>,
    open: bool,
    width: Transition,
    /// Handing over to the other right-hand panel: stays fully shown until then, then vanishes.
    hold_until: Option<Instant>,
    busy: bool,
}

impl Default for Changelog {
    fn default() -> Self {
        Self::new()
    }
}

impl Changelog {
    pub fn new() -> Self {
        Self {
            groups: Vec::new(),
            mode: Mode::Visual,
            selected: BTreeSet::new(),
            open: false,
            width: Transition::new(Duration::from_millis(300), easing::ease, 0.0),
            hold_until: None,
            busy: false,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// How far the panel is open (0 to 1), for the stacking container.
    pub fn level(&self, now: Instant) -> f32 {
        self.width.level(now)
    }

    /// Closes for a hand-over: the panel keeps its full width while the other one slides over it,
    /// and disappears once `delay` has passed (when the other has stopped animating).
    pub fn close_after(&mut self, delay: Duration, cx: &mut Context<Self>) {
        if !self.open {
            return;
        }
        self.open = false;
        self.hold_until = Some(Instant::now() + delay);
        cx.notify();
    }

    pub fn set_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.open = open;
        self.hold_until = None;
        self.width
            .set_target(if open { 1.0 } else { 0.0 }, Instant::now());
        cx.notify();
    }

    /// New pending changes; the selection is cleared, as in React.
    pub fn set_groups(&mut self, groups: Vec<Group>, cx: &mut Context<Self>) {
        self.groups = groups;
        self.selected.clear();
        cx.notify();
    }

    /// An apply or preview is running ("Cancel active operation" shows; confirm/discard disable).
    pub fn set_busy(&mut self, busy: bool, cx: &mut Context<Self>) {
        self.busy = busy;
        cx.notify();
    }

    pub fn total(&self) -> usize {
        self.groups.iter().map(|g| g.items.len()).sum()
    }

    pub fn selected_count(&self) -> usize {
        self.selected.len()
    }

    pub fn toggle(&mut self, tab: &str, index: usize, cx: &mut Context<Self>) {
        let key = (tab.to_string(), index);
        if !self.selected.remove(&key) {
            self.selected.insert(key);
        }
        cx.notify();
    }

    pub fn show_sql(&mut self, sql: bool, cx: &mut Context<Self>) {
        self.mode = if sql { Mode::Sql } else { Mode::Visual };
        cx.notify();
    }

    /// Confirm or discard: the selection when there is one, otherwise everything.
    pub fn confirm(&mut self, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            cx.emit(ChangelogEvent::Confirm);
        } else {
            let picked = selected_by_tab(&self.selected);
            self.selected.clear();
            cx.emit(ChangelogEvent::ConfirmSelected(picked));
        }
    }

    pub fn discard(&mut self, cx: &mut Context<Self>) {
        if self.selected.is_empty() {
            cx.emit(ChangelogEvent::Discard);
        } else {
            let picked = selected_by_tab(&self.selected);
            self.selected.clear();
            cx.emit(ChangelogEvent::DiscardSelected(picked));
        }
    }
}

fn kind_color(kind: Kind) -> (Color, Color) {
    match kind {
        Kind::Update => (
            Color {
                r: 245,
                g: 158,
                b: 11,
                a: 255,
            },
            Color {
                r: 245,
                g: 158,
                b: 11,
                a: 51,
            },
        ),
        Kind::Insert | Kind::AddColumn => (
            Color {
                r: 34,
                g: 197,
                b: 94,
                a: 255,
            },
            Color {
                r: 34,
                g: 197,
                b: 94,
                a: 51,
            },
        ),
        Kind::Delete | Kind::DropColumn => (
            Color {
                r: 255,
                g: 77,
                b: 77,
                a: 255,
            },
            Color {
                r: 255,
                g: 77,
                b: 77,
                a: 51,
            },
        ),
    }
}

impl Render for Changelog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let now = Instant::now();
        if self.width.is_animating(now) {
            window.request_animation_frame();
        }
        if let Some(until) = self.hold_until {
            if now >= until {
                self.hold_until = None;
                self.width = Transition::new(Duration::from_millis(300), easing::ease, 0.0);
            } else {
                window.request_animation_frame();
            }
        }
        let level = self.width.level(now);
        let shown = level > 0.0;
        let total = self.total();
        let picked = self.selected.len();
        let busy = self.busy;
        let mono = crate::ui::fonts::code(cx);

        let toggle_btn = |id: &'static str, label: &'static str, active: bool, sql: bool| {
            div()
                .id(id)
                .px(r(8.0))
                .py(r(2.0))
                .rounded(r(2.0))
                .text_size(r(12.0))
                .text_color(hsla(t.text_primary))
                .cursor_pointer()
                .when(active, |el| {
                    el.bg(hsla(t.bg_primary)).shadow(vec![BoxShadow {
                        color: hsla(Color {
                            r: 0,
                            g: 0,
                            b: 0,
                            a: 26,
                        }),
                        offset: point(px(0.0), px(1.0)),
                        blur_radius: px(2.0),
                        spread_radius: px(0.0),
                        inset: false,
                    }])
                })
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| this.show_sql(sql, cx)))
        };

        let header = h_flex()
            .h(r(40.0))
            .flex_none()
            .px(r(16.0))
            .items_center()
            .border_b_1()
            .border_color(hsla(t.border_color))
            .child(
                h_flex()
                    .p(r(2.0))
                    .rounded(r(4.0))
                    .bg(hsla(t.bg_tertiary))
                    .child(toggle_btn(
                        "mode-visual",
                        "Visual",
                        self.mode == Mode::Visual,
                        false,
                    ))
                    .child(toggle_btn("mode-sql", "SQL", self.mode == Mode::Sql, true)),
            );

        let body: AnyElement = if total == 0 {
            div()
                .mt(r(32.0))
                .text_center()
                .italic()
                .text_size(r(14.4))
                .text_color(hsla(t.text_secondary))
                .child("No pending changes")
                .into_any_element()
        } else if self.mode == Mode::Visual {
            v_flex()
                .children(self.groups.iter().flat_map(|group| {
                    group
                        .items
                        .iter()
                        .map(|item| self.card(group, item, &t, cx))
                        .collect::<Vec<_>>()
                }))
                .into_any_element()
        } else {
            v_flex()
                .p(r(8.0))
                .font_family(mono.clone())
                .text_size(r(13.6))
                .text_color(hsla(t.text_secondary))
                .child(
                    div()
                        .mb(r(16.0))
                        .italic()
                        .text_color(hsla(t.accent_primary))
                        .child("-- Generated SQL Preview"),
                )
                .children(
                    self.groups
                        .iter()
                        .flat_map(|g| g.items.iter().map(|i| i.sql.clone()))
                        .map(|sql| div().mb(r(12.0)).child(sql)),
                )
                .into_any_element()
        };

        let danger = Color {
            r: 255,
            g: 77,
            b: 77,
            a: 255,
        };
        let disabled = total == 0 || busy;
        let footer = h_flex()
            .flex_none()
            .p(r(12.0))
            .gap(r(8.0))
            .bg(hsla(t.bg_secondary))
            .border_t_1()
            .border_color(hsla(t.border_color))
            .when(busy, |el| {
                el.child(
                    div()
                        .id("cancel-operation")
                        .flex_1()
                        .h(r(28.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(r(6.0))
                        .border_1()
                        .border_color(hsla(t.border_color))
                        .bg(hsla(t.bg_primary))
                        .text_size(r(12.8))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(hsla(Color {
                            r: 245,
                            g: 158,
                            b: 11,
                            a: 255,
                        }))
                        .cursor_pointer()
                        .child("Cancel active operation")
                        .on_click(
                            cx.listener(|_, _, _, cx| cx.emit(ChangelogEvent::CancelOperation)),
                        ),
                )
            })
            .child(
                div()
                    .id("discard")
                    .flex_1()
                    .h(r(28.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(r(6.0))
                    .rounded(r(6.0))
                    .border_1()
                    .border_color(hsla(t.border_color))
                    .bg(hsla(t.bg_primary))
                    .text_size(r(12.8))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(hsla(danger))
                    .when(disabled, |el| el.opacity(0.5))
                    .when(!disabled, |el| el.cursor_pointer())
                    .child(icon(AppIcon::RiDeleteBinLine, 14.0, hsla(danger)))
                    .child(action_label("Discard", picked))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !disabled {
                            this.discard(cx);
                        }
                    })),
            )
            .child(
                div()
                    .id("confirm")
                    .flex_1()
                    .h(r(28.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(r(6.0))
                    .rounded(r(6.0))
                    .border_1()
                    .text_size(r(12.8))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(gpui_kit::white())
                    .when(disabled, |el| {
                        el.opacity(0.5)
                            .bg(hsla(t.text_muted))
                            .border_color(hsla(t.text_muted))
                    })
                    .when(!disabled, |el| {
                        let hover = hsla(t.accent_hover);
                        el.cursor_pointer()
                            .bg(hsla(t.accent_primary))
                            .border_color(hsla(t.accent_primary))
                            .hover(move |s| s.bg(hover).border_color(hover))
                    })
                    .child(icon(AppIcon::RiCheckLine, 14.0, gpui_kit::white()))
                    .child(action_label("Confirm", picked))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !disabled {
                            this.confirm(cx);
                        }
                    })),
            );

        div()
            .h_full()
            .w(r(WIDTH * level))
            .flex_none()
            .overflow_hidden()
            .bg(hsla(t.bg_secondary))
            .when(shown, |el| {
                el.border_l_1().border_color(hsla(t.border_color))
            })
            .child(
                v_flex()
                    .w(r(WIDTH))
                    .h_full()
                    .child(header)
                    .child(
                        div()
                            .id("changelog-body")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .p(r(16.0))
                            .bg(hsla(t.bg_primary))
                            .child(body),
                    )
                    .child(footer),
            )
    }
}

impl Changelog {
    fn card(
        &self,
        group: &Group,
        item: &Item,
        t: &crate::theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *t;
        let (fg, bg) = kind_color(item.kind);
        let key = (group.tab_id.clone(), item.index);
        let selected = self.selected.contains(&key);
        let (tab, index, row) = (group.tab_id.clone(), item.index, item.row);
        let schema = item.kind.is_schema();
        let (tab_toggle, tab_revert) = (tab.clone(), tab.clone());
        let line = |sign: &'static str, color: Color, text: String| {
            h_flex()
                .items_center()
                .font_family(crate::ui::fonts::code(cx))
                .text_size(r(13.6))
                .text_color(hsla(color))
                .child(div().w(r(10.0)).mr(r(8.0)).opacity(0.6).child(sign))
                .child(div().child(text))
        };
        let green = Color {
            r: 52,
            g: 211,
            b: 153,
            a: 255,
        };
        let red = Color {
            r: 255,
            g: 107,
            b: 107,
            a: 255,
        };
        let detail = match item.kind {
            Kind::Insert => v_flex().child(line("+", green, "New Row".into())),
            Kind::Delete => v_flex().child(line("-", red, "Deleted Row".into())),
            Kind::AddColumn | Kind::DropColumn => v_flex().child(
                div()
                    .italic()
                    .text_size(r(12.0))
                    .text_color(hsla(t.text_secondary))
                    .child(if item.kind == Kind::AddColumn {
                        "New Column"
                    } else {
                        "Drop Column"
                    }),
            ),
            Kind::Update => v_flex()
                .child(
                    div()
                        .mb(r(4.0))
                        .child(line("-", red, item.old.clone().unwrap_or_default())),
                )
                .child(line("+", green, item.new.clone().unwrap_or_default())),
        };
        div()
            .id(SharedString::from(format!(
                "change-{}-{}",
                group.tab_id, item.index
            )))
            .mb(r(12.0))
            .p(r(12.0))
            .rounded(r(6.0))
            .border_1()
            .border_color(hsla(t.border_color))
            .bg(hsla(t.bg_secondary))
            .cursor_pointer()
            // TR-13: entries fade to the tertiary background over 0.2 s.
            .hover_fade(
                crate::ui::hover_fade::TR_200,
                crate::ui::easing::ease,
                move |h, d| crate::ui::hover_fade::bg_towards(d, hsla(t.bg_tertiary), h),
            )
            .child(
                h_flex()
                    .mb(r(8.0))
                    .items_center()
                    .justify_between()
                    .text_size(r(12.8))
                    .text_color(hsla(t.text_secondary))
                    .child(
                        h_flex()
                            .items_center()
                            .child(
                                div()
                                    .id(SharedString::from(format!(
                                        "pick-{}-{}",
                                        group.tab_id, item.index
                                    )))
                                    .mr(r(8.0))
                                    .cursor_pointer()
                                    .child(icon(
                                        if selected {
                                            AppIcon::RiCheckboxLine
                                        } else {
                                            AppIcon::RiCheckboxBlankLine
                                        },
                                        16.0,
                                        if selected {
                                            hsla(t.accent_primary)
                                        } else {
                                            hsla(t.text_secondary)
                                        },
                                    ))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.toggle(&tab_toggle, index, cx);
                                    })),
                            )
                            .child(
                                div()
                                    .mr(r(8.0))
                                    .size(r(18.0))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(r(3.0))
                                    .bg(hsla(bg))
                                    .text_color(hsla(fg))
                                    .text_size(r(10.4))
                                    .font_weight(FontWeight::BOLD)
                                    .child(item.kind.badge()),
                            )
                            .child(
                                div()
                                    .font_family(crate::ui::fonts::code(cx))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(group.table.clone()),
                            )
                            .when(!item.kind.is_schema(), |el| {
                                el.child(
                                    div()
                                        .ml(r(8.0))
                                        .opacity(0.7)
                                        .child(format!("Row {}", item.row + 1)),
                                )
                                .when_some(
                                    item.column.clone(),
                                    |el, column| {
                                        el.child(
                                            div()
                                                .ml(r(8.0))
                                                .opacity(0.7)
                                                .italic()
                                                .child(format!("({column})")),
                                        )
                                    },
                                )
                            })
                            .when(item.kind.is_schema(), |el| {
                                el.child(div().ml(r(8.0)).opacity(0.7).child(format!(
                                    "Column: {}",
                                    item.column.clone().unwrap_or_default()
                                )))
                            }),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!(
                                "undo-{}-{}",
                                group.tab_id, item.index
                            )))
                            .opacity(0.6)
                            .cursor_pointer()
                            .child(icon(
                                AppIcon::RiArrowGoBackLine,
                                14.0,
                                hsla(t.text_secondary),
                            ))
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.stop_propagation();
                                cx.emit(ChangelogEvent::Revert(tab_revert.clone(), index));
                            })),
                    ),
            )
            .child(div().text_size(r(13.6)).child(detail))
            .on_click(cx.listener(move |_, _, _, cx| {
                if !schema {
                    cx.emit(ChangelogEvent::Navigate(tab.clone(), row));
                }
            }))
            .into_any_element()
    }
}
