//! Toast timing through GPUI's headless executor (virtual clock, no real waiting).

use std::time::Duration;

use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_app::toasts::{self, ToastHost, ToastSpec};
use gpui::{
    div, AppContext as _, Context, Entity, IntoElement, ParentElement, Render, Styled as _,
    TestAppContext, VisualTestContext, Window,
};

struct Root {
    toasts: Entity<ToastHost>,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.toasts.clone())
    }
}

fn open(cx: &mut TestAppContext) -> (Entity<ToastHost>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gpui_theme::apply(resolve("midnight-blue"), cx);
    });
    let (root, cx) = cx.add_window_view(|window, cx| Root {
        toasts: cx.new(|cx| ToastHost::new(window, cx)),
    });
    let toasts = root.read_with(cx, |root, _| root.toasts.clone());
    (toasts, cx)
}

fn count(toasts: &Entity<ToastHost>, cx: &mut VisualTestContext) -> usize {
    toasts.read_with(cx, |host, _| host.len())
}

#[gpui::test]
async fn a_toast_dismisses_itself_after_three_seconds_plus_the_slide_out(cx: &mut TestAppContext) {
    let (toasts, cx) = open(cx);
    cx.update(|window, cx| toasts::show(window, cx, ToastSpec::new("Saved", "Done")));
    assert_eq!(count(&toasts, cx), 1);

    cx.executor().advance_clock(Duration::from_millis(2_900));
    cx.run_until_parked();
    assert_eq!(count(&toasts, cx), 1, "still showing at 2.9 s");

    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    assert_eq!(count(&toasts, cx), 1, "sliding out at 3.1 s");

    cx.executor().advance_clock(Duration::from_millis(400));
    cx.run_until_parked();
    assert_eq!(count(&toasts, cx), 0, "gone after the 300 ms slide-out");
}

#[gpui::test]
async fn dismissing_early_removes_it_after_the_slide_out(cx: &mut TestAppContext) {
    let (toasts, cx) = open(cx);
    let id = cx
        .update(|window, cx| toasts::show(window, cx, ToastSpec::error("Failed", "x")))
        .unwrap();
    cx.executor().advance_clock(Duration::from_millis(500));
    cx.update(|window, cx| toasts::dismiss(window, cx, id));
    assert_eq!(count(&toasts, cx), 1, "still on screen while it slides out");
    cx.executor().advance_clock(Duration::from_millis(400));
    cx.run_until_parked();
    assert_eq!(count(&toasts, cx), 0);
}

#[gpui::test]
async fn toasts_are_independent(cx: &mut TestAppContext) {
    let (toasts, cx) = open(cx);
    cx.update(|window, cx| {
        toasts::show(window, cx, ToastSpec::new("one", ""));
    });
    cx.executor().advance_clock(Duration::from_millis(1_500));
    cx.update(|window, cx| {
        toasts::show(window, cx, ToastSpec::info("two", ""));
    });
    assert_eq!(count(&toasts, cx), 2);
    cx.executor().advance_clock(Duration::from_millis(2_000));
    cx.run_until_parked();
    assert_eq!(
        count(&toasts, cx),
        1,
        "the first has gone, the second remains"
    );
}

#[gpui::test]
async fn a_window_without_a_host_gets_no_toast(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gpui_theme::apply(resolve("midnight-blue"), cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| NoHost);
    let id = cx.update(|window, cx| toasts::show(window, cx, ToastSpec::new("lost", "")));
    assert_eq!(id, None);
}

struct NoHost;

impl Render for NoHost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
