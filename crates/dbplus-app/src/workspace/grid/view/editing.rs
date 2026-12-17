//! Editing a cell in place: the floating editor, committing or cancelling, paste, the cell menu.

use super::*;

impl DataGrid {
    /// Opens the editor over a cell (double-click, Enter, "Edit cell").
    pub fn start_edit(&mut self, cell: Cell, window: &mut Window, cx: &mut Context<Self>) {
        if !self.editable {
            return;
        }
        let Some(value) = self
            .rows
            .get(cell.row)
            .and_then(|r| r.get(cell.col))
            .cloned()
        else {
            return;
        };
        let text = cx.new(|cx| TextareaState::new(window, cx).submit_on_enter(true));
        let end = value.len();
        text.update(cx, |state, cx| {
            state.set_value(value, window, cx);
            state.set_selected_range(end..end, cx);
        });
        let subscription = cx.subscribe_in(
            &text,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                // Shift+Enter inserts a newline but still reports PressEnter; only a plain or
                // Enter saves; Shift+Enter is a newline unless Ctrl/Cmd is held.
                InputEvent::PressEnter { secondary, shift } if *secondary || !*shift => {
                    this.finish_edit(true, window, cx)
                }
                InputEvent::Blur => this.finish_edit(true, window, cx),
                _ => cx.notify(),
            },
        );
        let focus = text.read(cx).focus_handle(cx);
        window.focus(&focus, cx);
        self.cells.press(cell, false);
        self.editor = Some(CellEditor {
            row: cell.row,
            col: cell.col,
            text,
            opened: cx.background_executor().now(),
            _subscription: subscription,
        });
        cx.notify();
    }

    /// Saves or abandons the open editor; always returns focus to the grid.
    pub fn finish_edit(&mut self, save: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.take() else {
            return;
        };
        if save {
            let value = editor.text.read(cx).value().to_string();
            if let Some(column) = self.columns.get(editor.col) {
                cx.emit(GridEvent::Edit {
                    row: editor.row,
                    column: column.clone(),
                    value: if model::is_null(&value) {
                        None
                    } else {
                        Some(value)
                    },
                });
            }
        }
        window.focus(&self.focus, cx);
        cx.notify();
    }
}

impl DataGrid {
    pub(super) fn paste(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()) {
            self.paste_text(&text, cx);
        }
    }

    pub(super) fn cell_menu(
        &mut self,
        cell: Cell,
        window: &mut Window,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if !self.cells.contains(cell.row, cell.col) {
            self.cells.press(cell, false);
        }
        let this = cx.entity();
        let mut entries: Vec<Entry<crate::menu::Action>> = Vec::new();
        entries.push(Entry::Item(
            ItemSpec::new("Copy", {
                let this = this.clone();
                action(move |window, cx| this.update(cx, |g, cx| g.copy_selection(window, cx)))
            })
            .icon(AppIcon::RiFileCopyLine)
            .hint(KEYS.chord("C")),
        ));
        if self.editable {
            entries.push(Entry::Item(
                ItemSpec::new("Edit cell", {
                    let this = this.clone();
                    action(move |window, cx| {
                        this.update(cx, |g, cx| g.start_edit(cell, window, cx))
                    })
                })
                .icon(AppIcon::RiPencilLine)
                .hint(KEYS.enter),
            ));
        }
        let checked = self.checked.contains(cell.row);
        entries.push(Entry::Item(
            ItemSpec::new(
                if checked {
                    "Deselect row"
                } else {
                    "Select row"
                },
                {
                    let this = this.clone();
                    action(move |_, cx| this.update(cx, |g, cx| g.toggle_row(cell.row, cx)))
                },
            )
            .icon(AppIcon::RiCursorLine),
        ));
        if self.editable {
            let mark = self.marks.rows.get(&cell.row).copied();
            entries.push(Entry::Separator);
            if mark == Some(RowMark::Deleted) {
                entries.push(Entry::Item(
                    ItemSpec::new("Restore row", {
                        let this = this.clone();
                        action(move |_, cx| {
                            this.update(cx, |_, cx| cx.emit(GridEvent::RestoreRow(cell.row)))
                        })
                    })
                    .icon(AppIcon::RiRefreshLine),
                ));
            } else {
                entries.push(Entry::Item(
                    ItemSpec::new(
                        if mark == Some(RowMark::Inserted) {
                            "Remove new row"
                        } else {
                            "Delete row"
                        },
                        {
                            let this = this.clone();
                            action(move |_, cx| {
                                this.update(cx, |_, cx| cx.emit(GridEvent::DeleteRow(cell.row)))
                            })
                        },
                    )
                    .danger()
                    .icon(AppIcon::RiDeleteBinLine),
                ));
            }
        }
        show_context_menu(window, cx, position, entries);
    }
}

impl DataGrid {
    /// The floating editor, two columns wide and three rows tall, kept inside the grid.
    pub(super) fn editor_overlay(
        &self,
        t: &crate::theme::Tokens,
        unit: f32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let editor = self.editor.as_ref()?;
        let elapsed = cx
            .background_executor()
            .now()
            .saturating_duration_since(editor.opened)
            .as_secs_f32();
        let (appear, scale) = if cx.reduce_motion() {
            (1.0, 1.0)
        } else {
            model::pop_in(elapsed)
        };
        if appear < 1.0 {
            window.request_animation_frame();
        }
        let t = *t;
        let cell_w = self.widths.get(editor.col).copied().unwrap_or(120.0);
        let left_of_cell: f32 = CHECK_WIDTH
            + self
                .widths
                .iter()
                .enumerate()
                .take(editor.col)
                .filter(|(i, _)| self.is_visible(*i))
                .map(|(_, w)| w)
                .sum::<f32>();
        // Widths are CSS px laid out as rems; scroll offsets and bounds are window pixels, which
        // differ from CSS px by the interface zoom.
        let scroll_x = f32::from(self.h_scroll.offset().x) / unit;
        let scroll_y = f32::from(self.list.0.borrow().base_handle.offset().y) / unit;
        let view = self.h_scroll.bounds().size;
        let (view_w, view_h) = (f32::from(view.width) / unit, f32::from(view.height) / unit);
        let cell_left = left_of_cell + scroll_x;
        let cell_top = ROW_HEIGHT + editor.row as f32 * ROW_HEIGHT + scroll_y;
        let width = (cell_w * 2.0).max(280.0).min((view_w - 16.0).max(120.0));
        let height = (ROW_HEIGHT * 3.0)
            .max(96.0)
            .min((view_h - 16.0 - 28.0).max(60.0));
        let left = cell_left.min(view_w - 8.0 - width).max(8.0);
        let top = cell_top.min(view_h - 8.0 - height - 28.0).max(8.0);
        // `scale(0.98)` about the centre: GPUI cannot scale a box, so it is drawn that much
        // smaller and centred on where it ends up.
        let (full_w, full_h) = (width, height + 28.0);
        let left = left + full_w * (1.0 - scale) / 2.0;
        let top = top + full_h * (1.0 - scale) / 2.0;
        let (width, height) = (width * scale, full_h * scale - 28.0);
        let value = editor.text.read(cx).value().to_string();
        let lines = value.split('\n').count();
        let count = format!(
            "{}{} chars",
            if lines > 1 {
                format!("{lines} lines · ")
            } else {
                String::new()
            },
            group(value.chars().count())
        );
        let key = |label: &'static str| {
            div()
                .mr(r(3.0))
                .px(r(4.0))
                .text_size(r(10.88))
                .text_color(hsla(t.text_primary))
                .bg(hsla(t.bg_tertiary))
                .border_1()
                .border_color(hsla(t.border_color))
                .rounded(r(3.0))
                .child(label)
        };
        let hint = |keys: Vec<&'static str>, text: &'static str| {
            h_flex()
                .flex_none()
                .items_center()
                .children(keys.into_iter().map(key))
                .child(text)
        };
        Some(
            div()
                .id("cell-editor")
                .absolute()
                .left(r(left))
                .top(r(top))
                .w(r(width))
                .flex()
                .flex_col()
                .overflow_hidden()
                .bg(hsla(t.bg_primary))
                .border_2()
                .border_color(hsla(t.accent_primary))
                .rounded(r(8.0))
                .opacity(appear)
                .shadow(vec![BoxShadow {
                    color: hsla(Color {
                        r: 0,
                        g: 0,
                        b: 0,
                        a: 71,
                    }),
                    offset: point(px(0.0), px(14.0)),
                    blur_radius: px(36.0),
                    spread_radius: px(0.0),
                    inset: false,
                }])
                .occlude()
                .child(
                    div()
                        .h(r(height))
                        .px(r(4.0))
                        .py(r(4.0))
                        .text_size(r(13.12))
                        .child(
                            Textarea::new(&editor.text)
                                .appearance(false)
                                .bordered(false)
                                .h(relative(1.0)),
                        ),
                )
                .child(
                    h_flex()
                        .h(r(28.0))
                        .flex_none()
                        .px(r(10.0))
                        .gap(r(12.0))
                        .items_center()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(r(11.52))
                        .text_color(hsla(t.text_secondary))
                        .bg(hsla(t.bg_secondary))
                        .border_t_1()
                        .border_color(hsla(t.border_color))
                        // The hints give way when the editor is narrow; the count never does.
                        .child(
                            h_flex()
                                .id("cell-editor-hints")
                                .flex_1()
                                .min_w_0()
                                .gap(r(12.0))
                                .overflow_hidden()
                                .child(hint(vec![KEYS.enter], "save"))
                                .child(hint(vec![KEYS.shift, KEYS.enter], "new line"))
                                .child(hint(vec![KEYS.escape], "cancel")),
                        )
                        .child(div().id("cell-editor-count").flex_none().child(count)),
                )
                .into_any_element(),
        )
    }
}
