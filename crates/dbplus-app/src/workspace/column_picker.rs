//! Show / hide columns of a table tab: an icon button with a red count of hidden columns and a
//! popup with a search field (focused on open) and a checkbox per column. GPUI-only feature.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::ui::icon_names::AppIcon;
use crate::ui::{icon, r};

/// The columns whose name contains `query`, ignoring case, in table order.
pub fn matching<'a>(columns: &'a [String], query: &str) -> Vec<&'a String> {
    let query = query.trim().to_lowercase();
    columns
        .iter()
        .filter(|c| query.is_empty() || c.to_lowercase().contains(&query))
        .collect()
}

/// How many of `columns` are hidden (names saved for columns that no longer exist don't count).
pub fn hidden_count(columns: &[String], hidden: &[String]) -> usize {
    columns.iter().filter(|c| hidden.contains(c)).count()
}

/// The new hidden list after flipping `column`.
pub fn toggled(hidden: &[String], column: &str) -> Vec<String> {
    if hidden.iter().any(|c| c == column) {
        hidden.iter().filter(|c| *c != column).cloned().collect()
    } else {
        let mut next = hidden.to_vec();
        next.push(column.to_string());
        next
    }
}

/// The user changed which columns are hidden.
pub struct HiddenColumnsChanged(pub Vec<String>);

impl EventEmitter<HiddenColumnsChanged> for ColumnPicker {}

pub struct ColumnPicker {
    columns: Vec<String>,
    hidden: Vec<String>,
    open: bool,
    search: Entity<InputState>,
    focus: FocusHandle,
    trigger_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// Drop-down / fold-up animation of the panel.
    presence: crate::ui::presence::Presence,
    _subscription: Subscription,
}

impl ColumnPicker {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search columns..."));
        let subscription = cx.subscribe(&search, |_, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.notify();
            }
        });
        Self {
            columns: Vec::new(),
            hidden: Vec::new(),
            open: false,
            search,
            focus: cx.focus_handle(),
            trigger_bounds: Rc::new(Cell::new(Bounds::default())),
            presence: crate::ui::presence::Presence::new(crate::ui::presence::DROPDOWN),
            _subscription: subscription,
        }
    }

    pub fn set_columns(&mut self, columns: Vec<String>, cx: &mut Context<Self>) {
        self.columns = columns;
        cx.notify();
    }

    pub fn set_hidden(&mut self, hidden: Vec<String>, cx: &mut Context<Self>) {
        self.hidden = hidden;
        cx.notify();
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = true;
        self.presence
            .show(cx.background_executor().now(), cx.reduce_motion());
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        // Typing goes straight into the search field.
        self.search.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.open = false;
        self.presence
            .hide(cx.background_executor().now(), cx.reduce_motion());
        cx.notify();
    }

    pub fn search_text(&self, cx: &App) -> String {
        self.search.read(cx).value().to_string()
    }

    pub fn toggle(&mut self, column: &str, cx: &mut Context<Self>) {
        self.hidden = toggled(&self.hidden, column);
        cx.emit(HiddenColumnsChanged(self.hidden.clone()));
        cx.notify();
    }

    fn show_all(&mut self, cx: &mut Context<Self>) {
        let hidden: Vec<String> = self
            .hidden
            .iter()
            .filter(|c| !self.columns.contains(c))
            .cloned()
            .collect();
        if hidden != self.hidden {
            self.hidden = hidden;
            cx.emit(HiddenColumnsChanged(self.hidden.clone()));
        }
        cx.notify();
    }
}

impl Render for ColumnPicker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let count = hidden_count(&self.columns, &self.hidden);
        let bounds = self.trigger_bounds.clone();
        let red = hsla(crate::theme::palette::DANGER);
        let border = if self.open {
            hsla(t.accent_primary)
        } else {
            hsla(t.border_color)
        };
        // The badge is a sibling of the bordered button, not its child: GPUI paints a box's
        // border over its children, which would draw the button edge across the badge.
        let trigger = div()
            .id("columns-trigger")
            .group("columns-trigger")
            .relative()
            .flex_none()
            .cursor_pointer()
            .tooltip(crate::ui::buttons::tip("Show / hide columns"))
            .child(
                div()
                    .size(r(28.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(r(6.0))
                    .border_1()
                    .border_color(border)
                    .bg(hsla(t.bg_primary))
                    .group_hover("columns-trigger", move |s| {
                        s.border_color(hsla(t.accent_primary.mix(55.0, t.border_color)))
                    })
                    .child(
                        svg()
                            .path("app-art/columns.svg")
                            .size(r(16.0))
                            .text_color(hsla(t.text_primary)),
                    ),
            )
            .when(count > 0, |el| {
                el.child(
                    // A small count on the corner, ringed in the toolbar colour.
                    div()
                        .absolute()
                        .top(r(-5.0))
                        .right(r(-5.0))
                        .min_w(r(15.0))
                        .h(r(15.0))
                        .px(r(3.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded_full()
                        .border_2()
                        .border_color(hsla(t.bg_tertiary))
                        .bg(red)
                        .text_color(gpui_kit::white())
                        .text_size(r(9.0))
                        .line_height(r(9.0))
                        .font_weight(FontWeight::BOLD)
                        .child(count.to_string()),
                )
            })
            .on_click(cx.listener(|this, _, window, cx| {
                cx.stop_propagation();
                if this.open {
                    this.close(cx);
                } else {
                    this.open(window, cx);
                }
            }))
            .child(
                canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            );

        let now = cx.background_executor().now();
        self.presence.keep_animating(now, window);
        let level = self.presence.level(now);
        let panel = self.presence.is_visible(now).then(|| {
            let query = self.search_text(cx);
            let shown: Vec<String> = matching(&self.columns, &query)
                .into_iter()
                .cloned()
                .collect();
            let trigger_bounds = self.trigger_bounds.clone();
            let rows: Vec<AnyElement> = if shown.is_empty() {
                vec![div()
                    .px(r(10.0))
                    .py(r(6.0))
                    .text_size(r(12.8))
                    .italic()
                    .text_color(hsla(t.text_muted))
                    .child("No matching columns")
                    .into_any_element()]
            } else {
                shown
                    .iter()
                    .enumerate()
                    .map(|(i, name)| {
                        let visible = !self.hidden.contains(name);
                        let column = name.clone();
                        h_flex()
                            .id(("column-option", i))
                            .w_full()
                            .gap(r(8.0))
                            .px(r(8.0))
                            .py(r(6.0))
                            .rounded(r(5.0))
                            .cursor_pointer()
                            .hover(move |s| s.bg(hsla(t.bg_tertiary)))
                            .text_color(if visible {
                                hsla(t.text_primary)
                            } else {
                                hsla(t.text_muted)
                            })
                            .child(crate::workspace::grid::view::checkbox(&t, visible, false))
                            .child(
                                div()
                                    .flex_1()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(name.clone()),
                            )
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.toggle(&column, cx);
                            }))
                            .into_any_element()
                    })
                    .collect()
            };
            let panel = v_flex()
                .id("columns-menu")
                .track_focus(&self.focus)
                .absolute()
                .top(relative(1.0))
                .mt(r(4.0 - crate::ui::presence::drop_shift(level)))
                .opacity(level)
                .right_0()
                .w(r(240.0))
                .p(r(4.0))
                .gap(r(4.0))
                .text_size(r(13.44))
                .text_color(hsla(t.text_primary))
                .bg(hsla(t.bg_secondary))
                .border_1()
                .border_color(hsla(t.border_color))
                .rounded(r(8.0))
                .shadow(vec![BoxShadow {
                    color: gpui_kit::black().opacity(0.25),
                    offset: point(px(0.), px(10.)),
                    blur_radius: px(30.),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .occlude()
                .child(
                    h_flex()
                        .gap(r(6.0))
                        .px(r(8.0))
                        .py(r(4.0))
                        .rounded(r(5.0))
                        .border_1()
                        .border_color(hsla(t.border_color))
                        .bg(hsla(t.input_bg))
                        .child(icon(AppIcon::IoSearchOutline, 13.0, hsla(t.text_muted)))
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&self.search).appearance(false).bordered(false)),
                        ),
                )
                .child(
                    h_flex()
                        .px(r(8.0))
                        .pt(r(2.0))
                        .justify_between()
                        .text_size(r(11.5))
                        .text_color(hsla(t.text_muted))
                        .child(format!(
                            "{} of {} shown",
                            self.columns.len() - count,
                            self.columns.len()
                        ))
                        .when(count > 0, |el| {
                            el.child(
                                div()
                                    .id("columns-show-all")
                                    .cursor_pointer()
                                    .text_color(hsla(t.accent_primary))
                                    .hover(|s| s.underline())
                                    .child("Show all")
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.show_all(cx);
                                    })),
                            )
                        }),
                )
                .child(
                    v_flex()
                        .id("columns-list")
                        .max_h(r(280.0))
                        .overflow_y_scroll()
                        .children(rows),
                )
                .on_mouse_down_out(cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    if !trigger_bounds.get().contains(&event.position) {
                        this.close(cx);
                    }
                }))
                .key_context(crate::keymap::context::POPUP)
                .on_action(
                    cx.listener(|this, _: &crate::actions::popup::Cancel, _, cx| this.close(cx)),
                );
            deferred(panel).with_priority(100)
        });

        div().relative().flex().child(trigger).children(panel)
    }
}

#[cfg(test)]
mod tests {
    use super::{hidden_count, matching, toggled};

    fn cols() -> Vec<String> {
        ["id", "user_id", "Email", "created_at"]
            .into_iter()
            .map(String::from)
            .collect()
    }

    #[test]
    fn search_matches_any_part_of_the_name_ignoring_case() {
        let c = cols();
        assert_eq!(matching(&c, "ID"), [&c[0], &c[1]]);
        assert_eq!(matching(&c, " mail "), [&c[2]]);
        assert_eq!(matching(&c, "").len(), 4);
        assert!(matching(&c, "zzz").is_empty());
    }

    #[test]
    fn toggling_hides_and_shows_and_the_badge_counts_present_columns() {
        let c = cols();
        let hidden = toggled(&[], "Email");
        assert_eq!(hidden, ["Email"]);
        let hidden = toggled(&hidden, "gone");
        assert_eq!(hidden_count(&c, &hidden), 1);
        assert_eq!(toggled(&hidden, "Email"), ["gone"]);
    }
}
