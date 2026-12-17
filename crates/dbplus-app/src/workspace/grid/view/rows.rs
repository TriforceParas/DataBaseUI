//! Drawing the grid: header, rows, cells and the select-all checkbox.

use super::*;

impl DataGrid {
    pub(super) fn grid(
        &mut self,
        t: &crate::theme::Tokens,
        unit: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = *t;
        let widths = self.widths.clone();
        let hidden = self.hidden.clone();
        let total_width: f32 = CHECK_WIDTH
            + widths
                .iter()
                .enumerate()
                .filter(|(i, _)| !hidden.contains(i))
                .map(|(_, w)| w)
                .sum::<f32>();
        let rows = self.rows.len();
        let all = self.checked.all_selected(rows);
        let some = self.checked.indeterminate(rows);
        let (pks, fks) = (self.pks.clone(), self.fks.clone());
        let header_bg = hsla(t.bg_secondary);
        let header = h_flex()
            .h(r(31.0))
            .w(r(total_width))
            .flex_none()
            .bg(header_bg)
            .child(
                div()
                    .id("select-all")
                    .w(r(CHECK_WIDTH))
                    .h_full()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_r_1()
                    .border_b_1()
                    .border_color(hsla(t.border_color))
                    .cursor_pointer()
                    .child(checkbox(&t, all, some))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if all {
                            this.checked.clear();
                        } else {
                            let n = this.rows.len();
                            this.checked.select_all(n);
                        }
                        cx.emit(GridEvent::Checked);
                        cx.notify();
                    })),
            )
            .children(
                self.columns
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| !hidden.contains(i))
                    .map(|(i, name)| {
                        let column = name.clone();
                        let sorted = self
                            .sort
                            .as_ref()
                            .filter(|(c, _)| c == name)
                            .map(|(_, asc)| *asc);
                        h_flex()
                            .id(SharedString::from(format!("th-{i}")))
                            .group("th")
                            .w(r(widths[i]))
                            .h_full()
                            .flex_none()
                            .px(r(12.0))
                            .items_center()
                            .justify_between()
                            .gap(r(8.0))
                            .border_r_1()
                            .border_b_1()
                            .border_color(hsla(t.border_color))
                            .text_size(r(12.48))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(hsla(t.text_secondary))
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .cursor_pointer()
                            .hover(move |s| {
                                s.text_color(hsla(t.text_primary))
                                    .bg(hsla(t.bg_tertiary.mix(60.0, t.bg_secondary)))
                            })
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap(r(6.0))
                                    .child(name.clone())
                                    .when(pks[i], |el| {
                                        el.child(icon(
                                            AppIcon::RiKey2Line,
                                            12.0,
                                            hsla(crate::theme::palette::PK),
                                        ))
                                    })
                                    .when(fks[i], |el| {
                                        el.child(icon(
                                            AppIcon::RiLink,
                                            12.0,
                                            hsla(crate::theme::palette::FK),
                                        ))
                                    }),
                            )
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.emit(GridEvent::Sort(column.clone()))
                            }))
                            // TR-06: `.sortIcon { transition: opacity 0.1s }`, shown on header
                            // hover.
                            .hover_fade(SORT_FADE, easing::ease, move |h, d| {
                                let rest = if sorted.is_some() { 0.9 } else { 0.0 };
                                d.child(
                                    v_flex()
                                        .h(r(10.0))
                                        .justify_center()
                                        .opacity(rest + (0.6 - rest) * h)
                                        .child(icon(
                                            AppIcon::RiArrowUpSLine,
                                            8.0,
                                            if sorted == Some(true) {
                                                hsla(t.accent_primary)
                                            } else {
                                                hsla(t.text_secondary)
                                            },
                                        ))
                                        .child(icon(
                                            AppIcon::RiArrowDownSLine,
                                            8.0,
                                            if sorted == Some(false) {
                                                hsla(t.accent_primary)
                                            } else {
                                                hsla(t.text_secondary)
                                            },
                                        )),
                                )
                            })
                    }),
            );

        let body: AnyElement = if rows == 0 {
            div()
                .w(r(total_width))
                .p(r(32.0))
                .text_center()
                .italic()
                .text_color(hsla(t.text_muted))
                .child("No data in Table")
                .into_any_element()
        } else {
            let mut list = uniform_list(
                "grid-rows",
                rows,
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    range
                        .map(|row| this.render_row(row, &t, cx))
                        .collect::<Vec<_>>()
                }),
            )
            .w(r(total_width))
            .flex_1()
            .track_scroll(&self.list);
            // A sideways gesture (Shift+wheel) moves the columns, not the rows.
            list.style().restrict_scroll_to_axis = Some(true);
            list.into_any_element()
        };

        div()
            .id("grid")
            .relative()
            .track_focus(&self.focus)
            .size_full()
            .overflow_hidden()
            .key_context(crate::keymap::context::GRID)
            .on_action(cx.listener(|this, _: &popup::Cancel, window, cx| this.cancel(window, cx)))
            .on_action(cx.listener(|this, _: &grid::CopySelection, window, cx| {
                if !this.editing(cx) {
                    this.copy_selection(window, cx)
                }
            }))
            .on_action(cx.listener(|this, _: &grid::Paste, _, cx| {
                if !this.editing(cx) {
                    this.paste(cx)
                }
            }))
            .on_action(cx.listener(|this, _: &grid::EditCell, window, cx| {
                this.edit_selected_cell(window, cx)
            }))
            .on_action(cx.listener(|this, _: &grid::MoveUp, _, cx| this.step(Move::Up, false, cx)))
            .on_action(
                cx.listener(|this, _: &grid::MoveDown, _, cx| this.step(Move::Down, false, cx)),
            )
            .on_action(
                cx.listener(|this, _: &grid::MoveLeft, _, cx| this.step(Move::Left, false, cx)),
            )
            .on_action(
                cx.listener(|this, _: &grid::MoveRight, _, cx| this.step(Move::Right, false, cx)),
            )
            .on_action(cx.listener(|this, _: &grid::JumpUp, _, cx| this.step(Move::Up, true, cx)))
            .on_action(
                cx.listener(|this, _: &grid::JumpDown, _, cx| this.step(Move::Down, true, cx)),
            )
            .on_action(
                cx.listener(|this, _: &grid::JumpLeft, _, cx| this.step(Move::Left, true, cx)),
            )
            .on_action(
                cx.listener(|this, _: &grid::JumpRight, _, cx| this.step(Move::Right, true, cx)),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging = false),
            )
            .child(
                div()
                    .id("grid-h")
                    .size_full()
                    .overflow_x_scroll()
                    // Only sideways gestures scroll the columns: a plain wheel turn would
                    // otherwise move them as well as the rows.
                    .restrict_scroll_to_axis()
                    .track_scroll(&self.h_scroll)
                    .child(
                        v_flex()
                            .h_full()
                            .w(r(total_width))
                            .child(header)
                            .child(body),
                    ),
            )
            // Scroll bars over the rows (below the header) and along the bottom, so it is
            // clear when there are more rows or columns than fit.
            .when(rows > 0, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(r(ROW_HEIGHT))
                        .right_0()
                        .bottom_0()
                        .w(Scrollbar::width())
                        .child(Scrollbar::vertical(&self.list).viewport_from_layout()),
                )
            })
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom_0()
                    .h(Scrollbar::width())
                    .child(Scrollbar::horizontal(&self.h_scroll).viewport_from_layout()),
            )
            .children(self.editor_overlay(&t, unit, window, cx))
    }
}

impl DataGrid {
    fn render_row(
        &self,
        row: usize,
        t: &crate::theme::Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = *t;
        let checked = self.checked.contains(row);
        let accent = hsla(t.accent_primary);
        let values = &self.rows[row];
        let row_mark = self.marks.rows.get(&row).copied();
        let flash = self.flash.filter(|(r, _)| *r == row).map(|(_, started)| {
            let f = (started.elapsed().as_secs_f32() / FLASH.as_secs_f32()).clamp(0.0, 1.0);
            0.4 * (1.0 - crate::ui::easing::ease_out(f))
        });
        let editing = self.editing_cell();
        h_flex()
            .id(SharedString::from(format!("row-{row}")))
            .group("row")
            .h(r(ROW_HEIGHT))
            .flex_none()
            .child(
                div()
                    .id(SharedString::from(format!("check-{row}")))
                    .w(r(CHECK_WIDTH))
                    .h_full()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .border_r_1()
                    .border_b_1()
                    .border_color(hsla(t.border_color))
                    .bg(if checked {
                        hsla(t.accent_primary.mix(10.0, t.bg_secondary))
                    } else {
                        hsla(t.bg_secondary)
                    })
                    .cursor_pointer()
                    .child(checkbox(&t, checked, false))
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_row(row, cx))),
            )
            .children(
                values
                    .iter()
                    .enumerate()
                    .filter(|(col, _)| self.is_visible(*col))
                    .map(|(col, value)| {
                        let selected = self.cells.contains(row, col);
                        let active = self.cells.is_active(row, col);
                        let null = model::is_null(value);
                        let border = hsla(t.border_color.with_alpha(0.7));
                        let updated = self.marks.updated.contains(&(row, col));
                        let being_edited = editing == Some(Cell { row, col });
                        div()
                            .id(SharedString::from(format!("cell-{row}-{col}")))
                            .w(r(self.widths.get(col).copied().unwrap_or(120.0)))
                            .h_full()
                            .flex_none()
                            .px(r(12.0))
                            .flex()
                            .items_center()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .text_size(r(13.6))
                            .border_r_1()
                            .border_b_1()
                            .border_color(border)
                            .cursor(CursorStyle::Crosshair)
                            .text_color(if null {
                                hsla(t.text_muted)
                            } else {
                                hsla(t.text_primary)
                            })
                            .when(null, |el| el.italic())
                            .when(checked, |el| el.bg(hsla(t.accent_primary.with_alpha(0.10))))
                            .when(!checked, |el| {
                                el.group_hover("row", move |s| {
                                    s.bg(hsla(t.bg_tertiary.with_alpha(0.45)))
                                })
                            })
                            .when(row_mark == Some(RowMark::Deleted), |el| {
                                el.bg(hsla(crate::theme::palette::GRID_DELETED))
                            })
                            .when(row_mark == Some(RowMark::Inserted), |el| {
                                el.bg(hsla(crate::theme::palette::GRID_INSERTED))
                            })
                            .when(updated, |el| {
                                el.bg(hsla(crate::theme::palette::GRID_UPDATED))
                            })
                            .when_some(flash, |el, alpha| {
                                el.bg(hsla(Color {
                                    r: 245,
                                    g: 158,
                                    b: 11,
                                    a: (alpha * 255.0) as u8,
                                }))
                            })
                            .when(selected, |el| {
                                el.bg(hsla(t.accent_primary.with_alpha(0.16)))
                            })
                            .when(active, |el| el.border_2().border_color(accent))
                            .child(if being_edited {
                                String::new()
                            } else {
                                model::display(value).to_string()
                            })
                            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                                if event.click_count() >= 2 {
                                    this.start_edit(Cell { row, col }, window, cx);
                                }
                            }))
                            .on_mouse_down(
                                MouseButton::Right,
                                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                    this.cell_menu(Cell { row, col }, window, event.position, cx);
                                }),
                            )
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                                    this.press_cell(
                                        Cell { row, col },
                                        event.modifiers.control || event.modifiers.platform,
                                        window,
                                        cx,
                                    );
                                }),
                            )
                            .on_mouse_move(cx.listener(move |this, _, _, cx| {
                                this.enter_cell(Cell { row, col }, cx)
                            }))
                    }),
            )
            .into_any_element()
    }
}

pub(super) fn group(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// TR-06: the header sort arrows fade in over 0.1 s.
pub(super) const SORT_FADE: std::time::Duration = std::time::Duration::from_millis(100);
