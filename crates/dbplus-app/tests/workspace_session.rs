//! The workspace session against a throw-away SQLite file: it connects, reports health, and is
//! removed from the backend when closed.

use dbplus_app::services::Services;
use dbplus_app::startup::boot_in;
use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_app::workspace::WorkspaceSession;
use gpui::{AppContext as _, Entity, TestAppContext};

fn setup(cx: &mut TestAppContext, tag: &str) -> (Entity<WorkspaceSession>, std::path::PathBuf) {
    sqlx::any::install_default_drivers();
    cx.executor().allow_parking();
    let dir = std::env::temp_dir().join(format!("dbplus-ws-test-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("sample.sqlite");
    std::fs::File::create(&file).unwrap();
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
        if done(cx) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("timed out");
}

#[gpui::test]
async fn a_sqlite_session_connects_reports_health_and_closes(cx: &mut TestAppContext) {
    let (session, dir) = setup(cx, "ok");
    session.update(cx, |s, cx| s.start(None, cx));
    assert!(session.read_with(cx, |s, _| s.is_loading()));
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| s.session_id().is_some())
    })
    .await;
    let id = session.read_with(cx, |s, _| s.session_id().unwrap().to_string());
    let s2 = session.clone();
    wait_until(cx, move |cx| {
        s2.read_with(cx, |s, _| {
            s.health()
                .is_some_and(|h| h.healthy && h.latency_ms.is_some())
        })
    })
    .await;
    assert!(!session.read_with(cx, |s, _| s.is_loading()));
    let state = cx.update(|cx| cx.global::<Services>().backend.state().clone());
    assert!(state.sessions.get_session(&id).is_some());
    session.update(cx, |s, cx| s.close(cx));
    wait_until(cx, move |_| state.sessions.get_session(&id).is_none()).await;
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn a_missing_database_file_is_reported_as_an_error(cx: &mut TestAppContext) {
    let (session, dir) = setup(cx, "missing");
    std::fs::remove_file(dir.join("sample.sqlite")).unwrap();
    session.update(cx, |s, cx| s.start(None, cx));
    let s2 = session.clone();
    wait_until(cx, move |cx| s2.read_with(cx, |s, _| !s.is_loading())).await;
    assert!(session.read_with(cx, |s, _| s.session_id().is_none() && s.error().is_some()));
    let _ = std::fs::remove_dir_all(dir);
}
