//! End-to-end flows against a real PostgreSQL server, driven through the GPUI views.
//!
//! Opt-in: set `DBPLUS_TEST_POSTGRES=user:password@host:port`. Without it every test returns at
//! once. When `psql` is only available inside a container, set `DBPLUS_TEST_PSQL` to the command
//! prefix, e.g. `podman exec -i my-pg psql -U postgres -h 127.0.0.1`. Harness and isolation
//! rules: `live/mod.rs`.

mod live;

use std::cell::RefCell;
use std::rc::Rc;

use dbplus_app::services::Services;
use dbplus_app::shell::WindowRoot;
use dbplus_app::workspace::TableViewEvent;
use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};
use live::{
    answer, connect, dialogs, manager_idle, no_dialog, open_table, query_idle, setup, sql, try_sql,
    wait_until, workspace_window, Engine, Options, TestDb,
};

const ENGINE: Engine = Engine::Postgres;

/// Waits (pumping the app) until `check` returns `expected`.
async fn until_sql(cx: &mut VisualTestContext, db: &TestDb<'_>, check: &str, expected: &str) {
    for _ in 0..300 {
        if db.q(check) == expected {
            return;
        }
        cx.run_until_parked();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(db.q(check), expected, "{check}");
}

#[gpui::test]
async fn browsing_pages_sorts_filters_and_shows_an_empty_table(cx: &mut TestAppContext) {
    let t = require_server!(ENGINE);
    let db = TestDb::new(&t, "browse");
    db.q("CREATE TABLE events (id INT PRIMARY KEY, kind VARCHAR(10));
          INSERT INTO events SELECT n, (ARRAY['login','view','buy'])[1 + n % 3]
            FROM generate_series(1, 450) n;");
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
        ["empty_table", "events", "orders", "users"]
    );

    let (_, events) = open_table(cx, &ws, "events").await;
    events.read_with(cx, |v, cx| {
        assert_eq!(v.total(), 450);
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
        assert_eq!(v.rows(cx)[0][0], "401", "pages follow the primary key");
    });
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
    let (_, users) = open_table(cx, &ws, "users").await;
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
        w.read_with(cx, |w, cx| {
            w.pending_total(cx) == 0 || w.error_summary().is_some()
        })
    })
    .await;
    if let Some(summary) = ws.read_with(cx, |w, _| w.error_summary().cloned()) {
        summary.read_with(cx, |s, _| {
            for row in s.rows() {
                eprintln!("summary: {} -> {}", row.description, row.error);
            }
        });
        panic!("the batch reported errors");
    }
    assert_eq!(
        db.q("SELECT id, name, COALESCE(email,'<null>') FROM users ORDER BY id"),
        "1\tit's \"renamed\" \\ ünïcode\tu1@x.test\n2\tuser002\t<null>\n3\tuser003\t<null>\n4\tuser004\tu4@x.test\n6\tnewbie\t<null>"
    );
}

#[gpui::test]
async fn foreign_key_failures_are_summarised_without_the_mysql_retry(cx: &mut TestAppContext) {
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
    users.update(cx, |_, cx| {
        // A valid edit alongside the two that break foreign keys.
        cx.emit(TableViewEvent::EditCell {
            row: 3,
            column: "email".into(),
            value: Some("fine@x.test".into()),
        });
        cx.emit(TableViewEvent::DeleteRows(vec![0]));
    });
    cx.run_until_parked();
    assert_eq!(ws.read_with(cx, |w, cx| w.pending_total(cx)), 3);
    let changelog = ws.read_with(cx, |w, _| w.changelog().clone());
    changelog.update(cx, |c, cx| c.confirm(cx));
    answer(cx, true).await;
    let w = ws.clone();
    wait_until(cx, line!(), move |cx| {
        w.read_with(cx, |w, _| w.error_summary().is_some())
    })
    .await;
    let summary = ws.read_with(cx, |w, _| w.error_summary().cloned().unwrap());
    summary.read_with(cx, |s, _| {
        for row in s.rows() {
            eprintln!("summary: {} -> {}", row.description, row.error);
        }
        // One batch per table, all-or-nothing on Postgres: the valid users edit is rolled back
        // with the delete it shares a transaction with, and listed with it.
        assert_eq!(s.rows().len(), 3);
        assert!(s.rows().iter().all(|r| r.foreign_key));
        assert!(!s.can_retry(), "the retry is MySQL only");
    });
    assert_eq!(db.q("SELECT COUNT(*) FROM orders WHERE user_id = 999"), "0");
    assert_eq!(db.q("SELECT COUNT(*) FROM users WHERE id = 1"), "1");
    assert_eq!(db.q("SELECT email FROM users WHERE id = 4"), "u4@x.test");
    // Failed changes stay queued so they can be fixed or discarded.
    assert_eq!(ws.read_with(cx, |w, cx| w.pending_total(cx)), 3);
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
    until_sql(
        cx,
        &db,
        "SELECT COALESCE(email,'') FROM users WHERE id = 3",
        "now@x.test",
    )
    .await;
    let v = users.clone();
    wait_until(cx, line!(), move |cx| {
        v.read_with(cx, |v, _| !v.is_loading())
    })
    .await;
    users.update(cx, |_, cx| cx.emit(TableViewEvent::DeleteRows(vec![4])));
    cx.run_until_parked();
    assert_eq!(answer(cx, true).await, "Delete row now?");
    until_sql(cx, &db, "SELECT COUNT(*) FROM users", "4").await;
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
    let (session_id, backend) = cx.update(|_, cx| {
        (
            session.read(cx).session_id().unwrap().to_string(),
            cx.global::<Services>().backend.clone(),
        )
    });
    // Every statement goes through the app's check and the server's read-only session. Turning
    // the server guard off with set_config() and then writing through a function must fail.
    for statement in [
        "UPDATE users SET name = 'sneaky' WHERE id = 1",
        "SELECT set_config('default_transaction_read_only', 'off', false)",
        "SELECT setval('users_id_seq', 500)",
        "SELECT set_config('transaction_read_only', 'off', false)",
        "SELECT setval('users_id_seq', 501)",
    ] {
        let (sid, statement) = (session_id.clone(), statement.to_string());
        let result = backend
            .call(move |s| async move {
                dbplus_core::ops::db_ops::execute_query(&s, sid, statement, None, None).await
            })
            .await;
        eprintln!("read-only -> {result:?}");
    }
    assert_eq!(
        db.q("SELECT last_value FROM users_id_seq"),
        "5",
        "a read-only connection changed a sequence"
    );
    let sid = session_id.clone();
    let result = backend
        .call(move |s| async move {
            dbplus_core::ops::db_ops::execute_query(
                &s,
                sid,
                "UPDATE users SET name = 'sneaky' WHERE id = 1".into(),
                None,
                None,
            )
            .await
        })
        .await;
    assert!(result.is_err(), "{result:?}");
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
    ws.update_in(cx, |w, window, cx| w.edit_schema("users", window, cx));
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
    eprintln!("add column asked: {}", answer(cx, true).await);
    let w = ws.clone();
    wait_until(cx, line!(), move |cx| {
        w.read_with(cx, |w, cx| w.pending_total(cx) == 0)
    })
    .await;
    assert!(ws.read_with(cx, |w, _| w.error_summary().is_none()));
    assert_eq!(
        db.q("SELECT data_type || '(' || character_maximum_length || ')' FROM information_schema.columns
              WHERE table_name = 'users' AND column_name = 'nickname'"),
        "character varying(50)"
    );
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
              WHERE table_name = 'users' AND column_name = 'nickname'"),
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
        c.edit(2, ColumnEdit::Type("NUMERIC".into()), cx);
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
    db.q("INSERT INTO products (title) VALUES ('Keyboard')");
    assert_eq!(db.q("SELECT id, price FROM products"), "1\t0.00");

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
    until_sql(cx, &db, "SELECT COUNT(*) FROM users_full", "0").await;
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
    // Postgres refuses to truncate a table other tables reference.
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
    // A second source nobody is connected to: Postgres copies databases with
    // `CREATE DATABASE … TEMPLATE`, which needs the source to be idle.
    let source = format!("{}_src", db.name);
    sql(
        &t,
        None,
        &format!("CREATE DATABASE \"{source}\" TEMPLATE \"{}\"", db.name),
    );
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
    let exists = |name: &str| {
        sql(
            &t,
            None,
            &format!("SELECT COUNT(*) FROM pg_database WHERE datname = '{name}'"),
        ) == "1"
    };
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
    assert!(exists(&created));

    // Duplicating the database the workspace itself is connected to.
    manager.update_in(cx, |m, window, cx| {
        m.set_tab(Tab::Duplicate, cx);
        m.set_duplicate(&db.name, &format!("{}_busy", db.name), window, cx);
        m.duplicate(cx);
    });
    manager_idle(cx, &manager).await;
    let error = manager
        .read_with(cx, |m, _| m.error().map(str::to_string))
        .expect("Postgres cannot copy a database in use");
    eprintln!("duplicate of the open database -> {error}");
    assert!(error.contains("has no open connections"), "{error}");
    assert_eq!(
        error.matches("Failed to duplicate database").count(),
        1,
        "{error}"
    );

    manager.update_in(cx, |m, window, cx| {
        m.set_duplicate(&source, &copy, window, cx);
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
        sql(
            &t,
            Some(&created),
            "SELECT string_agg(table_name || '.' || column_name || ':' || data_type
                || COALESCE('(' || character_maximum_length || ')', ''), ' ' ORDER BY table_name, ordinal_position)
             FROM information_schema.columns WHERE table_schema = 'public'"
        ),
        sql(
            &t,
            Some(&db.name),
            "SELECT string_agg(table_name || '.' || column_name || ':' || data_type
                || COALESCE('(' || character_maximum_length || ')', ''), ' ' ORDER BY table_name, ordinal_position)
             FROM information_schema.columns WHERE table_schema = 'public'"
        ),
        "the exported DDL recreates the same columns"
    );

    manager.update_in(cx, |m, window, cx| {
        m.set_tab(Tab::Delete, cx);
        m.set_delete(&copy, "wrong", window, cx);
        m.delete(cx);
    });
    cx.run_until_parked();
    assert!(exists(&copy));
    manager.update_in(cx, |m, window, cx| {
        m.set_delete(&copy, &copy, window, cx);
        m.delete(cx);
    });
    manager_idle(cx, &manager).await;
    assert_eq!(
        manager.read_with(cx, |m, _| m.error().map(str::to_string)),
        None
    );
    assert!(!exists(&copy));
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

    run(cx, "SELEC nonsense");
    query_idle(cx, &view).await;
    let error = view
        .read_with(cx, |v, _| v.output().error.clone())
        .expect("a syntax error");
    eprintln!("syntax error -> {error}");

    // An error part-way through a script.
    run(cx, "UPDATE users SET name = 'x' WHERE id = 1; SELECT 1/0");
    query_idle(cx, &view).await;
    eprintln!(
        "script with an error -> {:?}; id 1 is now {}",
        view.read_with(cx, |v, _| v.output().error.clone()),
        db.q("SELECT name FROM users WHERE id = 1")
    );

    // A function with a `$$` body containing semicolons runs as one statement (C-10).
    run(
        cx,
        "CREATE FUNCTION twice(n int) RETURNS int AS $$ BEGIN RETURN n * 2; END; $$ LANGUAGE plpgsql;
         SELECT twice(21) AS answer",
    );
    query_idle(cx, &view).await;
    view.read_with(cx, |v, _| {
        assert_eq!(v.output().error, None);
        assert_eq!(v.output().sets.last().unwrap().rows[0][0], "42");
    });

    run(cx, "DELETE FROM orders");
    assert_eq!(answer(cx, false).await, "Confirm risky query");
    query_idle(cx, &view).await;
    assert_eq!(db.q("SELECT COUNT(*) FROM orders"), "3");
    run(cx, "DELETE FROM orders");
    answer(cx, true).await;
    query_idle(cx, &view).await;
    assert_eq!(view.read_with(cx, |v, _| v.output().error.clone()), None);
    assert_eq!(db.q("SELECT COUNT(*) FROM orders"), "0");

    let started = std::time::Instant::now();
    run(cx, "SELECT pg_sleep(10)");
    query_idle(cx, &view).await;
    let elapsed = started.elapsed();
    let error = view.read_with(cx, |v, _| v.output().error.clone());
    eprintln!("pg_sleep(10) with a 2 s timeout -> {error:?} after {elapsed:?}");
    assert!(error.is_some());
    assert!(
        elapsed < std::time::Duration::from_secs(8),
        "took {elapsed:?}"
    );
    // The timeout also stops the statement on the server.
    let mut running = String::new();
    for _ in 0..30 {
        running = db.q("SELECT COUNT(*) FROM pg_stat_activity WHERE query LIKE 'SELECT pg_sleep(10)%' AND state = 'active'");
        if running == "0" {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert_eq!(
        running, "0",
        "the timed-out statement is still running on the server"
    );
    // The app is usable again after the timeout.
    run(cx, "SELECT 42 AS answer");
    query_idle(cx, &view).await;
    view.read_with(cx, |v, _| {
        assert_eq!(v.output().error, None);
        assert_eq!(v.output().sets[0].rows[0][0], "42");
    });
}

#[gpui::test]
async fn whole_table_exports_round_trip_through_postgres(cx: &mut TestAppContext) {
    use dbplus_app::workspace::ExportFormat;
    let t = require_server!(ENGINE);
    let db = TestDb::new(&t, "export");
    db.q(r#"CREATE TABLE mixed (
            id INT PRIMARY KEY, label VARCHAR(50), note TEXT, price NUMERIC(10,2),
            ratio DOUBLE PRECISION, big BIGINT, flag BOOLEAN, day DATE, at TIMESTAMP,
            at_tz TIMESTAMPTZ, doc JSONB, uid UUID, tags TEXT[], raw BYTEA);
          INSERT INTO mixed SELECT n, 'row ' || n,
            CASE WHEN n % 7 = 0 THEN NULL ELSE 'it''s "q" \ ' || n || ' ünï' || E'\nline2' END,
            n / 100.0, n / 3.0, 9223372036854775807 - n, n % 2 = 0,
            DATE '2026-01-01' + n % 300, TIMESTAMP '2026-01-01 08:00:00' + n * INTERVAL '1 minute',
            TIMESTAMPTZ '2026-01-01 08:00:00+05:30' + n * INTERVAL '1 second',
            jsonb_build_object('n', n, 's', 'x"y'), md5(n::text)::uuid,
            ARRAY['a', 'b ' || n], decode(lpad(to_hex(n), 8, '0'), 'hex')
          FROM generate_series(1, 12000) n;"#);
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
        files.push(
            std::fs::read_dir(&exports)
                .unwrap()
                .filter_map(Result::ok)
                .map(|f| f.path())
                .find(|p| p.extension().is_some_and(|x| x == ext))
                .unwrap(),
        );
    }
    let csv = std::fs::read_to_string(&files[0]).unwrap();
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&files[1]).unwrap()).unwrap();
    let insert = std::fs::read_to_string(&files[2]).unwrap();
    assert!(csv.starts_with("id,label,note,price,ratio,big,flag,day,at,at_tz,doc,uid,tags,raw"));
    assert_eq!(json.as_array().unwrap().len(), 12000);
    eprintln!("json row 2: {}", json[1]);
    eprintln!(
        "sql row 7: {}",
        insert
            .lines()
            .find(|l| l.contains("VALUES (7,"))
            .unwrap_or("?")
    );
    eprintln!(
        "sql row 2: {}",
        insert
            .lines()
            .find(|l| l.contains("VALUES (2,"))
            .unwrap_or("?")
    );

    // The SQL file loads into a copy of the table and reproduces every value.
    db.q("CREATE TABLE mixed_copy (LIKE mixed INCLUDING ALL)");
    let load = try_sql(
        &t,
        Some(&db.name),
        &insert.replace("INSERT INTO \"mixed\"", "INSERT INTO \"mixed_copy\""),
    );
    if let Err(error) = &load {
        panic!(
            "the SQL export does not load: {}",
            error.lines().take(5).collect::<Vec<_>>().join("\n")
        );
    }
    let fingerprint = |table: &str| {
        db.q(&format!(
            "SELECT COUNT(*), md5(string_agg(t::text, E'\\n' ORDER BY id)) FROM {table} t"
        ))
    };
    let (a, b) = (fingerprint("mixed"), fingerprint("mixed_copy"));
    if a != b {
        eprintln!(
            "first differing row:\n{}",
            db.q("SELECT 'orig', m::text FROM mixed m WHERE m::text NOT IN (SELECT c::text FROM mixed_copy c)
                  UNION ALL SELECT 'copy', c::text FROM mixed_copy c WHERE c::text NOT IN (SELECT m::text FROM mixed m)
                  ORDER BY 2 LIMIT 4")
        );
    }
    assert_eq!(a, b, "the SQL export reproduces the table exactly");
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
        Some(database),
        "SELECT tc.table_name || '->' || ccu.table_name || ' ' || rc.delete_rule
         FROM information_schema.referential_constraints rc
         JOIN information_schema.table_constraints tc
           ON tc.constraint_name = rc.constraint_name AND tc.constraint_schema = rc.constraint_schema
         JOIN information_schema.constraint_column_usage ccu
           ON ccu.constraint_name = rc.constraint_name AND ccu.constraint_schema = rc.constraint_schema
         ORDER BY 1",
    )
}
