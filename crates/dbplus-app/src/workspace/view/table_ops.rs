//! Table operations from the sidebar menu: duplicate, truncate and drop.

use super::*;
use crate::dialogs::{self, DialogOptions};
use crate::workspace::database_manager::{DatabaseManager, ManagerEvent};
use crate::workspace::duplicate_dialog::{DuplicateDialog, DuplicateEvent};

/// The text shown for the two confirms.
pub fn confirm_text(drop: bool, table: &str) -> (&'static str, String, &'static str) {
    if drop {
        (
            "Drop Table",
            format!(
                "Are you sure you want to drop table \"{table}\"? This action cannot be undone."
            ),
            "Drop",
        )
    } else {
        (
            "Truncate Table",
            format!("Are you sure you want to truncate table \"{table}\"? All data will be lost."),
            "Truncate",
        )
    }
}

impl WorkspaceWindow {
    /// "Schema": loads every table's columns, then shows the relationship diagram.
    pub fn open_diagram(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let tables = self.sidebar_tables(cx);
        let (id, db) = {
            let c = self.session.read(cx).connection();
            (c.id, c.database_name.clone())
        };
        let list = tables.clone();
        let backend = cx.global::<crate::services::Services>().backend.clone();
        let task = backend.call(move |s| async move {
            let c = dbplus_core::ops::connection::get_connection_string(&s, id, db).await?;
            let mut schemas = std::collections::HashMap::new();
            for table in list {
                // A table that cannot be read is left out.
                if let Ok(schema) =
                    dbplus_core::ops::db_ops::get_table_schema(&s, c.clone(), table.clone()).await
                {
                    schemas.insert(table, schema);
                }
            }
            Ok::<_, String>(schemas)
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(schemas) = task.await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                let database = crate::workspace::sidebar::model::current_database(
                    this.session.read(cx).connection(),
                );
                let tab = this.tabs.open_singleton(
                    crate::workspace::tabs::TabKind::SchemaDiagram,
                    "Database Schema",
                    database.as_deref(),
                );
                let diagram = match &this.diagram {
                    Some((existing, d)) if *existing == tab => d.clone(),
                    _ => {
                        let d = cx.new(|_| crate::workspace::schema_diagram::SchemaDiagram::new());
                        cx.subscribe_in(&d, window, |this, _, event, window, cx| match event {
                            crate::workspace::schema_diagram::DiagramEvent::OpenTable(table) => {
                                let table = table.clone();
                                this.open_table(&table, cx);
                            }
                            crate::workspace::schema_diagram::DiagramEvent::SaveImage => {
                                this.save_diagram_image(window, cx)
                            }
                        })
                        .detach();
                        d
                    }
                };
                diagram.update(cx, |d, cx| d.set_data(tables, schemas, cx));
                this.diagram = Some((tab, diagram));
                cx.notify();
            });
        })
        .detach();
    }

    /// "Save Image": the diagram as a 2x PNG in `Pictures/SQL-UI`.
    pub(super) fn save_diagram_image(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use crate::workspace::diagram_export as export;
        let Some((_, diagram)) = &self.diagram else {
            return;
        };
        let (cards, lines) = diagram.read(cx).snapshot();
        let tokens = *cx.global::<crate::theme::gpui_theme::AppTheme>().tokens();
        let name = format!(
            "schema-diagram-{}.png",
            chrono::Local::now().format("%Y-%m-%d_%H-%M-%S")
        );
        // In-app progress (G-08).
        crate::ui::loader::set(
            window,
            cx,
            Some(
                crate::ui::loader::LoaderSpec::new("Creating your diagram")
                    .detail("Rendering tables and relationships to PNG.")
                    .icon(crate::ui::loader::LoaderIcon::Diagram),
            ),
        );
        let task = cx.background_spawn(async move {
            let (svg, _, _) = export::svg(&cards, &lines, &tokens, 40.0);
            let bytes = export::png(&svg, 2.0)?;
            export::write(&export::pictures_directory()?, &name, &bytes)
        });
        cx.spawn_in(window, async move |_, cx| {
            let result = task.await;
            let _ = cx.update(|window, cx| {
                crate::ui::loader::set(window, cx, None);
                let spec = match result {
                    Ok(path) => crate::toasts::ToastSpec::new(
                        "Image saved",
                        format!("Saved to {}", path.display()),
                    )
                    .file(path),
                    Err(error) => crate::toasts::ToastSpec::error("Could not save image", error),
                };
                crate::toasts::show(window, cx, spec);
            });
        })
        .detach();
    }

    /// The Logs tab (one per window); opening it again reloads the events.
    pub fn open_logs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = self
            .tabs
            .open_singleton(crate::workspace::tabs::TabKind::Logs, "Logs", None);
        if let Some((tab, view)) = &self.logs {
            if *tab == id {
                view.update(cx, |l, cx| l.refresh(cx));
                cx.notify();
                return;
            }
        }
        let view = cx.new(|cx| crate::workspace::logs_view::LogsView::new(window, cx));
        cx.subscribe_in(&view, window, |this, _, event, window, cx| {
            let crate::workspace::logs_view::LogsEvent::Export(format, text) = event;
            this.export_file(
                "logs",
                format.extension(),
                text.clone(),
                "Export Saved",
                window,
                cx,
            );
        })
        .detach();
        self.logs = Some((id, view));
        cx.notify();
    }

    pub fn logs_view(&self) -> Option<&Entity<crate::workspace::logs_view::LogsView>> {
        self.logs.as_ref().map(|(_, v)| v)
    }

    /// "View schema": a tab listing the table's columns.
    pub fn view_schema(&mut self, table: &str, cx: &mut Context<Self>) -> String {
        let database =
            crate::workspace::sidebar::model::current_database(self.session.read(cx).connection());
        let title = format!("Schema: {table}");
        let id = self.tabs.open_singleton(
            crate::workspace::tabs::TabKind::SchemaInfo,
            &title,
            database.as_deref(),
        );
        let grid = self
            .schema_grids
            .entry(id.clone())
            .or_insert_with(|| cx.new(crate::workspace::grid::view::DataGrid::new))
            .clone();
        let (cid, db) = (
            self.session.read(cx).connection().id,
            self.session.read(cx).connection().database_name.clone(),
        );
        let name = table.to_string();
        let backend = cx.global::<crate::services::Services>().backend.clone();
        let task = backend.call(move |s| async move {
            let c = dbplus_core::ops::connection::get_connection_string(&s, cid, db).await?;
            dbplus_core::ops::db_ops::get_table_schema(&s, c, name).await
        });
        let statement = format!("SHOW COLUMNS FROM {table}");
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(schema) => {
                    grid.update(cx, |g, cx| {
                        g.set_data(
                            crate::workspace::schema_info::columns(),
                            crate::workspace::schema_info::rows(&schema),
                            &[],
                            &[],
                            false,
                            cx,
                        )
                    });
                    this.record_run(&statement, true, true, None, 0, cx);
                }
                Err(e) => this.record_run(&statement, false, true, Some(e.message()), 0, cx),
            });
        })
        .detach();
        cx.notify();
        id
    }

    /// "New table": a designer tab (the "+" on the tab bar).
    pub fn open_table_creator(&mut self, cx: &mut Context<Self>) -> String {
        let database = self.session.read(cx).connection().database_name.clone();
        let id = self.tabs.add_table_creator(database);
        cx.notify();
        id
    }

    /// The designer for a "New Table" tab; it keeps its state while other tabs are shown.
    pub(super) fn ensure_creator(
        &mut self,
        tab_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<crate::workspace::table_creator::TableCreator> {
        if let Some(existing) = self.creators.get(tab_id) {
            return existing.clone();
        }
        let connection = self.session.read(cx).connection().clone();
        let database = crate::workspace::sidebar::model::current_database(&connection);
        let creator = cx.new(|cx| {
            crate::workspace::table_creator::TableCreator::new(
                &connection.db_type,
                connection.id,
                database,
                window,
                cx,
            )
        });
        self.watch_creator(tab_id, &creator, window, cx);
        self.creators.insert(tab_id.to_string(), creator.clone());
        creator
    }

    pub fn creator_tabs(&self) -> Vec<String> {
        self.creators.keys().cloned().collect()
    }

    fn watch_creator(
        &mut self,
        tab_id: &str,
        creator: &Entity<crate::workspace::table_creator::TableCreator>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::workspace::table_creator::CreatorEvent;
        let tab = tab_id.to_string();
        cx.subscribe_in(creator, window, move |this, _, event, _, cx| match event {
            CreatorEvent::Created(_) => {
                this.sidebar.update(cx, |s, cx| s.refresh(true, cx));
                this.close_tab(&tab, cx);
            }
            CreatorEvent::SchemaChanged => {
                this.sync_changes(cx);
                if this
                    .creators
                    .get(&tab)
                    .is_some_and(|c| !c.read(cx).pending().is_empty())
                {
                    this.set_changelog_open(true, cx);
                }
            }
        })
        .detach();
    }

    /// "Edit schema": loads the table's columns into a new designer tab.
    pub fn edit_schema(&mut self, table: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (id, db, engine) = {
            let c = self.session.read(cx).connection();
            (c.id, c.database_name.clone(), c.db_type.clone())
        };
        let name = table.to_string();
        let backend = cx.global::<crate::services::Services>().backend.clone();
        let (cdb, cname) = (db.clone(), name.clone());
        let task = backend.call(move |s| async move {
            let c = dbplus_core::ops::connection::get_connection_string(&s, id, cdb).await?;
            dbplus_core::ops::db_ops::get_table_schema(&s, c, cname).await
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(schema) => {
                    let database = crate::workspace::sidebar::model::current_database(
                        this.session.read(cx).connection(),
                    );
                    let tab = this.tabs.add_table_editor(&name, db.clone());
                    let creator = cx.new(|cx| {
                        crate::workspace::table_creator::TableCreator::new_edit(
                            &engine, id, database, &name, &schema, window, cx,
                        )
                    });
                    this.watch_creator(&tab, &creator, window, cx);
                    this.creators.insert(tab, creator);
                    cx.notify();
                }
                Err(error) => {
                    let alert = dialogs::alert(
                        window,
                        cx,
                        DialogOptions::new("Could not load table schema", error).danger(),
                    );
                    cx.spawn(async move |_, _| alert.await).detach();
                }
            });
        })
        .detach();
    }

    /// Opens the database manager (the sidebar menu only offers it where the engine allows).
    pub fn open_manager(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.manager.is_some() {
            return;
        }
        let connection = self.session.read(cx).connection().clone();
        let manager = cx.new(|cx| DatabaseManager::new(connection, window, cx));
        cx.subscribe_in(
            &manager,
            window,
            |this, _, event: &ManagerEvent, _, cx| match event {
                ManagerEvent::Close => {
                    this.manager = None;
                    cx.notify();
                }
                ManagerEvent::Changed => this.sidebar.update(cx, |s, cx| s.refresh(true, cx)),
            },
        )
        .detach();
        self.manager = Some(manager);
        cx.notify();
    }

    pub(super) fn duplicate_table(
        &mut self,
        table: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let existing = crate::workspace::sidebar::model::all_tables(self.sidebar.read(cx).data());
        let source = table.to_string();
        let dialog = cx.new(|cx| DuplicateDialog::new(&source, existing, window, cx));
        cx.subscribe_in(
            &dialog,
            window,
            move |this, _, event: &DuplicateEvent, window, cx| {
                this.duplicate_dialog = None;
                if let DuplicateEvent::Confirm { name, include_data } = event {
                    this.run_table_op(
                        TableOp::Duplicate {
                            source: source.clone(),
                            name: name.clone(),
                            include_data: *include_data,
                        },
                        window,
                        cx,
                    );
                }
                cx.notify();
            },
        )
        .detach();
        self.duplicate_dialog = Some(dialog);
        cx.notify();
    }

    pub(super) fn confirm_table_op(
        &mut self,
        table: &str,
        drop: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (title, message, label) = confirm_text(drop, table);
        let ask = dialogs::confirm(
            window,
            cx,
            DialogOptions::new(title, message)
                .confirm_label(label)
                .danger(),
        );
        let table = table.to_string();
        cx.spawn_in(window, async move |this, cx| {
            if ask.await {
                let _ = this.update_in(cx, |this, window, cx| {
                    let op = if drop {
                        TableOp::Drop(table)
                    } else {
                        TableOp::Truncate(table)
                    };
                    this.run_table_op(op, window, cx);
                });
            }
        })
        .detach();
    }

    pub fn run_table_op(&mut self, op: TableOp, window: &mut Window, cx: &mut Context<Self>) {
        let (id, database) = {
            let c = self.session.read(cx).connection();
            (c.id, c.database_name.clone())
        };
        let (statement, table, failure) = op.describe();
        let backend = cx.global::<crate::services::Services>().backend.clone();
        let task_op = op.clone();
        let task = backend.call(move |s| async move {
            let connection =
                dbplus_core::ops::connection::get_connection_string(&s, id, database).await?;
            match task_op {
                TableOp::Duplicate {
                    source,
                    name,
                    include_data,
                } => {
                    dbplus_core::ops::db_ops::duplicate_table(
                        &s,
                        connection,
                        source,
                        name,
                        include_data,
                    )
                    .await
                }
                TableOp::Truncate(t) => {
                    dbplus_core::ops::db_ops::truncate_table(&s, connection, t).await
                }
                TableOp::Drop(t) => dbplus_core::ops::db_ops::drop_table(&s, connection, t).await,
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(()) => {
                    this.record_run(&statement, true, !table.is_empty(), None, 0, cx);
                    if let TableOp::Drop(name) = &op {
                        let ids: Vec<String> = this
                            .tabs
                            .all()
                            .iter()
                            .filter(|t| {
                                t.kind == crate::workspace::tabs::TabKind::Table && &t.title == name
                            })
                            .map(|t| t.id.clone())
                            .collect();
                        for tab in ids {
                            this.close_tab(&tab, cx);
                        }
                    }
                    this.sidebar.update(cx, |s, cx| s.refresh(true, cx));
                    if let TableOp::Truncate(name) = &op {
                        for view in this.table_views_for(name) {
                            view.update(cx, |v, cx| v.reload(cx));
                        }
                    }
                }
                Err(error) => {
                    this.record_run(
                        &statement,
                        false,
                        !table.is_empty(),
                        Some(error.message()),
                        0,
                        cx,
                    );
                    let alert =
                        dialogs::alert(window, cx, DialogOptions::new(failure, error).danger());
                    cx.spawn(async move |_, _| alert.await).detach();
                }
            });
        })
        .detach();
    }

    fn table_views_for(&self, table: &str) -> Vec<Entity<crate::workspace::table_view::TableView>> {
        self.tabs
            .all()
            .iter()
            .filter(|t| t.kind == crate::workspace::tabs::TabKind::Table && t.title == table)
            .filter_map(|t| self.table_views.get(&t.id).cloned())
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TableOp {
    Duplicate {
        source: String,
        name: String,
        include_data: bool,
    },
    Truncate(String),
    Drop(String),
}

impl TableOp {
    /// (logged statement, table, alert title on failure)
    pub fn describe(&self) -> (String, String, &'static str) {
        match self {
            TableOp::Duplicate { source, name, .. } => (
                format!("CREATE TABLE {name} LIKE {source}"),
                name.clone(),
                "Duplicate failed",
            ),
            TableOp::Truncate(t) => (
                format!("TRUNCATE TABLE {t}"),
                t.clone(),
                "Could not truncate table",
            ),
            TableOp::Drop(t) => (format!("DROP TABLE {t}"), t.clone(), "Could not drop table"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{confirm_text, TableOp};

    #[test]
    fn confirms_use_the_react_wording() {
        let (title, message, label) = confirm_text(true, "users");
        assert_eq!((title, label), ("Drop Table", "Drop"));
        assert_eq!(
            message,
            "Are you sure you want to drop table \"users\"? This action cannot be undone."
        );
        let (title, message, label) = confirm_text(false, "users");
        assert_eq!((title, label), ("Truncate Table", "Truncate"));
        assert!(message.ends_with("All data will be lost."));
    }

    #[test]
    fn logged_statements_match_the_react_log() {
        let op = TableOp::Duplicate {
            source: "a".into(),
            name: "b".into(),
            include_data: false,
        };
        assert_eq!(op.describe().0, "CREATE TABLE b LIKE a");
        assert_eq!(
            TableOp::Drop("t".into()).describe().2,
            "Could not drop table"
        );
    }
}
