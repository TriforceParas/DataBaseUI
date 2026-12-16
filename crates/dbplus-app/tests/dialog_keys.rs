//! Keyboard behaviour of the dialog service, driven through GPUI's headless test windows.

use std::future::Future;
use std::pin::pin;
use std::task::{Context as TaskContext, Poll, Waker};

use dbplus_app::dialogs::{self, DialogHost, DialogOptions};
use dbplus_app::theme::{gpui_theme, resolve};
use gpui::{
    div, AppContext as _, Context, Entity, IntoElement, ParentElement, Render, Styled as _,
    TestAppContext, VisualTestContext, Window,
};

struct Root {
    dialogs: Entity<DialogHost>,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.dialogs.clone())
    }
}

fn open(cx: &mut TestAppContext) -> &mut VisualTestContext {
    cx.update(|cx| {
        gpui_kit::init(cx);
        dbplus_app::app::bind_global_keys(cx);
        gpui_theme::apply(resolve("midnight-blue"), cx);
    });
    let (_, cx) = cx.add_window_view(|window, cx| Root {
        dialogs: cx.new(|cx| DialogHost::new(window, cx)),
    });
    cx
}

/// `Some(value)` once the dialog has settled, `None` while it is still waiting.
fn poll<T>(future: &mut (impl Future<Output = T> + Unpin)) -> Option<T> {
    match pin!(future).poll(&mut TaskContext::from_waker(Waker::noop())) {
        Poll::Ready(value) => Some(value),
        Poll::Pending => None,
    }
}

#[gpui::test]
async fn escape_cancels_a_confirm(cx: &mut TestAppContext) {
    let cx = open(cx);
    let mut result =
        Box::pin(cx.update(|window, cx| {
            dialogs::confirm(window, cx, DialogOptions::new("Continue?", ""))
        }));
    cx.run_until_parked();
    assert_eq!(poll(&mut result), None, "still waiting for an answer");
    cx.simulate_keystrokes("escape");
    assert_eq!(poll(&mut result), Some(false));
}

#[gpui::test]
async fn the_cancel_action_cancels_a_confirm(cx: &mut TestAppContext) {
    let cx = open(cx);
    let mut result =
        Box::pin(cx.update(|window, cx| {
            dialogs::confirm(window, cx, DialogOptions::new("Continue?", ""))
        }));
    cx.run_until_parked();
    cx.dispatch_action(dbplus_app::actions::popup::Cancel);
    assert_eq!(poll(&mut result), Some(false));
}

#[gpui::test]
async fn enter_confirms_because_the_confirm_button_starts_focused(cx: &mut TestAppContext) {
    let cx = open(cx);
    let mut result =
        Box::pin(cx.update(|window, cx| {
            dialogs::confirm(window, cx, DialogOptions::new("Continue?", ""))
        }));
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    assert_eq!(poll(&mut result), Some(true));
}

#[gpui::test]
async fn a_destructive_confirm_starts_on_cancel_so_enter_does_not_delete(cx: &mut TestAppContext) {
    let cx = open(cx);
    let mut result = Box::pin(cx.update(|window, cx| {
        dialogs::confirm(
            window,
            cx,
            DialogOptions::new("Delete?", "")
                .confirm_label("Delete")
                .danger(),
        )
    }));
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    assert_eq!(poll(&mut result), Some(false));
}

#[gpui::test]
async fn tab_moves_from_cancel_to_confirm(cx: &mut TestAppContext) {
    let cx = open(cx);
    let mut result = Box::pin(cx.update(|window, cx| {
        dialogs::confirm(window, cx, DialogOptions::new("Delete?", "").danger())
    }));
    cx.run_until_parked();
    cx.simulate_keystrokes("tab enter");
    assert_eq!(poll(&mut result), Some(true));
}

#[gpui::test]
async fn an_alert_closes_on_enter(cx: &mut TestAppContext) {
    let cx = open(cx);
    let mut result = Box::pin(
        cx.update(|window, cx| dialogs::alert(window, cx, DialogOptions::new("Saved", "Done."))),
    );
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    assert_eq!(poll(&mut result), Some(()));
}

#[gpui::test]
async fn a_typed_confirmation_needs_the_exact_phrase(cx: &mut TestAppContext) {
    let cx = open(cx);
    let mut result = Box::pin(cx.update(|window, cx| {
        dialogs::typed_confirm(
            window,
            cx,
            DialogOptions::new("Production", "Live data").danger(),
            "prod-db",
        )
    }));
    cx.run_until_parked();

    cx.simulate_input("prod");
    cx.simulate_keystrokes("enter");
    assert_eq!(poll(&mut result), None, "a partial phrase does not confirm");

    cx.simulate_input("-db");
    cx.simulate_keystrokes("enter");
    assert_eq!(poll(&mut result), Some(true));
}

#[gpui::test]
async fn dialogs_queue_and_show_one_at_a_time(cx: &mut TestAppContext) {
    let cx = open(cx);
    let (mut first, mut second) = cx.update(|window, cx| {
        (
            Box::pin(dialogs::alert(window, cx, DialogOptions::new("First", ""))),
            Box::pin(dialogs::alert(window, cx, DialogOptions::new("Second", ""))),
        )
    });
    cx.run_until_parked();
    assert_eq!((poll(&mut first), poll(&mut second)), (None, None));
    cx.simulate_keystrokes("enter");
    assert_eq!(
        (poll(&mut first), poll(&mut second)),
        (Some(()), None),
        "the second waits its turn"
    );
    cx.simulate_keystrokes("enter");
    assert_eq!(poll(&mut second), Some(()));
}
