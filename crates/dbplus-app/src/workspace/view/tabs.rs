//! Tabs: restoring and remembering them, opening and previewing tables, switching, pinning,
//! closing and reordering, and the table tab views.

use super::*;

impl WorkspaceWindow {
    /// Reopens the tabs remembered for this connection once, when the welcome screen asked for it
    /// ("Continue"). Saved queries wait until the sidebar has loaded them.
    pub(super) fn restore_tabs(&mut self, cx: &mut Context<Self>) {
        let id = self.session.read(cx).connection().id;
        let restore = update_settings(cx, |prefs| prefs.take_tab_restore_request(id));
        let remembered = Settings::get(cx).recall_tabs(id);
        self.remembered = remembered.clone();
        if !restore {
            return;
        }
        let database = self.current_database_name(cx);
        for tab in &remembered {
            match tab {
                RememberedTab::Table {
                    title,
                    database_name,
                } if database_name.as_deref().is_none_or(|d| d == database) => {
                    self.tabs.pin_table(&database, title);
                }
                RememberedTab::SavedQuery { saved_query_id, .. } => {
                    self.pending_queries.push(*saved_query_id);
                }
                _ => {}
            }
        }
        if let Some(first) = self.tabs.all().first().map(|t| t.id.clone()) {
            self.tabs.activate(&first);
        }
        self.sync_current_table(cx);
    }
}

impl WorkspaceWindow {
    /// Saves the open table and saved-query tabs when they changed.
    pub(super) fn persist_tabs(&mut self, cx: &mut Context<Self>) {
        if !self.pending_queries.is_empty() {
            return;
        }
        let current = self.current_database_name(cx);
        let tabs: Vec<RememberedTab> = self
            .tabs
            .all()
            .iter()
            .filter_map(|tab| match tab.kind {
                crate::workspace::tabs::TabKind::Table if !tab.preview => {
                    Some(RememberedTab::Table {
                        title: tab.title.clone(),
                        database_name: Some(
                            tab.database.clone().unwrap_or_else(|| current.clone()),
                        ),
                    })
                }
                crate::workspace::tabs::TabKind::Query => {
                    tab.saved_query_id
                        .map(|saved_query_id| RememberedTab::SavedQuery {
                            title: tab.title.clone(),
                            saved_query_id,
                        })
                }
                _ => None,
            })
            .collect();
        if tabs == self.remembered {
            return;
        }
        let id = self.session.read(cx).connection().id;
        update_settings(cx, |prefs| prefs.remember_tabs(id, tabs.clone()));
        self.remembered = tabs;
    }

    /// Opens (and pins) a table tab, as a double click in the sidebar does.
    pub fn open_table(&mut self, table: &str, cx: &mut Context<Self>) {
        let database = self.current_database_name(cx);
        self.tabs.pin_table(&database, table);
        self.sync_current_table(cx);
        cx.notify();
    }

    /// Shows a table in the preview tab, as a single click in the sidebar does.
    pub fn preview_table(&mut self, table: &str, cx: &mut Context<Self>) {
        let database = self.current_database_name(cx);
        let (_, dropped) = self.tabs.preview_table(&database, table);
        if let Some(old) = dropped {
            self.table_views.remove(&old);
            self.sync_changes(cx);
        }
        self.sync_current_table(cx);
        cx.notify();
    }
}

impl WorkspaceWindow {
    pub(in crate::workspace) fn activate_tab(&mut self, id: &str, cx: &mut Context<Self>) {
        self.tabs.activate(id);
        self.sync_current_table(cx);
        cx.notify();
    }

    pub(in crate::workspace) fn pin_tab(&mut self, id: &str, cx: &mut Context<Self>) {
        self.tabs.pin(id);
        cx.notify();
    }

    pub(in crate::workspace) fn close_tab(&mut self, id: &str, cx: &mut Context<Self>) {
        self.tabs.close(id);
        self.creators.remove(id);
        self.schema_grids.remove(id);
        if self.logs.as_ref().is_some_and(|(tab, _)| tab == id) {
            self.logs = None;
        }
        if self.diagram.as_ref().is_some_and(|(tab, _)| tab == id) {
            self.diagram = None;
        }
        self.table_views.remove(id);
        self.sync_changes(cx);
        self.query_views.remove(id);
        self.sync_current_table(cx);
        cx.notify();
    }

    pub(in crate::workspace) fn drag_tab(
        &mut self,
        from: usize,
        grab: f32,
        x: f32,
        cx: &mut Context<Self>,
    ) {
        let ids = self.tab_ids();
        let drawn = self.tab_slots();
        self.tab_motion
            .drag_to(&ids, &drawn, from, grab, x, std::time::Instant::now());
        cx.notify();
    }

    /// The drag ended (dropped on the strip or released anywhere: like dnd-kit with its
    /// horizontal-axis modifier, the last slot the tab was over counts).
    pub(in crate::workspace) fn finish_tab_drag(&mut self, cx: &mut Context<Self>) {
        let ids = self.tab_ids();
        if let Some((from, to)) = self.tab_motion.finish(&ids, std::time::Instant::now()) {
            self.reorder_tabs(from, to, cx);
        }
        cx.notify();
    }

    /// Where the tabs were last drawn and the drag in progress (tests).
    pub fn tab_motion(&self) -> &crate::workspace::tab_motion::TabMotion {
        &self.tab_motion
    }

    /// Where the tabs are drawn now, in window pixels.
    pub fn tab_slots(&self) -> Vec<crate::workspace::tab_motion::Slot> {
        crate::workspace::tab_bar::slots(&self.tabs_scroll, self.tabs.all().len())
    }

    /// Vertical centre of the tab row, in window pixels (tests).
    pub fn tab_row_centre(&self) -> Option<f32> {
        self.tabs_scroll
            .bounds_for_item(0)
            .map(|b| f32::from(b.center().y))
    }

    fn tab_ids(&self) -> Vec<String> {
        self.tabs.all().iter().map(|t| t.id.clone()).collect()
    }

    pub(in crate::workspace) fn reorder_tabs(
        &mut self,
        from: usize,
        to: usize,
        cx: &mut Context<Self>,
    ) {
        self.tabs.reorder(from, to);
        cx.notify();
    }

    pub(super) fn current_database_name(&self, cx: &App) -> String {
        crate::workspace::sidebar::model::current_database(self.session.read(cx).connection())
            .unwrap_or_default()
    }

    pub(super) fn sync_current_table(&mut self, cx: &mut Context<Self>) {
        self.sync_edit_pane(cx);
        let table = self
            .tabs
            .active()
            .filter(|t| t.kind == crate::workspace::tabs::TabKind::Table)
            .map(|t| t.title.clone());
        self.sidebar
            .update(cx, |s, cx| s.set_current_table(table, cx));
    }

    /// The table view of a tab, created on first use and kept while the tab lives.
    pub(super) fn ensure_table_view(
        &mut self,
        id: &str,
        table: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<TableView> {
        if let Some(view) = self.table_views.get(id) {
            return view.clone();
        }
        let session = self.session.clone();
        let table = table.to_string();
        let view = cx.new(|cx| TableView::new(session, table, window, cx));
        let tab = id.to_string();
        cx.subscribe_in(
            &view,
            window,
            move |this, view, event: &TableViewEvent, window, cx| match event {
                TableViewEvent::Logged {
                    query,
                    ok,
                    error,
                    rows,
                } => {
                    this.record_run(query, *ok, true, error.as_deref(), *rows, cx);
                }
                TableViewEvent::InsertRow => this.on_insert_row(&tab, window, cx),
                TableViewEvent::DeleteRows(rows) => {
                    this.on_delete_rows(&tab, rows.clone(), window, cx)
                }
                TableViewEvent::EditCell { row, column, value } => {
                    this.on_edit_cell(&tab, *row, column.clone(), value.clone(), window, cx)
                }
                TableViewEvent::RestoreRow(row) => view.update(cx, |v, cx| v.restore_row(*row, cx)),
                // Interacting with a preview tab keeps it, so a later
                // sidebar click cannot replace it and drop its selection or pending edits.
                TableViewEvent::ChangesChanged => {
                    if !view.read(cx).changes().is_empty() {
                        this.tabs.pin(&tab);
                    }
                    this.sync_changes(cx)
                }
                TableViewEvent::SelectionChanged => {
                    if !view.read(cx).checked_rows(cx).is_empty() {
                        this.tabs.pin(&tab);
                    }
                    this.sync_edit_pane(cx)
                }
                TableViewEvent::OpenFilter => this.open_filter(&tab, window, cx),
                TableViewEvent::ExportReady {
                    extension, text, ..
                } => {
                    let title = view.read(cx).table().to_string();
                    this.export_file(&title, extension, text.clone(), "Export Saved", window, cx);
                }
                TableViewEvent::ExportFailed(error) => {
                    crate::toasts::show(
                        window,
                        cx,
                        ToastSpec::error("Export Failed", error.clone()),
                    );
                }
            },
        )
        .detach();
        self.table_views.insert(id.to_string(), view.clone());
        self.load_saved_filters(id, cx);
        view
    }
}
