//! The edit pane (port of `layout/EditPaneSidebar.tsx`): the checked rows of the active table as
//! forms or JSON. Form edits are queued live; "Update" applies the JSON differences.

use std::time::{Duration, Instant};

use gpui_kit::component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::edit_pane_model::{differences, parse_json_rows, rows_to_json};
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::theme::Color;
use crate::ui::icon_names::AppIcon;
use crate::ui::transition::Transition;
use crate::ui::{easing, icon, r};

pub const WIDTH: f32 = 400.0;

/// A selected grid row: its number, the values shown, and the stored values.
pub type SelectedRow = (usize, Vec<String>, Vec<String>);

pub enum EditPaneEvent {
    Close,
    /// A form field changed (applied live).
    Edit {
        row: usize,
        column: String,
        value: String,
    },
    AddRow,
    /// Remove a row from the selection (an unsaved new row is dropped).
    RemoveRow(usize),
    /// "Update": every differing value as `(grid row, column, value)`.
    Submit(Vec<(usize, String, String)>),
}

impl EventEmitter<EditPaneEvent> for EditPane {}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Form,
    Json,
}

pub struct EditPane {
    mode: Mode,
    open: bool,
    width: Transition,
    /// Handing over to the other right-hand panel: stays fully shown until then, then vanishes.
    hold_until: Option<Instant>,
    columns: Vec<String>,
    /// Grid row numbers of the selection, ascending.
    grid_rows: Vec<usize>,
    /// Values shown when the selection was taken, and the stored values to compare a submit with.
    shown: Vec<Vec<String>>,
    baseline: Vec<Vec<String>>,
    fields: Vec<Vec<Entity<InputState>>>,
    json: Option<Entity<TextareaState>>,
    error: Option<String>,
    pending: Option<(Vec<String>, Vec<SelectedRow>)>,
    _subscriptions: Vec<Subscription>,
}

impl Default for EditPane {
    fn default() -> Self {
        Self::new()
    }
}

impl EditPane {
    pub fn new() -> Self {
        Self {
            mode: Mode::Form,
            open: false,
            width: Transition::new(Duration::from_millis(300), easing::ease, 0.0),
            hold_until: None,
            columns: Vec::new(),
            grid_rows: Vec::new(),
            shown: Vec::new(),
            baseline: Vec::new(),
            fields: Vec::new(),
            json: None,
            error: None,
            pending: None,
            _subscriptions: Vec::new(),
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

    pub fn selected_rows(&self) -> &[usize] {
        &self.grid_rows
    }

    pub fn set_mode_json(&mut self, json: bool, cx: &mut Context<Self>) {
        self.mode = if json { Mode::Json } else { Mode::Form };
        cx.notify();
    }

    pub fn set_json(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(json) = &self.json {
            let text = text.to_string();
            json.update(cx, |state, cx| state.set_value(text, window, cx));
        }
    }

    /// Offers the selection; it is taken over on the next render, which has the window the inputs
    /// need.
    pub fn offer_selection(
        &mut self,
        columns: Vec<String>,
        rows: Vec<SelectedRow>,
        cx: &mut Context<Self>,
    ) {
        self.pending = Some((columns, rows));
        cx.notify();
    }

    /// The selection the pane edits. The inputs are rebuilt only when the selected rows or the
    /// columns change, so typing is never reset by a refresh of the same selection.
    pub fn set_selection(
        &mut self,
        columns: Vec<String>,
        rows: Vec<SelectedRow>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let grid_rows: Vec<usize> = rows.iter().map(|(i, _, _)| *i).collect();
        let same = columns == self.columns && grid_rows == self.grid_rows;
        self.baseline = rows.iter().map(|(_, _, b)| b.clone()).collect();
        if same {
            return;
        }
        self.columns = columns;
        self.grid_rows = grid_rows;
        self.shown = rows.iter().map(|(_, s, _)| s.clone()).collect();
        self.error = None;
        self._subscriptions.clear();
        self.fields = self
            .shown
            .clone()
            .iter()
            .enumerate()
            .map(|(ri, values)| {
                self.columns
                    .clone()
                    .iter()
                    .enumerate()
                    .map(|(ci, column)| {
                        let value = values.get(ci).cloned().unwrap_or_default();
                        let field = cx.new(|cx| {
                            let mut state = InputState::new(window, cx);
                            if column == "id" {
                                state = state.placeholder("(Auto)");
                            }
                            state
                        });
                        field.update(cx, |s, cx| s.set_value(value, window, cx));
                        let (row, column) = (self.grid_rows[ri], column.clone());
                        let subscription = cx.subscribe_in(
                            &field,
                            window,
                            move |_, field, event: &InputEvent, _, cx| {
                                if matches!(event, InputEvent::Change) {
                                    let value = field.read(cx).value().to_string();
                                    cx.emit(EditPaneEvent::Edit {
                                        row,
                                        column: column.clone(),
                                        value,
                                    });
                                }
                            },
                        );
                        self._subscriptions.push(subscription);
                        field
                    })
                    .collect()
            })
            .collect();
        let text = rows_to_json(&self.columns, &self.shown);
        let json = cx.new(|cx| TextareaState::new(window, cx));
        json.update(cx, |s, cx| s.set_value(text, window, cx));
        self.json = Some(json);
        cx.notify();
    }

    /// "Update": JSON mode submits the typed rows; form mode submits the fields.
    pub fn submit(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        let submitted = match self.mode {
            Mode::Form => self
                .fields
                .iter()
                .map(|row| {
                    self.columns
                        .iter()
                        .zip(row)
                        .map(|(c, f)| (c.clone(), f.read(cx).value().to_string()))
                        .collect()
                })
                .collect::<Vec<_>>(),
            Mode::Json => {
                let text = self
                    .json
                    .as_ref()
                    .map(|j| j.read(cx).value().to_string())
                    .unwrap_or_default();
                match parse_json_rows(&text) {
                    Some(rows) => rows,
                    None => {
                        self.error = Some("Invalid JSON format".into());
                        cx.notify();
                        return;
                    }
                }
            }
        };
        let changes = differences(&self.columns, &self.grid_rows, &self.baseline, &submitted);
        cx.emit(EditPaneEvent::Submit(changes));
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

impl Render for EditPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        if let Some((columns, rows)) = self.pending.take() {
            self.set_selection(columns, rows, window, cx);
        }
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
        let danger = Color {
            r: 255,
            g: 77,
            b: 77,
            a: 255,
        };
        let has_selection = !self.grid_rows.is_empty();

        let toggle_btn = |id: &'static str, label: &'static str, active: bool, json: bool| {
            div()
                .id(id)
                .px(r(12.0))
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
                .on_click(cx.listener(move |this, _, _, cx| this.set_mode_json(json, cx)))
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
                        "mode-form",
                        "Form",
                        self.mode == Mode::Form,
                        false,
                    ))
                    .child(toggle_btn(
                        "mode-json",
                        "JSON",
                        self.mode == Mode::Json,
                        true,
                    )),
            );

        let empty = |title: &'static str, hint: &'static str| {
            v_flex()
                .h_full()
                .items_center()
                .justify_center()
                .p(r(32.0))
                .text_center()
                .text_color(hsla(t.text_secondary))
                .child(div().mb(r(8.0)).opacity(0.6).child(title))
                .child(div().text_size(r(13.6)).child(hint))
                .into_any_element()
        };
        let body: AnyElement = if self.columns.is_empty() {
            empty("No table selected", "Open a table first to edit rows.")
        } else if !has_selection {
            empty(
                "No rows selected",
                "Select rows in the grid to edit them here.",
            )
        } else if self.mode == Mode::Form {
            v_flex()
                .gap(r(16.0))
                .children(self.grid_rows.iter().enumerate().map(|(ri, grid_row)| {
                    let grid_row = *grid_row;
                    v_flex()
                        .relative()
                        .p(r(12.0))
                        .rounded(r(6.0))
                        .border_1()
                        .border_color(hsla(t.border_color))
                        .child(
                            div()
                                .absolute()
                                .top(r(-10.0))
                                .left(r(10.0))
                                .px(r(5.0))
                                .bg(hsla(t.bg_secondary))
                                .text_size(r(12.0))
                                .font_weight(FontWeight::BOLD)
                                .text_color(hsla(t.text_secondary))
                                .child(format!("Row #{}", ri + 1)),
                        )
                        .child(
                            div()
                                .id(SharedString::from(format!("remove-row-{ri}")))
                                .absolute()
                                .top(r(-10.0))
                                .right(r(10.0))
                                .size(r(22.0))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .bg(hsla(t.bg_secondary))
                                .border_1()
                                .border_color(hsla(t.border_color))
                                .cursor_pointer()
                                .child(icon(AppIcon::RiDeleteBinLine, 12.0, hsla(danger)))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cx.emit(EditPaneEvent::RemoveRow(grid_row))
                                })),
                        )
                        .child(div().mt(r(8.0)).grid().grid_cols(2).gap(r(12.0)).children(
                            self.columns.iter().enumerate().map(|(ci, column)| {
                                v_flex()
                                    .child(
                                        div()
                                            .mb(r(3.2))
                                            .text_size(r(12.0))
                                            .text_color(hsla(t.text_secondary))
                                            .child(column.clone()),
                                    )
                                    .child(
                                        div()
                                            .px(r(6.4))
                                            .py(r(6.4))
                                            .rounded(r(4.0))
                                            .border_1()
                                            .border_color(hsla(t.border_color))
                                            .bg(hsla(t.bg_primary))
                                            .text_size(r(13.6))
                                            .child(
                                                Input::new(&self.fields[ri][ci])
                                                    .appearance(false)
                                                    .bordered(false),
                                            ),
                                    )
                            }),
                        ))
                }))
                .child(
                    h_flex()
                        .id("add-row")
                        .w_full()
                        .p(r(8.0))
                        .items_center()
                        .justify_center()
                        .gap(r(8.0))
                        .rounded(r(6.0))
                        .border_1()
                        .border_dashed()
                        .border_color(hsla(t.border_color))
                        .text_color(hsla(t.text_secondary))
                        .cursor_pointer()
                        .child(icon(AppIcon::RiAddLine, 16.0, hsla(t.text_secondary)))
                        .child("Add Another Row")
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(EditPaneEvent::AddRow))),
                )
                .into_any_element()
        } else {
            div()
                .size_full()
                .p(r(12.0))
                .rounded(r(4.0))
                .border_1()
                .border_color(hsla(t.border_color))
                .bg(hsla(t.bg_tertiary))
                .font_family(crate::ui::fonts::code(cx))
                .children(self.json.as_ref().map(|json| {
                    Textarea::new(json)
                        .appearance(false)
                        .bordered(false)
                        .h(relative(1.0))
                }))
                .into_any_element()
        };

        let footer = has_selection.then(|| {
            v_flex()
                .flex_none()
                .p(r(12.0))
                .gap(r(12.0))
                .bg(hsla(t.bg_secondary))
                .border_t_1()
                .border_color(hsla(t.border_color))
                .children(self.error.clone().map(|e| {
                    div()
                        .px(r(4.0))
                        .text_size(r(13.6))
                        .text_color(hsla(danger))
                        .child(e)
                }))
                .child(
                    h_flex()
                        .gap(r(8.0))
                        .child(
                            h_flex()
                                .id("pane-cancel")
                                .flex_1()
                                .h(r(28.0))
                                .items_center()
                                .justify_center()
                                .gap(r(6.0))
                                .rounded(r(6.0))
                                .border_1()
                                .border_color(hsla(t.border_color))
                                .bg(hsla(t.bg_primary))
                                .text_size(r(12.8))
                                .font_weight(FontWeight::MEDIUM)
                                .cursor_pointer()
                                .child(icon(AppIcon::RiCloseLine, 14.0, hsla(t.text_primary)))
                                .child("Cancel")
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(EditPaneEvent::Close))),
                        )
                        .child({
                            let hover = hsla(t.accent_hover);
                            h_flex()
                                .id("pane-update")
                                .flex_1()
                                .h(r(28.0))
                                .items_center()
                                .justify_center()
                                .gap(r(6.0))
                                .rounded(r(6.0))
                                .border_1()
                                .border_color(hsla(t.accent_primary))
                                .bg(hsla(t.accent_primary))
                                .text_color(gpui_kit::white())
                                .text_size(r(12.8))
                                .font_weight(FontWeight::SEMIBOLD)
                                .cursor_pointer()
                                .hover(move |s| s.bg(hover).border_color(hover))
                                .child(icon(AppIcon::RiSaveLine, 14.0, gpui_kit::white()))
                                .child("Update")
                                .on_click(cx.listener(|this, _, _, cx| this.submit(cx)))
                        }),
                )
        });

        div()
            .h_full()
            .w(r(WIDTH * level))
            .flex_none()
            .overflow_hidden()
            .bg(hsla(t.bg_secondary))
            .when(level > 0.0, |el| {
                el.border_l_1().border_color(hsla(t.border_color))
            })
            .child(
                v_flex()
                    .w(r(WIDTH))
                    .h_full()
                    .child(header)
                    .child(
                        div()
                            .id("edit-pane-body")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .p(r(16.0))
                            .bg(hsla(t.bg_primary))
                            .child(body),
                    )
                    .children(footer),
            )
    }
}
