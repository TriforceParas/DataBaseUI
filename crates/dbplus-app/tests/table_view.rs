//! The table view against a throw-away SQLite file: paging, sorting, selection and copy.

use dbplus_app::startup::boot_in;
use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_app::workspace::{TableView, WorkspaceSession};
use gpui::{AppContext as _, Entity, TestAppContext};

fn setup(cx: &mut TestAppContext, tag: &str) -> (Entity<WorkspaceSession>, std::path::PathBuf) {
    cx.executor().allow_parking();
    let dir = std::env::temp_dir().join(format!("dbplus-ws-test-{}-{tag}", std::process::id()));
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
        pool.execute("CREATE TABLE loans (id INTEGER PRIMARY KEY, amount REAL, due TEXT)")
            .await
            .unwrap();
        for i in 1..=450 {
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
async fn a_table_view_pages_sorts_selects_and_copies(cx: &mut TestAppContext) {
    let (session, dir) = setup(cx, "table");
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
    view.read_with(cx, |v, cx| {
        assert_eq!(v.columns(cx), ["id", "name", "email"]);
        assert_eq!(v.rows(cx).len(), 200);
        assert_eq!(v.total(), 450);
        assert_eq!(v.page(), 1);
        assert!(v.error().is_none());
    });

    view.update(cx, |v, cx| v.go_to_page(3, cx));
    let v = view.clone();
    wait_until(cx, move |cx| v.read_with(cx, |v, _| !v.is_loading())).await;
    view.read_with(cx, |v, cx| {
        assert_eq!(v.rows(cx).len(), 50);
        assert_eq!(v.rows(cx)[0][1], "user401");
    });

    view.update(cx, |v, cx| v.sort_by("name", cx));
    view.update(cx, |v, cx| v.sort_by("name", cx));
    let v = view.clone();
    wait_until(cx, move |cx| v.read_with(cx, |v, _| !v.is_loading())).await;
    view.read_with(cx, |v, cx| {
        assert_eq!(v.sort_state(), Some(("name", false)));
        assert_eq!(
            v.rows(cx)[0][1],
            "user050",
            "page 3 of the descending order"
        );
    });

    view.update(cx, |v, cx| v.set_page_size(500, cx));
    let v = view.clone();
    wait_until(cx, move |cx| v.read_with(cx, |v, _| !v.is_loading())).await;
    view.read_with(cx, |v, cx| assert_eq!(v.rows(cx).len(), 450));

    let grid = view.read_with(cx, |v, _| v.grid().clone());
    let _ = window.update(cx, |_, window, cx| {
        grid.update(cx, |g, cx| {
            g.press_cell(
                dbplus_app::workspace::grid::model::Cell { row: 0, col: 1 },
                false,
                window,
                cx,
            );
            g.enter_cell(
                dbplus_app::workspace::grid::model::Cell { row: 1, col: 1 },
                cx,
            );
            g.toggle_row(2, cx);
        });
    });
    grid.read_with(cx, |g, _| {
        assert_eq!(g.selection_text(), "user450\nuser449");
        assert_eq!(g.checked_rows(), [2]);
    });
    let _ = std::fs::remove_dir_all(dir);
}

/// An empty table still shows its columns (so rows can be inserted into it).
#[gpui::test]
async fn an_empty_table_shows_its_columns(cx: &mut TestAppContext) {
    let (session, dir) = setup(cx, "empty");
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
            cx.new(|cx| TableView::new(session, "loans".into(), window, cx))
        })
        .unwrap();
    let v = view.clone();
    wait_until(cx, move |cx| v.read_with(cx, |v, _| !v.is_loading())).await;
    view.read_with(cx, |v, cx| {
        assert!(v.error().is_none(), "{:?}", v.error());
        assert_eq!(v.total(), 0);
        assert_eq!(v.columns(cx), ["id", "amount", "due"]);
    });
    // Insert adds a row with one blank cell per column.
    view.update(cx, |v, cx| {
        assert!(v.can_insert());
        v.queue_insert(cx);
    });
    view.read_with(cx, |v, cx| assert_eq!(v.rows(cx).len(), 1));
    view.read_with(cx, |v, cx| assert_eq!(v.rows(cx)[0].len(), 3));
    let _ = std::fs::remove_dir_all(dir);
}

/// A table tab drawn before its connection is ready (a remembered tab at startup) loads once the
/// session is up, instead of staying empty.
#[gpui::test]
async fn a_table_opened_while_connecting_loads_when_the_session_is_ready(cx: &mut TestAppContext) {
    let (session, dir) = setup(cx, "early");
    let window = cx.add_window(|_, _| gpui::Empty);
    let view = window
        .update(cx, |_, window, cx| {
            let session = session.clone();
            cx.new(|cx| TableView::new(session, "loans".into(), window, cx))
        })
        .unwrap();
    session.update(cx, |s, cx| s.start(None, cx));
    let v = view.clone();
    wait_until(cx, move |cx| {
        v.read_with(cx, |v, cx| !v.is_loading() && !v.columns(cx).is_empty())
    })
    .await;
    view.read_with(cx, |v, cx| {
        assert_eq!(v.columns(cx), ["id", "amount", "due"])
    });
    let _ = std::fs::remove_dir_all(dir);
}
