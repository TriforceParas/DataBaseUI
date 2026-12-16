//! The credential prompt against a throw-away app store.

use dbplus_app::aux_windows::CredentialPrompt;
use dbplus_app::services::Services;
use dbplus_app::startup::boot_in;
use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_app::ui::loader::LoaderHost;
use gpui::{
    div, AppContext as _, Context, Entity, IntoElement, ParentElement, Render, Styled as _,
    TestAppContext, Window,
};

struct Root {
    prompt: Entity<CredentialPrompt>,
    loader: Entity<LoaderHost>,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(self.prompt.clone())
            .child(self.loader.clone())
    }
}

fn setup(
    cx: &mut TestAppContext,
) -> (
    Entity<CredentialPrompt>,
    &mut gpui::VisualTestContext,
    std::path::PathBuf,
) {
    sqlx::any::install_default_drivers();
    cx.executor().allow_parking();
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "dbplus-prompt-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    let booted = boot_in(&dir, None).expect("boot");
    let state = booted.backend.state().clone();
    // A Postgres profile on a closed local port: verification fails fast.
    let id = booted.backend.block_on(async move {
        dbplus_core::ops::connection::save_connection(
            &state,
            "Closed port".into(),
            "postgres".into(),
            "127.0.0.1".into(),
            1,
            Some("x".into()),
            None,
            Some("disable".into()),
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
            3,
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
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(Services::new(booted));
        gpui_theme::apply(resolve("midnight-blue"), cx);
    });
    let (root, cx) = cx.add_window_view(move |window, cx| Root {
        prompt: cx.new(|cx| CredentialPrompt::new(id, Some("Closed port".into()), window, cx)),
        loader: cx.new(|cx| LoaderHost::new(window, cx)),
    });
    let prompt = root.read_with(cx, |r, _| r.prompt.clone());
    (prompt, cx, dir)
}

#[gpui::test]
async fn both_fields_are_required(cx: &mut TestAppContext) {
    let (prompt, cx, dir) = setup(cx);
    cx.update(|window, cx| prompt.update(cx, |p, cx| p.connect(window, cx)));
    assert_eq!(
        prompt
            .read_with(cx, |p, _| p.error().map(str::to_string))
            .as_deref(),
        Some("Both fields are required")
    );
    cx.update(|window, cx| {
        prompt.update(cx, |p, cx| {
            p.set_credentials_for_test("app", "", window, cx);
            p.connect(window, cx);
        })
    });
    assert!(
        prompt.read_with(cx, |p, _| p.error().is_some()),
        "a password is required too"
    );
    assert!(!prompt.read_with(cx, |p, _| p.is_saving()));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn a_failed_verification_shows_the_error_and_re_enables_the_button(cx: &mut TestAppContext) {
    let (prompt, cx, dir) = setup(cx);
    cx.update(|window, cx| {
        prompt.update(cx, |p, cx| {
            p.set_credentials_for_test("app", "pw", window, cx);
            p.connect(window, cx);
        })
    });
    assert!(
        prompt.read_with(cx, |p, _| p.is_saving()),
        "the loader shows while verifying"
    );
    for _ in 0..3000 {
        cx.run_until_parked();
        if !prompt.read_with(cx, |p, _| p.is_saving()) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!prompt.read_with(cx, |p, _| p.is_saving()));
    assert!(prompt.read_with(cx, |p, _| p.error().is_some()));
    let _ = std::fs::remove_dir_all(dir);
}
