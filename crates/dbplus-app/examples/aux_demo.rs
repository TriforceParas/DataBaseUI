//! The credential prompt and error windows. `DEMO=prompt|error cargo run --release --example aux_demo`

use dbplus_app::aux_windows::{open_error_window, CredentialPrompt};
use dbplus_app::services::Services;
use dbplus_app::startup::boot;
use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_app::ui::loader::LoaderHost;
use dbplus_app::windows::WindowKind;
use gpui_kit::*;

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

fn main() {
    sqlx::any::install_default_drivers();
    let mode = std::env::var("DEMO").unwrap_or_else(|_| "prompt".into());
    let dir = std::env::temp_dir().join(format!("dbplus-aux-demo-{}", std::process::id()));
    let booted = boot(&dir).expect("boot");
    gpui_kit::application().with_assets(dbplus_app::ui::assets::Assets).run(move |cx: &mut App| {
        gpui_kit::init(cx);
        cx.set_global(Services::new(booted));
        gpui_theme::apply(resolve("midnight-blue"), cx);
            dbplus_app::app::bind_global_keys(cx);
        if mode == "error" {
            open_error_window(
                cx,
                "Save Failed",
                "Failed to save connection. The connection name is already used by another profile in this store.",
            );
        } else if mode == "update" {
            let options = WindowKind::UpdateNotification.options(None, cx);
            gpui_kit::open_window(options, cx, |_, cx| {
                cx.new(|cx| {
                    let mut w = dbplus_app::aux_windows::UpdateWindow::new("1.0.0-Snapshot-1", "1.0.0-Snapshot-2");
                    w.set_ready("1.0.0-Snapshot-1", "1.0.0-Snapshot-2", "## What's new\n- **Faster** grid scrolling\n- Fixed [a bug](http://x)\n\n## Fixes\n- Vault refresh", cx);
                    w.set_progress(40, cx);
                    w
                })
            })
            .detach_and_log_err(cx);
        } else {
            let options = WindowKind::CredentialPrompt.options(None, cx);
            gpui_kit::open_window(options, cx, |window, cx| {
                let prompt = cx.new(|cx| CredentialPrompt::new(1, Some("Analytics warehouse".into()), window, cx));
                let loader = cx.new(|cx| LoaderHost::new(window, cx));
                cx.new(|_| Root { prompt, loader })
            })
            .detach_and_log_err(cx);
        }
        cx.activate(true);
    });
}
