//! The welcome screen: "Continue" card for the last opened connection, the other connections by
//! recency, profile import/export and the connect flow.

use std::collections::HashMap;

use dbplus_core::features::engines::Engine;
use dbplus_core::models::Connection;
use dbplus_core::prefs::RememberedTab;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::model::{self, Ranked};
use super::relative_time::{format_last_opened, format_short_ago};
use crate::dialogs::{self, DialogOptions};
use crate::menu::{action, Align, Entry, ItemSpec, MenuButton};
use crate::services::Services;
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::theme::Color;
use crate::ui::easing;
use crate::ui::hover_fade::{bg_towards, border_towards, HoverFadeExt as _};
use crate::ui::icon_names::AppIcon;
use crate::ui::keys::KEYS;
use crate::ui::loader::{self, LoaderSpec};
use crate::ui::{brand_mark, db_icon, icon, r};
use std::time::Duration;

/// Engines shown on the first-run card.
const SUPPORTED_ENGINES: [Engine; 5] = [
    Engine::Postgres,
    Engine::Mysql,
    Engine::Sqlite,
    Engine::Mssql,
    Engine::Oracle,
];

/// What the welcome screen asks its window to do.
pub enum WelcomeEvent {
    /// Open the workspace for this (already verified) connection.
    Connect(Box<Connection>),
    NewConnection,
    EditConnection(i64),
    OpenVault,
    /// No credential is stored for this connection: ask for one first.
    PromptCredential {
        id: i64,
        name: String,
    },
    CheckForUpdates,
}

impl EventEmitter<WelcomeEvent> for WelcomeScreen {}

pub struct WelcomeScreen {
    connections: Vec<Connection>,
    ranked: Vec<Ranked>,
    remembered: Vec<RememberedTab>,
    filter: Entity<InputState>,
    filter_text: String,
    connecting: bool,
    /// Set as soon as a connect starts (before its confirmation), so a second click is ignored.
    connect_pending: bool,
    error: Option<String>,
    notice: Option<String>,
    update_label: Option<(String, bool)>,
    checking_update: bool,
    focus: FocusHandle,
    hero_menu: Option<Entity<MenuButton>>,
    row_menus: HashMap<i64, Entity<MenuButton>>,
    header_menu: Entity<MenuButton>,
    scroll: ScrollHandle,
    /// Counts reads so a slow, older read never overwrites a newer one.
    reads: u64,
}

/// Look of a "more" (⋮ / …) icon button.
struct MoreStyle {
    glyph: AppIcon,
    size: f32,
    color: Color,
    hover_bg: Color,
    hover_fg: Color,
    button: f32,
    radius: f32,
    /// Row buttons stay invisible until the row is hovered or the menu is open.
    hidden_until_hover: bool,
}

fn more_trigger(style: MoreStyle) -> impl Fn(bool) -> AnyElement {
    move |open| {
        let MoreStyle {
            glyph,
            size,
            color,
            hover_bg,
            hover_fg,
            button,
            radius,
            hidden_until_hover,
        } = style;
        let el = div()
            .size(r(button))
            .flex()
            .items_center()
            .justify_center()
            .rounded(r(radius))
            .when(open, |el| el.bg(hsla(hover_bg)))
            .hover(move |s| s.bg(hsla(hover_bg)))
            .child(icon(glyph, size, hsla(if open { hover_fg } else { color })));
        if hidden_until_hover {
            el.opacity(if open { 1.0 } else { 0.0 })
                .group_hover("welcome-row", |s| s.opacity(1.0))
                .into_any_element()
        } else {
            el.into_any_element()
        }
    }
}

impl WelcomeScreen {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Filter"));
        cx.subscribe_in(&filter, window, |this, state, event: &InputEvent, _, cx| {
            if matches!(event, InputEvent::Change) {
                this.filter_text = state.read(cx).value().to_string();
                cx.notify();
            }
        })
        .detach();

        let t = *cx.global::<AppTheme>().tokens();
        let header_menu = cx.new(|cx| {
            MenuButton::new(
                "welcome-header-menu",
                more_trigger(MoreStyle {
                    glyph: AppIcon::RiMoreFill,
                    size: 18.0,
                    color: t.text_secondary,
                    hover_bg: t.bg_tertiary,
                    hover_fg: t.text_primary,
                    button: 38.0,
                    radius: 10.0,
                    hidden_until_hover: false,
                }),
                Vec::new(),
                cx,
            )
            .align(Align::Right)
            .hide_chevron()
        });
        let mut screen = Self {
            connections: Vec::new(),
            ranked: Vec::new(),
            remembered: Vec::new(),
            filter,
            filter_text: String::new(),
            connecting: false,
            connect_pending: false,
            error: None,
            notice: None,
            update_label: None,
            checking_update: false,
            focus: cx.focus_handle(),
            hero_menu: None,
            row_menus: HashMap::new(),
            header_menu,
            scroll: ScrollHandle::new(),
            reads: 0,
        };
        screen.rebuild_header_menu(cx);
        screen.reload(window, cx);
        window.focus(&screen.focus, cx);
        screen
    }

    /// Re-reads the saved connections (also done when the window regains focus).
    pub fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let backend = cx.global::<Services>().backend.clone();
        let task = backend.call(|state| async move {
            dbplus_core::ops::connection::list_connections(&state).await
        });
        self.reads += 1;
        let read = self.reads;
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.reads != read {
                    return;
                }
                match result {
                    Ok(connections) => this.set_connections(connections, cx),
                    Err(error) => log::error!("Could not list connections: {error}"),
                }
            });
        })
        .detach();
    }

    pub fn set_connections(&mut self, connections: Vec<Connection>, cx: &mut Context<Self>) {
        self.connections = connections.clone();
        self.ranked = model::rank(connections);
        let prefs = &cx.global::<Services>().prefs;
        self.remembered = model::hero(&self.ranked)
            .map(|hero| prefs.recall_tabs(hero.connection.id))
            .unwrap_or_default();
        self.rebuild_menus(cx);
        self.rebuild_header_menu(cx);
        cx.notify();
    }

    fn connection_entries(
        &self,
        connection: &Connection,
        cx: &mut Context<Self>,
    ) -> Vec<Entry<crate::menu::Action>> {
        let id = connection.id;
        let this = cx.entity().downgrade();
        let edit = {
            let this = this.clone();
            action(move |_, cx| {
                let _ = this.update(cx, |_, cx| cx.emit(WelcomeEvent::EditConnection(id)));
            })
        };
        let delete = {
            let this = this.clone();
            action(move |window, cx| {
                let _ = this.update(cx, |this, cx| this.delete(id, window, cx));
            })
        };
        vec![
            Entry::Item(ItemSpec::new("Edit connection", edit).icon(AppIcon::RiEdit2Line)),
            Entry::Item(
                ItemSpec::new("Delete", delete)
                    .icon(AppIcon::RiDeleteBin7Line)
                    .danger(),
            ),
        ]
    }

    fn rebuild_menus(&mut self, cx: &mut Context<Self>) {
        let t = *cx.global::<AppTheme>().tokens();
        self.row_menus.clear();
        self.hero_menu = None;
        let hero_id = model::hero(&self.ranked).map(|h| h.connection.id);
        let all: Vec<Connection> = self.ranked.iter().map(|r| r.connection.clone()).collect();
        for connection in all {
            let entries = self.connection_entries(&connection, cx);
            let is_hero = Some(connection.id) == hero_id;
            let menu = cx.new(|cx| {
                let trigger = if is_hero {
                    more_trigger(MoreStyle {
                        glyph: AppIcon::RiMore2Fill,
                        size: 17.0,
                        color: t.text_secondary,
                        hover_bg: t.bg_tertiary,
                        hover_fg: t.text_primary,
                        button: 38.0,
                        radius: 10.0,
                        hidden_until_hover: false,
                    })
                } else {
                    more_trigger(MoreStyle {
                        glyph: AppIcon::RiMore2Fill,
                        size: 17.0,
                        color: t.text_muted,
                        hover_bg: t.bg_tertiary,
                        hover_fg: t.text_primary,
                        button: 34.0,
                        radius: 8.0,
                        hidden_until_hover: true,
                    })
                };
                MenuButton::new(
                    format!("welcome-menu-{}", connection.id),
                    trigger,
                    entries,
                    cx,
                )
                .align(Align::Right)
                .hide_chevron()
            });
            if is_hero {
                self.hero_menu = Some(menu);
            } else {
                self.row_menus.insert(connection.id, menu);
            }
        }
    }

    fn rebuild_header_menu(&mut self, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        let direct = |run: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let this = this.clone();
            action(move |window, cx| {
                let _ = this.update(cx, |this, cx| run(this, window, cx));
            })
        };
        let emit = |event: fn() -> WelcomeEvent| {
            let this = this.clone();
            action(move |_, cx| {
                let _ = this.update(cx, |_, cx| cx.emit(event()));
            })
        };
        let entries = vec![
            Entry::Item(
                ItemSpec::new(
                    "Import profiles",
                    direct(|this, window, cx| this.import_profiles(window, cx)),
                )
                .icon(AppIcon::RiUpload2Line),
            ),
            Entry::Item(
                ItemSpec::new(
                    "Export profiles",
                    direct(|this, window, cx| this.export_profiles(window, cx)),
                )
                .icon(AppIcon::RiDownload2Line)
                .disabled(self.connections.is_empty()),
            ),
            Entry::Item(
                ItemSpec::new("Credential vault", emit(|| WelcomeEvent::OpenVault))
                    .icon(AppIcon::RiShieldKeyholeLine),
            ),
        ];
        self.header_menu
            .update(cx, |menu, cx| menu.set_entries(entries, cx));
    }

    pub fn set_error(&mut self, message: Option<String>, cx: &mut Context<Self>) {
        self.error = message;
        cx.notify();
    }

    pub fn set_notice(&mut self, message: Option<String>, cx: &mut Context<Self>) {
        self.notice = message;
        cx.notify();
    }

    /// Shows the outcome of an update check in the footer (`(label, update is ready)`).
    pub fn set_update_result(&mut self, label: Option<(String, bool)>, cx: &mut Context<Self>) {
        self.update_label = label;
        self.checking_update = false;
        cx.notify();
    }

    pub fn set_checking_update(&mut self, checking: bool, cx: &mut Context<Self>) {
        self.checking_update = checking;
        cx.notify();
    }

    pub fn connection_count(&self) -> usize {
        self.connections.len()
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn is_connecting(&self) -> bool {
        self.connecting
    }

    // ----- profiles -----

    fn start_directory(&self, cx: &App) -> std::path::PathBuf {
        let saved = cx.global::<Services>().prefs.default_export_path.clone();
        if !saved.is_empty() {
            return saved.into();
        }
        std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| ".".into())
    }

    /// Asks where to save, then writes the sanitized profiles there.
    pub fn export_profiles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.notice = None;
        let picked = cx.prompt_for_new_path(
            &self.start_directory(cx),
            Some("dbplus-connection-profiles.json"),
        );
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = picked.await else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| this.export_to(path, window, cx));
        })
        .detach();
    }

    /// Writes the sanitized connection profiles (no secrets, no vault IDs) to `path`.
    pub fn export_to(
        &mut self,
        path: std::path::PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let backend = cx.global::<Services>().backend.clone();
        let count = self.connections.len();
        cx.spawn_in(window, async move |this, cx| {
            let result = backend
                .call(|state| async move {
                    dbplus_core::ops::connection::export_connection_profiles(&state, None).await
                })
                .await
                ;
            let result = match result {
                Ok(content) => {
                    cx.background_spawn(async move {
                        std::fs::write(&path, content)
                            .map_err(|_| "Connection profile export failed.".to_string())
                    })
                    .await
                }
                Err(e) => Err(e.into_message()),
            };
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => {
                        this.notice = Some(format!(
                            "Exported {count} sanitized connection profile(s). No secrets or vault IDs were included."
                        ));
                    }
                    Err(message) => this.error = Some(message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks for a profiles file, then imports it.
    pub fn import_profiles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.notice = None;
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| this.import_from(path, window, cx));
        })
        .detach();
    }

    /// Imports the profiles in `path`, after asking whether to re-link vault items by name.
    pub fn import_from(
        &mut self,
        path: std::path::PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let backend = cx.global::<Services>().backend.clone();
        let relink = dialogs::confirm(
            window,
            cx,
            DialogOptions::new(
                "Re-link vault items?",
                "Link imported profiles to local credentials, SSH keys, and TLS profiles whose display names match exactly. No secret material is imported.",
            )
            .confirm_label("Re-link matches")
            .cancel_label("Import without linking"),
        );
        // Read off the UI thread, and refuse an oversized file before loading it all into memory.
        let content = cx.background_spawn(async move {
            let limit = dbplus_core::ops::connection::MAX_CONNECTION_PROFILE_IMPORT_BYTES as u64;
            match std::fs::metadata(&path) {
                Ok(meta) if meta.len() > limit => {
                    return Err(
                        "Connection profile bundle must be between 1 byte and 1 MiB".to_string()
                    )
                }
                Err(_) => return Err("Connection profile import failed.".to_string()),
                Ok(_) => {}
            }
            std::fs::read_to_string(&path)
                .map_err(|_| "Connection profile import failed.".to_string())
        });
        cx.spawn_in(window, async move |this, cx| {
            let content = content.await;
            let relink = relink.await;
            let result = match content {
                Ok(content) => {
                    backend
                        .call(move |state| async move {
                            dbplus_core::ops::connection::import_connection_profiles(&state, content, relink).await
                        })
                        .await
                }
                Err(message) => Err(dbplus_core::CoreError::from(message)),
            };
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(result) => {
                        this.notice = Some(format!(
                            "Imported {} profile(s). {} profile(s) still need a local credential, TLS profile, or SSH key link.",
                            result.imported, result.needs_secret_relink
                        ));
                        this.reload(window, cx);
                    }
                    Err(message) => this.error = Some(message.into_message()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    // ----- actions -----

    fn delete(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(connection) = self.connections.iter().find(|c| c.id == id).cloned() else {
            return;
        };
        let confirmed = dialogs::confirm(
            window,
            cx,
            DialogOptions::new(
                "Delete connection?",
                format!(
                    "“{}” will be removed from DB+. Its vault credentials, SSH keys, and TLS profiles are kept.",
                    connection.name
                ),
            )
            .confirm_label("Delete")
            .danger(),
        );
        let backend = cx.global::<Services>().backend.clone();
        cx.spawn_in(window, async move |this, cx| {
            if !confirmed.await {
                return;
            }
            match backend
                .call(move |state| async move {
                    dbplus_core::ops::connection::delete_connection(&state, id).await
                })
                .await
            {
                Ok(()) => {
                    let _ = this.update_in(cx, |this, window, cx| {
                        let services = cx.global_mut::<Services>();
                        services.prefs.forget_workspace(id);
                        services.save_prefs();
                        this.reload(window, cx);
                    });
                }
                Err(message) => {
                    let message = if message.message().is_empty() {
                        "The connection could not be deleted.".to_string()
                    } else {
                        message.into_message()
                    };
                    let _ = this.update(cx, |this, cx| this.set_error(Some(message), cx));
                }
            }
        })
        .detach();
    }

    /// Continue: reopen last time's tabs.
    fn continue_with(
        &mut self,
        connection: Connection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.remembered.is_empty() {
            let services = cx.global_mut::<Services>();
            services.prefs.request_tab_restore(connection.id);
            services.save_prefs();
        }
        self.connect(connection, window, cx);
    }

    /// Open without restoring tabs (Start fresh, or any connection from the list).
    fn open_fresh(&mut self, connection: Connection, window: &mut Window, cx: &mut Context<Self>) {
        let services = cx.global_mut::<Services>();
        services.prefs.take_tab_restore_request(connection.id);
        services.save_prefs();
        self.connect(connection, window, cx);
    }

    /// Starts the connect flow for a saved connection by id (switching from a workspace).
    pub fn start_connect(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(connection) = self.connections.iter().find(|c| c.id == id).cloned() {
            self.connect(connection, window, cx);
        }
    }

    fn connect(&mut self, connection: Connection, window: &mut Window, cx: &mut Context<Self>) {
        if self.connecting || self.connect_pending {
            return;
        }
        self.connect_pending = true;
        self.error = None;
        let production_writable = connection.environment == "production" && !connection.read_only;
        let confirmed = production_writable.then(|| {
            dialogs::typed_confirm(
                window,
                cx,
                DialogOptions::new(
                    "Open a writable production connection?",
                    format!(
                        "Production writes are enabled for {}. Changes you make will affect live data.",
                        connection.name
                    ),
                )
                .confirm_label("Open connection")
                .danger(),
                connection.name.clone(),
            )
        });
        let backend = cx.global::<Services>().backend.clone();
        cx.spawn_in(window, async move |this, cx| {
            if let Some(confirmed) = confirmed {
                if !confirmed.await {
                    let _ = this.update(cx, |this, cx| {
                        this.connect_pending = false;
                        let services = cx.global_mut::<Services>();
                        services.prefs.take_tab_restore_request(connection.id);
                        services.save_prefs();
                        this.error = Some("Production connection cancelled. The connection name must match exactly.".into());
                        cx.notify();
                    });
                    return;
                }
            }
            // A credential is required but missing (except for SQLite): ask for it first.
            if connection.engine() != Engine::Sqlite && connection.credential_id.is_none() {
                let _ = this.update(cx, |this, cx| {
                    this.connect_pending = false;
                    cx.emit(WelcomeEvent::PromptCredential { id: connection.id, name: connection.name.clone() })
                });
                return;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                this.connecting = true;
                loader::set(window, cx, Some(LoaderSpec::new("Connecting to database...")));
                cx.notify();
            });
            let id = connection.id;
            let result = backend
                .call(move |state| async move { dbplus_core::ops::connection::verify_connection_by_id(&state, id).await })
                .await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.connecting = false;
                this.connect_pending = false;
                loader::set(window, cx, None);
                match result {
                    Ok(()) => cx.emit(WelcomeEvent::Connect(Box::new(connection))),
                    Err(message) => {
                        let services = cx.global_mut::<Services>();
                        services.prefs.take_tab_restore_request(connection.id);
                        services.save_prefs();
                        this.error = Some(if message.message().is_empty() { "Failed to connect.".into() } else { message.into_message() });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

fn logo_tile(engine: Engine, large: bool) -> Div {
    let (size, glyph, radius) = if large {
        (64.0, 34.0, 18.0)
    } else {
        (30.0, 18.0, 8.0)
    };
    let shadow = if large {
        vec![inset_ring(), drop_shadow(4.0, 14.0, 0.22)]
    } else {
        vec![inset_ring()]
    };
    div()
        .size(r(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(r(radius))
        .bg(hsla(Color::parse("#f8fafc").expect("valid colour")))
        .shadow(shadow)
        .child(db_icon::db_icon(engine, glyph, None))
}

fn inset_ring() -> BoxShadow {
    BoxShadow {
        color: gpui_kit::black().opacity(0.06),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(1.),
        inset: true,
    }
}

fn drop_shadow(y: f32, blur: f32, alpha: f32) -> BoxShadow {
    BoxShadow {
        color: gpui_kit::black().opacity(alpha),
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(0.),
        inset: false,
    }
}

impl Render for WelcomeScreen {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let now = chrono::Local::now();
        let to_local = |at: &chrono::DateTime<chrono::Utc>| at.with_timezone(&chrono::Local);
        let viewport_height = f32::from(window.viewport_size().height);
        let narrow = f32::from(window.viewport_size().width) <= 640.0;

        let hero = model::hero(&self.ranked).cloned();
        let others: Vec<Ranked> = model::others(&self.ranked, &self.filter_text)
            .into_iter()
            .cloned()
            .collect();
        let has_others = model::has_others(&self.ranked);
        let filter_active = !self.filter_text.trim().is_empty();

        let caption = |text: String| {
            div()
                .min_h(r(14.0))
                .mb(r(12.0))
                .ml(r(4.0))
                .text_size(r(13.0))
                .text_color(hsla(t.text_muted))
                .child(text)
        };

        let continue_button =
            |label: &'static str,
             cx: &mut Context<Self>,
             on: fn(&mut Self, &mut Window, &mut Context<Self>)| {
                h_flex()
                    .id(label)
                    .h(r(48.0))
                    .items_center()
                    .gap(r(12.0))
                    .pl(r(22.0))
                    .pr(r(12.0))
                    .rounded(r(14.0))
                    .bg(hsla(t.accent_primary))
                    .hover(move |s| s.bg(hsla(t.accent_hover)))
                    .cursor_pointer()
                    .text_color(gpui_kit::white())
                    .text_size(r(15.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .on_click(cx.listener(move |this, _, window, cx| on(this, window, cx)))
            };
        let secondary_button =
            |label: &'static str,
             cx: &mut Context<Self>,
             on: fn(&mut Self, &mut Window, &mut Context<Self>)| {
                div()
                    .id(label)
                    .h(r(48.0))
                    .flex()
                    .items_center()
                    .px(r(16.0))
                    .rounded(r(14.0))
                    .border_1()
                    .border_color(hsla(t.border_color))
                    .hover(move |s| s.bg(hsla(t.bg_tertiary)))
                    .cursor_pointer()
                    .text_color(hsla(t.text_primary))
                    .font_weight(FontWeight::MEDIUM)
                    .child(label)
                    .on_click(cx.listener(move |this, _, window, cx| on(this, window, cx)))
            };

        // ---- hero ----
        let hero_card = if self.connections.is_empty() {
            let engines = SUPPORTED_ENGINES.iter().map(|engine| {
                h_flex()
                    .items_center()
                    .gap(r(8.0))
                    .py(r(4.0))
                    .pl(r(4.0))
                    .pr(r(12.0))
                    .rounded(r(10.0))
                    .bg(hsla(t.bg_tertiary))
                    .text_size(r(13.0))
                    .child(logo_tile(*engine, false))
                    .child(engine.definition().short_label)
            });
            let new_button = continue_button("New connection", cx, |_, _, cx| {
                cx.emit(WelcomeEvent::NewConnection)
            })
            .pl(r(22.0))
            .child(icon(AppIcon::RiAddLine, 17.0, gpui_kit::white()))
            .child("New connection");
            Some(
                v_flex()
                    .child(caption("Nothing to continue yet".into()))
                    .child(
                    hero_shell(&t, false)
                        .child(
                            div()
                                .absolute()
                                .right(r(-28.0))
                                .bottom(r(-52.0))
                                .text_size(r(190.0))
                                .font_weight(FontWeight::EXTRA_BOLD)
                                .line_height(relative(1.0))
                                .text_color(hsla(t.text_primary.with_alpha(0.04)))
                                .child("DB+"),
                        )
                        .child(
                            v_flex()
                                .gap(r(8.0))
                                .child(
                                    div()
                                        .text_size(r(hero_name_size(narrow)))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .line_height(relative(1.15))
                                        .child("Add your first connection"),
                                )
                                .child(
                                    div()
                                        .text_size(r(14.0))
                                        .line_height(relative(1.5))
                                        .text_color(hsla(t.text_secondary))
                                        .child(
                                            "Passwords stay in your system keychain, never in DB+.",
                                        ),
                                ),
                        )
                        .child(
                            v_flex()
                                .gap(r(10.0))
                                .mt(r(22.0))
                                .child(
                                    div()
                                        .text_size(r(12.5))
                                        .text_color(hsla(t.text_muted))
                                        .child("Works with"),
                                )
                                .child(h_flex().flex_wrap().gap(r(8.0)).children(engines)),
                        )
                        .child(
                            h_flex()
                                .flex_wrap()
                                .items_center()
                                .gap(r(10.0))
                                .mt(r(26.0))
                                .child(new_button)
                                .child(secondary_button(
                                    "Import profiles",
                                    cx,
                                    |this, window, cx| this.import_profiles(window, cx),
                                )),
                        ),
                ),
            )
        } else {
            hero.as_ref().map(|hero| {
                let connection = hero.connection.clone();
                let engine = Engine::from_id(&connection.db_type);
                let production = connection.environment == "production";
                let tab_count = self.remembered.len();
                let label = hero
                    .opened_at
                    .map(|at| format_last_opened(&to_local(&at), &now))
                    .unwrap_or_default();
                let chips = self.remembered.iter().map(|tab| {
                    h_flex()
                        .h(r(30.0))
                        .items_center()
                        .gap(r(7.0))
                        .px(r(11.0))
                        .rounded(r(8.0))
                        .bg(hsla(t.bg_tertiary))
                        .text_size(r(12.5))
                        .child(icon(
                            match tab {
                                RememberedTab::Table { .. } => AppIcon::RiTableLine,
                                RememberedTab::SavedQuery { .. } => AppIcon::RiCodeSSlashLine,
                            },
                            13.0,
                            hsla(t.text_secondary),
                        ))
                        .child(match tab {
                            RememberedTab::Table { title, .. }
                            | RememberedTab::SavedQuery { title, .. } => title.clone(),
                        })
                });
                let c1 = connection.clone();
                let c2 = connection.clone();
                v_flex().child(caption(label)).child(
                    hero_shell(&t, production)
                        .when_some(engine, |el, engine| {
                            el.child(div().absolute().right(r(-28.0)).bottom(r(-52.0)).child(
                                db_icon::db_icon(
                                    engine,
                                    240.0,
                                    Some(hsla(t.text_primary.with_alpha(0.04))),
                                ),
                            ))
                        })
                        .child(
                            h_flex()
                                .items_center()
                                .gap(r(if narrow { 14.0 } else { 20.0 }))
                                .when_some(engine, |el, engine| el.child(logo_tile(engine, true)))
                                .child(
                                    v_flex()
                                        .min_w_0()
                                        .gap(r(8.0))
                                        .when(production, |el| {
                                            el.child(
                                                h_flex()
                                                    .items_center()
                                                    .gap(r(8.0))
                                                    .text_size(r(12.5))
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(hsla(t.error))
                                                    .child(
                                                        div()
                                                            .size(r(7.0))
                                                            .rounded_full()
                                                            .bg(hsla(t.error)),
                                                    )
                                                    .child(format!(
                                                        "Production{}",
                                                        if connection.read_only {
                                                            " · read-only"
                                                        } else {
                                                            ""
                                                        }
                                                    )),
                                            )
                                        })
                                        .child(
                                            div()
                                                .text_size(r(hero_name_size(narrow)))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .line_height(relative(1.15))
                                                .child(connection.name.clone()),
                                        )
                                        .child(
                                            h_flex()
                                                .gap(r(4.0))
                                                .flex_wrap()
                                                .text_size(r(14.0))
                                                .text_color(hsla(t.text_secondary))
                                                .child(
                                                    engine
                                                        .map(|e| e.definition().label)
                                                        .unwrap_or("Unknown engine"),
                                                )
                                                .child("·")
                                                .child(
                                                    div()
                                                        .text_size(r(13.0))
                                                        .font_family(crate::ui::fonts::code(cx))
                                                        .child(model::format_endpoint(&connection)),
                                                ),
                                        ),
                                ),
                        )
                        .when(tab_count > 0, |el| {
                            el.child(
                                v_flex()
                                    .gap(r(8.0))
                                    .mt(r(22.0))
                                    .child(
                                        div()
                                            .text_size(r(12.5))
                                            .text_color(hsla(t.text_muted))
                                            .child(format!(
                                                "You left {tab_count} {} open",
                                                if tab_count == 1 { "tab" } else { "tabs" }
                                            )),
                                    )
                                    .child(h_flex().flex_wrap().gap(r(6.0)).children(chips)),
                            )
                        })
                        .child(
                            h_flex()
                                .flex_wrap()
                                .items_center()
                                .gap(r(10.0))
                                .mt(r(26.0))
                                .child(
                                    continue_button("Continue", cx, |_, _, _| {})
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.continue_with(c1.clone(), window, cx)
                                        }))
                                        .child("Continue")
                                        .child(
                                            div()
                                                .h(r(24.0))
                                                .flex()
                                                .items_center()
                                                .px(r(7.0))
                                                .rounded(r(6.0))
                                                .bg(gpui_kit::white().opacity(0.16))
                                                .text_size(r(12.0))
                                                .font_weight(FontWeight::MEDIUM)
                                                .child(format!("↵ {}", KEYS.enter)),
                                        ),
                                )
                                .when(tab_count > 0, |el| {
                                    el.child(
                                        secondary_button("Start fresh", cx, |_, _, _| {}).on_click(
                                            cx.listener(move |this, _, window, cx| {
                                                this.open_fresh(c2.clone(), window, cx)
                                            }),
                                        ),
                                    )
                                })
                                .children(
                                    self.hero_menu
                                        .clone()
                                        .map(|menu| div().ml_auto().child(menu)),
                                ),
                        ),
                )
            })
        };

        // ---- other connections ----
        let list = (!self.connections.is_empty() && has_others).then(|| {
            let rows = others.iter().map(|ranked| {
                let connection = ranked.connection.clone();
                let engine = Engine::from_id(&connection.db_type);
                let when = ranked
                    .opened_at
                    .map(|at| format_short_ago(&to_local(&at), &now))
                    .unwrap_or_default();
                let open = connection.clone();
                h_flex()
                    .id(("welcome-row", connection.id as usize))
                    .group("welcome-row")
                    .items_center()
                    .rounded(r(12.0))
                    .hover(move |s| s.bg(hsla(t.bg_secondary)))
                    .child(
                        h_flex()
                            .id(("welcome-row-open", connection.id as usize))
                            .min_w_0()
                            .min_h(r(48.0))
                            .flex_1()
                            .items_center()
                            .gap(r(12.0))
                            .pl(r(12.0))
                            .pr(r(8.0))
                            .rounded(r(12.0))
                            .cursor_pointer()
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_fresh(open.clone(), window, cx)
                            }))
                            .when_some(engine, |el, engine| el.child(logo_tile(engine, false)))
                            .child(
                                div()
                                    .flex_none()
                                    .text_size(r(14.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(connection.name.clone()),
                            )
                            .when(!narrow, |el| {
                                el.child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .text_size(r(12.0))
                                        .font_family(crate::ui::fonts::code(cx))
                                        .text_color(hsla(t.text_muted))
                                        .child(model::format_endpoint(&connection)),
                                )
                            })
                            .when(connection.environment == "production", |el| {
                                el.child(
                                    div()
                                        .flex_none()
                                        .text_size(r(12.0))
                                        .text_color(hsla(t.error))
                                        .child("production"),
                                )
                            })
                            .when(!narrow, |el| {
                                el.child(
                                    div()
                                        .w(r(76.0))
                                        .flex_none()
                                        .text_size(r(12.0))
                                        .text_color(hsla(t.text_muted))
                                        .text_right()
                                        .child(when),
                                )
                            }),
                    )
                    .children(
                        self.row_menus
                            .get(&connection.id)
                            .cloned()
                            .map(|menu| div().mr(r(6.0)).child(menu)),
                    )
            });
            v_flex()
                .child(
                    h_flex()
                        .flex_wrap()
                        .items_center()
                        .gap(r(12.0))
                        .mt(r(38.0))
                        .mx(r(4.0))
                        .mb(r(8.0))
                        .child(
                            div()
                                .mr_auto()
                                .text_size(r(13.0))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(hsla(t.text_muted))
                                .child(if model::hero(&self.ranked).is_some() {
                                    "Other connections"
                                } else {
                                    "Connections"
                                }),
                        )
                        .child(
                            h_flex()
                                .w(r(200.0))
                                .max_w_full()
                                .h(r(34.0))
                                .items_center()
                                .gap(r(8.0))
                                .text_color(hsla(t.text_muted))
                                .border_b_1()
                                .border_color(hsla(
                                    if self.filter.focus_handle(cx).is_focused(window) {
                                        t.accent_primary
                                    } else {
                                        t.border_color
                                    },
                                ))
                                .text_size(r(13.5))
                                .child(icon(AppIcon::RiSearchLine, 14.0, hsla(t.text_muted)))
                                .child(div().flex_1().min_w_0().child(
                                    Input::new(&self.filter).appearance(false).bordered(false),
                                )),
                        ),
                )
                .child(v_flex().gap(r(2.0)).children(rows))
                .when(others.is_empty() && filter_active, |el| {
                    el.child(
                        div()
                            .mt(r(12.0))
                            .mx(r(4.0))
                            .text_size(r(13.5))
                            .text_color(hsla(t.text_secondary))
                            .child(format!(
                                "No connection matches “{}”.",
                                self.filter_text.trim()
                            )),
                    )
                })
        });

        // ---- alerts ----
        let banner = |bg: Color,
                      border: Color,
                      close_label: &'static str,
                      text: String,
                      leading: Option<AnyElement>,
                      on_close: fn(&mut Self, &mut Context<Self>),
                      cx: &mut Context<Self>| {
            h_flex()
                .items_start()
                .gap(r(10.0))
                .mb(r(16.0))
                .px(r(12.0))
                .py(r(10.0))
                .rounded(r(10.0))
                .bg(hsla(bg))
                .border_1()
                .border_color(hsla(border))
                .text_size(r(13.5))
                .line_height(relative(1.45))
                .children(leading)
                .child(div().flex_1().min_w_0().child(text))
                .child(
                    div()
                        .id(close_label)
                        .size(r(24.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(r(6.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(hsla(t.bg_tertiary)))
                        .child(icon(AppIcon::RiCloseLine, 16.0, hsla(t.text_secondary)))
                        .on_click(cx.listener(move |this, _, _, cx| on_close(this, cx))),
                )
        };
        let error_banner = self.error.clone().map(|text| {
            banner(
                t.error.mix(12.0, t.bg_primary),
                t.error.mix(45.0, t.border_color),
                "Dismiss error",
                text,
                Some(
                    div()
                        .flex_none()
                        .mt(r(1.0))
                        .child(icon(AppIcon::RiErrorWarningLine, 17.0, hsla(t.error)))
                        .into_any_element(),
                ),
                |this, cx| this.set_error(None, cx),
                cx,
            )
        });
        let notice_banner = self.notice.clone().map(|text| {
            banner(
                t.accent_primary.mix(10.0, t.bg_primary),
                t.accent_primary.mix(35.0, t.border_color),
                "Dismiss",
                text,
                None,
                |this, cx| this.set_notice(None, cx),
                cx,
            )
        });

        // ---- footer ----
        let version = format!("v{}", env!("CARGO_PKG_VERSION"));
        let update_ready = self.update_label.as_ref().is_some_and(|(_, ready)| *ready);
        let update_text = self
            .update_label
            .as_ref()
            .map(|(text, _)| text.clone())
            .unwrap_or_else(|| "Check for updates".into());
        let footer = h_flex()
            .items_center()
            .justify_center()
            .gap(r(8.0))
            .px(r(24.0))
            .pt(r(14.0))
            .pb(r(18.0))
            .text_size(r(12.0))
            .text_color(hsla(t.text_muted))
            .child(version)
            .child("·")
            .child(if self.checking_update {
                crate::ui::spinner::spinner(12.0, None, hsla(t.accent_primary)).into_any_element()
            } else {
                div()
                    .id("check-updates")
                    .p(r(2.0))
                    .rounded(r(4.0))
                    .cursor_pointer()
                    .when(update_ready, |el| {
                        el.text_color(hsla(t.accent_primary))
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .hover(move |s| s.text_color(hsla(t.accent_primary)).underline())
                    .child(update_text)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(WelcomeEvent::CheckForUpdates)))
                    .into_any_element()
            });

        // ---- header ----
        let header = h_flex()
            .items_center()
            .gap(r(6.0))
            .px(r(24.0))
            .py(r(18.0))
            .child(brand_mark(22.0, hsla(t.accent_primary)))
            .child(
                div()
                    .mr_auto()
                    .ml(r(4.0))
                    .text_size(r(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("DB+"),
            )
            .child(
                h_flex()
                    .id("welcome-new")
                    .h(r(38.0))
                    .items_center()
                    .gap(r(6.0))
                    .px(r(14.0))
                    .rounded_full()
                    .border_1()
                    .border_color(hsla(t.border_color))
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .child(icon(AppIcon::RiAddLine, 16.0, hsla(t.text_primary)))
                    .child("New")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(WelcomeEvent::NewConnection)))
                    // TR-07: `.newButton` border colour and background 0.12 s ease.
                    .hover_fade(Duration::from_millis(120), easing::ease, move |h, d| {
                        let d = bg_towards(d, hsla(t.bg_secondary), h);
                        border_towards(d, hsla(t.accent_primary.mix(50.0, t.border_color)), h)
                    }),
            )
            .child(self.header_menu.clone());

        let enter_target = hero.clone().map(|h| h.connection);
        div()
            .id("welcome-root")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(hsla(t.bg_primary))
            .text_color(hsla(t.text_primary))
            .text_size(r(14.0))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                // Enter continues when nothing else has focus.
                if event.keystroke.key == "enter"
                    && !event.is_held
                    && !this.connecting
                    && this.focus.is_focused(window)
                {
                    if let Some(connection) = enter_target.clone() {
                        cx.stop_propagation();
                        this.continue_with(connection, window, cx);
                    }
                }
            }))
            .child(header)
            .child(
                div()
                    .id("welcome-scroll")
                    .track_scroll(&self.scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        v_flex()
                            .w_full()
                            .max_w(r(820.0))
                            .mx_auto()
                            .px(r(if narrow { 16.0 } else { 24.0 }))
                            .pt(px(viewport_height * if narrow { 0.04 } else { 0.07 }))
                            .pb(r(24.0))
                            .children(error_banner)
                            .children(notice_banner)
                            .children(hero_card)
                            .children(list),
                    ),
            )
            .child(footer)
    }
}

fn hero_name_size(narrow: bool) -> f32 {
    if narrow {
        28.0
    } else {
        36.0
    }
}

/// The card (`.hero`): rounded 22 px, border, production tint.
fn hero_shell(t: &crate::theme::Tokens, production: bool) -> Div {
    let border = if production {
        t.error.mix(45.0, t.border_color)
    } else {
        t.border_color
    };
    div()
        .relative()
        .overflow_hidden()
        .p(r(30.0))
        .px(r(32.0))
        .bg(hsla(t.bg_secondary))
        .border_1()
        .border_color(hsla(border))
        .rounded(r(22.0))
        .when(production, |el| {
            el.shadow(vec![BoxShadow {
                color: hsla(t.error.with_alpha(0.07)),
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(4.),
                inset: false,
            }])
        })
}
