//! End-to-end flows against a real MySQL / MariaDB server, driven through the GPUI views.
//!
//! Opt-in: set `DBPLUS_TEST_MYSQL=user:password@host:port`. Without it every test returns at
//! once, so the normal suite stays offline. Harness and isolation rules: `live/mod.rs`.

mod live;

use dbplus_app::services::Services;
use dbplus_app::shell::WindowRoot;
use dbplus_app::workspace::TableViewEvent;
use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};
use live::{
    answer, connect, dialogs, manager_idle, no_dialog, open_table, query_idle, setup, sql,
    wait_until, workspace_window, Engine, Options, TestDb,
};
use std::cell::RefCell;
use std::rc::Rc;

const ENGINE: Engine = Engine::Mysql;

/// `seq(n)` holding 1..=100000, built without recursive CTEs (whose limits differ between
/// MySQL and MariaDB).
const SEQ: &str = "CREATE TABLE seq (n INT PRIMARY KEY);
    CREATE TABLE d (v INT); INSERT INTO d VALUES (0),(1),(2),(3),(4),(5),(6),(7),(8),(9);
    INSERT INTO seq SELECT 1 + a.v + 10*b.v + 100*c.v + 1000*e.v + 10000*f.v
      FROM d a, d b, d c, d e, d f;
    DROP TABLE d;";

// ----- tests -----

#[gpui::test]
async fn browsing_pages_sorts_filters_and_shows_an_empty_table(cx: &mut TestAppContext) {
    let t = require_server!(ENGINE);
    let db = TestDb::new(&t, "browse");
    db.q(SEQ);
    db.q("CREATE TABLE events (id INT PRIMARY KEY, kind VARCHAR(10));
          INSERT INTO events
            SELECT n, ELT(1 + n % 3, 'login', 'view', 'buy') FROM seq WHERE n <= 450;");
    let (session, _dir) = setup(cx, &t, &db.name, "browse", Options::default());
    connect(cx, &session).await;
    let (ws, cx) = workspace_window(cx, &session);
    let w = ws.clone();
    wait_until(cx, line!(), move |cx| {
        w.read_with(cx, |w, cx| {
            w.sidebar_tables(cx).contains(&"users".to_string())
        })
    })
    .await;
    assert_eq!(
        ws.read_with(cx, |w, cx| w.sidebar_tables(cx)),
        ["empty_table", "events", "orders", "seq", "users"]
    );

    let (_, events) = open_table(cx, &ws, "events").await;
    events.read_with(cx, |v, cx| {
        assert_eq!(v.total(), 450);
        assert_eq!(v.page_size(), 200);
        assert_eq!(v.rows(cx).len(), 200);
    });
    events.update(cx, |v, cx| v.go_to_page(3, cx));
    let v = events.clone();
    wait_until(cx, line!(), move |cx| {
        v.read_with(cx, |v, _| !v.is_loading())
    })
    .await;
    events.read_with(cx, |v, cx| {
        assert_eq!(v.rows(cx).len(), 50);
        assert_eq!(v.rows(cx)[0][0], "401");
    });
    // Sorting goes ascending, then descending, from page 3 as it is.
    events.update(cx, |v, cx| {
        v.go_to_page(1, cx);
        v.sort_by("id", cx);
    });
    let v = events.clone();
    wait_until(cx, line!(), move |cx| {
        v.read_with(cx, |v, _| !v.is_loading())
    })
    .await;
    events.update(cx, |v, cx| v.sort_by("id", cx));
    let v = events.clone();
    wait_until(cx, line!(), move |cx| {
        v.read_with(cx, |v, _| !v.is_loading())
    })
    .await;
    events.read_with(cx, |v, cx| assert_eq!(v.rows(cx)[0][0], "450"));

    // A filter narrows the count server side.
    let filter: dbplus_core::ops::filter::FilterGroup = serde_json::from_value(serde_json::json!({
        "id": "root", "combinator": "and", "enabled": true,
        "children": [{"kind": "condition", "value": {"id": "c1", "column": "kind",
                      "operator": "equals", "value": "buy", "enabled": true}}]
    }))
    .expect("filter json");
    events.update(cx, |v, cx| v.set_filters(filter, cx));
    let v = events.clone();
    wait_until(cx, line!(), move |cx| {
        v.read_with(cx, |v, _| !v.is_loading())
    })
    .await;
    events.read_with(cx, |v, cx| {
        assert_eq!(v.total(), 150, "{:?}", v.error());
        assert!(v.rows(cx).iter().all(|r| r[1] == "buy"));
    });

    let (_, empty) = open_table(cx, &ws, "empty_table").await;
    empty.read_with(cx, |v, cx| {
        assert_eq!(v.columns(cx), ["id", "label"]);
        assert!(v.rows(cx).is_empty());
        assert!(v.error().is_none());
    });
}

#[gpui::test]
async fn a_wrong_password_is_reported_without_leaking_it(cx: &mut TestAppContext) {
    let t = require_server!(ENGINE);
    let db = TestDb::new(&t, "badlogin");
    let (session, _dir) = setup(
        cx,
        &t,
        &db.name,
        "badpass",
        Options {
            password: Some("definitely-wrong"),
            ..Default::default()
        },
    );
    session.update(cx, |s, cx| s.start(None, cx));
    let s = session.clone();
    wait_until(cx, line!(), move |cx| {
        s.read_with(cx, |s, _| s.error().is_some() || s.session_id().is_some())
    })
    .await;
    let error = session.read_with(cx, |s, _| s.error().map(str::to_string));
    assert!(session.read_with(cx, |s, _| s.session_id().is_none()));
    let error = error.expect("an error is shown");
    assert!(
        !error.contains("definitely-wrong"),
        "the password leaked: {error}"
    );
    eprintln!("wrong password -> {error}");
}

#[gpui::test]
async fn an_unreachable_port_is_reported(cx: &mut TestAppContext) {
    let t = require_server!(ENGINE);
    let (session, _dir) = setup(
        cx,
        &t,
        "dbplus_test_none",
        "noport",
        Options {
            port: Some(1),
            ..Default::default()
        },
    );
    let started = std::time::Instant::now();
    session.update(cx, |s, cx| s.start(None, cx));
    let s = session.clone();
    wait_until(cx, line!(), move |cx| {
        s.read_with(cx, |s, _| s.error().is_some() || s.session_id().is_some())
    })
    .await;
    assert!(session.read_with(cx, |s, _| s.session_id().is_none()));
    let elapsed = started.elapsed();
    let error = session.read_with(cx, |s, _| s.error().unwrap_or_default().to_string());
    eprintln!("unreachable after {elapsed:?} -> {error}");
    assert!(
        error.contains("refused"),
        "the real cause is shown: {error}"
    );
    assert!(
        elapsed < std::time::Duration::from_secs(3),
        "took {elapsed:?}"
    );
}

#[gpui::test]
async fn edits_inserts_and_deletes_apply_in_one_batch(cx: &mut TestAppContext) {
    let t = require_server!(ENGINE);
    let db = TestDb::new(&t, "batch");
    let (session, _dir) = setup(cx, &t, &db.name, "batch", Options::default());
    connect(cx, &session).await;
    let (ws, cx) = workspace_window(cx, &session);
    let (tab, users) = open_table(cx, &ws, "users").await;
    users.update(cx, |_, cx| {
        cx.emit(TableViewEvent::EditCell {
            row: 0,
            column: "name".into(),
            value: Some("it's \"renamed\" \\ ünïcode".into()),
        });
        cx.emit(TableViewEvent::EditCell {
            row: 1,
            column: "email".into(),
            value: None,
        });
        cx.emit(TableViewEvent::DeleteRows(vec![4]));
        cx.emit(TableViewEvent::InsertRow);
    });
    cx.run_until_parked();
    let inserted = users.read_with(cx, |v, cx| v.rows(cx).len() - 1);
    users.update(cx, |_, cx| {
        cx.emit(TableViewEvent::EditCell {
            row: inserted,
            column: "name".into(),
            value: Some("newbie".into()),
        })
    });
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |w, cx| w.pending_total(cx)), 4);
    let changelog = ws.read_with(cx, |w, _| w.changelog().clone());
    changelog.update(cx, |c, cx| c.confirm(cx));
    assert_eq!(answer(cx, true).await, "Confirm Changes");
    let w = ws.clone();
    wait_until(cx, line!(), move |cx| {
        w.read_with(cx, |w, cx| w.pending_total(cx) == 0)
    })
    .await;
    assert!(ws.read_with(cx, |w, _| w.error_summary().is_none()));
    assert_eq!(
        db.q("SELECT id, name, IFNULL(email,'<null>') FROM users ORDER BY id"),
        "1\tit's \"renamed\" \\\\ ünïcode\tu1@x.test\n2\tuser002\t<null>\n3\tuser003\t<null>\n4\tuser004\tu4@x.test\n6\tnewbie\t<null>"
    );
    let v = users.clone();
    wait_until(cx, line!(), move |cx| {
        v.read_with(cx, |v, cx| !v.is_loading() && v.rows(cx).len() == 5)
    })
    .await;
    let _ = tab;
}

#[gpui::test]
async fn foreign_key_failures_are_summarised_and_the_mysql_retry_applies_them(
    cx: &mut TestAppContext,
) {
    let t = require_server!(ENGINE);
    let db = TestDb::new(&t, "fk");
    let (session, _dir) = setup(cx, &t, &db.name, "fk", Options::default());
    connect(cx, &session).await;
    let (ws, cx) = workspace_window(cx, &session);
    let (_, orders) = open_table(cx, &ws, "orders").await;
    orders.update(cx, |_, cx| cx.emit(TableViewEvent::InsertRow));
    cx.run_until_parked();
    let row = orders.read_with(cx, |v, cx| v.rows(cx).len() - 1);
    orders.update(cx, |_, cx| {
        for (column, value) in [("user_id", "999"), ("total", "1.00")] {
            cx.emit(TableViewEvent::EditCell {
                row,
                column: column.into(),
                value: Some(value.into()),
            });
        }
    });
    let (_, users) = open_table(cx, &ws, "users").await;
    // User 1 still has orders, so this delete fails on the foreign key too.
    users.update(cx, |_, cx| cx.emit(TableViewEvent::DeleteRows(vec![0])));
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |w, cx| w.pending_total(cx)), 2);
    let changelog = ws.read_with(cx, |w, _| w.changelog().clone());
    changelog.update(cx, |c, cx| c.confirm(cx));
    answer(cx, true).await;
    let w = ws.clone();
    wait_until(cx, line!(), move |cx| {
        w.read_with(cx, |w, _| w.error_summary().is_some())
    })
    .await;
    let summary = ws.read_with(cx, |w, _| w.error_summary().cloned().unwrap());
    let fk_rows = summary.read_with(cx, |s, _| {
        for row in s.rows() {
            eprintln!("summary: {} -> {}", row.description, row.error);
        }
        assert_eq!(s.rows().len(), 2);
        assert!(s.rows().iter().all(|r| r.foreign_key));
        s.foreign_key_rows()
    });
    assert_eq!(db.q("SELECT COUNT(*) FROM orders WHERE user_id = 999"), "0");
    assert_eq!(db.q("SELECT COUNT(*) FROM users WHERE id = 1"), "1");
    summary.update(cx, |_, cx| {
        cx.emit(dbplus_app::workspace::error_summary::ErrorSummaryEvent::RetryForeignKeys(fk_rows))
    });
    let w = ws.clone();
    wait_until(cx, line!(), move |cx| {
        w.read_with(cx, |w, cx| w.pending_total(cx) == 0)
    })
    .await;
    assert!(ws.read_with(cx, |w, _| w.error_summary().is_none()));
    assert_eq!(db.q("SELECT COUNT(*) FROM orders WHERE user_id = 999"), "1");
    assert_eq!(db.q("SELECT COUNT(*) FROM users WHERE id = 1"), "0");
    // The retry must leave the pool's connections with checks on.
    assert_eq!(db.q("SELECT @@FOREIGN_KEY_CHECKS"), "1");
}

#[gpui::test]
async fn with_the_change_log_off_edits_and_deletes_are_written_at_once(cx: &mut TestAppContext) {
    let t = require_server!(ENGINE);
    let db = TestDb::new(&t, "direct");
    let (session, _dir) = setup(
        cx,
        &t,
        &db.name,
        "direct",
        Options {
            change_log: false,
            ..Default::default()
        },
    );
    connect(cx, &session).await;
    let (ws, cx) = workspace_window(cx, &session);
    let (_, users) = open_table(cx, &ws, "users").await;
    users.update(cx, |_, cx| {
        cx.emit(TableViewEvent::EditCell {
            row: 2,
            column: "email".into(),
            value: Some("now@x.test".into()),
        })
    });
    cx.run_until_parked();
    if !no_dialog(cx) {
        eprintln!("edit asked: {}", answer(cx, true).await);
    }
    for _ in 0..300 {
        if db.q("SELECT IFNULL(email,'') FROM users WHERE id = 3") == "now@x.test" {
            break;
        }
        cx.run_until_parked();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(db.q("SELECT email FROM users WHERE id = 3"), "now@x.test");
    let v = users.clone();
    wait_until(cx, line!(), move |cx| {
        v.read_with(cx, |v, _| !v.is_loading())
    })
    .await;
    users.update(cx, |_, cx| cx.emit(TableViewEvent::DeleteRows(vec![4])));
    cx.run_until_parked();
    eprintln!("delete asked: {}", answer(cx, true).await);
    for _ in 0..300 {
        if db.q("SELECT COUNT(*) FROM users") == "4" {
            break;
        }
        cx.run_until_parked();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(db.q("SELECT COUNT(*) FROM users"), "4");
    assert_eq!(ws.read_with(cx, |w, cx| w.pending_total(cx)), 0);
}

#[gpui::test]
async fn a_read_only_connection_blocks_writes_in_the_app_and_on_the_server(
    cx: &mut TestAppContext,
) {
    let t = require_server!(ENGINE);
    let db = TestDb::new(&t, "readonly");
    let (session, _dir) = setup(
        cx,
        &t,
        &db.name,
        "readonly",
        Options {
            read_only: true,
            ..Default::default()
        },
    );
    connect(cx, &session).await;
    let (ws, cx) = workspace_window(cx, &session);
    let (_, users) = open_table(cx, &ws, "users").await;
    users.update(cx, |_, cx| {
        cx.emit(TableViewEvent::EditCell {
            row: 0,
            column: "name".into(),
            value: Some("blocked".into()),
        });
        cx.emit(TableViewEvent::DeleteRows(vec![0]));
        cx.emit(TableViewEvent::InsertRow);
    });
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |w, cx| w.pending_total(cx)), 0);
    // The server session refuses writes too, even typed into the SQL editor.
    let (session_id, backend) = cx.update(|_, cx| {
        (
            session.read(cx).session_id().unwrap().to_string(),
            cx.global::<Services>().backend.clone(),
        )
    });
    let result = backend
        .call(move |s| async move {
            dbplus_core::ops::db_ops::execute_query(
                &s,
                session_id,
                "UPDATE users SET name = 'sneaky' WHERE id = 1".into(),
                None,
                None,
            )
            .await
        })
        .await;
    eprintln!("read-only UPDATE -> {result:?}");
    assert!(result.is_err());
    assert_eq!(db.q("SELECT name FROM users WHERE id = 1"), "user001");
}

#[gpui::test]
async fn schema_edits_add_and_drop_columns_after_the_typed_confirmation(cx: &mut TestAppContext) {
    use dbplus_core::features::table_creator::ColumnEdit;
    let t = require_server!(ENGINE);
    let db = TestDb::new(&t, "schema");
    let (session, _dir) = setup(cx, &t, &db.name, "schema", Options::default());
    connect(cx, &session).await;
    let (ws, cx) = workspace_window(cx, &session);
    let edit = |cx: &mut VisualTestContext| {
        ws.update_in(cx, |w, window, cx| w.edit_schema("users", window, cx));
    };
    edit(cx);
    let w = ws.clone();
    wait_until(cx, line!(), move |cx| {
        w.read_with(cx, |w, _| !w.creator_tabs().is_empty())
    })
    .await;
    let tab = ws.read_with(cx, |w, _| w.creator_tabs().remove(0));
    let creator = ws.read_with(cx, |w, _| w.creator(&tab).cloned().unwrap());
    let c = creator.clone();
    wait_until(cx, line!(), move |cx| {
        c.read_with(cx, |c, _| c.state().columns.len() == 4)
    })
    .await;

    // An invalid type is refused before anything is queued.
    creator.update(cx, |c, cx| {
        c.add_column(cx);
        let last = c.state().columns.len() - 1;
        c.edit(last, ColumnEdit::Name("nickname".into()), cx);
        c.edit(
            last,
            ColumnEdit::Type("VARCHAR(20); DROP TABLE users".into()),
            cx,
        );
        c.save_changes(cx);
        assert!(c.error().is_some(), "an injected type must be rejected");
        c.edit(last, ColumnEdit::Type("VARCHAR".into()), cx);
        c.edit(last, ColumnEdit::Length("50".into()), cx);
        c.save_changes(cx);
    });
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |w, cx| w.pending_total(cx)), 1);
    let changelog = ws.read_with(cx, |w, _| w.changelog().clone());
    changelog.update(cx, |c, cx| c.confirm(cx));
    assert_eq!(answer(cx, true).await, "Confirm Changes");
    let first = answer(cx, true).await;
    eprintln!("add column asked: {first}");
    let w = ws.clone();
    wait_until(cx, line!(), move |cx| {
        w.read_with(cx, |w, cx| w.pending_total(cx) == 0)
    })
    .await;
    assert!(ws.read_with(cx, |w, _| w.error_summary().is_none()));
    assert_eq!(
        db.q("SELECT COLUMN_TYPE FROM information_schema.columns
              WHERE table_schema = DATABASE() AND table_name = 'users' AND column_name = 'nickname'"),
        "varchar(50)"
    );

    // Dropping it again: red row, then the "−C" change through the same confirmation.
    let c = creator.clone();
    wait_until(cx, line!(), move |cx| {
        c.read_with(cx, |c, _| c.pending().is_empty())
    })
    .await;
    creator.update(cx, |c, cx| {
        let index = c
            .state()
            .columns
            .iter()
            .position(|col| col.name == "nickname")
            .expect("the designer shows the new column");
        c.remove_column(index, cx);
        c.save_changes(cx);
    });
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |w, cx| w.pending_total(cx)), 1);
    changelog.update(cx, |c, cx| c.confirm(cx));
    answer(cx, true).await;
    eprintln!("drop column asked: {}", answer(cx, true).await);
    let w = ws.clone();
    wait_until(cx, line!(), move |cx| {
        w.read_with(cx, |w, cx| w.pending_total(cx) == 0)
    })
    .await;
    assert_eq!(
        db.q("SELECT COUNT(*) FROM information_schema.columns
              WHERE table_schema = DATABASE() AND table_name = 'users' AND column_name = 'nickname'"),
        "0"
    );
    assert_eq!(db.q("SELECT COUNT(*) FROM users"), "5", "rows survive");
}

#[gpui::test]
async fn the_designer_creates_and_the_sidebar_duplicates_truncates_and_drops_tables(
    cx: &mut TestAppContext,
) {
    use dbplus_app::workspace::TableOp;
    use dbplus_core::features::table_creator::ColumnEdit;
    let t = require_server!(ENGINE);
    let db = TestDb::new(&t, "tables");
    let (session, _dir) = setup(cx, &t, &db.name, "tables", Options::default());
    connect(cx, &session).await;
    let (ws, cx) = workspace_window(cx, &session);
    let tab = ws.update(cx, |w, cx| w.open_table_creator(cx));
    cx.run_until_parked();
    let creator = ws.read_with(cx, |w, _| w.creator(&tab).cloned().unwrap());
    creator.update_in(cx, |c, window, cx| {
        c.set_table_name("products", window, cx);
        c.add_column(cx);
        c.edit(1, ColumnEdit::Name("title".into()), cx);
        c.edit(1, ColumnEdit::Type("VARCHAR".into()), cx);
        c.edit(1, ColumnEdit::Length("80".into()), cx);
        c.add_column(cx);
        c.edit(2, ColumnEdit::Name("price".into()), cx);
        c.edit(2, ColumnEdit::Type("DECIMAL".into()), cx);
        c.edit(2, ColumnEdit::Length("10,2".into()), cx);
        c.edit(2, ColumnEdit::Default("0".into()), cx);
        c.create(cx);
    });
    let (w, c) = (ws.clone(), creator.clone());
    wait_until(cx, line!(), move |cx| {
        c.read_with(cx, |c, _| c.error().is_some())
            || w.read_with(cx, |w, cx| {
                w.sidebar_tables(cx).contains(&"products".to_string())
            })
    })
    .await;
    if let Some(error) = creator.read_with(cx, |c, _| c.error().map(str::to_string)) {
        panic!("create failed: {error}");
    }
    eprintln!("{}", db.q("SHOW CREATE TABLE products"));
    db.q("INSERT INTO products (title) VALUES ('Keyboard')");
    assert_eq!(db.q("SELECT price FROM products"), "0.00");

    for op in [
        TableOp::Duplicate {
            source: "users".into(),
            name: "users_schema".into(),
            include_data: false,
        },
        TableOp::Duplicate {
            source: "users".into(),
            name: "users_full".into(),
            include_data: true,
        },
    ] {
        ws.update_in(cx, |w, window, cx| w.run_table_op(op, window, cx));
    }
    let w = ws.clone();
    wait_until(cx, line!(), move |cx| {
        w.read_with(cx, |w, cx| {
            let t = w.sidebar_tables(cx);
            t.contains(&"users_schema".to_string()) && t.contains(&"users_full".to_string())
        })
    })
    .await;
    assert_eq!(db.q("SELECT COUNT(*) FROM users_schema"), "0");
    assert_eq!(db.q("SELECT COUNT(*) FROM users_full"), "5");
    ws.update_in(cx, |w, window, cx| {
        w.run_table_op(TableOp::Truncate("users_full".into()), window, cx)
    });
    for _ in 0..300 {
        if db.q("SELECT COUNT(*) FROM users_full") == "0" {
            break;
        }
        cx.run_until_parked();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(db.q("SELECT COUNT(*) FROM users_full"), "0");
    let (users_tab, _) = open_table(cx, &ws, "users_schema").await;
    ws.update_in(cx, |w, window, cx| {
        w.run_table_op(TableOp::Drop("users_schema".into()), window, cx)
    });
    let w = ws.clone();
    wait_until(cx, line!(), move |cx| {
        w.read_with(cx, |w, cx| {
            !w.sidebar_tables(cx).contains(&"users_schema".to_string())
        })
    })
    .await;
    assert!(ws.read_with(cx, |w, _| w.table_view(&users_tab).is_none()));
    // Truncating a table that others reference: MySQL refuses unless checks are off.
    ws.update_in(cx, |w, window, cx| {
        w.run_table_op(TableOp::Truncate("users".into()), window, cx)
    });
    let host = dialogs(cx);
    let h = host.clone();
    wait_until(cx, line!(), move |cx| {
        h.read_with(cx, |h, _| h.showing().is_some())
    })
    .await;
    assert_eq!(
        host.read_with(cx, |h, _| h.showing()),
        Some(("Could not truncate table".to_string(), None))
    );
    assert_eq!(db.q("SELECT COUNT(*) FROM users"), "5");
}

#[gpui::test]
async fn the_database_manager_creates_duplicates_exports_and_deletes(cx: &mut TestAppContext) {
    use dbplus_app::workspace::database_manager::Tab;
    let t = require_server!(ENGINE);
    let db = TestDb::new(&t, "mgr");
    // A cascading foreign key, and two tables that reference each other.
    db.q("CREATE TABLE notes (id INT PRIMARY KEY, user_id INT,
            FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE);
          CREATE TABLE a (id INT PRIMARY KEY, b_id INT);
          CREATE TABLE b (id INT PRIMARY KEY, a_id INT, FOREIGN KEY (a_id) REFERENCES a(id));
          ALTER TABLE a ADD FOREIGN KEY (b_id) REFERENCES b(id);");
    let (session, dir) = setup(cx, &t, &db.name, "mgr", Options::default());
    connect(cx, &session).await;
    let (ws, cx) = workspace_window(cx, &session);
    ws.update_in(cx, |w, window, cx| w.open_manager(window, cx));
    let manager = ws.read_with(cx, |w, _| w.manager().cloned()).unwrap();
    let m = manager.clone();
    let name = db.name.clone();
    wait_until(cx, line!(), move |cx| {
        m.read_with(cx, |m, _| m.databases().contains(&name))
    })
    .await;
    let created = format!("{}_created", db.name);
    let copy = format!("{}_copy", db.name);
    manager.update_in(cx, |m, window, cx| {
        m.set_tab(Tab::Create, cx);
        m.set_create_name(&created, window, cx);
        m.create(cx);
    });
    manager_idle(cx, &manager).await;
    assert_eq!(
        manager.read_with(cx, |m, _| m.error().map(str::to_string)),
        None
    );
    assert_eq!(
        sql(&t, None, &format!("SHOW DATABASES LIKE '{created}'")),
        created
    );

    manager.update_in(cx, |m, window, cx| {
        m.set_tab(Tab::Duplicate, cx);
        m.set_duplicate(&db.name, &copy, window, cx);
        m.duplicate(cx);
    });
    manager_idle(cx, &manager).await;
    assert_eq!(
        manager.read_with(cx, |m, _| m.error().map(str::to_string)),
        None
    );
    assert_eq!(sql(&t, Some(&copy), "SELECT COUNT(*) FROM users"), "5");
    assert_eq!(sql(&t, Some(&copy), "SELECT COUNT(*) FROM orders"), "3");

    let out = dir.join("schema-export");
    std::fs::create_dir_all(&out).unwrap();
    manager.update(cx, |m, cx| {
        m.set_tab(Tab::Export, cx);
        m.set_directory(out.to_string_lossy().to_string(), cx);
        m.transfer(cx);
    });
    manager_idle(cx, &manager).await;
    let log = manager.read_with(cx, |m, _| m.logs().join("\n"));
    assert!(
        log.contains("Left out the foreign key a.b_id -> b"),
        "the broken cycle is reported: {log}"
    );
    let mut ddl: Vec<(String, String)> = std::fs::read_dir(&out)
        .unwrap()
        .map(|e| {
            let p = e.unwrap().path();
            (
                p.file_name().unwrap().to_string_lossy().to_string(),
                std::fs::read_to_string(p).unwrap(),
            )
        })
        .collect();
    assert_eq!(ddl.len(), 6, "one file per table");
    // Import runs the files in name order; referenced tables must already exist.
    ddl.sort();
    for (name, text) in &ddl {
        eprintln!("{name}:\n{text}");
        sql(&t, Some(&created), text);
    }
    let without_cut = |rules: String| -> Vec<String> {
        rules
            .lines()
            .filter(|l| !l.starts_with("a->"))
            .map(str::to_string)
            .collect()
    };
    let exported = without_cut(foreign_keys(&t, &created));
    assert_eq!(exported, without_cut(foreign_keys(&t, &db.name)));
    assert!(
        exported.contains(&"notes->users CASCADE".to_string()),
        "{exported:?}"
    );
    assert_eq!(
        sql(&t, Some(&created), "SHOW TABLES"),
        "a\nb\nempty_table\nnotes\norders\nusers"
    );

    // Deleting needs the exact name typed.
    manager.update_in(cx, |m, window, cx| {
        m.set_tab(Tab::Delete, cx);
        m.set_delete(&copy, "wrong", window, cx);
        m.delete(cx);
    });
    cx.run_until_parked();
    assert!(!manager.read_with(cx, |m, _| m.is_busy()));
    assert_eq!(
        sql(&t, None, &format!("SHOW DATABASES LIKE '{copy}'")),
        copy
    );
    manager.update_in(cx, |m, window, cx| {
        m.set_delete(&copy, &copy, window, cx);
        m.delete(cx);
    });
    manager_idle(cx, &manager).await;
    assert_eq!(
        manager.read_with(cx, |m, _| m.error().map(str::to_string)),
        None
    );
    assert_eq!(sql(&t, None, &format!("SHOW DATABASES LIKE '{copy}'")), "");
}

#[gpui::test]
async fn the_sql_editor_runs_statements_guards_risky_ones_and_times_out(cx: &mut TestAppContext) {
    use dbplus_app::workspace::query::QueryView;
    let t = require_server!(ENGINE);
    let db = TestDb::new(&t, "query");
    let (session, _dir) = setup(
        cx,
        &t,
        &db.name,
        "query",
        Options {
            query_timeout: 2,
            ..Default::default()
        },
    );
    connect(cx, &session).await;
    let slot: Rc<RefCell<Option<Entity<QueryView>>>> = Rc::default();
    let s = slot.clone();
    let sess = session.clone();
    let (_root, cx) = cx.add_window_view(move |window, cx| {
        let q = cx.new(|cx| QueryView::new(sess, String::new(), None, window, cx));
        s.replace(Some(q.clone()));
        WindowRoot::new(q, window, cx)
    });
    let view = slot.borrow().clone().unwrap();
    let run = |cx: &mut VisualTestContext, sql: &str| {
        let sql = sql.to_string();
        cx.update(|window, cx| view.update(cx, |v, cx| v.run(sql, None, window, cx)));
    };

    run(
        cx,
        "SELECT name FROM users ORDER BY id; SELECT COUNT(*) AS n FROM orders",
    );
    query_idle(cx, &view).await;
    view.read_with(cx, |v, _| {
        let o = v.output();
        assert_eq!(o.error, None);
        assert_eq!(o.sets.len(), 2, "two result sets");
        assert_eq!(o.sets[0].rows.len(), 5);
        assert_eq!(o.sets[1].columns, ["n"]);
    });

    // A `#` comment holding a quote and a `;` does not split or open a string.
    run(cx, "SELECT 7 AS n # it's ; not a split\n");
    query_idle(cx, &view).await;
    view.read_with(cx, |v, _| {
        assert_eq!(v.output().error, None);
        assert_eq!(v.output().sets.len(), 1);
        assert_eq!(v.output().sets[0].rows[0][0], "7");
    });

    run(cx, "SELEC nonsense");
    query_idle(cx, &view).await;
    let error = view
        .read_with(cx, |v, _| v.output().error.clone())
        .expect("a syntax error");
    eprintln!("syntax error -> {error}");

    // A DELETE without WHERE asks for the typed phrase; cancelling leaves the table alone.
    run(cx, "DELETE FROM orders");
    let title = answer(cx, false).await;
    assert_eq!(title, "Confirm risky query");
    query_idle(cx, &view).await;
    assert_eq!(db.q("SELECT COUNT(*) FROM orders"), "3");
    run(cx, "DELETE FROM orders");
    answer(cx, true).await;
    query_idle(cx, &view).await;
    assert_eq!(view.read_with(cx, |v, _| v.output().error.clone()), None);
    assert_eq!(db.q("SELECT COUNT(*) FROM orders"), "0");

    // The connection's 2 s query timeout stops a long statement.
    let started = std::time::Instant::now();
    run(cx, "SELECT SLEEP(10)");
    query_idle(cx, &view).await;
    let elapsed = started.elapsed();
    let outcome = view.read_with(cx, |v, _| {
        (
            v.output().error.clone(),
            v.output().sets.first().map(|s| s.rows.clone()),
        )
    });
    eprintln!("SLEEP(10) with a 2 s timeout -> {outcome:?} after {elapsed:?}");
    assert!(
        elapsed < std::time::Duration::from_secs(8),
        "took {elapsed:?}"
    );
    // The timeout also stops the statement on the server.
    let mut running = String::new();
    for _ in 0..30 {
        running = db.q(
            "SELECT COUNT(*) FROM information_schema.processlist WHERE info = 'SELECT SLEEP(10)'",
        );
        if running == "0" {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert_eq!(
        running, "0",
        "the timed-out statement is still running on the server"
    );
    // And the editor keeps working on a fresh connection.
    run(cx, "SELECT 42 AS answer");
    query_idle(cx, &view).await;
    view.read_with(cx, |v, _| {
        assert_eq!(v.output().error, None);
        assert_eq!(v.output().sets[0].rows[0][0], "42");
    });
}

#[gpui::test]
async fn whole_table_exports_round_trip_through_mysql(cx: &mut TestAppContext) {
    use dbplus_app::workspace::ExportFormat;
    let t = require_server!(ENGINE);
    let db = TestDb::new(&t, "export");
    db.q(SEQ);
    db.q("CREATE TABLE mixed (
            id INT PRIMARY KEY, label VARCHAR(50), note TEXT, price DECIMAL(10,2), ratio DOUBLE,
            big BIGINT UNSIGNED, flag TINYINT(1), day DATE, at DATETIME, doc JSON, kind ENUM('a','b'));
          INSERT INTO mixed
            SELECT n, CONCAT('row ', n), IF(n % 7 = 0, NULL, CONCAT('it''s \"q\" \\\\ ', n, ' ünï')),
                   n / 100, n / 3, 18446744073709551615 - n, n % 2, DATE('2026-01-01') + INTERVAL n % 300 DAY,
                   TIMESTAMP('2026-01-01 08:00:00') + INTERVAL n MINUTE,
                   JSON_OBJECT('n', n, 's', 'x'), IF(n % 2 = 0, 'a', 'b')
            FROM (SELECT seq.n FROM seq WHERE seq.n <= 12000) seq;");
    let (session, dir) = setup(cx, &t, &db.name, "export", Options::default());
    connect(cx, &session).await;
    let (ws, cx) = workspace_window(cx, &session);
    let (_, mixed) = open_table(cx, &ws, "mixed").await;
    let exports = dir.join("exports");
    let mut files = Vec::new();
    for format in [ExportFormat::Csv, ExportFormat::Json, ExportFormat::Sql] {
        mixed.update(cx, |v, cx| v.export_table(format, cx));
        let ext = format.extension();
        let e = exports.clone();
        wait_until(cx, line!(), move |_| {
            std::fs::read_dir(&e)
                .map(|d| {
                    d.filter_map(Result::ok)
                        .any(|f| f.path().extension().is_some_and(|x| x == ext))
                })
                .unwrap_or(false)
        })
        .await;
        let v = mixed.clone();
        wait_until(cx, line!(), move |cx| {
            v.read_with(cx, |v, _| !v.is_exporting())
        })
        .await;
        let path = std::fs::read_dir(&exports)
            .unwrap()
            .filter_map(Result::ok)
            .map(|f| f.path())
            .find(|p| p.extension().is_some_and(|x| x == ext))
            .unwrap();
        files.push(path);
    }
    let csv = std::fs::read_to_string(&files[0]).unwrap();
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&files[1]).unwrap()).unwrap();
    let insert = std::fs::read_to_string(&files[2]).unwrap();
    assert_eq!(
        csv.lines().next().unwrap(),
        "id,label,note,price,ratio,big,flag,day,at,doc,kind"
    );
    assert_eq!(json.as_array().unwrap().len(), 12000);
    assert_eq!(insert.lines().count(), 12000);
    eprintln!("csv row 2: {}", csv.lines().nth(2).unwrap());
    eprintln!("sql row 7: {}", insert.lines().nth(6).unwrap());

    // The SQL file loads into a copy of the table and reproduces every value.
    db.q("CREATE TABLE mixed_copy LIKE mixed");
    let script = dir.join("load.sql");
    std::fs::write(
        &script,
        insert.replace("INSERT INTO `mixed`", "INSERT INTO `mixed_copy`"),
    )
    .unwrap();
    db.q(&format!("SOURCE {}", script.display()));
    let fingerprint = |table: &str| {
        db.q(&format!(
            "SET SESSION group_concat_max_len = 100000000; {}",
            fingerprint_sql(table)
        ))
    };
    let (a, b) = (fingerprint("mixed"), fingerprint("mixed_copy"));
    eprintln!("fingerprints {a} / {b}");
    assert_eq!(a, b, "the SQL export reproduces the table exactly");
}

fn fingerprint_sql(table: &str) -> String {
    format!(
        "SELECT COUNT(*), MD5(GROUP_CONCAT(CONCAT_WS('|', id, label, IFNULL(note,'~'), price,
           ratio, big, flag, day, at, doc, kind) ORDER BY id SEPARATOR '\\n')) FROM {table}"
    )
}

#[gpui::test]
async fn auto_refresh_picks_up_changes_made_elsewhere(cx: &mut TestAppContext) {
    let t = require_server!(ENGINE);
    let db = TestDb::new(&t, "poll");
    let (session, _dir) = setup(cx, &t, &db.name, "poll", Options::default());
    connect(cx, &session).await;
    let (ws, cx) = workspace_window(cx, &session);
    let (_, users) = open_table(cx, &ws, "users").await;
    users.update(cx, |v, cx| v.check_row(1, cx));
    db.q("INSERT INTO users (name) VALUES ('from elsewhere')");
    users.update(cx, |v, cx| v.poll_tick(cx));
    let v = users.clone();
    wait_until(cx, line!(), move |cx| {
        v.read_with(cx, |v, cx| !v.is_loading() && v.rows(cx).len() == 6)
    })
    .await;
    assert_eq!(users.read_with(cx, |v, cx| v.checked_rows(cx)), [1]);
}

/// "table->referenced RULE" for each foreign key in `database`, sorted.
fn foreign_keys(t: &live::Target, database: &str) -> String {
    sql(
        t,
        None,
        &format!(
            "SELECT CONCAT(TABLE_NAME, '->', REFERENCED_TABLE_NAME, ' ', DELETE_RULE)
             FROM information_schema.REFERENTIAL_CONSTRAINTS
             WHERE CONSTRAINT_SCHEMA = '{database}' ORDER BY 1"
        ),
    )
}
