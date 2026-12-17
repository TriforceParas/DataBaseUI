//! Table toolbar features of the GPUI build: hidden columns and auto refresh saved per table,
//! auto refresh keeping the selection, and exporting the whole table page by page.

use dbplus_app::startup::boot_in;
use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_app::workspace::{ExportFormat, TableView, TableViewEvent, WorkspaceSession};
use gpui::{AppContext as _, Entity, TestAppContext};

/// A SQLite table of `rows` users on a connection whose row budget is `row_limit`.
fn setup(
    cx: &mut TestAppContext,
    tag: &str,
    row_limit: i32,
    rows: usize,
) -> (Entity<WorkspaceSession>, std::path::PathBuf) {
    cx.executor().allow_parking();
    let dir =
        std::env::temp_dir().join(format!("dbplus-toolbar-test-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("sample.sqlite");
    seed(&file, rows);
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
            row_limit,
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

fn seed(file: &std::path::Path, rows: usize) {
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
        for i in 1..=rows as i64 {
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

async fn wait_until(cx: &mut TestAppContext, mut done: impl FnMut(&mut TestAppContext) -> bool) {
    for _ in 0..3000 {
        cx.run_until_parked();
        if done(cx) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("timed out");
}

async fn open(
    cx: &mut TestAppContext,
    session: &Entity<WorkspaceSession>,
) -> (gpui::WindowHandle<gpui::Empty>, Entity<TableView>) {
    let window = cx.add_window(|_, _| gpui::Empty);
    let view = window
        .update(cx, |_, window, cx| {
            let session = session.clone();
            cx.new(|cx| TableView::new(session, "users".into(), window, cx))
        })
        .unwrap();
    let v = view.clone();
    wait_until(cx, move |cx| v.read_with(cx, |v, _| !v.is_loading())).await;
    (window, view)
}

async fn start(
    cx: &mut TestAppContext,
    tag: &str,
    row_limit: i32,
    rows: usize,
) -> (Entity<WorkspaceSession>, std::path::PathBuf) {
    let (session, dir) = setup(cx, tag, row_limit, rows);
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    (session, dir)
}

#[gpui::test]
async fn hidden_columns_and_auto_refresh_are_remembered_per_table(cx: &mut TestAppContext) {
    let (session, dir) = start(cx, "settings", 1000, 5).await;
    let (_w, view) = open(cx, &session).await;
    view.update(cx, |v, cx| {
        v.set_hidden_columns(vec!["email".into()], cx);
        v.set_poll(Some(30), cx);
    });
    let grid = view.read_with(cx, |v, _| v.grid().clone());
    grid.read_with(cx, |g, _| {
        let (columns, rows) = g.visible_data(&[0]);
        assert_eq!(columns, ["id", "name"]);
        assert_eq!(rows, [vec!["1".to_string(), "user001".to_string()]]);
    });
    // A new tab on the same table, and a store read back from disk, see the same settings.
    let (_w2, again) = open(cx, &session).await;
    again.read_with(cx, |v, cx| {
        assert_eq!(v.hidden_columns(cx), ["email"]);
        assert_eq!(v.poll_seconds(), Some(30));
    });
    let store = dbplus_app::workspace::table_settings::TableSettingsStore::load(&dir.join("store"));
    let key = cx.update(|cx| {
        let c = session.read(cx).connection();
        dbplus_app::workspace::table_settings::key(c.id, &c.name, "users")
    });
    assert_eq!(store.get(&key).hidden_columns, ["email"]);
    assert_eq!(store.get(&key).poll_seconds, Some(30));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn auto_refresh_keeps_the_selection_stays_out_of_the_log_and_waits_for_edits(
    cx: &mut TestAppContext,
) {
    let (session, dir) = start(cx, "poll", 1000, 5).await;
    let (_w, view) = open(cx, &session).await;
    let logged = std::rc::Rc::new(std::cell::Cell::new(0));
    let sink = logged.clone();
    let _sub = cx.update(|cx| {
        cx.subscribe(&view, move |_, event: &TableViewEvent, _| {
            if matches!(event, TableViewEvent::Logged { .. }) {
                sink.set(sink.get() + 1);
            }
        })
    });
    view.update(cx, |v, cx| v.check_row(2, cx));
    view.update(cx, |v, cx| v.poll_tick(cx));
    assert!(view.read_with(cx, |v, _| v.is_loading()));
    let v = view.clone();
    wait_until(cx, move |cx| v.read_with(cx, |v, _| !v.is_loading())).await;
    assert_eq!(view.read_with(cx, |v, cx| v.checked_rows(cx)), [2]);
    assert_eq!(logged.get(), 0, "automatic refreshes are not logged");
    // With an edit pending the tick does nothing.
    view.update(cx, |v, cx| v.queue_edit(0, "name", Some("x".into()), cx));
    view.update(cx, |v, cx| v.poll_tick(cx));
    assert!(!view.read_with(cx, |v, _| v.is_loading()));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn export_fetches_every_page_and_leaves_out_hidden_columns(cx: &mut TestAppContext) {
    // The smallest row budget, 100, makes the 250 rows arrive in three requests.
    let (session, dir) = start(cx, "export", 100, 250).await;
    let (_w, view) = open(cx, &session).await;
    let exported = std::rc::Rc::new(std::cell::RefCell::new(None));
    let sink = exported.clone();
    let _sub = cx.update(|cx| {
        cx.subscribe(&view, move |_, event: &TableViewEvent, _| match event {
            TableViewEvent::ExportReady { text, rows, .. } => {
                *sink.borrow_mut() = Some((text.clone(), *rows));
            }
            TableViewEvent::ExportFailed(e) => panic!("export failed: {e}"),
            _ => {}
        })
    });
    view.update(cx, |v, cx| {
        v.set_hidden_columns(vec!["email".into()], cx);
        v.export_table(ExportFormat::Sql, cx);
    });
    let e = exported.clone();
    wait_until(cx, move |_| e.borrow().is_some()).await;
    let (text, rows) = exported.borrow().clone().unwrap();
    assert_eq!(rows, 250);
    assert_eq!(text.lines().count(), 250);
    assert!(text.ends_with("(250, 'user250');\n"));
    assert_eq!(
        text.lines().next().unwrap(),
        "INSERT INTO \"users\" (\"id\", \"name\") VALUES (1, 'user001');"
    );
    assert!(!text.contains("email"));
    assert!(!view.read_with(cx, |v, _| v.is_exporting()));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn the_column_menu_opens_with_its_search_focused(cx: &mut TestAppContext) {
    use dbplus_app::workspace::column_picker::ColumnPicker;
    let (_session, dir) = setup(cx, "picker", 1000, 1);
    let (picker, vcx) = cx.add_window_view(ColumnPicker::new);
    vcx.update(|window, cx| {
        picker.update(cx, |p, cx| {
            p.set_columns(vec!["id".into(), "name".into(), "email".into()], cx);
            p.open(window, cx);
        })
    });
    vcx.run_until_parked();
    vcx.simulate_input("mail");
    picker.read_with(vcx, |p, cx| {
        assert!(p.is_open());
        assert_eq!(p.search_text(cx), "mail");
    });
    vcx.simulate_keystrokes("escape");
    picker.read_with(vcx, |p, _| assert!(!p.is_open()));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn choosing_an_interval_from_the_refresh_menu_turns_auto_refresh_on(cx: &mut TestAppContext) {
    let (session, dir) = start(cx, "poll-menu", 1000, 5).await;
    let (view, vcx) =
        cx.add_window_view(|window, cx| TableView::new(session, "users".into(), window, cx));
    for _ in 0..3000 {
        vcx.run_until_parked();
        if view.read_with(vcx, |v, _| !v.is_loading()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let menu = view.read_with(vcx, |v, _| v.poll_menu().clone());
    vcx.update(|window, cx| menu.update(cx, |m, cx| m.open(window, cx)));
    vcx.run_until_parked();
    // "Off" is highlighted first; the next item is "Every 5 sec". Picking it rebuilds this
    // same menu, which used to panic with "already being updated".
    vcx.simulate_keystrokes("down enter");
    vcx.run_until_parked();
    assert_eq!(view.read_with(vcx, |v, _| v.poll_seconds()), Some(5));
    assert!(!menu.read_with(vcx, |m, _| m.is_open()));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn clicking_the_column_button_again_closes_the_menu(cx: &mut TestAppContext) {
    use dbplus_app::workspace::column_picker::ColumnPicker;
    let (_session, dir) = setup(cx, "picker-toggle", 1000, 1);
    let (picker, vcx) = cx.add_window_view(ColumnPicker::new);
    picker.update(vcx, |p, cx| {
        p.set_columns(vec!["id".into(), "name".into(), "email".into()], cx)
    });
    vcx.run_until_parked();
    let at = gpui::point(gpui::px(10.0), gpui::px(10.0));
    vcx.simulate_click(at, gpui::Modifiers::none());
    vcx.run_until_parked();
    assert!(
        picker.read_with(vcx, |p, _| p.is_open()),
        "first click opens"
    );
    vcx.simulate_click(at, gpui::Modifiers::none());
    vcx.run_until_parked();
    assert!(
        !picker.read_with(vcx, |p, _| p.is_open()),
        "second click closes"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The filter builder opens below the Filter button, so the button's measured box must be the
/// button itself (a toolbar-height box near the top), not a strip down the window.
#[gpui::test]
async fn the_filter_button_is_measured_where_it_is_drawn(cx: &mut TestAppContext) {
    let (session, dir) = start(cx, "filter-anchor", 1000, 5).await;
    let (view, vcx) =
        cx.add_window_view(|window, cx| TableView::new(session, "users".into(), window, cx));
    for _ in 0..3000 {
        vcx.run_until_parked();
        if view.read_with(vcx, |v, _| !v.is_loading()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    vcx.run_until_parked();
    let b = view.read_with(vcx, |v, _| v.filter_button_bounds());
    assert!(b.size.width > gpui::px(40.0), "{b:?}");
    assert!(b.size.height < gpui::px(60.0), "{b:?}");
    assert!(b.origin.y < gpui::px(60.0), "{b:?}");
    let _ = std::fs::remove_dir_all(dir);
}
