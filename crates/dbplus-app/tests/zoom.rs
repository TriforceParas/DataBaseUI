//! Ctrl +/-/0 scale the window's rem size and persist the zoom (A-06).

use dbplus_app::app::{apply_zoom, bind_global_keys};
use dbplus_app::startup::boot_in;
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
    let booted = boot_in(&dir, None).expect("boot");
    cx.update(|cx| {
        gpui_kit::init(cx);
        dbplus_app::app::install_globals(booted, cx);
        bind_global_keys(cx);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        apply_zoom(window, cx);
        Blank
    });
    let rem =
        |cx: &mut gpui::VisualTestContext| cx.update(|window, _| f32::from(window.rem_size()));
    assert_eq!(rem(cx), 16.0);
    cx.simulate_keystrokes("secondary-=");
    assert!((rem(cx) - 17.6).abs() < 0.01, "got {}", rem(cx));
    cx.simulate_keystrokes("secondary--");
    cx.simulate_keystrokes("secondary--");
    assert!((rem(cx) - 14.4).abs() < 0.01, "got {}", rem(cx));
    let saved = cx.update(|_, cx| dbplus_app::settings::Settings::get(cx).zoom);
    assert!((saved - 0.9).abs() < 1e-9);
    cx.simulate_keystrokes("secondary-0");
    assert_eq!(rem(cx), 16.0);
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn the_zoom_actions_change_the_zoom(cx: &mut TestAppContext) {
    use dbplus_app::actions::app::{ZoomIn, ZoomReset};
    cx.executor().allow_parking();
    let dir = std::env::temp_dir().join(format!("dbplus-zoom-actions-{}", std::process::id()));
    let booted = boot_in(&dir, None).expect("boot");
    cx.update(|cx| {
        gpui_kit::init(cx);
        dbplus_app::app::install_globals(booted, cx);
        bind_global_keys(cx);
    });
    let (_, cx) = cx.add_window_view(|window, cx| {
        apply_zoom(window, cx);
        Blank
    });
    let rem =
        |cx: &mut gpui::VisualTestContext| cx.update(|window, _| f32::from(window.rem_size()));
    cx.dispatch_action(ZoomIn);
    assert!((rem(cx) - 17.6).abs() < 0.01, "got {}", rem(cx));
    cx.dispatch_action(ZoomReset);
    assert_eq!(rem(cx), 16.0);
    let _ = std::fs::remove_dir_all(dir);
}

struct Probe(std::rc::Rc<std::cell::Cell<f32>>);
impl Render for Probe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        use gpui::ParentElement as _;
        let seen = self.0.clone();
        div().size_full().child(
            div().w(dbplus_app::ui::r(160.0)).h(gpui::px(10.0)).child(
                gpui::canvas(
                    move |b, _, _| seen.set(f32::from(b.size.width)),
                    |_, _, _, _| {},
                )
                .size_full(),
            ),
        )
    }
}

#[gpui::test]
async fn a_zoom_change_resizes_what_is_drawn(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = std::env::temp_dir().join(format!("dbplus-zoom-probe-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let booted = boot_in(&dir, None).expect("boot");
    cx.update(|cx| {
        gpui_kit::init(cx);
        dbplus_app::app::install_globals(booted, cx);
        bind_global_keys(cx);
    });
    let seen = std::rc::Rc::new(std::cell::Cell::new(0.0f32));
    let probe = seen.clone();
    let (_, cx) = cx.add_window_view(move |window, cx| {
        apply_zoom(window, cx);
        Probe(probe.clone())
    });
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!((seen.get() - 160.0).abs() < 0.5, "100%: {}", seen.get());
    cx.simulate_keystrokes("secondary-=");
    cx.run_until_parked();
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    assert!((seen.get() - 176.0).abs() < 0.5, "110%: {}", seen.get());
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn a_real_shell_window_follows_the_zoom(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = std::env::temp_dir().join(format!("dbplus-zoom-shell-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let booted = boot_in(&dir, None).expect("boot");
    cx.update(|cx| {
        gpui_kit::init(cx);
        dbplus_app::app::install_globals(booted, cx);
        dbplus_app::theme::gpui_theme::apply(dbplus_app::theme::resolve("midnight-blue"), cx);
        bind_global_keys(cx);
        dbplus_app::shell::open_main_window(cx);
    });
    cx.run_until_parked();
    let rems = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            cx.windows()
                .into_iter()
                .map(|h| {
                    h.update(cx, |_, w, _| f32::from(w.rem_size()))
                        .unwrap_or(-1.0)
                })
                .collect::<Vec<_>>()
        })
    };
    assert_eq!(rems(cx), vec![16.0]);
    cx.update(|cx| dbplus_app::app::change_zoom(cx, |p| p.zoom_by(0.5)));
    cx.run_until_parked();
    eprintln!(
        "ZOOM pref {} windows {}",
        cx.update(|cx| dbplus_app::settings::Settings::get(cx).zoom),
        cx.update(|cx| cx.windows().len())
    );
    assert_eq!(rems(cx), vec![24.0]);
    let _ = std::fs::remove_dir_all(dir);
}
