//! Window roots and cross-window wiring: every window is its content plus the per-window hosts
//! (dialogs, toasts, loader, context menu), and the welcome/editor/vault/prompt events open and
//! close each other's windows.

use dbplus_core::features::engines::Engine;
use gpui_kit::*;

use crate::aux_windows::{open_error_window, CredentialPrompt, CredentialPromptEvent};
use crate::connection_editor::{ConnectionEditor, EditorEvent};
use crate::dialogs::DialogHost;
use crate::menu::ContextMenuHost;
use crate::toasts::ToastHost;
use crate::ui::loader::LoaderHost;
use crate::vault::{VaultEvent, VaultWindow};
use crate::welcome::{WelcomeEvent, WelcomeScreen};
use crate::windows::WindowKind;

/// A window's content with the shared hosts layered on top.
pub struct WindowRoot {
    content: AnyView,
    hosts: (
        Entity<DialogHost>,
        Entity<ToastHost>,
        Entity<LoaderHost>,
        Entity<ContextMenuHost>,
    ),
}

impl WindowRoot {
    pub fn new(content: impl Into<AnyView>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            content: content.into(),
            hosts: (
                cx.new(|cx| DialogHost::new(window, cx)),
                cx.new(|cx| ToastHost::new(window, cx)),
                cx.new(|cx| LoaderHost::new(window, cx)),
                cx.new(|cx| ContextMenuHost::new(window, cx)),
            ),
        }
    }
}

impl WindowRoot {
    pub fn content(&self) -> &AnyView {
        &self.content
    }
}

impl Render for WindowRoot {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .relative()
            .child(self.content.clone())
            .child(self.hosts.3.clone())
            .child(self.hosts.0.clone())
            .child(self.hosts.1.clone())
            .child(self.hosts.2.clone())
    }
}

#[derive(Default)]
struct Open {
    vault: Option<(AnyWindowHandle, WeakEntity<VaultWindow>)>,
    welcome: Option<(AnyWindowHandle, WeakEntity<WelcomeScreen>)>,
    editors: Vec<(AnyWindowHandle, WeakEntity<ConnectionEditor>)>,
    /// Open workspace windows by connection id (one per connection, re-focused on reopen).
    workspaces: Vec<(i64, AnyWindowHandle)>,
}

impl Global for Open {}

pub fn open_main_window(cx: &mut App) {
    cx.set_global(Open::default());
    let options = WindowKind::Main.options(None, cx);
    gpui_kit::open_window(options, cx, |window, cx| {
        crate::app::apply_zoom(window, cx);
        let welcome = cx.new(|cx| WelcomeScreen::new(window, cx));
        cx.default_global::<Open>().welcome = Some((window.window_handle(), welcome.downgrade()));
        window
            .subscribe(&welcome, cx, |_, event: &WelcomeEvent, window, cx| {
                on_welcome(event, window, cx)
            })
            .detach();
        cx.new(|cx| WindowRoot::new(welcome, window, cx))
    })
    .detach_and_log_err(cx);
}

fn on_welcome(event: &WelcomeEvent, _window: &mut Window, cx: &mut App) {
    match event {
        WelcomeEvent::NewConnection => open_editor(None, cx),
        WelcomeEvent::EditConnection(id) => open_editor(Some(*id), cx),
        WelcomeEvent::OpenVault => open_vault(cx),
        WelcomeEvent::PromptCredential { id, name } => open_prompt(*id, name.clone(), cx),
        WelcomeEvent::Connect(connection) => open_workspace((**connection).clone(), None, cx),
        WelcomeEvent::CheckForUpdates => check_for_updates(true, cx),
    }
}

/// D-05: a quiet check at launch (main window only) or one from the welcome footer; the result
/// shows in the footer.
pub fn check_for_updates(manual: bool, cx: &mut App) {
    let welcome = cx.try_global::<Open>().and_then(|o| o.welcome.clone());
    if let Some((_, weak)) = &welcome {
        if manual {
            let _ = weak.update(cx, |w, cx| w.set_checking_update(true, cx));
        }
    }
    crate::updater::check_and_prompt(
        manual,
        move |result, cx| {
            let Some((_, weak)) = welcome else {
                return;
            };
            // A quiet launch check only speaks up when there is something to install.
            let label = crate::updater::footer_label(result);
            if manual || label.1 {
                let _ = weak.update(cx, |w, cx| w.set_update_result(Some(label), cx));
            }
        },
        cx,
    );
}

fn refresh_welcome(cx: &mut App) {
    let Some((handle, weak)) = cx.try_global::<Open>().and_then(|o| o.welcome.clone()) else {
        return;
    };
    let _ = handle.update(cx, |_, window, cx| {
        if let Some(welcome) = weak.upgrade() {
            welcome.update(cx, |w, cx| w.reload(window, cx));
        }
    });
}

pub fn open_editor(id: Option<i64>, cx: &mut App) {
    let title = if id.is_some() {
        "Edit Connection"
    } else {
        "New Connection"
    };
    let options = WindowKind::ConnectionEditor.options(Some(title), cx);
    gpui_kit::open_window(options, cx, move |window, cx| {
        crate::app::apply_zoom(window, cx);
        let editor = cx.new(|cx| ConnectionEditor::new(id, window, cx));
        cx.default_global::<Open>()
            .editors
            .push((window.window_handle(), editor.downgrade()));
        window
            .subscribe(
                &editor,
                cx,
                |_, event: &EditorEvent, window, cx| match event {
                    EditorEvent::Close => {
                        refresh_welcome(cx);
                        window.remove_window();
                    }
                    EditorEvent::ShowError { title, message } => {
                        open_error_window(cx, title.clone(), message.clone())
                    }
                    EditorEvent::OpenVault => open_vault(cx),
                },
            )
            .detach();
        cx.new(|cx| WindowRoot::new(editor, window, cx))
    })
    .detach_and_log_err(cx);
}

/// The vault is a singleton: a second request focuses the open one.
pub fn open_vault(cx: &mut App) {
    if let Some((handle, _)) = cx.try_global::<Open>().and_then(|o| o.vault.clone()) {
        if handle
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
        {
            return;
        }
    }
    let options = WindowKind::Vault.options(None, cx);
    gpui_kit::open_window(options, cx, |window, cx| {
        crate::app::apply_zoom(window, cx);
        let vault = cx.new(|cx| VaultWindow::new(window, cx));
        cx.default_global::<Open>().vault = Some((window.window_handle(), vault.downgrade()));
        window
            .subscribe(&vault, cx, |_, _: &VaultEvent, _, cx| {
                let editors = cx.default_global::<Open>().editors.clone();
                for (handle, editor) in editors {
                    let _ = handle.update(cx, |_, window, cx| {
                        if let Some(editor) = editor.upgrade() {
                            editor.update(cx, |e, cx| e.refresh_vault(window, cx));
                        }
                    });
                }
            })
            .detach();
        cx.new(|cx| WindowRoot::new(vault, window, cx))
    })
    .detach_and_log_err(cx);
}

pub fn open_prompt(id: i64, name: String, cx: &mut App) {
    let options = WindowKind::CredentialPrompt.options(None, cx);
    gpui_kit::open_window(options, cx, move |window, cx| {
        crate::app::apply_zoom(window, cx);
        let prompt = cx.new(|cx| CredentialPrompt::new(id, Some(name), window, cx));
        window
            .subscribe(
                &prompt,
                cx,
                |_, event: &CredentialPromptEvent, window, cx| {
                    // The database accepted these credentials: open the workspace with them. They
                    // are handed to the session once and never stored.
                    let CredentialPromptEvent::Verified {
                        connection_id,
                        username,
                        password,
                    } = event;
                    let (id, username, password) =
                        (*connection_id, username.clone(), password.to_string());
                    let backend = cx.global::<crate::services::Services>().backend.clone();
                    let task = backend.call(move |s| async move {
                        dbplus_core::ops::connection::connection_by_id(&s, id).await
                    });
                    cx.spawn(async move |cx| match task.await {
                        Ok(connection) => {
                            cx.update(|cx| {
                                open_workspace(connection, Some((username, password)), cx)
                            });
                        }
                        Err(message) => {
                            cx.update(|cx| {
                                open_error_window(
                                    cx,
                                    "Could not open the connection",
                                    message.into_message(),
                                )
                            });
                        }
                    })
                    .detach();
                    window.remove_window();
                },
            )
            .detach();
        cx.new(|cx| WindowRoot::new(prompt, window, cx))
    })
    .detach_and_log_err(cx);
}

/// The update window; the updater (Phase 9) drives the returned view.
pub fn open_update_window(
    current: String,
    new: String,
    setup: impl FnOnce(&Entity<crate::aux_windows::UpdateWindow>, &mut App) + 'static,
    cx: &mut App,
) {
    let options = WindowKind::UpdateNotification.options(None, cx);
    gpui_kit::open_window(options, cx, move |window, cx| {
        crate::app::apply_zoom(window, cx);
        let view = cx.new(|_| crate::aux_windows::UpdateWindow::new(current, new));
        setup(&view, cx);
        cx.new(|cx| WindowRoot::new(view, window, cx))
    })
    .detach_and_log_err(cx);
}

/// Opens the workspace window for `connection`, or focuses it when it is already open.
/// `manual` credentials are handed to the session through the app state and never stored.
pub fn open_workspace(
    connection: dbplus_core::models::Connection,
    manual: Option<(String, String)>,
    cx: &mut App,
) {
    use crate::workspace::{WorkspaceSession, WorkspaceWindow};
    let id = connection.id;
    let known = cx
        .default_global::<Open>()
        .workspaces
        .iter()
        .find(|(c, _)| *c == id)
        .map(|(_, h)| *h);
    if let Some(handle) = known {
        if handle
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
        {
            return;
        }
    }
    let key = format!("workspace-{id}-{}", uuid::Uuid::new_v4());
    if let Some((username, password)) = manual {
        cx.global::<crate::services::Services>()
            .backend
            .state()
            .store_manual_credentials(key.clone(), username, password);
    }
    let title = format!("{} · DB+ SQL Manager", connection.name);
    let options = WindowKind::Workspace.options(Some(&title), cx);
    let opened = gpui_kit::open_window(options, cx, move |window, cx| {
        crate::app::apply_zoom(window, cx);
        let session = cx.new(|_| WorkspaceSession::new(connection.clone(), key));
        session.update(cx, |s, cx| s.start(None, cx));
        let view = cx.new(|cx| WorkspaceWindow::new(session, window, cx));
        cx.default_global::<Open>()
            .workspaces
            .push((id, window.window_handle()));
        cx.new(|cx| WindowRoot::new(view, window, cx))
    });
    opened.detach_and_log_err(cx);
}

pub fn forget_workspace(handle: AnyWindowHandle, cx: &mut App) {
    if cx.has_global::<Open>() {
        cx.default_global::<Open>()
            .workspaces
            .retain(|(_, h)| *h != handle);
    }
}

/// Switching connection from inside a workspace opens (or focuses) that connection's window.
/// Writable production profiles and profiles without a stored credential go through the welcome
/// flow, which owns the confirmation and the credential prompt.
pub fn switch_connection(connection: dbplus_core::models::Connection, cx: &mut App) {
    let welcome = cx.default_global::<Open>().welcome.clone();
    let needs_flow = (connection.environment == "production" && !connection.read_only)
        || (connection.credential_id.is_none() && connection.engine() != Engine::Sqlite);
    if needs_flow {
        if let Some((handle, weak)) = welcome {
            let _ = handle.update(cx, |_, window, cx| {
                window.activate_window();
                if let Some(screen) = weak.upgrade() {
                    screen.update(cx, |s, cx| s.start_connect(connection.id, window, cx));
                }
            });
            return;
        }
    }
    open_workspace(connection, None, cx);
}
