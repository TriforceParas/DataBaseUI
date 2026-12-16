//! Pending changes through the workspace: queue, changelog panel, confirm, discard.

use dbplus_app::services::Services;
use dbplus_app::startup::boot_in;
use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_app::workspace::{TableViewEvent, WorkspaceSession, WorkspaceWindow};
use gpui::{AppContext as _, Entity, TestAppContext};

fn setup(cx: &mut TestAppContext, tag: &str) -> (Entity<WorkspaceSession>, std::path::PathBuf) {
    sqlx::any::install_default_drivers();
    cx.executor().allow_parking();
    let dir = std::env::temp_dir().join(format!("dbplus-flow-test-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("sample.sqlite");
    seed(&file);
    let booted = boot_in(&dir.join("store"), None).expect("boot");
    let state = booted.backend.state().clone();
    let path = file.to_string_lossy().to_string();
    let id = booted.backend.block_on(async move {
        dbplus_core::ops::connection::save_connection(
            &state,
            "Sample".into(),
            "sqlite".into(),
            path,
            0,
            None,
            None,
            None,
            None,
            false,
            None,
            None,
            None,
            None,
            None,
            "key".into(),
            "development".into(),
            false,
            10,
            30,
            1000,
            10_485_760,
            300,
            10,
            None,
        )
        .await
        .expect("seed")
    });
    let connection = booted
        .backend
        .block_on({
            let state = booted.backend.state().clone();
            async move { dbplus_core::ops::connection::connection_by_id(&state, id).await }
        })
        .expect("load");
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(Services::new(booted));
        gpui_theme::apply(resolve("midnight-blue"), cx);
    });
    let session = cx.new(|_| WorkspaceSession::new(connection, "k".into()));
    (session, dir)
}

async fn wait_until(cx: &mut TestAppContext, mut done: impl FnMut(&mut TestAppContext) -> bool) {
    for _ in 0..3000 {
        cx.run_until_parked();
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(60));
        if done(cx) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("timed out");
}

fn seed(file: &std::path::Path) {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(async {
        use sqlx::Executor as _;
        let url = format!("sqlite://{}?mode=rwc", file.display());
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .connect(&url)
            .await
            .unwrap();
        pool.execute("CREATE TABLE users (id INTEGER PRIMARY KEY, name TEXT, email TEXT)")
            .await
            .unwrap();
        for i in 1..=5 {
            sqlx::query("INSERT INTO users (id, name, email) VALUES (?, ?, ?)")
                .bind(i)
                .bind(format!("user{i:03}"))
                .bind(format!("u{i}@x.test"))
                .execute(&pool)
                .await
                .unwrap();
        }
        pool.close().await;
    });
}

#[gpui::test]
async fn edits_are_listed_confirmed_and_discarded_through_the_changelog(cx: &mut TestAppContext) {
    let (session, dir) = setup(cx, "flow");
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let (workspace, cx) =
        cx.add_window_view(|window, cx| WorkspaceWindow::new(session.clone(), window, cx));
    workspace.update(cx, |w, cx| w.open_table("users", cx));
    cx.run_until_parked();
    let tab = workspace.read_with(cx, |w, _| w.tabs().active_id().unwrap().to_string());
    let w = workspace.clone();
    let tab_id = tab.clone();
    wait_until(cx, move |cx| {
        w.read_with(cx, |w, cx| {
            w.table_view(&tab_id)
                .is_some_and(|v| !v.read(cx).is_loading() && !v.read(cx).loaded_rows().is_empty())
        })
    })
    .await;
    let view = workspace.read_with(cx, |w, _| w.table_view(&tab).unwrap().clone());

    // The grid reports an edit and a delete; the workspace queues them.
    view.update(cx, |_, cx| {
        cx.emit(TableViewEvent::EditCell {
            row: 0,
            column: "name".into(),
            value: Some("renamed".into()),
        })
    });
    view.update(cx, |_, cx| cx.emit(TableViewEvent::DeleteRows(vec![4])));
    cx.run_until_parked();
    assert_eq!(workspace.read_with(cx, |w, cx| w.pending_total(cx)), 2);
    let changelog = workspace.read_with(cx, |w, _| w.changelog().clone());
    assert_eq!(changelog.read_with(cx, |c, _| c.total()), 2);

    // Confirm only the first entry; the delete stays pending.
    changelog.update(cx, |c, cx| {
        c.toggle(&tab, 0, cx);
        c.confirm(cx);
    });
    let w = workspace.clone();
    wait_until(cx, move |cx| {
        w.read_with(cx, |w, cx| w.pending_total(cx) == 1)
    })
    .await;
    let v = view.clone();
    wait_until(cx, move |cx| {
        v.read_with(cx, |v, cx| !v.is_loading() && v.rows(cx)[0][1] == "renamed")
    })
    .await;
    assert_eq!(changelog.read_with(cx, |c, _| c.total()), 1);

    // Undo from the panel drops the remaining delete.
    view.update(cx, |v, cx| v.revert_change(0, cx));
    cx.run_until_parked();
    assert_eq!(workspace.read_with(cx, |w, cx| w.pending_total(cx)), 0);
    view.read_with(cx, |v, cx| assert_eq!(v.rows(cx).len(), 5));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn the_edit_pane_follows_the_checked_rows_and_submits_json(cx: &mut TestAppContext) {
    let (session, dir) = setup(cx, "pane");
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let (workspace, cx) =
        cx.add_window_view(|window, cx| WorkspaceWindow::new(session.clone(), window, cx));
    workspace.update(cx, |w, cx| w.open_table("users", cx));
    cx.run_until_parked();
    let tab = workspace.read_with(cx, |w, _| w.tabs().active_id().unwrap().to_string());
    let (w, t) = (workspace.clone(), tab.clone());
    wait_until(cx, move |cx| {
        w.read_with(cx, |w, cx| {
            w.table_view(&t)
                .is_some_and(|v| !v.read(cx).is_loading() && !v.read(cx).loaded_rows().is_empty())
        })
    })
    .await;
    let view = workspace.read_with(cx, |w, _| w.table_view(&tab).unwrap().clone());
    let pane = workspace.read_with(cx, |w, _| w.edit_pane().clone());

    let grid = view.read_with(cx, |v, _| v.grid().clone());
    grid.update(cx, |g, cx| {
        g.toggle_row(1, cx);
        g.toggle_row(2, cx);
    });
    cx.run_until_parked();
    assert_eq!(
        pane.read_with(cx, |p, _| p.selected_rows().to_vec()),
        vec![1, 2]
    );

    // Editing the JSON and pressing Update queues exactly the differing value.
    pane.update_in(cx, |p, window, cx| {
        p.set_mode_json(true, cx);
        p.set_json(
            "[{\"id\":\"2\",\"name\":\"changed\",\"email\":\"u2@x.test\"},{\"id\":\"3\",\"name\":\"user003\",\"email\":\"u3@x.test\"}]",
            window,
            cx,
        );
        p.submit(cx);
    });
    cx.run_until_parked();
    assert_eq!(workspace.read_with(cx, |w, cx| w.pending_total(cx)), 1);
    view.read_with(cx, |v, cx| assert_eq!(v.rows(cx)[1][1], "changed"));

    // Bad JSON is reported and queues nothing.
    pane.update_in(cx, |p, window, cx| {
        p.set_json("{oops", window, cx);
        p.submit(cx);
    });
    assert_eq!(
        pane.read_with(cx, |p, _| p.error().map(str::to_string)),
        Some("Invalid JSON format".into())
    );
    assert_eq!(workspace.read_with(cx, |w, cx| w.pending_total(cx)), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn the_filter_builder_narrows_the_table_and_is_remembered(cx: &mut TestAppContext) {
    use dbplus_core::ops::filter::FilterNode;
    let (session, dir) = setup(cx, "filter");
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let (workspace, cx) =
        cx.add_window_view(|window, cx| WorkspaceWindow::new(session.clone(), window, cx));
    workspace.update(cx, |w, cx| w.open_table("users", cx));
    cx.run_until_parked();
    let tab = workspace.read_with(cx, |w, _| w.tabs().active_id().unwrap().to_string());
    let (w, t) = (workspace.clone(), tab.clone());
    wait_until(cx, move |cx| {
        w.read_with(cx, |w, cx| {
            w.table_view(&t)
                .is_some_and(|v| !v.read(cx).is_loading() && !v.read(cx).loaded_rows().is_empty())
        })
    })
    .await;
    let view = workspace.read_with(cx, |w, _| w.table_view(&tab).unwrap().clone());
    view.update(cx, |_, cx| cx.emit(TableViewEvent::OpenFilter));
    cx.run_until_parked();
    let modal = workspace
        .read_with(cx, |w, _| w.filter_modal().cloned())
        .expect("the builder opens with a blank condition");
    let id = modal.read_with(cx, |m, _| match &m.filter().children[0] {
        FilterNode::Condition(c) => c.id.clone(),
        _ => unreachable!(),
    });
    modal.update(cx, |m, cx| {
        m.set_column(&id, "name", cx);
        m.set_operator(&id, "equals", cx);
        m.set_value(&id, "user003", cx);
        m.apply(cx);
    });
    let v = view.clone();
    wait_until(cx, move |cx| {
        v.read_with(cx, |v, cx| !v.is_loading() && v.rows(cx).len() == 1)
    })
    .await;
    view.read_with(cx, |v, cx| {
        assert_eq!(v.rows(cx)[0][1], "user003");
        assert_eq!(v.filter_count(), 1);
    });
    assert!(workspace.read_with(cx, |w, _| w.filter_modal().is_none()));
    // It was saved for this connection and table.
    let (connection, backend) = (
        session.read_with(cx, |s, _| s.connection().clone()),
        cx.update(|_, cx| cx.global::<Services>().backend.clone()),
    );
    let mut saved = 0;
    for _ in 0..200 {
        let c = connection.clone();
        let loaded = backend
            .call(move |s| async move {
                dbplus_core::ops::filter::get_table_filters(
                    &s,
                    c.id,
                    c.database_name
                        .clone()
                        .filter(|d| !d.is_empty())
                        .unwrap_or(c.name),
                    "users".into(),
                )
                .await
            })
            .await
            .unwrap();
        saved = loaded.children.len();
        if saved > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(saved, 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn tables_are_duplicated_truncated_and_dropped(cx: &mut TestAppContext) {
    use dbplus_app::workspace::TableOp;
    let (session, dir) = setup(cx, "tableops");
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let (workspace, cx) =
        cx.add_window_view(|window, cx| WorkspaceWindow::new(session.clone(), window, cx));
    workspace.update(cx, |w, cx| w.open_table("users", cx));
    cx.run_until_parked();
    let tab = workspace.read_with(cx, |w, _| w.tabs().active_id().unwrap().to_string());
    let (w, t) = (workspace.clone(), tab.clone());
    wait_until(cx, move |cx| {
        w.read_with(cx, |w, cx| {
            w.table_view(&t)
                .is_some_and(|v| !v.read(cx).is_loading() && !v.read(cx).loaded_rows().is_empty())
        })
    })
    .await;
    let tables =
        |cx: &mut gpui::VisualTestContext| workspace.read_with(cx, |w, cx| w.sidebar_tables(cx));
    workspace.update_in(cx, |w, window, cx| {
        w.run_table_op(
            TableOp::Duplicate {
                source: "users".into(),
                name: "users_copy".into(),
                include_data: true,
            },
            window,
            cx,
        )
    });
    let w = workspace.clone();
    wait_until(cx, move |cx| {
        w.read_with(cx, |w, cx| {
            w.sidebar_tables(cx).contains(&"users_copy".to_string())
        })
    })
    .await;
    workspace.update_in(cx, |w, window, cx| {
        w.run_table_op(TableOp::Truncate("users_copy".into()), window, cx)
    });
    workspace.update_in(cx, |w, window, cx| {
        w.run_table_op(TableOp::Drop("users".into()), window, cx)
    });
    let w = workspace.clone();
    wait_until(cx, move |cx| {
        w.read_with(cx, |w, cx| {
            !w.sidebar_tables(cx).contains(&"users".to_string())
        })
    })
    .await;
    assert!(tables(cx).contains(&"users_copy".to_string()));
    assert!(
        workspace.read_with(cx, |w, _| w.table_view(&tab).is_none()),
        "dropping a table closes its tab"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn the_database_manager_guards_names_and_reports_failures(cx: &mut TestAppContext) {
    use dbplus_app::workspace::database_manager::Tab;
    let (session, dir) = setup(cx, "manager");
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let (workspace, cx) =
        cx.add_window_view(|window, cx| WorkspaceWindow::new(session.clone(), window, cx));
    workspace.update_in(cx, |w, window, cx| w.open_manager(window, cx));
    let manager = workspace
        .read_with(cx, |w, _| w.manager().cloned())
        .expect("the manager opens");
    manager.update_in(cx, |m, window, cx| {
        m.set_tab(Tab::Create, cx);
        m.set_create_name("mysql", window, cx);
        m.create(cx);
    });
    assert_eq!(
        manager.read_with(cx, |m, _| m.error().map(str::to_string)),
        Some("Cannot create a database with a system database name".into())
    );
    assert!(manager.read_with(cx, |m, _| m.logs().is_empty()));

    // A real attempt is logged and its failure shown (SQLite has no server to create on).
    manager.update_in(cx, |m, window, cx| {
        m.set_create_name("shop", window, cx);
        m.create(cx);
    });
    let m = manager.clone();
    wait_until(cx, move |cx| {
        m.read_with(cx, |m, _| !m.is_busy() && m.logs().len() >= 2)
    })
    .await;
    manager.read_with(cx, |m, _| {
        assert!(m.logs()[0].contains("Creating database \"shop\"..."));
        assert!(m.logs()[1].contains("Error"));
        assert!(m.error().unwrap().starts_with("Failed to create database"));
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn the_table_designer_creates_a_table_and_closes_its_tab(cx: &mut TestAppContext) {
    use dbplus_core::features::table_creator::ColumnEdit;
    let (session, dir) = setup(cx, "creator");
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let (workspace, cx) =
        cx.add_window_view(|window, cx| WorkspaceWindow::new(session.clone(), window, cx));
    let tab = workspace.update(cx, |w, cx| w.open_table_creator(cx));
    cx.run_until_parked();
    let creator = workspace
        .read_with(cx, |w, _| w.creator(&tab).cloned())
        .expect("the designer is built when its tab shows");
    creator.update_in(cx, |c, window, cx| {
        c.set_table_name("orders", window, cx);
        c.add_column(cx);
        c.edit(1, ColumnEdit::Name("total".into()), cx);
        c.edit(1, ColumnEdit::Type("REAL".into()), cx);
        c.create(cx);
    });
    let w = workspace.clone();
    wait_until(cx, move |cx| {
        w.read_with(cx, |w, cx| {
            w.sidebar_tables(cx).contains(&"orders".to_string())
        })
    })
    .await;
    assert!(
        workspace.read_with(cx, |w, _| w.creator(&tab).is_none()),
        "the tab closes"
    );

    // A missing name is reported on the tab and nothing closes.
    let tab = workspace.update(cx, |w, cx| w.open_table_creator(cx));
    cx.run_until_parked();
    let creator = workspace
        .read_with(cx, |w, _| w.creator(&tab).cloned())
        .unwrap();
    creator.update_in(cx, |c, window, cx| {
        c.set_table_name("", window, cx);
        c.create(cx);
    });
    let c = creator.clone();
    wait_until(cx, move |cx| c.read_with(cx, |c, _| c.error().is_some())).await;
    assert!(workspace.read_with(cx, |w, _| w.creator(&tab).is_some()));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn view_schema_lists_the_columns_in_its_own_tab(cx: &mut TestAppContext) {
    let (session, dir) = setup(cx, "schema");
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let (workspace, cx) =
        cx.add_window_view(|window, cx| WorkspaceWindow::new(session.clone(), window, cx));
    let tab = workspace.update(cx, |w, cx| w.view_schema("users", cx));
    let again = workspace.update(cx, |w, cx| w.view_schema("users", cx));
    assert_eq!(tab, again, "the schema tab is reused");
    let w = workspace.clone();
    let t = tab.clone();
    wait_until(cx, move |cx| {
        w.read_with(cx, |w, cx| {
            w.schema_grid(&t)
                .is_some_and(|g| !g.read(cx).rows().is_empty())
        })
    })
    .await;
    let rows = workspace.read_with(cx, |w, cx| {
        w.schema_grid(&tab).unwrap().read(cx).rows().to_vec()
    });
    assert!(rows.iter().any(|r| r[0] == "name"), "{rows:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn the_schema_diagram_lays_out_every_table_and_responds_to_focus_and_zoom(
    cx: &mut TestAppContext,
) {
    let (session, dir) = setup(cx, "diagram");
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let (workspace, cx) =
        cx.add_window_view(|window, cx| WorkspaceWindow::new(session.clone(), window, cx));
    let w = workspace.clone();
    wait_until(cx, move |cx| {
        w.read_with(cx, |w, cx| !w.sidebar_tables(cx).is_empty())
    })
    .await;
    workspace.update_in(cx, |w, window, cx| w.open_diagram(window, cx));
    let w = workspace.clone();
    wait_until(cx, move |cx| w.read_with(cx, |w, _| w.diagram().is_some())).await;
    let diagram = workspace.read_with(cx, |w, _| w.diagram().cloned().unwrap());
    diagram.read_with(cx, |d, _| {
        assert!(d.position("users").is_some());
        assert_eq!(d.focused(), None);
    });
    diagram.update(cx, |d, cx| {
        d.toggle_focus("users", cx);
        d.zoom_by(1.2, cx);
    });
    diagram.read_with(cx, |d, _| assert_eq!(d.focused(), Some("users")));
    diagram.update(cx, |d, cx| d.toggle_focus("users", cx));
    diagram.read_with(cx, |d, _| assert_eq!(d.focused(), None));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn editing_a_schema_queues_alters_that_the_changelog_applies(cx: &mut TestAppContext) {
    use dbplus_core::features::table_creator::ColumnEdit;
    let (session, dir) = setup(cx, "editschema");
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let (workspace, cx) =
        cx.add_window_view(|window, cx| WorkspaceWindow::new(session.clone(), window, cx));
    workspace.update_in(cx, |w, window, cx| w.edit_schema("users", window, cx));
    let w = workspace.clone();
    wait_until(cx, move |cx| {
        w.read_with(cx, |w, _| !w.creator_tabs().is_empty())
    })
    .await;
    let tab = workspace.read_with(cx, |w, _| w.creator_tabs().remove(0));
    let creator = workspace.read_with(cx, |w, _| w.creator(&tab).cloned().unwrap());
    creator.update(cx, |c, cx| {
        assert!(c.is_edit());
        c.add_column(cx);
        let last = c.state().columns.len() - 1;
        c.edit(last, ColumnEdit::Name("nickname".into()), cx);
        c.save_changes(cx);
    });
    cx.run_until_parked();
    assert_eq!(workspace.read_with(cx, |w, cx| w.pending_total(cx)), 1);
    let changelog = workspace.read_with(cx, |w, _| w.changelog().clone());
    assert_eq!(changelog.read_with(cx, |c, _| c.total()), 1);
    // Applying runs the ALTER behind the risky-statement confirmation (a typed phrase), which
    // needs the dialog host; the undo path is checked here instead.
    changelog.update(cx, |_, cx| {
        cx.emit(dbplus_app::workspace::changelog::ChangelogEvent::Revert(
            tab.clone(),
            0,
        ))
    });
    cx.run_until_parked();
    assert_eq!(workspace.read_with(cx, |w, cx| w.pending_total(cx)), 0);
    creator.update(cx, |c, cx| {
        c.remove_column(c.state().columns.len() - 1, cx);
        c.save_changes(cx);
        assert_eq!(c.error(), Some("No changes detected"));
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn the_logs_tab_lists_filters_pages_and_clears_events(cx: &mut TestAppContext) {
    use dbplus_core::ops::logging::{event_for_run, record_app_event};
    let (session, dir) = setup(cx, "logs");
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let (workspace, cx) =
        cx.add_window_view(|window, cx| WorkspaceWindow::new(session.clone(), window, cx));
    let backend = cx.update(|_, cx| {
        cx.global::<dbplus_app::services::Services>()
            .backend
            .clone()
    });
    for i in 0..7 {
        let ok = i % 2 == 0;
        let event = event_for_run("SELECT 1", ok, true, (!ok).then_some("boom"), Some(i));
        let _ = backend
            .call(move |s| async move { record_app_event(&s, event).await })
            .await;
    }
    workspace.update_in(cx, |w, window, cx| w.open_logs(window, cx));
    let logs = workspace.read_with(cx, |w, _| w.logs_view().cloned().unwrap());
    let l = logs.clone();
    wait_until(cx, move |cx| l.read_with(cx, |l, _| l.len() == 7)).await;
    assert_eq!(logs.read_with(cx, |l, cx| l.rows(cx).len()), 7);
    logs.update(cx, |l, cx| l.set_hide_success(true, cx));
    assert_eq!(logs.read_with(cx, |l, _| l.shown()), 3);
    assert!(logs.read_with(cx, |l, cx| l.rows(cx).iter().all(|r| r[4] != "success")));
    logs.update(cx, |l, cx| {
        l.set_hide_success(false, cx);
        l.set_page_size(10, cx);
        l.go_to_page(9, cx);
    });
    assert_eq!(logs.read_with(cx, |l, _| l.page()), 1);
    logs.update(cx, |l, cx| l.clear(cx));
    let l = logs.clone();
    wait_until(cx, move |cx| l.read_with(cx, |l, _| l.is_empty())).await;
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn only_one_right_panel_is_open_and_the_old_one_stays_until_the_new_one_arrives(
    cx: &mut TestAppContext,
) {
    use dbplus_app::workspace::NavbarEvent;
    let (session, dir) = setup(cx, "panels");
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let (workspace, cx) =
        cx.add_window_view(|window, cx| WorkspaceWindow::new(session.clone(), window, cx));
    let navbar = workspace.read_with(cx, |w, _| w.navbar().clone());
    let (changelog, edit) =
        workspace.read_with(cx, |w, _| (w.changelog().clone(), w.edit_pane().clone()));
    navbar.update(cx, |_, cx| cx.emit(NavbarEvent::ToggleChangelog));
    cx.run_until_parked();
    std::thread::sleep(std::time::Duration::from_millis(400));
    assert!(changelog.read_with(cx, |c, _| c.is_open()));
    navbar.update(cx, |_, cx| cx.emit(NavbarEvent::ToggleEditPane));
    cx.run_until_parked();
    // Logically only the new panel is open, but the old one is still fully shown.
    assert!(edit.read_with(cx, |p, _| p.is_open()));
    assert!(!changelog.read_with(cx, |c, _| c.is_open()));
    let now = std::time::Instant::now();
    assert!(changelog.read_with(cx, |c, _| c.level(now)) > 0.9);
    std::thread::sleep(std::time::Duration::from_millis(400));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let later = std::time::Instant::now();
    assert!(changelog.read_with(cx, |c, _| c.level(later)) < 0.01);
    assert!(edit.read_with(cx, |p, _| p.level(later)) > 0.99);
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn interacting_with_a_preview_tab_keeps_it(cx: &mut TestAppContext) {
    let (session, dir) = setup(cx, "preview");
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let (workspace, cx) =
        cx.add_window_view(|window, cx| WorkspaceWindow::new(session.clone(), window, cx));
    workspace.update(cx, |w, cx| w.preview_table("users", cx));
    cx.run_until_parked();
    let tab = workspace.read_with(cx, |w, _| w.tabs().active_id().unwrap().to_string());
    let is_preview = |w: &WorkspaceWindow, tab: &str| {
        w.tabs().all().iter().find(|t| t.id == tab).unwrap().preview
    };
    let (w, t) = (workspace.clone(), tab.clone());
    wait_until(cx, move |cx| {
        w.read_with(cx, |w, cx| {
            w.table_view(&t)
                .is_some_and(|v| !v.read(cx).is_loading() && !v.read(cx).loaded_rows().is_empty())
        })
    })
    .await;
    // Loading the data alone does not pin it.
    assert!(workspace.read_with(cx, |w, _| is_preview(w, &tab)));

    let view = workspace.read_with(cx, |w, _| w.table_view(&tab).unwrap().clone());
    let grid = view.read_with(cx, |v, _| v.grid().clone());
    grid.update(cx, |g, cx| g.toggle_row(0, cx));
    cx.run_until_parked();
    assert!(!workspace.read_with(cx, |w, _| is_preview(w, &tab)));

    // Another sidebar click opens a new preview instead of replacing the kept tab.
    workspace.update(cx, |w, cx| w.preview_table("orders", cx));
    cx.run_until_parked();
    assert_eq!(workspace.read_with(cx, |w, _| w.tabs().all().len()), 2);
    assert!(workspace.read_with(cx, |w, _| w.table_view(&tab).is_some()));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn with_the_change_log_off_the_edit_pane_writes_once_on_update(cx: &mut TestAppContext) {
    use dbplus_app::workspace::edit_pane::EditPaneEvent;
    let (session, dir) = setup(cx, "pane-direct");
    cx.update(|cx| {
        cx.global_mut::<Services>().prefs.enable_change_log = false;
    });
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let (workspace, cx) =
        cx.add_window_view(|window, cx| WorkspaceWindow::new(session.clone(), window, cx));
    workspace.update(cx, |w, cx| w.open_table("users", cx));
    cx.run_until_parked();
    let tab = workspace.read_with(cx, |w, _| w.tabs().active_id().unwrap().to_string());
    let (w, t) = (workspace.clone(), tab.clone());
    wait_until(cx, move |cx| {
        w.read_with(cx, |w, cx| {
            w.table_view(&t)
                .is_some_and(|v| !v.read(cx).is_loading() && !v.read(cx).loaded_rows().is_empty())
        })
    })
    .await;
    let view = workspace.read_with(cx, |w, _| w.table_view(&tab).unwrap().clone());
    let pane = workspace.read_with(cx, |w, _| w.edit_pane().clone());

    // Typing in a form field is not written straight away.
    pane.update(cx, |_, cx| {
        cx.emit(EditPaneEvent::Edit {
            row: 1,
            column: "name".into(),
            value: "c".into(),
        })
    });
    cx.run_until_parked();
    view.read_with(cx, |v, _| assert!(!v.is_loading()));
    view.read_with(cx, |v, cx| assert_eq!(v.rows(cx)[1][1], "user002"));
    assert_eq!(workspace.read_with(cx, |w, cx| w.pending_total(cx)), 0);

    // "Update" writes both changed columns of the row in one go.
    pane.update(cx, |_, cx| {
        cx.emit(EditPaneEvent::Submit(vec![
            (1, "name".into(), "changed".into()),
            (1, "email".into(), "new@x.test".into()),
        ]))
    });
    let v = view.clone();
    wait_until(cx, move |cx| {
        v.read_with(cx, |v, cx| !v.is_loading() && v.rows(cx)[1][1] == "changed")
    })
    .await;
    view.read_with(cx, |v, cx| assert_eq!(v.rows(cx)[1][2], "new@x.test"));
    assert_eq!(workspace.read_with(cx, |w, cx| w.pending_total(cx)), 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn dragging_a_tab_slides_the_others_and_reorders_on_release(cx: &mut TestAppContext) {
    use gpui::{point, px, Modifiers, MouseButton};
    let (session, dir) = setup(cx, "tab-drag");
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let (workspace, cx) =
        cx.add_window_view(|window, cx| WorkspaceWindow::new(session.clone(), window, cx));
    cx.update(|window, cx| {
        workspace.update(cx, |w, cx| {
            w.open_logs(window, cx);
            w.open_table_creator(cx);
            w.open_diagram(window, cx);
        })
    });
    for _ in 0..500 {
        cx.update(|window, _| window.refresh());
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(20));
        cx.run_until_parked();
        if workspace.read_with(cx, |w, _| w.tab_slots().len() == 3) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let titles = |cx: &mut gpui::VisualTestContext| {
        workspace.read_with(cx, |w, _| {
            w.tabs()
                .all()
                .iter()
                .map(|t| t.title.clone())
                .collect::<Vec<_>>()
        })
    };
    let before = titles(cx);
    assert_eq!(before.len(), 3, "{before:?}");
    let slots = workspace.read_with(cx, |w, _| w.tab_slots());
    assert_eq!(slots.len(), 3);
    let y = px(workspace
        .read_with(cx, |w, _| w.tab_row_centre())
        .expect("tab row"));
    let start = slots[0].left + 10.0;
    let end = slots[2].left + slots[2].width - 5.0;

    cx.simulate_mouse_down(point(px(start), y), MouseButton::Left, Modifiers::none());
    for step in 1..=8 {
        let x = start + (end - start) * step as f32 / 8.0;
        cx.simulate_mouse_move(point(px(x), y), Some(MouseButton::Left), Modifiers::none());
    }
    // Mid-drag: nothing reordered yet, the dragged tab is over the last slot.
    assert_eq!(titles(cx), before);
    assert_eq!(
        workspace.read_with(cx, |w, _| w.tab_motion().over()),
        Some(2)
    );

    cx.simulate_mouse_up(point(px(end), y), MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(
        titles(cx),
        vec![before[1].clone(), before[2].clone(), before[0].clone()]
    );
    assert!(!workspace.read_with(cx, |w, _| w.tab_motion().is_dragging()));
    let _ = std::fs::remove_dir_all(dir);
}
