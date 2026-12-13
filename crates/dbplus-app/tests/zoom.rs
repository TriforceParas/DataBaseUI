//! Ctrl +/-/0 scale the window's rem size and persist the zoom (A-06).

use dbplus_app::app::{apply_zoom, bind_global_keys};
use dbplus_app::services::Services;
use dbplus_app::startup::boot;
use gpui::{div, Context, IntoElement, Render, Styled as _, TestAppContext, Window};

struct Blank;
impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full()
    }
}

#[gpui::test]
async fn ctrl_plus_minus_zero_change_and_persist_the_zoom(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = std::env::temp_dir().join(format!("dbplus-zoom-test-{}", std::process::id()));
    let booted = boot(&dir).expect("boot");
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(Services::new(booted));
        bind_global_keys(cx);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        apply_zoom(window, cx);
        Blank
    });
    let rem =
        |cx: &mut gpui::VisualTestContext| cx.update(|window, _| f32::from(window.rem_size()));
    assert_eq!(rem(cx), 16.0);
    cx.simulate_keystrokes("ctrl-=");
    assert!((rem(cx) - 17.6).abs() < 0.01, "got {}", rem(cx));
    cx.simulate_keystrokes("ctrl--");
    cx.simulate_keystrokes("ctrl--");
    assert!((rem(cx) - 14.4).abs() < 0.01, "got {}", rem(cx));
    let saved = cx.update(|_, cx| cx.global::<Services>().prefs.zoom);
    assert!((saved - 0.9).abs() < 1e-9);
    cx.simulate_keystrokes("ctrl-0");
    assert_eq!(rem(cx), 16.0);
    let _ = std::fs::remove_dir_all(dir);
}
