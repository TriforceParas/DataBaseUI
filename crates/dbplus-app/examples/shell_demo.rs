//! Shows the app-shell pieces for a side-by-side check against the React build.
//! `DEMO=alert|confirm|danger|typed|queue|toast cargo run --release --example shell_demo`

use std::time::Duration;

use dbplus_app::dialogs::{self, DialogHost, DialogOptions};
use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_app::toasts::{self, ToastHost, ToastSpec};
use gpui_kit::*;

struct Root {
    dialogs: Entity<DialogHost>,
    toasts: Entity<ToastHost>,
}

impl Root {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let toasts = cx.new(|cx| ToastHost::new(window, cx));
        let dialogs = cx.new(|cx| DialogHost::new(window, cx));
        cx.spawn_in(window, async move |_, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(600))
                .await;
            let which = std::env::var("DEMO").unwrap_or_else(|_| "confirm".into());
            let _ = cx.update(|window, cx| match which.as_str() {
                "toast" => {
                    toasts::show(
                        window,
                        cx,
                        ToastSpec::new("Export finished", "Saved 3 files to Downloads."),
                    );
                    toasts::show(
                        window,
                        cx,
                        ToastSpec::error(
                            "Connection failed",
                            "Could not reach db.example.com:5432",
                        ),
                    );
                    toasts::show(
                        window,
                        cx,
                        ToastSpec::info("Diagram saved", "Click to show the file")
                            .file("/tmp/diagram.png"),
                    );
                }
                "alert" => {
                    let f = dialogs::alert(
                        window,
                        cx,
                        DialogOptions::new("Export finished", "Saved 3 files to Downloads."),
                    );
                    cx.spawn(async move |_| f.await).detach();
                }
                "danger" => {
                    let f = dialogs::confirm(
                        window,
                        cx,
                        DialogOptions::new(
                            "Delete key?",
                            "This removes the key from your vault.\nThis cannot be undone.",
                        )
                        .confirm_label("Delete")
                        .danger(),
                    );
                    cx.spawn(async move |_| eprintln!("danger -> {}", f.await))
                        .detach();
                }
                "typed" => {
                    let f = dialogs::typed_confirm(
                        window,
                        cx,
                        DialogOptions::new(
                            "Production connection",
                            "You are about to change live data.",
                        )
                        .danger(),
                        "prod-db",
                    );
                    cx.spawn(async move |_| eprintln!("typed -> {}", f.await))
                        .detach();
                }
                "queue" => {
                    let a =
                        dialogs::alert(window, cx, DialogOptions::new("First", "One at a time."));
                    let b = dialogs::alert(window, cx, DialogOptions::new("Second", ""));
                    cx.spawn(async move |_| {
                        a.await;
                        b.await;
                    })
                    .detach();
                }
                _ => {
                    let f = dialogs::confirm(
                        window,
                        cx,
                        DialogOptions::new("Close Window?", "Unsaved changes will be lost."),
                    );
                    cx.spawn(async move |_| eprintln!("confirm -> {}", f.await))
                        .detach();
                }
            });
        })
        .detach();
        Self { dialogs, toasts }
    }
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = *cx.global::<gpui_theme::AppTheme>().tokens();
        div()
            .size_full()
            .relative()
            .bg(gpui_theme::hsla(tokens.bg_primary))
            .text_color(gpui_theme::hsla(tokens.text_primary))
            .child(div().p_4().child("Page underneath the dialog"))
            .child(self.toasts.clone())
            .child(self.dialogs.clone())
    }
}

fn main() {
    dbplus_app::logging::init();
    let theme = std::env::var("THEME").unwrap_or_else(|_| "midnight-blue".into());
    gpui_kit::application()
        .with_assets(dbplus_app::ui::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            gpui_theme::apply(resolve(&theme), cx);
            let options = dbplus_app::windows::WindowKind::Main.options(Some("Dialog demo"), cx);
            gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| Root::new(window, cx)))
                .detach_and_log_err(cx);
            cx.activate(true);
        });
}
