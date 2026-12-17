//! The "Close Window?" modal, driven headlessly.

use dbplus_app::chrome::{request_close, CloseConfirm};
use dbplus_app::theme::{gpui_theme, resolve};
use gpui::{
    div, AppContext as _, Context, Entity, IntoElement, ParentElement, Render, Styled as _,
    TestAppContext, VisualTestContext, Window,
};

struct Root {
    modal: Entity<CloseConfirm>,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.modal.clone())
    }
}

fn open(cx: &mut TestAppContext) -> (Entity<CloseConfirm>, &mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gpui_theme::apply(resolve("midnight-blue"), cx);
    });
    let (root, cx) = cx.add_window_view(|window, cx| Root {
        modal: cx.new(|cx| CloseConfirm::new(window, cx)),
    });
    let modal = root.read_with(cx, |root, _| root.modal.clone());
    (modal, cx)
}

#[gpui::test]
async fn the_modal_starts_closed_and_opens_on_request(cx: &mut TestAppContext) {
    let (modal, cx) = open(cx);
    assert!(!modal.read_with(cx, |m, _| m.is_open()));
    cx.update(|window, cx| request_close(window, cx));
    assert!(modal.read_with(cx, |m, _| m.is_open()));
}

#[gpui::test]
async fn requesting_it_in_a_window_without_the_modal_is_harmless(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gpui_theme::apply(resolve("midnight-blue"), cx);
    });
    let (_, cx) = cx.add_window_view(|_, _| Bare);
    cx.update(|window, cx| request_close(window, cx));
}

struct Bare;

impl Render for Bare {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
