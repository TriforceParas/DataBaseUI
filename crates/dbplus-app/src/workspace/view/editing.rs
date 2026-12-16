//! Row editing in a table tab: edits, inserts and deletes are queued as pending changes, or applied
//! at once when the change log is off.

use dbplus_core::ops::crud::{BatchChange, CellUpdate};

use super::*;
use crate::dialogs::{self, DialogOptions};
use crate::settings::Settings;
use crate::workspace::model::Write;

impl WorkspaceWindow {
    pub(super) fn change_log_enabled(cx: &App) -> bool {
        Settings::get(cx).enable_change_log
    }

    /// Pending changes across every open table tab.
    pub fn pending_total(&self, cx: &App) -> usize {
        let rows: usize = self
            .table_views
            .values()
            .map(|v| v.read(cx).changes().len())
            .sum();
        let schema: usize = self
            .creators
            .values()
            .map(|c| c.read(cx).pending().len())
            .sum();
        rows + schema
    }

    /// Pushes the pending count and the change-log switch to the navbar.
    pub(super) fn sync_changes(&mut self, cx: &mut Context<Self>) {
        let (total, enabled) = (self.pending_total(cx), Self::change_log_enabled(cx));
        self.navbar
            .update(cx, |n, cx| n.set_changes(total, enabled, cx));
        self.refresh_changelog(cx);
        cx.notify();
    }

    pub(super) fn on_insert_row(
        &mut self,
        tab_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.allow_write(Write::Grid, window, cx) {
            return;
        }
        let Some(view) = self.table_views.get(tab_id).cloned() else {
            return;
        };
        if !view.read(cx).can_insert() {
            return;
        }
        let index = view.update(cx, |v, cx| v.queue_insert(cx));
        view.update(cx, |v, cx| v.check_row(index, cx));
    }

    pub(super) fn on_edit_cell(
        &mut self,
        tab_id: &str,
        row: usize,
        column: String,
        value: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.allow_write(Write::Grid, window, cx) {
            return;
        }
        let Some(view) = self.table_views.get(tab_id).cloned() else {
            return;
        };
        if Self::change_log_enabled(cx) {
            view.update(cx, |v, cx| v.queue_edit(row, &column, value, cx));
            return;
        }
        // Change log off: apply this one edit now (inserted rows still wait for their save).
        let (batch, table) = view.update(cx, |v, _| {
            let loaded = v.loaded_rows().len();
            if row >= loaded {
                return (Vec::new(), v.table().to_string());
            }
            let identifier = dbplus_core::features::row_identifier::get_row_identifier(
                &v.loaded_rows()[row],
                v.loaded_columns(),
                v.schema(),
            );
            let change = BatchChange {
                operation: "UPDATE".into(),
                table_name: v.table().to_string(),
                identifier: Some(identifier),
                updates: Some(vec![CellUpdate {
                    column: column.trim().to_string(),
                    value,
                }]),
                insert_values: None,
            };
            (vec![change], v.table().to_string())
        });
        if batch.is_empty() {
            return;
        }
        let _ = table;
        self.apply_now(tab_id, batch, "Update failed", window, cx);
    }

    pub(super) fn on_delete_rows(
        &mut self,
        tab_id: &str,
        rows: Vec<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.allow_write(Write::Grid, window, cx) {
            return;
        }
        let Some(view) = self.table_views.get(tab_id).cloned() else {
            return;
        };
        if Self::change_log_enabled(cx) {
            view.update(cx, |v, cx| v.queue_delete(&rows, cx));
            return;
        }
        let (loaded, table, batch) = view.update(cx, |v, _| {
            let loaded = v.loaded_rows().len();
            let batch: Vec<BatchChange> = rows
                .iter()
                .filter(|r| **r < loaded)
                .map(|r| BatchChange {
                    operation: "DELETE".into(),
                    table_name: v.table().to_string(),
                    identifier: Some(dbplus_core::features::row_identifier::get_row_identifier(
                        &v.loaded_rows()[*r],
                        v.loaded_columns(),
                        v.schema(),
                    )),
                    updates: None,
                    insert_values: None,
                })
                .collect();
            (loaded, v.table().to_string(), batch)
        });
        // Inserted rows only ever exist locally.
        let local: Vec<usize> = rows.iter().copied().filter(|r| *r >= loaded).collect();
        if !local.is_empty() {
            view.update(cx, |v, cx| v.queue_delete(&local, cx));
        }
        if batch.is_empty() {
            return;
        }
        let count = batch.len();
        let options = DialogOptions::new(
            if count == 1 {
                "Delete row now?".to_string()
            } else {
                format!("Delete {count} rows now?")
            },
            format!(
                "The change log is off, so {} will be deleted from {table} immediately.",
                if count == 1 { "this row" } else { "these rows" }
            ),
        )
        .confirm_label(if count == 1 {
            "Delete row".to_string()
        } else {
            format!("Delete {count} rows")
        })
        .danger();
        let ask = dialogs::confirm(window, cx, options);
        let tab = tab_id.to_string();
        cx.spawn_in(window, async move |this, cx| {
            if ask.await {
                let _ = this.update_in(cx, |this, window, cx| {
                    this.apply_now(&tab, batch, "Delete failed", window, cx)
                });
            }
        })
        .detach();
    }

    /// The edit pane's "Update" with the change log off: one UPDATE per row carrying every
    /// changed column, all in one batch, so the row is identified by its values before any write.
    fn apply_pane_now(
        &mut self,
        tab_id: &str,
        changes: &[(usize, String, String)],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if changes.is_empty() || !self.allow_write(Write::Grid, window, cx) {
            return;
        }
        let Some(view) = self.table_views.get(tab_id).cloned() else {
            return;
        };
        let to_value =
            |value: &String| (value != crate::workspace::changes::NULL).then(|| value.clone());
        // Values for inserted rows stay queued until their own save.
        let local: Vec<(usize, String, Option<String>)> = {
            let loaded = view.read(cx).loaded_rows().len();
            changes
                .iter()
                .filter(|(row, _, _)| *row >= loaded)
                .map(|(row, column, value)| (*row, column.clone(), to_value(value)))
                .collect()
        };
        for (row, column, value) in local {
            view.update(cx, |v, cx| v.queue_edit(row, &column, value, cx));
        }
        let batch: Vec<BatchChange> = view.update(cx, |v, _| {
            let loaded = v.loaded_rows();
            let mut rows: Vec<usize> = changes
                .iter()
                .map(|(row, _, _)| *row)
                .filter(|row| *row < loaded.len())
                .collect();
            rows.sort_unstable();
            rows.dedup();
            rows.into_iter()
                .map(|row| BatchChange {
                    operation: "UPDATE".into(),
                    table_name: v.table().to_string(),
                    identifier: Some(dbplus_core::features::row_identifier::get_row_identifier(
                        &loaded[row],
                        v.loaded_columns(),
                        v.schema(),
                    )),
                    updates: Some(
                        changes
                            .iter()
                            .filter(|(r, _, _)| *r == row)
                            .map(|(_, column, value)| CellUpdate {
                                column: column.trim().to_string(),
                                value: to_value(value),
                            })
                            .collect(),
                    ),
                    insert_values: None,
                })
                .collect()
        });
        if !batch.is_empty() {
            self.apply_now(tab_id, batch, "Update failed", window, cx);
        }
    }

    /// Applies a batch straight away (change log off), then reloads the tab.
    fn apply_now(
        &mut self,
        tab_id: &str,
        batch: Vec<BatchChange>,
        failure_title: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session_id) = self.session.read(cx).session_id().cloned() else {
            return;
        };
        let view = self.table_views.get(tab_id).cloned();
        let sample = batch
            .first()
            .map(|c| c.operation.clone())
            .unwrap_or_else(|| "BATCH".into());
        let backend = cx.global::<crate::services::Services>().backend.clone();
        let task = backend.call(move |s| async move {
            dbplus_core::ops::crud::apply_batch_changes(&s, session_id, batch, None).await
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(affected) => {
                    this.record_run(&sample, true, true, None, affected as usize, cx);
                    if let Some(view) = view {
                        view.update(cx, |v, cx| v.reload(cx));
                    }
                }
                Err(error) => {
                    this.record_run(&sample, false, true, Some(error.message()), 0, cx);
                    let alert = dialogs::alert(
                        window,
                        cx,
                        DialogOptions::new(failure_title, error).danger(),
                    );
                    cx.spawn(async move |_, _| alert.await).detach();
                }
            });
        })
        .detach();
    }
}

pub(super) fn new_edit_pane(
    window: &mut Window,
    cx: &mut Context<WorkspaceWindow>,
) -> Entity<crate::workspace::edit_pane::EditPane> {
    let pane = cx.new(|_| crate::workspace::edit_pane::EditPane::new());
    cx.subscribe_in(&pane, window, WorkspaceWindow::on_edit_pane)
        .detach();
    pane
}

impl WorkspaceWindow {
    pub(super) fn toggle_edit_pane(&mut self, cx: &mut Context<Self>) {
        let open = !self.edit_pane.read(cx).is_open();
        self.set_edit_pane_open(open, cx);
    }

    pub(super) fn set_edit_pane_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if open {
            self.changelog
                .update(cx, |c, cx| c.close_after(PANEL_HANDOVER, cx));
            self.right_top = super::RightPane::EditPane;
        }
        self.edit_pane.update(cx, |p, cx| p.set_open(open, cx));
        let changelog = self.changelog.read(cx).is_open();
        self.navbar
            .update(cx, |n, cx| n.set_panes(changelog, open, cx));
        self.sync_edit_pane(cx);
        cx.notify();
    }

    /// Gives the edit pane the checked rows of the active table (nothing for other tabs).
    pub(super) fn sync_edit_pane(&mut self, cx: &mut Context<Self>) {
        let view = self
            .tabs
            .active()
            .filter(|t| t.kind == crate::workspace::tabs::TabKind::Table)
            .and_then(|t| self.table_views.get(&t.id))
            .cloned();
        let (columns, rows) = match view {
            None => (Vec::new(), Vec::new()),
            Some(view) => {
                let view = view.read(cx);
                let checked = view.checked_rows(cx);
                let shown = view.rows(cx);
                let loaded = view.loaded_rows();
                let rows = checked
                    .into_iter()
                    .filter_map(|i| {
                        let shown_row = shown.get(i)?.clone();
                        Some((i, shown_row, loaded.get(i).cloned().unwrap_or_default()))
                    })
                    .collect();
                (view.loaded_columns().to_vec(), rows)
            }
        };
        self.edit_pane
            .update(cx, |p, cx| p.offer_selection(columns, rows, cx));
    }

    pub(super) fn on_edit_pane(
        &mut self,
        _: &Entity<crate::workspace::edit_pane::EditPane>,
        event: &crate::workspace::edit_pane::EditPaneEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::workspace::edit_pane::EditPaneEvent;
        let Some(tab) = self.tabs.active().map(|t| t.id.clone()) else {
            return;
        };
        match event {
            EditPaneEvent::Close => self.set_edit_pane_open(false, cx),
            EditPaneEvent::Edit { row, column, value } => {
                // With the change log off an edit is written at once; doing that per keystroke
                // would run an UPDATE for every character, so those wait for "Update".
                if !Self::change_log_enabled(cx) {
                    return;
                }
                let value = (value != crate::workspace::changes::NULL).then(|| value.clone());
                self.on_edit_cell(&tab, *row, column.clone(), value, window, cx);
            }
            EditPaneEvent::AddRow => self.on_insert_row(&tab, window, cx),
            EditPaneEvent::RemoveRow(row) => {
                let Some(view) = self.table_views.get(&tab).cloned() else {
                    return;
                };
                if *row >= view.read(cx).loaded_rows().len() {
                    view.update(cx, |v, cx| v.queue_delete(&[*row], cx));
                } else {
                    view.update(cx, |v, cx| v.uncheck_row(*row, cx));
                }
            }
            EditPaneEvent::Submit(changes) if !Self::change_log_enabled(cx) => {
                self.apply_pane_now(&tab, changes, window, cx);
                self.set_edit_pane_open(false, cx);
            }
            EditPaneEvent::Submit(changes) => {
                for (row, column, value) in changes {
                    let value = (value != crate::workspace::changes::NULL).then(|| value.clone());
                    self.on_edit_cell(&tab, *row, column.clone(), value, window, cx);
                }
                self.set_edit_pane_open(false, cx);
            }
        }
    }
}
