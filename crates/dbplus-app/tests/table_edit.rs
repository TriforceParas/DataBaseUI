//! Editing in a table tab: queued edits, inserts and deletes, the cell editor, and applying the batch.

use dbplus_app::services::Services;
use dbplus_app::startup::boot_in;
use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_app::workspace::{TableView, WorkspaceSession};
use gpui::{AppContext as _, Entity, TestAppContext};

fn setup(cx: &mut TestAppContext, tag: &str) -> (Entity<WorkspaceSession>, std::path::PathBuf) {
    cx.executor().allow_parking();
    let dir = std::env::temp_dir().join(format!("dbplus-edit-test-{}-{tag}", std::process::id()));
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
        dbplus_app::app::bind_global_keys(cx);
        dbplus_app::app::install_globals(booted, cx);
        gpui_theme::apply(resolve("midnight-blue"), cx);
    });
    let session = cx.new(|_| WorkspaceSession::new(connection, "k".into()));
    (session, dir)
}

async fn wait_until(cx: &mut TestAppContext, mut done: impl FnMut(&mut TestAppContext) -> bool) {
    for _ in 0..3000 {
        cx.run_until_parked();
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

async fn open_table(
    cx: &mut TestAppContext,
    tag: &str,
) -> (
    gpui::WindowHandle<gpui::Empty>,
    Entity<TableView>,
    Entity<WorkspaceSession>,
    std::path::PathBuf,
) {
    let (session, dir) = setup(cx, tag);
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let window = cx.add_window(|_, _| gpui::Empty);
    let view = window
        .update(cx, |_, window, cx| {
            let session = session.clone();
            cx.new(|cx| TableView::new(session, "users".into(), window, cx))
        })
        .unwrap();
    let v = view.clone();
    wait_until(cx, move |cx| v.read_with(cx, |v, _| !v.is_loading())).await;
    (window, view, session, dir)
}

#[gpui::test]
async fn edits_inserts_and_deletes_are_queued_shown_and_applied(cx: &mut TestAppContext) {
    let (_window, view, session, dir) = open_table(cx, "queue").await;

    view.update(cx, |v, cx| {
        v.queue_edit(0, "name", Some("renamed".into()), cx);
        let index = v.queue_insert(cx);
        assert_eq!(index, 5, "inserted rows follow the five loaded rows");
        v.queue_edit(index, "id", Some("6".into()), cx);
        v.queue_edit(index, "name", Some("new".into()), cx);
        v.queue_delete(&[4], cx);
    });
    view.read_with(cx, |v, cx| {
        assert_eq!(
            v.changes().len(),
            3,
            "edits to a new row go into the insert"
        );
        let rows = v.rows(cx);
        assert_eq!(rows.len(), 6);
        assert_eq!(
            rows[0][1], "renamed",
            "the edit is shown before it is applied"
        );
        assert_eq!(rows[5][1], "new");
    });

    // Apply exactly what the changelog would.
    let (batch, session_id) = view.read_with(cx, |v, cx| {
        let columns = v.loaded_columns().to_vec();
        (
            v.changes().batch("users", &columns, None),
            session.read(cx).session_id().unwrap().clone(),
        )
    });
    assert_eq!(batch.len(), 3);
    let backend = cx.update(|cx| cx.global::<Services>().backend.clone());
    let task = backend.call(move |s| async move {
        dbplus_core::ops::crud::apply_batch_changes(&s, session_id, batch, None).await
    });
    let affected = task.await.expect("batch applies");
    assert_eq!(affected, 3);

    view.update(cx, |v, cx| {
        v.discard_changes(cx);
        v.reload(cx);
    });
    let v = view.clone();
    wait_until(cx, move |cx| v.read_with(cx, |v, _| !v.is_loading())).await;
    view.read_with(cx, |v, cx| {
        let rows = v.rows(cx);
        assert_eq!(rows.len(), 5, "one deleted, one inserted");
        assert_eq!(rows[0][1], "renamed");
        assert!(rows.iter().any(|r| r[0] == "6" && r[1] == "new"));
        assert!(!rows.iter().any(|r| r[0] == "5"));
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn the_cell_editor_saves_with_enter_and_cancels_with_escape(cx: &mut TestAppContext) {
    use dbplus_app::workspace::grid::model::Cell;
    use dbplus_app::workspace::TableViewEvent;
    let (window, view, _session, dir) = open_table(cx, "editor").await;
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = seen.clone();
    let _sub = cx.update(|cx| {
        cx.subscribe(&view, move |_, event: &TableViewEvent, _| {
            if let TableViewEvent::EditCell { row, column, value } = event {
                sink.borrow_mut()
                    .push((*row, column.clone(), value.clone()));
            }
        })
    });
    let grid = view.read_with(cx, |v, _| v.grid().clone());
    let _ = window.update(cx, |_, window, cx| {
        grid.update(cx, |g, cx| {
            g.start_edit(Cell { row: 1, col: 1 }, window, cx);
            g.set_editor_text("typed", window, cx);
            g.finish_edit(true, window, cx);
        })
    });
    let _ = window.update(cx, |_, window, cx| {
        grid.update(cx, |g, cx| {
            g.start_edit(Cell { row: 2, col: 1 }, window, cx);
            g.set_editor_text("ignored", window, cx);
            g.finish_edit(false, window, cx);
            g.start_edit(Cell { row: 3, col: 2 }, window, cx);
            g.set_editor_text("NULL", window, cx);
            g.finish_edit(true, window, cx);
        })
    });
    cx.run_until_parked();
    assert_eq!(
        *seen.borrow(),
        vec![
            (1, "name".to_string(), Some("typed".to_string())),
            (3, "email".to_string(), None),
        ]
    );
    grid.read_with(cx, |g, _| assert!(!g.is_editing()));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn shift_enter_in_the_cell_editor_adds_a_line_and_enter_saves(cx: &mut TestAppContext) {
    use dbplus_app::workspace::grid::model::Cell;
    use dbplus_app::workspace::TableViewEvent;
    let (session, dir) = setup(cx, "shift-enter");
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let (view, vcx) =
        cx.add_window_view(|window, cx| TableView::new(session, "users".into(), window, cx));
    for _ in 0..3000 {
        vcx.run_until_parked();
        if view.read_with(vcx, |v, _| !v.is_loading()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = seen.clone();
    let _sub = vcx.update(|_, cx| {
        cx.subscribe(&view, move |_, event: &TableViewEvent, _| {
            if let TableViewEvent::EditCell { value, .. } = event {
                sink.borrow_mut().push(value.clone());
            }
        })
    });
    let grid = view.read_with(vcx, |v, _| v.grid().clone());
    vcx.update(|window, cx| {
        grid.update(cx, |g, cx| {
            g.start_edit(Cell { row: 1, col: 1 }, window, cx);
        })
    });
    let original = grid.read_with(vcx, |g, cx| g.editor_text(cx)).unwrap();
    let expected = format!("{original}\nb");
    vcx.run_until_parked();
    press_native(vcx, "shift-enter");
    vcx.simulate_input("b");
    grid.read_with(vcx, |g, cx| {
        assert!(g.is_editing(), "Shift+Enter must not save");
        assert_eq!(g.editor_text(cx).as_deref(), Some(expected.as_str()));
    });
    assert!(seen.borrow().is_empty());
    press_native(vcx, "enter");
    vcx.run_until_parked();
    grid.read_with(vcx, |g, _| assert!(!g.is_editing()));
    assert_eq!(*seen.borrow(), vec![Some(expected)]);
    let _ = std::fs::remove_dir_all(dir);
}

/// A real key press. `simulate_keystrokes` also feeds Enter through the simulated IME as "\n",
/// which a native keyboard never does (gpui-kit's own test helper sidesteps it the same way).
fn press_native(cx: &mut gpui::VisualTestContext, key: &'static str) {
    use gpui::InputEvent as _;
    let keystroke = gpui::Keystroke::parse(key).unwrap();
    cx.update(|window, cx| {
        window.dispatch_event(
            gpui::KeyDownEvent {
                keystroke: keystroke.clone(),
                is_held: false,
                prefer_character_input: false,
            }
            .to_platform_input(),
            cx,
        );
        window.dispatch_event(gpui::KeyUpEvent { keystroke }.to_platform_input(), cx);
    });
    cx.run_until_parked();
}
