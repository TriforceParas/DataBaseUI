//! The connection editor over a throw-away app store.
//! `DEMO=new|edit|sqlite|ssh cargo run --release --example editor_demo`

use dbplus_app::connection_editor::ConnectionEditor;
use dbplus_app::dialogs::DialogHost;
use dbplus_app::services::Services;
use dbplus_app::startup::boot;
use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_app::windows::WindowKind;
use gpui_kit::*;

struct Root {
    editor: Entity<ConnectionEditor>,
    dialogs: Entity<DialogHost>,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(self.editor.clone())
            .child(self.dialogs.clone())
    }
}

fn main() {
    sqlx::any::install_default_drivers();
    let mode = std::env::var("DEMO").unwrap_or_else(|_| "new".into());
    let dir = std::env::temp_dir().join(format!("dbplus-editor-demo-{}", std::process::id()));
    let booted = boot(&dir).expect("boot");
    let edit_id = (mode == "edit").then(|| {
        let state = booted.backend.state().clone();
        booted.backend.block_on(async move {
            dbplus_core::ops::connection::save_connection(
                &state,
                "Analytics warehouse".into(),
                "postgres".into(),
                "db.abcdefghijklmnop.supabase.co".into(),
                5432,
                Some("postgres".into()),
                None,
                Some("verify-full".into()),
                None,
                false,
                None,
                None,
                None,
                None,
                None,
                "key".into(),
                "production".into(),
                false,
                10,
                30,
                1000,
                10_485_760,
                300,
                10,
                Some("supabase".into()),
            )
            .await
            .expect("seed")
        })
    });

    gpui_kit::application()
        .with_assets(dbplus_app::ui::assets::Assets)
        .run(move |cx: &mut App| {
            gpui_kit::init(cx);
            cx.set_global(Services::new(booted));
            gpui_theme::apply(resolve("midnight-blue"), cx);
            dbplus_app::app::bind_global_keys(cx);
            let options = WindowKind::ConnectionEditor.options(Some("Connection editor demo"), cx);
            let mode = mode.clone();
            gpui_kit::open_window(options, cx, move |window, cx| {
                let editor = cx.new(|cx| ConnectionEditor::new(edit_id, window, cx));
                if mode == "sqlite" {
                    editor.update(cx, |e, cx| {
                        e.change_engine(dbplus_core::features::engines::Engine::Sqlite, window, cx)
                    });
                }
                if mode == "ssh" {
                    editor.update(cx, |e, cx| {
                        e.change_engine(
                            dbplus_core::features::engines::Engine::Postgres,
                            window,
                            cx,
                        )
                    });
                }
                let dialogs = cx.new(|cx| DialogHost::new(window, cx));
                cx.new(|_| Root { editor, dialogs })
            })
            .detach_and_log_err(cx);
            cx.activate(true);
        });
}
