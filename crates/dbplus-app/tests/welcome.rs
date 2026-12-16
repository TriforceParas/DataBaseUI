//! The welcome screen's connect flow against a throw-away app store.

use dbplus_app::dialogs::DialogHost;
use dbplus_app::services::Services;
use dbplus_app::startup::boot_in;
use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_app::ui::loader::LoaderHost;
use dbplus_app::welcome::WelcomeScreen;
use gpui::{
    div, AppContext as _, Context, Entity, IntoElement, ParentElement, Render, Styled as _,
    TestAppContext, VisualTestContext, Window,
};

struct Root {
    welcome: Entity<WelcomeScreen>,
    dialogs: Entity<DialogHost>,
    loader: Entity<LoaderHost>,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(self.welcome.clone())
            .child(self.loader.clone())
            .child(self.dialogs.clone())
    }
}

fn seed(booted: &dbplus_app::startup::Booted, environment: &str, read_only: bool) {
    let state = booted.backend.state().clone();
    let environment = environment.to_string();
    booted.backend.block_on(async move {
        dbplus_core::ops::connection::save_connection(
            &state,
            "Orders".into(),
            "sqlite".into(),
            "/nonexistent-dir/orders.db".into(),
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
            environment,
            read_only,
            10,
            30,
            1000,
            10_485_760,
            300,
            10,
            None,
        )
        .await
        .expect("seed");
        sqlx::query("UPDATE connections SET last_opened_at = '2026-12-01 10:00:00'")
            .execute(&state.db)
            .await
            .expect("seed time");
    });
}

fn open<'a>(
    cx: &'a mut TestAppContext,
    environment: &str,
    read_only: bool,
) -> (
    Entity<WelcomeScreen>,
    &'a mut VisualTestContext,
    std::path::PathBuf,
) {
    sqlx::any::install_default_drivers();
    // The backend runs on its own threads and wakes GPUI tasks from them.
    cx.executor().allow_parking();
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "dbplus-welcome-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    let booted = boot_in(&dir, None).expect("boot");
    seed(&booted, environment, read_only);
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(Services::new(booted));
        gpui_theme::apply(resolve("midnight-blue"), cx);
    });
    let (root, cx) = cx.add_window_view(|window, cx| Root {
        welcome: cx.new(|cx| WelcomeScreen::new(window, cx)),
        dialogs: cx.new(|cx| DialogHost::new(window, cx)),
        loader: cx.new(|cx| LoaderHost::new(window, cx)),
    });
    let welcome = root.read_with(cx, |r, _| r.welcome.clone());
    // The list loads on the backend runtime; wait for it.
    for _ in 0..200 {
        cx.run_until_parked();
        if welcome.read_with(cx, |w, _| w.connection_count()) > 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    (welcome, cx, dir)
}

fn wait_for<T: 'static>(cx: &mut VisualTestContext, entity: &Entity<T>, done: impl Fn(&T) -> bool) {
    for _ in 0..300 {
        cx.run_until_parked();
        if entity.read_with(cx, |e, _| done(e)) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[gpui::test]
async fn it_lists_the_saved_connections(cx: &mut TestAppContext) {
    let (welcome, cx, dir) = open(cx, "development", false);
    assert_eq!(welcome.read_with(cx, |w, _| w.connection_count()), 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn enter_continues_and_a_failed_connect_shows_the_error(cx: &mut TestAppContext) {
    let (welcome, cx, dir) = open(cx, "development", false);
    cx.simulate_keystrokes("enter");
    wait_for(cx, &welcome, |w| w.error().is_some());
    let error = welcome.read_with(cx, |w, _| w.error().map(str::to_string));
    assert!(error.is_some(), "an unreachable database reports an error");
    assert!(
        !welcome.read_with(cx, |w, _| w.is_connecting()),
        "the loader goes away"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn a_writable_production_connection_needs_its_name_typed(cx: &mut TestAppContext) {
    let (welcome, cx, dir) = open(cx, "production", false);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    // The typed confirmation is up; cancelling must not try to connect.
    cx.simulate_keystrokes("escape");
    wait_for(cx, &welcome, |w| w.error().is_some());
    assert_eq!(
        welcome
            .read_with(cx, |w, _| w.error().map(str::to_string))
            .as_deref(),
        Some("Production connection cancelled. The connection name must match exactly.")
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn profiles_export_without_secrets_and_import_back(cx: &mut TestAppContext) {
    let (welcome, cx, dir) = open(cx, "development", false);
    let file = dir.join("profiles.json");

    cx.update(|window, cx| welcome.update(cx, |w, cx| w.export_to(file.clone(), window, cx)));
    wait_for(cx, &welcome, |w| w.notice().is_some());
    assert!(welcome
        .read_with(cx, |w, _| w.notice().map(str::to_string))
        .unwrap()
        .starts_with("Exported 1 sanitized connection profile(s)"));
    let exported = std::fs::read_to_string(&file).expect("file written");
    assert!(exported.contains("Orders"));
    assert!(!exported.contains("credential_id\":\"") || exported.contains("credential_id\":null"));

    // Import it again; decline re-linking in the dialog (Escape cancels).
    cx.update(|window, cx| welcome.update(cx, |w, cx| w.import_from(file.clone(), window, cx)));
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    wait_for(cx, &welcome, |w| {
        w.notice().is_some_and(|n| n.starts_with("Imported"))
    });
    let notice = welcome
        .read_with(cx, |w, _| w.notice().map(str::to_string))
        .unwrap();
    assert!(notice.starts_with("Imported 1 profile(s)."), "{notice}");
    let _ = std::fs::remove_dir_all(dir);
}
