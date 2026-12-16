//! The query tab against a throw-away SQLite file: running statements, results and errors.

use dbplus_app::startup::boot_in;
use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_app::workspace::query::model::View;
use dbplus_app::workspace::query::QueryView;
use dbplus_app::workspace::WorkspaceSession;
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

async fn open(
    cx: &mut TestAppContext,
    tag: &str,
) -> (
    gpui::WindowHandle<gpui::Empty>,
    Entity<QueryView>,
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
            cx.new(|cx| QueryView::new(session, String::new(), None, window, cx))
        })
        .unwrap();
    (window, view, dir)
}

async fn finish(cx: &mut TestAppContext, view: &Entity<QueryView>) {
    let v = view.clone();
    wait_until(cx, move |cx| v.read_with(cx, |v, _| !v.output().loading)).await;
}

#[gpui::test]
async fn running_all_statements_shows_the_last_result_and_every_message(cx: &mut TestAppContext) {
    let (window, view, dir) = open(cx, "run").await;
    let _ = window.update(cx, |_, window, cx| {
        view.update(cx, |v, cx| {
            v.set_text(
                "select 1 as a; select id, name from users where id <= 3 order by id".into(),
                window,
                cx,
            );
            v.run_all(window, cx);
        })
    });
    assert!(view.read_with(cx, |v, _| v.output().loading));
    finish(cx, &view).await;
    view.read_with(cx, |v, _| {
        let out = v.output();
        assert!(out.error.is_none());
        assert_eq!(out.sets.len(), 2);
        assert_eq!(out.sets[1].rows.len(), 3);
        assert_eq!(v.current_view(), View::Set(1));
        assert!(out.duration_ms.is_some());
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn a_failing_statement_shows_the_error_in_messages(cx: &mut TestAppContext) {
    let (window, view, dir) = open(cx, "error").await;
    let _ = window.update(cx, |_, window, cx| {
        view.update(cx, |v, cx| {
            v.set_text("select * from missing_table".into(), window, cx);
            v.run_all(window, cx);
        })
    });
    finish(cx, &view).await;
    view.read_with(cx, |v, _| {
        assert!(v
            .output()
            .error
            .as_deref()
            .is_some_and(|e| e.contains("missing_table")));
        assert_eq!(v.current_view(), View::Messages);
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn run_current_runs_only_the_statement_at_the_caret(cx: &mut TestAppContext) {
    let (window, view, dir) = open(cx, "current").await;
    let _ = window.update(cx, |_, window, cx| {
        view.update(cx, |v, cx| {
            v.set_text("select 1 as first;\nselect 2 as second".into(), window, cx);
        })
    });
    cx.run_until_parked();
    let _ = window.update(cx, |_, window, cx| {
        view.update(cx, |v, cx| {
            let end = v.text(cx).len();
            v.set_selection(end..end, cx);
            assert_eq!((v.cursor().line, v.cursor().column), (2, 19));
            v.run_current(window, cx)
        })
    });
    finish(cx, &view).await;
    view.read_with(cx, |v, _| {
        let out = v.output();
        assert_eq!(out.sets.len(), 1, "{:?}", out.error);
        assert_eq!(out.sets[0].columns, ["second"]);
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn a_selection_runs_instead_of_the_statement_at_the_caret(cx: &mut TestAppContext) {
    let (window, view, dir) = open(cx, "selection").await;
    let _ = window.update(cx, |_, window, cx| {
        view.update(cx, |v, cx| {
            v.set_text("select 1 as first;\nselect 2 as second".into(), window, cx);
        })
    });
    cx.run_until_parked();
    let _ = window.update(cx, |_, window, cx| {
        view.update(cx, |v, cx| {
            v.set_selection(0..8, cx);
            assert_eq!(v.cursor().selected, 8);
            v.run_current(window, cx)
        })
    });
    finish(cx, &view).await;
    view.read_with(cx, |v, _| {
        assert_eq!(v.output().sets[0].columns, ["1"]);
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn keyboard_shortcuts_run_the_statement_and_all_statements(cx: &mut TestAppContext) {
    let (session, dir) = setup(cx, "keys");
    cx.update(dbplus_app::app::bind_global_keys);
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let (view, cx) = cx.add_window_view(|window, cx| {
        QueryView::new(
            session,
            "select 1 as first;\nselect 2 as second".into(),
            None,
            window,
            cx,
        )
    });
    cx.update(|window, cx| view.update(cx, |v, cx| v.focus_editor(window, cx)));
    cx.update(|_, cx| view.update(cx, |v, cx| v.set_selection(0..0, cx)));
    cx.simulate_keystrokes("secondary-enter");
    for _ in 0..3000 {
        cx.run_until_parked();
        if view.read_with(cx, |v, _| {
            !v.output().loading && !v.output().sets.is_empty()
        }) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    view.read_with(cx, |v, _| {
        assert_eq!(v.output().sets.len(), 1);
        assert_eq!(v.output().sets[0].columns, ["first"]);
    });
    cx.simulate_keystrokes("secondary-shift-enter");
    for _ in 0..3000 {
        cx.run_until_parked();
        if view.read_with(cx, |v, _| !v.output().loading && v.output().sets.len() == 2) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    view.read_with(cx, |v, _| assert_eq!(v.output().sets.len(), 2));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn completion_offers_the_columns_of_the_referenced_table(cx: &mut TestAppContext) {
    use dbplus_app::workspace::query::completion::{Schema, SqlProvider};
    use gpui_kit::component::input::{CompletionProvider, Rope};
    use lsp_types::{CompletionContext, CompletionResponse, CompletionTriggerKind};
    use std::{cell::RefCell, rc::Rc};

    let (session, dir) = setup(cx, "completion");
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let provider = SqlProvider {
        engine: dbplus_core::features::engines::Engine::Sqlite,
        session,
        offered_snippets: Default::default(),
        schema: Rc::new(RefCell::new(Schema {
            tables: vec!["users".into()],
            ..Schema::default()
        })),
    };
    let window = cx.add_window(|_, _| gpui::Empty);
    let sql = "select u. from users u";
    let offset = sql.find("u.").unwrap() + 2;
    let task = window
        .update(cx, |_, window, cx| {
            provider.completions(
                &Rope::from(sql),
                offset,
                CompletionContext {
                    trigger_kind: CompletionTriggerKind::INVOKED,
                    trigger_character: None,
                },
                window,
                cx,
            )
        })
        .unwrap();
    let response = task.await.expect("completions");
    let CompletionResponse::Array(items) = response else {
        panic!("expected a list");
    };
    let labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
    // Monaco orders by sort text (the column name) when nothing is typed yet.
    assert_eq!(labels, ["email", "id", "name"]);
    // The columns are now cached, so a second request does not need the database.
    assert!(provider.schema.borrow().columns.contains_key("users"));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn the_statement_that_would_run_is_tracked_as_the_caret_moves(cx: &mut TestAppContext) {
    let (window, view, dir) = open(cx, "band").await;
    let _ = window.update(cx, |_, window, cx| {
        view.update(cx, |v, cx| {
            v.set_text("select 1;\nselect 2,\n  3;".into(), window, cx);
            v.set_selection(0..0, cx);
        })
    });
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(v.current_statement_rows(), Some(0..1))
    });
    let _ = window.update(cx, |_, _, cx| {
        view.update(cx, |v, cx| v.set_selection(12..12, cx))
    });
    view.read_with(cx, |v, _| {
        assert_eq!(v.current_statement_rows(), Some(1..3))
    });
    let _ = window.update(cx, |_, _, cx| {
        view.update(cx, |v, cx| v.set_selection(0..3, cx))
    });
    view.read_with(cx, |v, _| assert_eq!(v.current_statement_rows(), None));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn tab_accepts_the_selected_suggestion_and_indents_otherwise(cx: &mut TestAppContext) {
    let (session, dir) = setup(cx, "tab");
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let (view, cx) =
        cx.add_window_view(|window, cx| QueryView::new(session, String::new(), None, window, cx));
    cx.update(|window, cx| view.update(cx, |v, cx| v.focus_editor(window, cx)));

    // Typing opens the suggestion list with SELECT first; Tab accepts it.
    cx.simulate_input("sele");
    for _ in 0..300 {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(20));
        cx.run_until_parked();
        if view.read_with(cx, |v, cx| v.completion_open(cx)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(view.read_with(cx, |v, cx| v.completion_open(cx)));
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    view.read_with(cx, |v, cx| {
        assert_eq!(v.text(cx), "SELECT");
        assert!(!v.completion_open(cx));
    });

    // With no list open, Tab still indents.
    cx.simulate_keystrokes("escape enter tab");
    cx.run_until_parked();
    view.read_with(cx, |v, cx| assert_eq!(v.text(cx), "SELECT\n    "));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn the_results_pane_eases_open_and_closed(cx: &mut TestAppContext) {
    let (_window, view, dir) = open(cx, "results-anim").await;
    view.read_with(cx, |v, _| assert_eq!(v.drawn_results_height(), 300.0));
    view.update(cx, |v, cx| v.toggle_results(cx));
    std::thread::sleep(std::time::Duration::from_millis(60));
    let mid = view.read_with(cx, |v, _| v.drawn_results_height());
    assert!(mid > 34.0 && mid < 300.0, "part way: {mid}");
    std::thread::sleep(std::time::Duration::from_millis(200));
    view.read_with(cx, |v, _| assert_eq!(v.drawn_results_height(), 34.0));
    view.update(cx, |v, cx| v.toggle_results(cx));
    std::thread::sleep(std::time::Duration::from_millis(250));
    view.read_with(cx, |v, _| assert_eq!(v.drawn_results_height(), 300.0));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn clicking_a_run_lens_runs_its_statement(cx: &mut TestAppContext) {
    use gpui::{px, Modifiers};
    let (session, dir) = setup(cx, "lens");
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let text = "select 1 as first;\nselect 2 as second";
    let (view, cx) = cx.add_window_view(|window, cx| {
        QueryView::new(session.clone(), text.into(), None, window, cx)
    });
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let (lens, gap, line_height) = view.read_with(cx, |v, cx| {
        let e = v.editor().read(cx);
        let line_height = e.line_height().expect("laid out");
        let (first, second) = (e.row_bounds(0).unwrap(), e.row_bounds(1).unwrap());
        let start = e.range_to_bounds(&(19..19)).unwrap();
        (
            gpui::point(
                start.origin.x + px(4.0),
                second.origin.y - line_height / 2.0,
            ),
            second.origin.y - first.bottom(),
            line_height,
        )
    });
    // One blank row above each statement holds its lens.
    assert_eq!(gap, line_height, "a spacer row above the second statement");
    cx.simulate_click(lens, Modifiers::none());
    let v = view.clone();
    for _ in 0..200 {
        cx.run_until_parked();
        if v.read_with(cx, |v, _| {
            !v.output().loading && !v.output().sets.is_empty()
        }) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    view.read_with(cx, |v, _| {
        let out = v.output();
        assert_eq!(out.sets.len(), 1, "{:?}", out.error);
        assert_eq!(out.sets[0].columns, ["second"]);
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn brackets_are_matched_and_guided_without_disturbing_the_text(cx: &mut TestAppContext) {
    let (session, dir) = setup(cx, "brackets");
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let text = "select coalesce(\n    (select 1),\n    2\n) as x";
    let (view, cx) = cx.add_window_view(|window, cx| {
        QueryView::new(session.clone(), text.into(), None, window, cx)
    });
    for caret in [0, 16, 17, 30, text.len()] {
        view.update(cx, |v, cx| v.set_selection(caret..caret, cx));
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
    }
    view.read_with(cx, |v, cx| assert_eq!(v.text(cx), text));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn a_snippet_completion_walks_its_tab_stops(cx: &mut TestAppContext) {
    let (session, dir) = setup(cx, "snippet");
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let (view, cx) =
        cx.add_window_view(|window, cx| QueryView::new(session, String::new(), None, window, cx));
    cx.update(|window, cx| view.update(cx, |v, cx| v.focus_editor(window, cx)));
    let selections = |view: &Entity<QueryView>, cx: &mut gpui::VisualTestContext| {
        view.read_with(cx, |v, cx| {
            let state = v.editor().read(cx);
            let text = state.value().to_string();
            let mut all: Vec<String> = state
                .selections()
                .into_iter()
                .map(|(r, _)| text[r].to_string())
                .collect();
            all.sort();
            all
        })
    };

    cx.simulate_input("join");
    for _ in 0..300 {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(20));
        cx.run_until_parked();
        if view.read_with(cx, |v, cx| v.completion_open(cx)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // An exact label match ranks the `join` snippet above the JOIN keyword.
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    view.read_with(cx, |v, cx| {
        assert_eq!(v.text(cx), "JOIN table t ON t.id = other.id")
    });
    assert_eq!(selections(&view, cx), ["table"]);

    cx.simulate_input("users");
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert_eq!(selections(&view, cx), ["t", "t"], "both aliases");
    cx.simulate_input("u");
    cx.run_until_parked();
    view.read_with(cx, |v, cx| {
        assert_eq!(v.text(cx), "JOIN users u ON u.id = other.id")
    });
    // Typing opened suggestions, where Tab would accept one (as in Monaco); close them.
    for _ in 0..50 {
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(20));
        cx.run_until_parked();
    }
    if view.read_with(cx, |v, cx| v.completion_open(cx)) {
        cx.simulate_keystrokes("escape");
    }
    assert_eq!(
        selections(&view, cx),
        ["", ""],
        "two carets after the typed alias"
    );
    cx.simulate_keystrokes("tab");
    assert_eq!(selections(&view, cx), ["id"]);
    cx.simulate_keystrokes("shift-tab");
    assert_eq!(selections(&view, cx), ["u", "u"], "back one stop");
    cx.simulate_keystrokes("tab tab tab tab");
    cx.run_until_parked();
    view.read_with(cx, |v, cx| {
        let end = v.text(cx).len();
        assert_eq!(
            v.editor().read(cx).selections(),
            [(end..end, false)],
            "at the end"
        );
    });
    // Past the final stop Tab indents again.
    cx.simulate_keystrokes("tab");
    view.read_with(cx, |v, cx| assert!(v.text(cx).ends_with("other.id    ")));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn monaco_editing_keys_work_and_undo_in_one_step(cx: &mut TestAppContext) {
    let (session, dir) = setup(cx, "editkeys");
    cx.update(dbplus_app::app::bind_global_keys);
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let text = "select id\nfrom t\nwhere id = 1";
    let (view, cx) =
        cx.add_window_view(|window, cx| QueryView::new(session, text.into(), None, window, cx));
    cx.update(|window, cx| view.update(cx, |v, cx| v.focus_editor(window, cx)));
    let text_of = |view: &Entity<QueryView>, cx: &mut gpui::VisualTestContext| {
        view.read_with(cx, |v, cx| v.text(cx))
    };

    // Alt+Down moves the caret's line down; Ctrl+Z puts it back in one step.
    view.update(cx, |v, cx| v.set_selection(2..2, cx));
    cx.simulate_keystrokes("alt-down");
    assert_eq!(text_of(&view, cx), "from t\nselect id\nwhere id = 1");
    cx.simulate_keystrokes("secondary-z");
    assert_eq!(text_of(&view, cx), text);

    // Ctrl+/ comments the line and toggles back.
    view.update(cx, |v, cx| v.set_selection(12..12, cx));
    cx.simulate_keystrokes("secondary-/");
    assert_eq!(text_of(&view, cx), "select id\n-- from t\nwhere id = 1");
    cx.simulate_keystrokes("secondary-/");
    assert_eq!(text_of(&view, cx), text);

    // Ctrl+D twice selects both `id`s; typing renames them together.
    view.update(cx, |v, cx| v.set_selection(8..8, cx));
    cx.simulate_keystrokes("secondary-d secondary-d");
    view.read_with(cx, |v, cx| {
        assert_eq!(v.editor().read(cx).selections().len(), 2)
    });
    cx.simulate_input("user_id");
    assert_eq!(
        text_of(&view, cx),
        "select user_id\nfrom t\nwhere user_id = 1"
    );
    cx.simulate_keystrokes("escape");
    // Typing undoes in the editor's own chunks.
    for _ in 0..10 {
        if text_of(&view, cx) == text {
            break;
        }
        cx.simulate_keystrokes("secondary-z");
    }
    assert_eq!(text_of(&view, cx), text);

    // Ctrl+Shift+K deletes the line; Ctrl+Shift+L selects every `id`.
    view.update(cx, |v, cx| v.set_selection(12..12, cx));
    cx.simulate_keystrokes("secondary-shift-k");
    assert_eq!(text_of(&view, cx), "select id\nwhere id = 1");
    cx.simulate_keystrokes("secondary-z");
    view.update(cx, |v, cx| v.set_selection(8..8, cx));
    cx.simulate_keystrokes("secondary-shift-l");
    view.read_with(cx, |v, cx| {
        assert_eq!(v.editor().read(cx).selections().len(), 2)
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn f1_opens_a_command_palette_that_runs_editor_commands(cx: &mut TestAppContext) {
    let (session, dir) = setup(cx, "palette");
    cx.update(dbplus_app::app::bind_global_keys);
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let (view, cx) = cx
        .add_window_view(|window, cx| QueryView::new(session, "select 1".into(), None, window, cx));
    cx.update(|window, cx| view.update(cx, |v, cx| v.focus_editor(window, cx)));
    cx.simulate_keystrokes("f1");
    let palette = view
        .read_with(cx, |v, _| v.command_palette().cloned())
        .expect("palette open");
    palette.read_with(cx, |p, _| {
        assert!(p.shown().contains(&"Toggle Line Comment"));
        assert_eq!(p.shown().len(), 20);
    });
    cx.simulate_input("tlc");
    palette.read_with(cx, |p, _| {
        assert_eq!(
            p.shown()[0],
            "Toggle Line Comment",
            "a match at the start ranks first"
        )
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    view.read_with(cx, |v, cx| {
        assert!(v.command_palette().is_none(), "closed after running");
        assert_eq!(v.text(cx), "-- select 1");
    });
    // Escape closes without running anything; the editor has focus again.
    cx.simulate_keystrokes("f1");
    assert!(view.read_with(cx, |v, _| v.command_palette().is_some()));
    cx.simulate_keystrokes("down escape");
    view.read_with(cx, |v, _| assert!(v.command_palette().is_none()));
    cx.simulate_input("x");
    view.read_with(cx, |v, cx| assert!(v.text(cx).contains('x')));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn carets_glide_and_a_wheel_step_scrolls_smoothly(cx: &mut TestAppContext) {
    use gpui::{point, Modifiers, ScrollDelta, ScrollEvent, TouchPhase};
    let (session, dir) = setup(cx, "smooth");
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let text: String = (0..200).map(|i| format!("select {i};\n")).collect();
    let (view, cx) =
        cx.add_window_view(|window, cx| QueryView::new(session, text.clone(), None, window, cx));
    cx.update(|window, cx| view.update(cx, |v, cx| v.focus_editor(window, cx)));
    cx.run_until_parked();
    // Carets show only in the active window, as the editor's own.
    view.read_with(cx, |v, _| {
        assert_eq!(v.caret().drawn().0, 0, "inactive window")
    });
    cx.update(|window, _| window.activate_window());
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    view.read_with(cx, |v, _| assert_eq!(v.caret().drawn().0, 1, "one caret"));

    // Moving the caret starts a glide.
    view.update(cx, |v, cx| v.set_selection(30..30, cx));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    view.read_with(cx, |v, _| assert!(v.caret().drawn().1, "gliding"));
    std::thread::sleep(std::time::Duration::from_millis(100));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    view.read_with(cx, |v, _| assert!(!v.caret().drawn().1, "settled"));

    // A wheel step eases rather than jumping.
    let (centre, before) = view.read_with(cx, |v, cx| {
        let e = v.editor().read(cx);
        (e.input_bounds().center(), e.scroll_y_f64())
    });
    cx.simulate_mouse_move(centre, None, Modifiers::none());
    cx.simulate_event(ScrollEvent {
        position: centre,
        delta: ScrollDelta::Lines(point(0.0, -3.0)),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
        source: Default::default(),
    });
    // Headless windows draw only when asked, so ask for each frame of the ease.
    for _ in 0..100 {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        if !view.read_with(cx, |v, _| v.caret().scrolling().0) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let (easing, steps) = view.read_with(cx, |v, _| v.caret().scrolling());
    assert!(!easing, "finished");
    assert!(
        steps > 3,
        "eased over several frames, not one jump: {steps}"
    );
    let after = view.read_with(cx, |v, cx| v.editor().read(cx).scroll_y_f64());
    assert!(
        (after - (before - 60.0)).abs() < 0.5,
        "three lines down: {before} -> {after}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn the_minimap_sits_right_of_the_text_and_scrolls_the_editor(cx: &mut TestAppContext) {
    use gpui::{point, px, Modifiers, MouseButton};
    let (session, dir) = setup(cx, "minimap");
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let text: String = (0..400).map(|i| format!("select {i};\n")).collect();
    let (view, cx) =
        cx.add_window_view(|window, cx| QueryView::new(session, text.clone(), None, window, cx));
    cx.run_until_parked();
    let bounds = view.read_with(cx, |v, cx| v.editor().read(cx).input_bounds());
    assert_eq!(
        view.read_with(cx, |v, cx| v.editor().read(cx).scroll_y_f64()),
        0.0
    );

    // 80 px to the right of the editor; a click far down the minimap jumps there.
    let x = bounds.right() + px(40.0);
    cx.simulate_click(point(x, bounds.top() + px(600.0)), Modifiers::none());
    cx.run_until_parked();
    let jumped = view.read_with(cx, |v, cx| v.editor().read(cx).scroll_y_f64());
    assert!(
        jumped < -1000.0,
        "scrolled down to the clicked line: {jumped}"
    );

    // Dragging the slider down scrolls further.
    let slider = bounds.top() + px(600.0);
    cx.simulate_mouse_down(point(x, slider), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(
        point(x, slider + px(50.0)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.simulate_mouse_up(
        point(x, slider + px(50.0)),
        MouseButton::Left,
        Modifiers::none(),
    );
    cx.run_until_parked();
    let dragged = view.read_with(cx, |v, cx| v.editor().read(cx).scroll_y_f64());
    assert!(dragged < jumped, "dragged further: {jumped} -> {dragged}");
    let _ = std::fs::remove_dir_all(dir);
}
