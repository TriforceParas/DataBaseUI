//! The vault window against a throw-away app store and an in-memory keyring.

use std::cell::RefCell;
use std::rc::Rc;

use dbplus_app::dialogs::DialogHost;
use dbplus_app::startup::boot_in;
use dbplus_app::stores::VaultStore;
use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_app::vault::{Kind, VaultWindow};
use gpui::{
    div, AppContext as _, Context, Entity, IntoElement, ParentElement, Render, Styled as _,
    TestAppContext, VisualTestContext, Window,
};

struct Root {
    vault: Entity<VaultWindow>,
    dialogs: Entity<DialogHost>,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(self.vault.clone())
            .child(self.dialogs.clone())
    }
}

struct Fixture<'a> {
    cx: &'a mut VisualTestContext,
    vault: Entity<VaultWindow>,
    changed: Rc<RefCell<usize>>,
    dir: std::path::PathBuf,
}

fn open(cx: &mut TestAppContext) -> Fixture<'_> {
    // Never touch the real OS keyring from a test.
    keyring::set_default_credential_builder(keyring::mock::default_credential_builder());
    cx.executor().allow_parking();
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "dbplus-vault-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
    ));
    let booted = boot_in(&dir, None).expect("boot");
    cx.update(|cx| {
        gpui_kit::init(cx);
        dbplus_app::app::bind_global_keys(cx);
        dbplus_app::app::install_globals(booted, cx);
        gpui_theme::apply(resolve("midnight-blue"), cx);
    });
    let (root, cx) = cx.add_window_view(|window, cx| Root {
        vault: cx.new(|cx| VaultWindow::new(window, cx)),
        dialogs: cx.new(|cx| DialogHost::new(window, cx)),
    });
    let vault = root.read_with(cx, |r, _| r.vault.clone());
    // Another window's view of the vault: the credentials it sees in the shared store.
    let changed = Rc::new(RefCell::new(0));
    let sink = changed.clone();
    cx.update(|_, cx| {
        let store = VaultStore::global(cx);
        cx.observe(&store, move |store, cx| {
            *sink.borrow_mut() = store.read(cx).credentials().len()
        })
        .detach();
    });
    Fixture {
        cx,
        vault,
        changed,
        dir,
    }
}

impl Fixture<'_> {
    fn wait(&mut self, done: impl Fn(&VaultWindow) -> bool) {
        for _ in 0..300 {
            self.cx.run_until_parked();
            if self.vault.read_with(self.cx, |v, _| done(v)) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

impl Drop for Fixture<'_> {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[gpui::test]
async fn an_incomplete_form_shows_the_inline_error_and_stores_nothing(cx: &mut TestAppContext) {
    let f = open(cx);
    f.cx.update(|window, cx| {
        f.vault.update(cx, |v, cx| {
            v.open_form(Kind::Credential, window, cx);
            v.store(window, cx);
        })
    });
    assert_eq!(
        f.vault
            .read_with(f.cx, |v, _| v.error().map(str::to_string))
            .as_deref(),
        Some("Name, username, and password are required.")
    );
    assert_eq!(f.vault.read_with(f.cx, |v, _| v.counts()), (0, 0, 0));
    assert_eq!(*f.changed.borrow(), 0);
}

#[gpui::test]
async fn a_credential_is_stored_listed_and_deleted_after_confirmation(cx: &mut TestAppContext) {
    let mut f = open(cx);
    f.cx.update(|window, cx| {
        f.vault.update(cx, |v, cx| {
            v.open_form(Kind::Credential, window, cx);
            v.set_field_for_test("name", "Prod access", window, cx);
            v.set_field_for_test("username", "app", window, cx);
            v.set_field_for_test("password", "s3cret", window, cx);
            v.store(window, cx);
        })
    });
    f.wait(|v| v.counts().0 == 1);
    assert_eq!(f.vault.read_with(f.cx, |v, _| v.counts()), (1, 0, 0));
    assert_eq!(
        *f.changed.borrow(),
        1,
        "other windows see the stored credential"
    );
    assert!(f.vault.read_with(f.cx, |v, _| v.error().is_none()));

    let id = f
        .vault
        .read_with(f.cx, |v, _| v.first_credential_id().unwrap());
    f.cx.update(|window, cx| {
        f.vault.update(cx, |v, cx| {
            v.remove(Kind::Credential, id, "Prod access".into(), window, cx)
        })
    });
    f.cx.run_until_parked();
    // A danger confirm starts on Cancel; Tab moves to Delete, Enter confirms.
    f.cx.simulate_keystrokes("tab enter");
    f.wait(|v| v.counts().0 == 0);
    assert_eq!(f.vault.read_with(f.cx, |v, _| v.counts()), (0, 0, 0));
    assert_eq!(*f.changed.borrow(), 0, "and see it go");
}

#[gpui::test]
async fn cancelling_the_delete_confirmation_keeps_the_item(cx: &mut TestAppContext) {
    let mut f = open(cx);
    f.cx.update(|window, cx| {
        f.vault.update(cx, |v, cx| {
            v.open_form(Kind::Credential, window, cx);
            v.set_field_for_test("name", "Keep me", window, cx);
            v.set_field_for_test("username", "u", window, cx);
            v.set_field_for_test("password", "p", window, cx);
            v.store(window, cx);
        })
    });
    f.wait(|v| v.counts().0 == 1);
    let id = f
        .vault
        .read_with(f.cx, |v, _| v.first_credential_id().unwrap());
    f.cx.update(|window, cx| {
        f.vault.update(cx, |v, cx| {
            v.remove(Kind::Credential, id, "Keep me".into(), window, cx)
        })
    });
    f.cx.run_until_parked();
    f.cx.simulate_keystrokes("escape");
    f.cx.run_until_parked();
    assert_eq!(f.vault.read_with(f.cx, |v, _| v.counts()), (1, 0, 0));
}
