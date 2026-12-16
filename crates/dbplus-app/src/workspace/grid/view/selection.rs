//! Cell selection, copying (with the sensitive-data check), and the grid's key actions.

use super::*;

impl DataGrid {
    pub fn press_cell(
        &mut self,
        cell: Cell,
        ctrl: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.dragging = true;
        self.cells.press(cell, ctrl);
        cx.notify();
    }

    pub fn enter_cell(&mut self, cell: Cell, cx: &mut Context<Self>) {
        if self.dragging {
            self.cells.drag_to(cell);
            cx.notify();
        }
    }

    pub fn selection_text(&self) -> String {
        self.cells.tsv_visible(&self.rows, |c| self.is_visible(c))
    }

    /// Ctrl+C: copies the selected cells, asking first when sensitive columns are included.
    pub fn copy_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.selection_text();
        if text.is_empty() {
            return;
        }
        let names: Vec<&str> = self
            .cells
            .columns()
            .into_iter()
            .filter(|i| self.is_visible(*i))
            .filter_map(|i| self.columns.get(i).map(String::as_str))
            .collect();
        let sensitive = model::sensitive_columns(names);
        if sensitive.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            return;
        }
        let ask = dialogs::confirm(
            window,
            cx,
            DialogOptions::new(
                "Copy sensitive data?",
                format!(
                    "The selection includes likely sensitive fields: {}.\n\nCopy them to the system clipboard? DB+ will clear this value after 60 seconds if it has not changed.",
                    sensitive.join(", ")
                ),
            )
            .confirm_label("Copy anyway"),
        );
        cx.spawn(async move |_, cx| {
            if ask.await {
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text.clone())));
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(60))
                    .await;
                cx.update(|cx| {
                    let same = cx.read_from_clipboard().and_then(|c| c.text()).as_deref()
                        == Some(text.as_str());
                    if same {
                        cx.write_to_clipboard(ClipboardItem::new_string(String::new()));
                    }
                });
            }
        })
        .detach();
    }

    pub fn copy_rows(&mut self, format: Format, window: &mut Window, cx: &mut Context<Self>) {
        let indices = self.checked.indices();
        self.copy_indices(format, indices, window, cx);
    }

    /// The checked rows, or every row when none are checked (results pane "Copy").
    pub fn copy_all_or_checked(
        &mut self,
        format: Format,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut indices = self.checked.indices();
        if indices.is_empty() {
            indices = (0..self.rows.len()).collect();
        }
        self.copy_indices(format, indices, window, cx);
    }

    fn copy_indices(
        &mut self,
        format: Format,
        indices: Vec<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if indices.is_empty() {
            return;
        }
        let (columns, rows) = self.visible_data(&indices);
        let all: Vec<usize> = (0..rows.len()).collect();
        let text = data_text::generate(format, &columns, &rows, &all);
        let sensitive = model::sensitive_columns(columns.iter().map(String::as_str));
        if sensitive.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
            return;
        }
        let ask = dialogs::confirm(
            window,
            cx,
            DialogOptions::new(
                "Copy sensitive data?",
                format!(
                    "The selection includes likely sensitive fields: {}.\n\nCopy them to the system clipboard? DB+ will clear this value after 60 seconds if it has not changed.",
                    sensitive.join(", ")
                ),
            )
            .confirm_label("Copy anyway"),
        );
        cx.spawn(async move |_, cx| {
            if ask.await {
                cx.update(|cx| cx.write_to_clipboard(ClipboardItem::new_string(text)));
            }
        })
        .detach();
    }

    /// Escape: cancels the cell edit, or clears the cell selection.
    pub(super) fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.is_some() {
            self.finish_edit(false, window, cx);
        } else {
            self.cells.clear();
            cx.notify();
        }
    }

    /// The other grid keys belong to the cell editor while it is open.
    pub(super) fn editing(&self, cx: &mut Context<Self>) -> bool {
        if self.editor.is_some() {
            cx.propagate();
        }
        self.editor.is_some()
    }

    pub(super) fn edit_selected_cell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.cells.last() {
            Some(cell) if self.editable && !self.editing(cx) => self.start_edit(cell, window, cx),
            _ => cx.propagate(),
        }
    }

    /// Arrow keys; with Ctrl/Cmd (`jump`) to the first or last row or column.
    pub(super) fn step(&mut self, direction: Move, jump: bool, cx: &mut Context<Self>) {
        if self.editing(cx) {
            return;
        }
        let (rows, cols) = (self.rows.len(), self.columns.len());
        let hidden = self.hidden.clone();
        if self
            .cells
            .step_visible(direction, jump, rows, cols, |c| !hidden.contains(&c))
        {
            if let Some(last) = self.cells.last() {
                self.list.scroll_to_item(last.row, ScrollStrategy::Nearest);
            }
            cx.notify();
        }
    }
}
