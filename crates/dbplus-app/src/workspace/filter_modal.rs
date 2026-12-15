//! The advanced filter builder (port of `modals/FilterModal.tsx`): nested ALL/ANY groups of
//! conditions with a parameterized predicate preview.

use std::collections::{HashMap, HashSet};

use dbplus_core::features::filter_model::{count_enabled_conditions, filter_predicate_preview};
use dbplus_core::ops::filter::{FilterGroup, FilterNode};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::filter_edit::{self as edit, OPERATORS};
use crate::select::{SelectOption, ThemedSelect};
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::theme::Color;
use crate::ui::icon_names::AppIcon;
use crate::ui::{icon, r};

pub enum FilterModalEvent {
    Apply(FilterGroup),
    Cancel,
}

impl EventEmitter<FilterModalEvent> for FilterModal {}

struct Widgets {
    column: Entity<ThemedSelect>,
    operator: Entity<ThemedSelect>,
    value: Entity<InputState>,
    value2: Entity<InputState>,
    path: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

pub struct FilterModal {
    local: FilterGroup,
    columns: Vec<String>,
    db_type: String,
    widgets: HashMap<String, Widgets>,
    combinators: HashMap<String, Entity<ThemedSelect>>,
}

impl FilterModal {
    pub fn new(saved: &FilterGroup, columns: Vec<String>, db_type: String) -> Self {
        let first = columns.first().cloned().unwrap_or_default();
        Self {
            local: edit::initial(saved, &first),
            columns,
            db_type,
            widgets: HashMap::new(),
            combinators: HashMap::new(),
        }
    }

    pub fn filter(&self) -> &FilterGroup {
        &self.local
    }

    pub fn apply(&mut self, cx: &mut Context<Self>) {
        cx.emit(FilterModalEvent::Apply(self.local.clone()));
    }

    pub fn add_condition(&mut self, group: &str, cx: &mut Context<Self>) {
        let column = self.columns.first().cloned().unwrap_or_default();
        edit::add_condition(&mut self.local, group, &column);
        cx.notify();
    }

    pub fn add_group(&mut self, group: &str, cx: &mut Context<Self>) {
        edit::add_group(&mut self.local, group);
        cx.notify();
    }

    pub fn remove(&mut self, id: &str, cx: &mut Context<Self>) {
        edit::remove_node(&mut self.local, id);
        cx.notify();
    }

    pub fn set_value(&mut self, id: &str, value: &str, cx: &mut Context<Self>) {
        edit::update_condition(&mut self.local, id, &mut |c| c.value = value.to_string());
        cx.notify();
    }

    pub fn set_column(&mut self, id: &str, column: &str, cx: &mut Context<Self>) {
        edit::update_condition(&mut self.local, id, &mut |c| c.column = column.to_string());
        cx.notify();
    }

    pub fn set_operator(&mut self, id: &str, operator: &str, cx: &mut Context<Self>) {
        edit::update_condition(&mut self.local, id, &mut |c| {
            c.operator = operator.to_string()
        });
        cx.notify();
    }

    fn ids(group: &FilterGroup, conditions: &mut Vec<String>, groups: &mut Vec<String>) {
        groups.push(group.id.clone());
        for node in &group.children {
            match node {
                FilterNode::Condition(c) => conditions.push(c.id.clone()),
                FilterNode::Group(g) => Self::ids(g, conditions, groups),
            }
        }
    }

    /// Creates inputs for new conditions and drops those of removed ones.
    fn sync_widgets(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (mut conditions, mut groups) = (Vec::new(), Vec::new());
        Self::ids(&self.local, &mut conditions, &mut groups);
        let live: HashSet<&String> = conditions.iter().collect();
        self.widgets.retain(|id, _| live.contains(id));
        let live_groups: HashSet<&String> = groups.iter().collect();
        self.combinators.retain(|id, _| live_groups.contains(id));
        let this = cx.weak_entity();
        for id in groups {
            if self.combinators.contains_key(&id) {
                continue;
            }
            let (this, gid) = (this.clone(), id.clone());
            let current = self.group_combinator(&id);
            let select = cx.new(|cx| {
                ThemedSelect::new(
                    SharedString::from(format!("combinator-{id}")),
                    vec![
                        SelectOption::new("and", "ALL (AND)"),
                        SelectOption::new("or", "ANY (OR)"),
                    ],
                    current,
                    move |value, _, cx| {
                        let value = value.to_string();
                        let gid = gid.clone();
                        let _ = this.update(cx, |m, cx| {
                            edit::update_group(&mut m.local, &gid, &mut |g| {
                                g.combinator = value.clone()
                            });
                            cx.notify();
                        });
                    },
                    cx,
                )
                .compact()
            });
            self.combinators.insert(id, select);
        }
        let column_options: Vec<SelectOption> = self
            .columns
            .iter()
            .map(|c| SelectOption::new(c.clone(), c.clone()))
            .collect();
        for id in conditions {
            if self.widgets.contains_key(&id) {
                continue;
            }
            let condition = self.condition(&id);
            let Some(condition) = condition else { continue };
            let select =
                |cx: &mut Context<Self>,
                 tag: &'static str,
                 options: Vec<SelectOption>,
                 value: String,
                 set: fn(&mut dbplus_core::ops::filter::FilterCondition, String)| {
                    let (this, cid) = (this.clone(), id.clone());
                    cx.new(|cx| {
                        ThemedSelect::new(
                            SharedString::from(format!("{tag}-{cid}")),
                            options,
                            value,
                            move |value, _, cx| {
                                let (value, cid) = (value.to_string(), cid.clone());
                                let _ = this.update(cx, |m, cx| {
                                    edit::update_condition(&mut m.local, &cid, &mut |c| {
                                        set(c, value.clone())
                                    });
                                    cx.notify();
                                });
                            },
                            cx,
                        )
                        .compact()
                    })
                };
            let column = select(
                cx,
                "column",
                column_options.clone(),
                condition.column.clone(),
                |c, v| c.column = v,
            );
            let operator = select(
                cx,
                "operator",
                OPERATORS
                    .iter()
                    .map(|(v, l)| SelectOption::new(*v, *l))
                    .collect(),
                condition.operator.clone(),
                |c, v| c.operator = v,
            );
            let mut subscriptions = Vec::new();
            let mut input =
                |cx: &mut Context<Self>,
                 placeholder: &'static str,
                 text: String,
                 set: fn(&mut dbplus_core::ops::filter::FilterCondition, String)| {
                    let state = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
                    state.update(cx, |s, cx| s.set_value(text, window, cx));
                    let cid = id.clone();
                    subscriptions.push(cx.subscribe_in(
                        &state,
                        window,
                        move |this, state, event: &InputEvent, _, cx| {
                            if matches!(event, InputEvent::Change) {
                                let value = state.read(cx).value().to_string();
                                edit::update_condition(&mut this.local, &cid, &mut |c| {
                                    set(c, value.clone())
                                });
                                cx.notify();
                            }
                        },
                    ));
                    state
                };
            let value = input(cx, "Value", condition.value.clone(), |c, v| c.value = v);
            let value2 = input(cx, "Upper value", condition.value2.clone(), |c, v| {
                c.value2 = v
            });
            let path = input(cx, "profile.name", condition.path.clone(), |c, v| {
                c.path = v
            });
            self.widgets.insert(
                id,
                Widgets {
                    column,
                    operator,
                    value,
                    value2,
                    path,
                    _subscriptions: subscriptions,
                },
            );
        }
    }

    fn condition(&self, id: &str) -> Option<dbplus_core::ops::filter::FilterCondition> {
        fn find(
            group: &FilterGroup,
            id: &str,
        ) -> Option<dbplus_core::ops::filter::FilterCondition> {
            group.children.iter().find_map(|n| match n {
                FilterNode::Condition(c) if c.id == id => Some(c.clone()),
                FilterNode::Group(g) => find(g, id),
                _ => None,
            })
        }
        find(&self.local, id)
    }

    fn group_combinator(&self, id: &str) -> String {
        fn find(group: &FilterGroup, id: &str) -> Option<String> {
            if group.id == id {
                return Some(group.combinator.clone());
            }
            group.children.iter().find_map(|n| match n {
                FilterNode::Group(g) => find(g, id),
                _ => None,
            })
        }
        find(&self.local, id).unwrap_or_else(|| "and".into())
    }
}

impl Render for FilterModal {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync_widgets(window, cx);
        let t = *cx.global::<AppTheme>().tokens();
        let note = match self.db_type.as_str() {
            "postgres" => "PostgreSQL capability: JSON/JSONB paths use #>>; dates and enum/list values remain bound parameters.",
            "mysql" => "MySQL capability: JSON paths use JSON_EXTRACT; dates and enum/list values remain bound parameters.",
            "sqlite" => "SQLite capability: JSON paths use json_extract and require SQLite JSON functions; dates and list values remain bound parameters.",
            _ => "",
        };
        let button = |id: &'static str, label: &'static str, primary: bool| {
            let hover = hsla(t.accent_hover);
            div()
                .id(id)
                .h(r(28.0))
                .px(r(10.0))
                .flex()
                .items_center()
                .rounded(r(6.0))
                .border_1()
                .text_size(r(12.8))
                .cursor_pointer()
                .when(primary, |el| {
                    el.bg(hsla(t.accent_primary))
                        .border_color(hsla(t.accent_primary))
                        .text_color(gpui_kit::white())
                        .font_weight(FontWeight::SEMIBOLD)
                        .hover(move |s| s.bg(hover).border_color(hover))
                })
                .when(!primary, |el| {
                    el.bg(hsla(t.bg_primary))
                        .border_color(hsla(t.border_color))
                        .text_color(hsla(t.text_primary))
                        .font_weight(FontWeight::MEDIUM)
                })
                .child(label)
        };
        let root = self.group_editor(&self.local.clone(), 0, &t, cx);
        v_flex()
            .id("filter-modal")
            .w(r(760.0))
            .max_h(r(640.0))
            .overflow_y_scroll()
            .p(r(12.0))
            .rounded(r(9.0))
            .border_1()
            .border_color(hsla(t.border_color))
            .bg(hsla(t.bg_secondary))
            .text_color(hsla(t.text_primary))
            .shadow(vec![BoxShadow {
                color: hsla(Color {
                    r: 0,
                    g: 0,
                    b: 0,
                    a: 115,
                }),
                offset: point(px(0.0), px(12.0)),
                blur_radius: px(36.0),
                spread_radius: px(0.0),
                inset: false,
            }])
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(FilterModalEvent::Cancel);
                }
            }))
            .child(
                h_flex()
                    .mb(r(10.0))
                    .items_center()
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .child("Advanced filter builder"),
                    )
                    .child(
                        div()
                            .ml(r(10.0))
                            .text_size(r(11.52))
                            .text_color(hsla(t.text_muted))
                            .child(format!(
                                "{} active conditions",
                                count_enabled_conditions(&self.local)
                            )),
                    )
                    .child(
                        div()
                            .id("filter-close")
                            .ml_auto()
                            .cursor_pointer()
                            .child(icon(AppIcon::RiCloseLine, 16.0, hsla(t.text_primary)))
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(FilterModalEvent::Cancel))),
                    ),
            )
            .child(root)
            .child(
                div()
                    .mt(r(9.0))
                    .text_size(r(11.2))
                    .text_color(hsla(t.text_muted))
                    .child(note),
            )
            .child(
                v_flex()
                    .mt(r(10.0))
                    .p(r(8.0))
                    .rounded(r(6.0))
                    .bg(hsla(t.bg_primary))
                    .text_color(hsla(t.text_secondary))
                    .font_family(crate::ui::fonts::code(cx))
                    .text_size(r(11.52))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .child("Parameterized predicate preview"),
                    )
                    .child(
                        div()
                            .mt(r(5.0))
                            .child(filter_predicate_preview(&self.local)),
                    )
                    .child(div().mt(r(4.0)).opacity(0.7).child(
                        "Values are always bound separately and never inserted into SQL text.",
                    )),
            )
            .child(
                h_flex()
                    .mt(r(10.0))
                    .gap(r(8.0))
                    .justify_end()
                    .child(
                        button("filter-cancel", "Cancel", false)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(FilterModalEvent::Cancel))),
                    )
                    .child(
                        button("filter-apply", "Apply filter", true)
                            .on_click(cx.listener(|this, _, _, cx| this.apply(cx))),
                    ),
            )
    }
}

impl FilterModal {
    fn group_editor(
        &self,
        group: &FilterGroup,
        depth: usize,
        t: &crate::theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *t;
        let gid = group.id.clone();
        let small_button = |id: SharedString, label: &'static str| {
            h_flex()
                .id(id)
                .h(r(28.0))
                .px(r(10.0))
                .items_center()
                .gap(r(4.0))
                .rounded(r(6.0))
                .border_1()
                .border_color(hsla(t.border_color))
                .bg(hsla(t.bg_primary))
                .text_size(r(12.8))
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .child(icon(AppIcon::RiAddLine, 14.0, hsla(t.text_primary)))
                .child(label)
        };
        let header =
            h_flex()
                .mb(r(8.0))
                .gap(r(7.0))
                .items_center()
                .child(
                    div()
                        .id(SharedString::from(format!("group-on-{gid}")))
                        .cursor_pointer()
                        .child(check(&t, group.enabled))
                        .on_click({
                            let gid = gid.clone();
                            cx.listener(move |this, _, _, cx| {
                                edit::update_group(&mut this.local, &gid, &mut |g| {
                                    g.enabled = !g.enabled
                                });
                                cx.notify();
                            })
                        }),
                )
                .child(
                    div()
                        .text_size(r(11.52))
                        .text_color(hsla(t.text_secondary))
                        .child(if depth > 0 { "Nested group" } else { "Match" }),
                )
                .children(self.combinators.get(&group.id).cloned())
                .child(
                    small_button(SharedString::from(format!("add-cond-{gid}")), "Condition")
                        .on_click({
                            let gid = gid.clone();
                            cx.listener(move |this, _, _, cx| this.add_condition(&gid, cx))
                        }),
                )
                .when(depth < edit::MAX_DEPTH, |el| {
                    el.child(
                        small_button(SharedString::from(format!("add-group-{gid}")), "Group")
                            .on_click({
                                let gid = gid.clone();
                                cx.listener(move |this, _, _, cx| this.add_group(&gid, cx))
                            }),
                    )
                })
                .when(depth > 0, |el| {
                    el.child(
                        div()
                            .id(SharedString::from(format!("rm-group-{gid}")))
                            .ml_auto()
                            .cursor_pointer()
                            .child(icon(
                                AppIcon::RiDeleteBinLine,
                                14.0,
                                hsla(Color {
                                    r: 239,
                                    g: 68,
                                    b: 68,
                                    a: 255,
                                }),
                            ))
                            .on_click({
                                let gid = gid.clone();
                                cx.listener(move |this, _, _, cx| this.remove(&gid, cx))
                            }),
                    )
                });
        let rows = group.children.iter().map(|node| match node {
            FilterNode::Group(inner) => self.group_editor(inner, depth + 1, &t, cx),
            FilterNode::Condition(c) => self.condition_row(c, &t, cx),
        });
        v_flex()
            .mt(r(if depth > 0 { 8.0 } else { 0.0 }))
            .p(r(8.0))
            .rounded(r(7.0))
            .border_1()
            .border_color(hsla(t.border_color))
            .when(depth > 0, |el| el.bg(hsla(t.bg_primary)))
            .child(header)
            .children(rows)
            .into_any_element()
    }

    fn condition_row(
        &self,
        c: &dbplus_core::ops::filter::FilterCondition,
        t: &crate::theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *t;
        let Some(w) = self.widgets.get(&c.id) else {
            return div().into_any_element();
        };
        let (path, value, upper) = edit::fields(&c.operator);
        let field = |input: &Entity<InputState>| {
            div()
                .flex_1()
                .min_w_0()
                .px(r(8.0))
                .py(r(6.0))
                .rounded(r(5.0))
                .border_1()
                .border_color(hsla(t.border_color))
                .bg(hsla(t.bg_tertiary))
                .text_size(r(12.16))
                .child(Input::new(input).appearance(false).bordered(false))
        };
        let id = c.id.clone();
        let toggle_id = c.id.clone();
        h_flex()
            .mb(r(7.0))
            .gap(r(6.0))
            .items_center()
            .opacity(if c.enabled { 1.0 } else { 0.55 })
            .child(
                div()
                    .id(SharedString::from(format!("cond-on-{}", c.id)))
                    .w(r(22.0))
                    .cursor_pointer()
                    .child(check(&t, c.enabled))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        edit::update_condition(&mut this.local, &toggle_id, &mut |c| {
                            c.enabled = !c.enabled
                        });
                        cx.notify();
                    })),
            )
            .child(div().flex_1().child(w.column.clone()))
            .child(div().flex_1().child(w.operator.clone()))
            .when(path, |el| el.child(field(&w.path)))
            .when(c.operator == "between", |el| el.child(field(&w.value)))
            .when(value, |el| el.child(field(&w.value)))
            .when(upper, |el| el.child(field(&w.value2)))
            .child(
                div()
                    .id(SharedString::from(format!("rm-cond-{}", c.id)))
                    .w(r(28.0))
                    .cursor_pointer()
                    .child(icon(
                        AppIcon::RiCloseLine,
                        14.0,
                        hsla(Color {
                            r: 239,
                            g: 68,
                            b: 68,
                            a: 255,
                        }),
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| this.remove(&id, cx))),
            )
            .into_any_element()
    }
}

fn check(t: &crate::theme::Tokens, on: bool) -> impl IntoElement {
    div()
        .size(r(14.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(r(3.0))
        .border_1()
        .border_color(if on {
            hsla(t.accent_primary)
        } else {
            hsla(t.border_color)
        })
        .when(on, |el| {
            el.bg(hsla(t.accent_primary))
                .child(icon(AppIcon::RiCheckLine, 11.0, gpui_kit::white()))
        })
}
