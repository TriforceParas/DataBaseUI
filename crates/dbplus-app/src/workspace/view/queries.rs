//! Query tabs: their views and events, the run log, saving, renaming and deleting saved queries,
//! and exporting a query's result to a file.

use super::*;

impl WorkspaceWindow {
    /// The query view of a tab, created on first use. Saved queries start with their stored text.
    pub(super) fn ensure_query_view(
        &mut self,
        id: &str,
        saved_query_id: Option<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<QueryView> {
        if let Some(view) = self.query_views.get(id) {
            return view.clone();
        }
        let text = saved_query_id
            .and_then(|qid| {
                self.sidebar
                    .read(cx)
                    .queries()
                    .iter()
                    .find(|q| q.id == qid)
                    .map(|q| q.query.clone())
            })
            .unwrap_or_default();
        let session = self.session.clone();
        let view = cx.new(|cx| QueryView::new(session, text, saved_query_id, window, cx));
        let tables = crate::workspace::sidebar::model::all_tables(self.sidebar.read(cx).data());
        view.update(cx, |v, _| v.set_tables(tables));
        let tab_id = id.to_string();
        cx.subscribe_in(
            &view,
            window,
            move |this, view, event: &QueryViewEvent, window, cx| {
                this.on_query_event(&tab_id, view, event, window, cx)
            },
        )
        .detach();
        view.update(cx, |v, cx| v.focus_editor(window, cx));
        self.query_views.insert(id.to_string(), view.clone());
        view
    }

    fn on_query_event(
        &mut self,
        tab_id: &str,
        view: &Entity<QueryView>,
        event: &QueryViewEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            QueryViewEvent::Logged {
                query,
                ok,
                error,
                rows,
            } => {
                self.record_run(query, *ok, false, error.as_deref(), *rows, cx);
            }
            QueryViewEvent::Save { text } => {
                if text.trim().is_empty() {
                    return;
                }
                match view.read(cx).saved_query_id() {
                    Some(id) => self.update_saved_query(tab_id, id, text.clone(), window, cx),
                    None => {
                        let dialog = cx.new(|cx| SaveDialog::new("", window, cx));
                        let tab = tab_id.to_string();
                        let text = text.clone();
                        cx.subscribe_in(
                            &dialog,
                            window,
                            move |this, _, event: &SaveDialogEvent, window, cx| {
                                this.save_dialog = None;
                                if let SaveDialogEvent::Saved(name) = event {
                                    this.save_new_query(
                                        &tab,
                                        name.clone(),
                                        text.clone(),
                                        window,
                                        cx,
                                    );
                                }
                                cx.notify();
                            },
                        )
                        .detach();
                        self.save_dialog = Some((tab_id.to_string(), dialog));
                    }
                }
            }
            QueryViewEvent::RelaxLimits => {
                let dialog = cx.new(|_| RelaxedDialog::default());
                let tab = tab_id.to_string();
                cx.subscribe_in(
                    &dialog,
                    window,
                    move |this, _, event: &RelaxedEvent, window, cx| {
                        this.relaxed_dialog = None;
                        if let RelaxedEvent::Confirmed = event {
                            if let Some(view) = this.query_views.get(&tab).cloned() {
                                view.update(cx, |v, cx| v.run_relaxed(window, cx));
                            }
                        }
                        cx.notify();
                    },
                )
                .detach();
                self.relaxed_dialog = Some((tab_id.to_string(), dialog));
            }
            QueryViewEvent::ExportSql { text } => {
                if !text.trim().is_empty() {
                    let title = self.tab_title(tab_id, "query");
                    self.export_file(&title, "sql", text.clone(), "Query Saved", window, cx);
                }
            }
            QueryViewEvent::Export(format, indices, set) => {
                let text = crate::workspace::grid::data_text::generate(
                    *format,
                    &set.columns,
                    &set.rows,
                    indices,
                );
                let title = self.tab_title(tab_id, "export");
                self.export_file(&title, format.extension(), text, "Export Saved", window, cx);
            }
        }
        cx.notify();
    }

    /// Stores a redacted activity event for a run (no SQL, names, values or error text).
    pub(in crate::workspace) fn record_run(
        &self,
        query: &str,
        ok: bool,
        has_table: bool,
        error: Option<&str>,
        rows: usize,
        cx: &mut Context<Self>,
    ) {
        let event =
            dbplus_core::ops::logging::event_for_run(query, ok, has_table, error, Some(rows));
        let backend = cx.global::<crate::services::Services>().backend.clone();
        backend.spawn_detached({
            let backend = backend.clone();
            async move {
                let _ = backend
                    .call(move |s| async move {
                        dbplus_core::ops::logging::record_app_event(&s, event).await
                    })
                    .await;
            }
        });
        if let Some((_, logs)) = &self.logs {
            // The new event is stored in the background; reload shortly after.
            let logs = logs.clone();
            cx.spawn(async move |_, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(150))
                    .await;
                logs.update(cx, |l, cx| l.refresh(cx));
            })
            .detach();
        }
    }

    fn tab_title(&self, tab_id: &str, fallback: &str) -> String {
        self.tabs
            .get(tab_id)
            .map(|t| t.title.clone())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| fallback.to_string())
    }

    /// Writes an export into the default export directory and offers to open its folder.
    pub(super) fn export_file(
        &mut self,
        title: &str,
        extension: &str,
        content: String,
        success_title: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = crate::workspace::export::file_name(title, chrono::Utc::now(), extension);
        let configured = Settings::get(cx).default_export_path.clone();
        let write = cx.background_executor().spawn(async move {
            let dir = crate::workspace::export::export_directory(&configured)?;
            crate::workspace::export::save(&dir, &name, &content)
        });
        cx.spawn_in(window, async move |_, cx| {
            let result = write.await;
            let _ = cx.update(|window, cx| match result {
                Ok(path) => {
                    crate::toasts::show(
                        window,
                        cx,
                        ToastSpec::new(success_title, "Click to open folder").file(path),
                    );
                }
                Err(error) => {
                    crate::toasts::show(window, cx, ToastSpec::error("Export Failed", error));
                }
            });
        })
        .detach();
    }

    fn save_new_query(
        &mut self,
        tab_id: &str,
        name: String,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let connection = self.session.read(cx).connection().clone();
        let backend = cx.global::<crate::services::Services>().backend.clone();
        let (n, t) = (name.clone(), text);
        let task = backend.call(move |s| async move {
            dbplus_core::ops::saved::save_query(
                &s,
                n,
                t,
                connection.id,
                connection.database_name.clone().filter(|d| !d.is_empty()),
            )
            .await
        });
        let tab = tab_id.to_string();
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(id) => {
                    this.tabs.set_saved(&tab, id, &name);
                    if let Some(view) = this.query_views.get(&tab) {
                        view.update(cx, |v, cx| v.set_saved_query_id(Some(id), cx));
                    }
                    this.sidebar.update(cx, |s, cx| s.refresh(true, cx));
                    cx.notify();
                }
                Err(error) => {
                    crate::toasts::show(
                        window,
                        cx,
                        ToastSpec::error("Could not save query", error),
                    );
                }
            });
        })
        .detach();
    }

    fn update_saved_query(
        &mut self,
        tab_id: &str,
        id: i64,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self
            .tabs
            .get(tab_id)
            .map(|t| t.title.clone())
            .unwrap_or_default();
        let backend = cx.global::<crate::services::Services>().backend.clone();
        let task = backend.call(move |s| async move {
            dbplus_core::ops::saved::update_query(&s, id, name, text).await
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(()) => this.sidebar.update(cx, |s, cx| s.refresh(true, cx)),
                Err(error) => {
                    crate::toasts::show(
                        window,
                        cx,
                        ToastSpec::error("Could not update query", error),
                    );
                }
            });
        })
        .detach();
    }

    /// Opens a saved query's tab and runs it straight away (sidebar ▶ / context menu).
    pub(super) fn run_saved_query(
        &mut self,
        query: &dbplus_core::models::SavedQuery,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (id, _) = self.tabs.open_saved_query(query.id, &query.name);
        let view = self.ensure_query_view(&id, Some(query.id), window, cx);
        view.update(cx, |v, cx| v.run_all(window, cx));
    }

    pub(super) fn delete_saved_query(
        &mut self,
        query: dbplus_core::models::SavedQuery,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ask = crate::dialogs::confirm(
            window,
            cx,
            crate::dialogs::DialogOptions::new(
                "Delete saved query?",
                format!("\"{}\" will be permanently deleted.", query.name),
            )
            .confirm_label("Delete")
            .danger(),
        );
        let backend = cx.global::<crate::services::Services>().backend.clone();
        cx.spawn_in(window, async move |this, cx| {
            if !ask.await {
                return;
            }
            let id = query.id;
            let result = backend
                .call(move |s| async move { dbplus_core::ops::saved::delete_query(&s, id).await })
                .await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(()) => {
                    if let Some(tab) = this
                        .tabs
                        .all()
                        .iter()
                        .find(|t| t.saved_query_id == Some(id))
                        .map(|t| t.id.clone())
                    {
                        this.close_tab(&tab, cx);
                    }
                    this.sidebar.update(cx, |s, cx| s.refresh(true, cx));
                }
                Err(error) => {
                    crate::toasts::show(
                        window,
                        cx,
                        ToastSpec::error("Could not delete query", error),
                    );
                }
            });
        })
        .detach();
    }

    pub(super) fn open_pending_queries(&mut self, cx: &mut Context<Self>) {
        if self.pending_queries.is_empty() {
            return;
        }
        let queries: Vec<_> = self.sidebar.read(cx).queries().to_vec();
        for id in std::mem::take(&mut self.pending_queries) {
            if let Some(q) = queries.iter().find(|q| q.id == id) {
                self.tabs.open_saved_query(q.id, &q.name);
            }
        }
        cx.notify();
    }
}
