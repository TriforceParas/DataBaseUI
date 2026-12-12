use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_app::ui::loader::{self, LoaderHost, LoaderSpec};
use gpui::{
    div, AppContext as _, Context, Entity, IntoElement, ParentElement, Render, Styled as _,
    TestAppContext, Window,
};

struct Root {
    host: Entity<LoaderHost>,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.host.clone())
    }
}

#[gpui::test]
async fn the_loader_shows_and_hides_on_request(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        gpui_theme::apply(resolve("midnight-blue"), cx);
    });
    let (root, cx) = cx.add_window_view(|window, cx| Root {
        host: cx.new(|cx| LoaderHost::new(window, cx)),
    });
    let host = root.read_with(cx, |root, _| root.host.clone());
    assert!(!host.read_with(cx, |h, _| h.is_visible()));

    cx.update(|window, cx| {
        loader::set(
            window,
            cx,
            Some(LoaderSpec::new("Exporting").detail("Large table")),
        )
    });
    assert!(host.read_with(cx, |h, _| h.is_visible()));
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(500));
    cx.run_until_parked();

    cx.update(|window, cx| loader::set(window, cx, None));
    assert!(!host.read_with(cx, |h, _| h.is_visible()));
}
