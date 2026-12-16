//! The connection editor's save, validation and edit flows against a throw-away app store.

use std::cell::RefCell;
use std::rc::Rc;

use dbplus_app::connection_editor::{ConnectionEditor, EditorEvent};
use dbplus_app::dialogs::DialogHost;
use dbplus_app::services::Services;
use dbplus_app::startup::boot_in;
use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_core::features::engines::Engine;
use gpui::{
    div, AppContext as _, Context, Entity, IntoElement, ParentElement, Render, Styled as _,
    TestAppContext, VisualTestContext, Window,
};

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

type Events = Rc<RefCell<Vec<String>>>;

struct Fixture<'a> {
    cx: &'a mut VisualTestContext,
    editor: Entity<ConnectionEditor>,
    events: Events,
    backend: dbplus_app::backend::BackendHandle,
    dir: std::path::PathBuf,
}

fn open(cx: &mut TestAppContext, edit: Option<i64>) -> Fixture<'_> {
    open_with(cx, edit, false)
}

/// Opens the editor on a freshly seeded profile (id 1).
fn open_seeded(cx: &mut TestAppContext) -> Fixture<'_> {
    open_with(cx, Some(1), true)
}

fn open_with(cx: &mut TestAppContext, edit: Option<i64>, seed: bool) -> Fixture<'_> {
    sqlx::any::install_default_drivers();
    cx.executor().allow_parking();
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "dbplus-editor-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    let booted = boot_in(&dir, None).expect("boot");
    let backend = booted.backend.clone();
    if seed {
        let state = backend.state().clone();
        backend.block_on(async move {
            dbplus_core::ops::connection::save_connection(
                &state,
                "Orders".into(),
                "postgres".into(),
                "db.local".into(),
                5432,
                Some("orders".into()),
                None,
                Some("prefer".into()),
                None,
                false,
                None,
                None,
                None,
                None,
                None,
                "key".into(),
                "development".into(),
                false,
                10,
                30,
                1000,
                10_485_760,
                300,
                10,
                None,
            )
            .await
            .expect("seed");
        });
    }
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(Services::new(booted));
        gpui_theme::apply(resolve("midnight-blue"), cx);
    });
    let (root, cx) = cx.add_window_view(move |window, cx| Root {
        editor: cx.new(|cx| ConnectionEditor::new(edit, window, cx)),
        dialogs: cx.new(|cx| DialogHost::new(window, cx)),
    });
    let editor = root.read_with(cx, |r, _| r.editor.clone());
    let events: Events = Default::default();
    let sink = events.clone();
    cx.update(|_, cx| {
        cx.subscribe(&editor, move |_, event: &EditorEvent, _| {
            sink.borrow_mut().push(match event {
                EditorEvent::Close => "close".to_string(),
                EditorEvent::OpenVault => "vault".to_string(),
                EditorEvent::ShowError { title, message } => format!("{title}: {message}"),
            });
        })
        .detach();
    });
    Fixture {
        cx,
        editor,
        events,
        backend,
        dir,
    }
}

impl Fixture<'_> {
    fn wait(&mut self, done: impl Fn(&Events) -> bool) {
        for _ in 0..300 {
            self.cx.run_until_parked();
            if done(&self.events) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    fn rows(&self) -> Vec<(String, String, bool)> {
        let state = self.backend.state().clone();
        self.backend.block_on(async move {
            sqlx::query_as::<_, (String, String, bool)>(
                "SELECT name, host, read_only FROM connections ORDER BY id",
            )
            .fetch_all(&state.db)
            .await
            .unwrap()
        })
    }
}

impl Drop for Fixture<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[gpui::test]
async fn saving_without_a_name_reports_a_validation_error(cx: &mut TestAppContext) {
    let f = open(cx, None);
    f.cx.update(|window, cx| f.editor.update(cx, |e, cx| e.save(window, cx)));
    assert_eq!(
        *f.events.borrow(),
        ["Validation Error: Connection name and database host/path are required."]
    );
    assert!(f.rows().is_empty());
}

#[gpui::test]
async fn a_pasted_url_fills_the_form_then_save_stores_the_profile(cx: &mut TestAppContext) {
    let mut f = open(cx, None);
    f.cx.update(|window, cx| {
        f.editor.update(cx, |e, cx| {
            e.set_name("Shop (staging)", window, cx);
            e.fill_from_url(
                "postgresql://alice:s3cret@db.example.com:5433/shop",
                window,
                cx,
            );
            e.set_environment("staging", window, cx);
        })
    });
    let form = f.editor.read_with(f.cx, |e, _| e.form().clone());
    assert_eq!(
        (form.engine, form.host.as_str(), form.port),
        (Engine::Postgres, "db.example.com", 5433)
    );

    f.cx.update(|window, cx| f.editor.update(cx, |e, cx| e.save(window, cx)));
    f.wait(|events| events.borrow().iter().any(|e| e == "close"));
    assert_eq!(
        f.rows(),
        [(
            "Shop (staging)".to_string(),
            "db.example.com".to_string(),
            false
        )]
    );
}

#[gpui::test]
async fn a_writable_production_profile_needs_the_name_typed(cx: &mut TestAppContext) {
    let mut f = open(cx, None);
    f.cx.update(|window, cx| {
        f.editor.update(cx, |e, cx| {
            e.set_name("Prod", window, cx);
            e.set_environment("production", window, cx);
        })
    });
    f.cx.update(|window, cx| f.editor.update(cx, |e, cx| e.save(window, cx)));
    f.cx.run_until_parked();
    f.cx.simulate_keystrokes("escape");
    f.wait(|events| !events.borrow().is_empty());
    assert_eq!(
        *f.events.borrow(),
        ["Production Write Guard: Connection name did not match. The writable production profile was not saved."]
    );
    assert!(
        f.rows().is_empty(),
        "nothing is saved when the guard is declined"
    );
}

#[gpui::test]
async fn a_read_only_production_profile_saves_without_the_guard(cx: &mut TestAppContext) {
    let mut f = open(cx, None);
    f.cx.update(|window, cx| {
        f.editor.update(cx, |e, cx| {
            e.set_name("Prod RO", window, cx);
            e.set_environment("production", window, cx);
            e.set_read_only(true, window, cx);
        })
    });
    f.cx.update(|window, cx| f.editor.update(cx, |e, cx| e.save(window, cx)));
    f.wait(|events| events.borrow().iter().any(|e| e == "close"));
    assert_eq!(
        f.rows(),
        [("Prod RO".to_string(), "localhost".to_string(), true)]
    );
}

#[gpui::test]
async fn editing_prefills_and_updates_the_same_profile(cx: &mut TestAppContext) {
    let mut f = open_seeded(cx);
    for _ in 0..300 {
        f.cx.run_until_parked();
        if f.editor.read_with(f.cx, |e, _| e.form().name == "Orders") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let name = f.editor.read_with(f.cx, |e, _| e.form().name.clone());
    assert_eq!(name, "Orders", "the saved profile is prefilled");

    f.cx.update(|window, cx| {
        f.editor
            .update(cx, |e, cx| e.set_name("Orders v2", window, cx))
    });
    f.cx.update(|window, cx| f.editor.update(cx, |e, cx| e.save(window, cx)));
    f.wait(|events| events.borrow().iter().any(|e| e == "close"));
    assert_eq!(
        f.rows(),
        [("Orders v2".to_string(), "db.local".to_string(), false)]
    );
}
