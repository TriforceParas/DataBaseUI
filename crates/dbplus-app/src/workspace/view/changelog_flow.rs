//! Confirming, discarding and undoing pending changes.

use dbplus_core::features::engines::Engine;
use dbplus_core::ops::crud::BatchChange;

use super::*;
use crate::dialogs::{self, DialogOptions};
use crate::workspace::changelog::{Changelog, ChangelogEvent};
use crate::workspace::changelog_model::{
    confirm_message, describe, discard_message, items, schema_items, Group,
};
use crate::workspace::changes::{is_foreign_key_error, Change};
use crate::workspace::error_summary::{ErrorRow, ErrorSummary, ErrorSummaryEvent};
use crate::workspace::model::Write;
use dbplus_core::{CoreError, ErrorKind};

/// A change that could not be applied, kept for the retry.
#[derive(Clone)]
pub(super) struct Failed {
    pub tab_id: String,
    pub index: usize,
    pub table: String,
    pub columns: Vec<String>,
    pub change: Change,
    pub error: CoreError,
}

/// Everything one tab contributes to a confirm.
struct Job {
    tab_id: String,
    table: String,
    columns: Vec<String>,
    indices: Vec<usize>,
    changes: Vec<Change>,
    batch: Vec<BatchChange>,
}

pub(super) fn new_changelog(
    window: &mut Window,
    cx: &mut Context<WorkspaceWindow>,
) -> Entity<Changelog> {
    let changelog = cx.new(|_| Changelog::new());
    cx.subscribe_in(&changelog, window, WorkspaceWindow::on_changelog)
        .detach();
    changelog
}

impl WorkspaceWindow {
    /// Rebuilds the panel's list from every open table tab.
    pub(super) fn refresh_changelog(&mut self, cx: &mut Context<Self>) {
        let mut groups = Vec::new();
        for tab in self.tabs.all() {
            let Some(view) = self.table_views.get(&tab.id) else {
                continue;
            };
            let view = view.read(cx);
            if view.changes().is_empty() {
                continue;
            }
            groups.push(Group {
                tab_id: tab.id.clone(),
                table: view.table().to_string(),
                items: items(view.table(), view.changes(), view.loaded_rows().len()),
            });
        }
        for tab in self.tabs.all() {
            let Some(creator) = self.creators.get(&tab.id) else {
                continue;
            };
            let creator = creator.read(cx);
            if creator.pending().is_empty() {
                continue;
            }
            groups.push(Group {
                tab_id: tab.id.clone(),
                table: creator.table().to_string(),
                items: schema_items(creator.pending()),
            });
        }
        self.changelog.update(cx, |c, cx| c.set_groups(groups, cx));
    }

    /// Runs the pending `ALTER TABLE`s of designer tabs (all, or the selection) one by one.
    /// Returns what failed as (tab, index, description, error).
    fn schema_jobs(
        &self,
        selection: Option<&[(String, Vec<usize>)]>,
        cx: &App,
    ) -> Vec<(
        String,
        Vec<(usize, dbplus_core::features::table_creator::SchemaChange)>,
    )> {
        let mut jobs = Vec::new();
        for tab in self.tabs.all() {
            let Some(creator) = self.creators.get(&tab.id) else {
                continue;
            };
            let pending = creator.read(cx).pending().to_vec();
            let picked: Vec<(usize, _)> = pending
                .into_iter()
                .enumerate()
                .filter(|(i, _)| match selection {
                    None => true,
                    Some(sel) => sel.iter().any(|(t, idx)| *t == tab.id && idx.contains(i)),
                })
                .collect();
            if !picked.is_empty() {
                jobs.push((tab.id.clone(), picked));
            }
        }
        jobs
    }

    pub(super) fn toggle_changelog(&mut self, cx: &mut Context<Self>) {
        let open = !self.changelog.read(cx).is_open();
        self.set_changelog_open(open, cx);
    }

    pub(super) fn set_changelog_open(&mut self, open: bool, cx: &mut Context<Self>) {
        if open {
            // One right-hand panel at a time: the edit pane stays until this one has slid over it.
            self.edit_pane
                .update(cx, |p, cx| p.close_after(PANEL_HANDOVER, cx));
            self.right_top = super::RightPane::Changelog;
        }
        self.changelog.update(cx, |c, cx| c.set_open(open, cx));
        let edit = self.edit_pane.read(cx).is_open();
        self.navbar.update(cx, |n, cx| n.set_panes(open, edit, cx));
        cx.notify();
    }

    fn set_change_op(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        let busy = id.is_some() || self.confirm_running;
        self.change_op = id;
        self.changelog.update(cx, |c, cx| c.set_busy(busy, cx));
    }

    fn jobs(&self, selection: Option<&[(String, Vec<usize>)]>, cx: &App) -> Vec<Job> {
        let mut jobs = Vec::new();
        for tab in self.tabs.all() {
            let Some(view) = self.table_views.get(&tab.id) else {
                continue;
            };
            let view = view.read(cx);
            let all: Vec<usize> = (0..view.changes().len()).collect();
            let indices = match selection {
                None => all,
                Some(sel) => match sel.iter().find(|(id, _)| *id == tab.id) {
                    Some((_, picked)) => picked
                        .iter()
                        .copied()
                        .filter(|i| *i < view.changes().len())
                        .collect(),
                    None => continue,
                },
            };
            if indices.is_empty() {
                continue;
            }
            let columns = view.loaded_columns().to_vec();
            jobs.push(Job {
                tab_id: tab.id.clone(),
                table: view.table().to_string(),
                batch: view.changes().batch(view.table(), &columns, Some(&indices)),
                changes: indices
                    .iter()
                    .map(|i| view.changes().changes()[*i].clone())
                    .collect(),
                columns,
                indices,
            });
        }
        jobs
    }

    pub(super) fn on_changelog(
        &mut self,
        _: &Entity<Changelog>,
        event: &ChangelogEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            ChangelogEvent::Close => self.set_changelog_open(false, cx),
            ChangelogEvent::Confirm => {
                if !self.allow_write(Write::Grid, window, cx) {
                    return;
                }
                let count = self.pending_total(cx);
                let ask = dialogs::confirm(
                    window,
                    cx,
                    DialogOptions::new("Confirm Changes", confirm_message(count))
                        .confirm_label("Apply"),
                );
                cx.spawn_in(window, async move |this, cx| {
                    if ask.await {
                        let _ = this
                            .update_in(cx, |this, window, cx| this.run_confirm(None, window, cx));
                    }
                })
                .detach();
            }
            ChangelogEvent::ConfirmSelected(selection) => {
                if self.allow_write(Write::Grid, window, cx) {
                    self.run_confirm(Some(selection.clone()), window, cx);
                }
            }
            ChangelogEvent::Discard => {
                let count = self.pending_total(cx);
                let ask = dialogs::confirm(
                    window,
                    cx,
                    DialogOptions::new("Discard Changes", discard_message(count))
                        .confirm_label("Discard")
                        .danger(),
                );
                cx.spawn_in(window, async move |this, cx| {
                    if ask.await {
                        let _ = this.update(cx, |this, cx| this.discard_all(cx));
                    }
                })
                .detach();
            }
            ChangelogEvent::DiscardSelected(selection) => {
                for (tab, indices) in selection {
                    if let Some(creator) = self.creators.get(tab).cloned() {
                        creator.update(cx, |c, cx| {
                            for i in indices.iter().rev() {
                                c.revert_pending(*i, cx);
                            }
                        });
                    }
                    if let Some(view) = self.table_views.get(tab).cloned() {
                        view.update(cx, |v, cx| {
                            v.remove_changes(indices, cx);
                            v.reload(cx);
                        });
                    }
                }
            }
            ChangelogEvent::Revert(tab, index) => {
                if let Some(creator) = self.creators.get(tab).cloned() {
                    creator.update(cx, |c, cx| c.revert_pending(*index, cx));
                }
                if let Some(view) = self.table_views.get(tab).cloned() {
                    view.update(cx, |v, cx| v.revert_change(*index, cx));
                }
            }
            ChangelogEvent::Navigate(tab, row) => {
                if self.tabs.get(tab).is_some() {
                    self.tabs.activate(tab);
                    self.sync_current_table(cx);
                }
                if let Some(view) = self.table_views.get(tab).cloned() {
                    view.update(cx, |v, cx| v.flash_row(*row, cx));
                }
                cx.notify();
            }
            ChangelogEvent::CancelOperation => {
                if let Some(id) = self.change_op.clone() {
                    let backend = cx.global::<crate::services::Services>().backend.clone();
                    backend.spawn_detached({
                        let backend = backend.clone();
                        async move {
                            let _ = backend
                                .call(move |s| async move {
                                    dbplus_core::ops::crud::cancel_change_operation(&s, id)
                                })
                                .await;
                        }
                    });
                }
            }
        }
    }

    fn discard_all(&mut self, cx: &mut Context<Self>) {
        for creator in self.creators.values().cloned().collect::<Vec<_>>() {
            if !creator.read(cx).pending().is_empty() {
                creator.update(cx, |c, cx| c.discard_pending(cx));
            }
        }
        for view in self.table_views.values().cloned().collect::<Vec<_>>() {
            if !view.read(cx).changes().is_empty() {
                view.update(cx, |v, cx| {
                    v.discard_changes(cx);
                    v.reload(cx);
                });
            }
        }
        self.set_changelog_open(false, cx);
    }

    /// Previews, then applies, the changes of every tab (or of the selection). Nothing is applied
    /// if a preview fails; failed tabs keep their changes and are listed in the error summary.
    fn run_confirm(
        &mut self,
        selection: Option<Vec<(String, Vec<usize>)>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session_id) = self.session.read(cx).session_id().map(str::to_string) else {
            return;
        };
        let everything = selection.is_none();
        let jobs = self.jobs(selection.as_deref(), cx);
        let schema = self.schema_jobs(selection.as_deref(), cx);
        // `change_op` is only set while a backend call runs, so it cannot stop a second click
        // between calls from applying the same changes again.
        if (jobs.is_empty() && schema.is_empty())
            || self.change_op.is_some()
            || self.confirm_running
        {
            return;
        }
        self.confirm_running = true;
        self.changelog.update(cx, |c, cx| c.set_busy(true, cx));
        let backend = cx.global::<crate::services::Services>().backend.clone();
        cx.spawn_in(window, async move |this, cx| {
            async {
            // Designer changes run first, statement by statement, each on its own.
            let mut schema_failures: Vec<(String, String)> = Vec::new();
            for (tab, picked) in schema {
                let mut done = Vec::new();
                for (index, change) in picked {
                    let run = |confirmation: Option<String>| {
                        let (sid, sql) = (session_id.clone(), change.sql.clone());
                        backend.call(move |s| async move {
                            dbplus_core::ops::db_ops::execute_query(&s, sid, sql, None, confirmation)
                                .await
                        })
                    };
                    let mut result = run(None).await;
                    if let Err(error) = &result {
                        if let Some((phrase, reason)) =
                            crate::workspace::query::model::parse_safety_confirmation(error.message())
                        {
                            let ask = this.update_in(cx, |_, window, cx| {
                                dialogs::typed_confirm(
                                    window,
                                    cx,
                                    DialogOptions::new("Confirm risky query", reason)
                                        .confirm_label("Run query")
                                        .danger(),
                                    phrase.clone(),
                                )
                            });
                            let confirmed = match ask {
                                Ok(ask) => ask.await,
                                Err(_) => return,
                            };
                            result = if confirmed {
                                run(Some(phrase)).await
                            } else {
                                Err(CoreError::cancelled("Risky query cancelled because the confirmation phrase did not match."))
                            };
                        }
                    }
                    let statement = change.sql.clone();
                    match result {
                        Ok(_) => {
                            done.push(index);
                            let _ = this.update(cx, |this, cx| {
                                this.record_run(&statement, true, true, None, 1, cx)
                            });
                        }
                        Err(error) => {
                            let what = match change.kind {
                                dbplus_core::features::table_creator::SchemaChangeKind::AddColumn => {
                                    format!("Add column \"{}\" to \"{}\"", change.column, change.table)
                                }
                                _ => format!("Drop column \"{}\" from \"{}\"", change.column, change.table),
                            };
                            let _ = this.update(cx, |this, cx| {
                                this.record_run(&statement, false, true, Some(error.message()), 0, cx)
                            });
                            schema_failures.push((what, error.into_message()));
                        }
                    }
                }
                let _ = this.update(cx, |this, cx| {
                    if let Some(creator) = this.creators.get(&tab).cloned() {
                        creator.update(cx, |c, cx| c.schema_applied(&done, cx));
                    }
                });
            }
            for job in &jobs {
                let id = uuid::Uuid::new_v4().to_string();
                let _ = this.update(cx, |this, cx| this.set_change_op(Some(id.clone()), cx));
                let (batch, sid, op) = (job.batch.clone(), session_id.clone(), id);
                let preview = backend
                    .call(move |s| async move {
                        dbplus_core::ops::crud::preview_batch_changes(&s, sid, batch, op).await
                    })
                    .await;
                let _ = this.update(cx, |this, cx| this.set_change_op(None, cx));
                if preview.is_err() {
                    let _ = this.update_in(cx, |_, window, cx| {
                        let alert = dialogs::alert(
                            window,
                            cx,
                            DialogOptions::new(
                                "Changes not applied",
                                "The change impact preview could not be completed, so no changes were applied.",
                            )
                            .danger(),
                        );
                        cx.spawn(async move |_, _| alert.await).detach();
                    });
                    return;
                }
            }
            let mut applied: Vec<(String, Vec<usize>, usize)> = Vec::new();
            let mut failed: Vec<Failed> = Vec::new();
            for job in jobs {
                let id = uuid::Uuid::new_v4().to_string();
                let _ = this.update(cx, |this, cx| this.set_change_op(Some(id.clone()), cx));
                let (batch, sid) = (job.batch.clone(), session_id.clone());
                let op = id.clone();
                let result = backend
                    .call(move |s| async move {
                        dbplus_core::ops::crud::apply_batch_changes(&s, sid, batch, Some(op)).await
                    })
                    .await;
                let _ = this.update(cx, |this, cx| this.set_change_op(None, cx));
                match result {
                    Ok(affected) => {
                        let table = job.table.clone();
                        let _ = this.update(cx, |this, cx| {
                            this.record_run("BATCH", true, !table.is_empty(), None, affected as usize, cx)
                        });
                        applied.push((job.tab_id, job.indices, affected as usize));
                    }
                    Err(error) => {
                        let _ = this.update(cx, |this, cx| {
                            this.record_run("BATCH", false, true, Some(error.message()), 0, cx)
                        });
                        for (index, change) in job.indices.iter().zip(job.changes) {
                            failed.push(Failed {
                                tab_id: job.tab_id.clone(),
                                index: *index,
                                table: job.table.clone(),
                                columns: job.columns.clone(),
                                change,
                                error: error.clone(),
                            });
                        }
                    }
                }
            }
            let _ = this.update_in(cx, |this, window, cx| {
                this.confirm_running = false;
                this.finish_confirm(applied, failed, schema_failures, everything, window, cx)
            });
            }
            .await;
            let _ = this.update(cx, |this, cx| {
                this.confirm_running = false;
                let busy = this.change_op.is_some();
                this.changelog.update(cx, |c, cx| c.set_busy(busy, cx));
            });
        })
        .detach();
    }

    fn finish_confirm(
        &mut self,
        applied: Vec<(String, Vec<usize>, usize)>,
        failed: Vec<Failed>,
        schema_failures: Vec<(String, String)>,
        everything: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for (tab, indices, _) in &applied {
            if let Some(view) = self.table_views.get(tab).cloned() {
                view.update(cx, |v, cx| {
                    v.remove_changes(indices, cx);
                    v.reload(cx);
                });
            }
        }
        if failed.is_empty() && schema_failures.is_empty() {
            if everything {
                self.set_changelog_open(false, cx);
            }
            return;
        }
        self.show_errors(failed, schema_failures, window, cx);
    }

    fn show_errors(
        &mut self,
        failed: Vec<Failed>,
        schema_failures: Vec<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut rows: Vec<ErrorRow> = failed
            .iter()
            .map(|f| ErrorRow {
                description: describe(&f.change, &f.table),
                error: f.error.to_string(),
                // Typed when the driver classified it; the wording is only a fallback for
                // failures that arrive without a kind.
                foreign_key: f.error.is_foreign_key()
                    || (f.error.kind() == ErrorKind::Other
                        && is_foreign_key_error(f.error.message())),
            })
            .collect();
        // Schema failures follow the row failures; they cannot be retried without integrity checks.
        rows.extend(
            schema_failures
                .into_iter()
                .map(|(description, error)| ErrorRow {
                    description,
                    error,
                    foreign_key: false,
                }),
        );
        let mysql = self.session.read(cx).connection().engine() == Engine::Mysql;
        let summary = cx.new(|_| ErrorSummary::new(rows, mysql));
        cx.subscribe_in(
            &summary,
            window,
            |this, _, event: &ErrorSummaryEvent, window, cx| match event {
                ErrorSummaryEvent::Close => {
                    this.error_summary = None;
                    cx.notify();
                }
                ErrorSummaryEvent::RetryForeignKeys(rows) => {
                    let picked: Vec<Failed> = rows
                        .iter()
                        .filter_map(|i| this.failed.get(*i).cloned())
                        .collect();
                    this.error_summary = None;
                    this.retry_without_fk_checks(picked, window, cx);
                }
            },
        )
        .detach();
        self.failed = failed;
        self.error_summary = Some(summary);
        cx.notify();
    }

    /// MySQL only: re-runs the chosen failures with integrity checks off, on one connection.
    fn retry_without_fk_checks(
        &mut self,
        picked: Vec<Failed>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(session_id) = self.session.read(cx).session_id().map(str::to_string) else {
            return;
        };
        let mut statements = Vec::new();
        let mut kept: Vec<Failed> = Vec::new();
        for f in picked {
            if let Some(sql) = f.change.mysql_statement(&f.table, &f.columns) {
                statements.push(sql);
                kept.push(f);
            }
        }
        if statements.is_empty() {
            return;
        }
        let backend = cx.global::<crate::services::Services>().backend.clone();
        let task = backend.call(move |s| async move {
            dbplus_core::ops::crud::retry_without_fk_checks(&s, session_id, statements).await
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Err(error) => {
                    let alert = dialogs::alert(
                        window,
                        cx,
                        DialogOptions::new("Retry failed", error).danger(),
                    );
                    cx.spawn(async move |_, _| alert.await).detach();
                }
                Ok(outcomes) => {
                    let mut still_failing = Vec::new();
                    let mut by_tab: std::collections::BTreeMap<String, Vec<usize>> =
                        Default::default();
                    for (f, outcome) in kept.into_iter().zip(outcomes) {
                        match outcome.error {
                            None => by_tab.entry(f.tab_id.clone()).or_default().push(f.index),
                            Some(error) => still_failing.push(Failed {
                                error: CoreError::other(error),
                                ..f
                            }),
                        }
                    }
                    for (tab, indices) in by_tab {
                        if let Some(view) = this.table_views.get(&tab).cloned() {
                            view.update(cx, |v, cx| {
                                v.remove_changes(&indices, cx);
                                v.reload(cx);
                            });
                        }
                    }
                    if !still_failing.is_empty() {
                        this.show_errors(still_failing, Vec::new(), window, cx);
                    }
                }
            });
        })
        .detach();
    }
}
