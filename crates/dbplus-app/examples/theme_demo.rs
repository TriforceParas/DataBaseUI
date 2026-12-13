//! The theme picker. `cargo run --release --example theme_demo`

use dbplus_app::services::Services;
use dbplus_app::startup::boot;
use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_app::theme_picker::ThemePicker;
use dbplus_app::windows::WindowKind;
use gpui_kit::component::ActiveTheme as _;
use gpui_kit::*;

struct Root(Entity<ThemePicker>);

impl Render for Root {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .p_6()
            .bg(cx.theme().background)
            .overflow_hidden()
            .child(self.0.clone())
    }
}

fn main() {
    let dir = std::env::temp_dir().join(format!("dbplus-theme-demo-{}", std::process::id()));
    let booted = boot(&dir).expect("boot");
    gpui_kit::application()
        .with_assets(dbplus_app::ui::assets::Assets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            cx.set_global(Services::new(booted));
            gpui_theme::apply(resolve("midnight-blue"), cx);
            dbplus_app::app::bind_global_keys(cx);
            let mut options = WindowKind::Main.options(Some("Themes"), cx);
            options.window_bounds = Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(900.0), px(700.0)),
                cx,
            )));
            gpui_kit::open_window(options, cx, |_, cx| {
                let picker = cx.new(|cx| ThemePicker::new(cx));
                cx.new(|_| Root(picker))
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
