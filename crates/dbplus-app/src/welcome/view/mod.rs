//! The welcome screen: "Continue" card for the last opened connection, the other connections by
//! recency, profile import/export and the connect flow.

use std::collections::HashMap;

use dbplus_core::features::engines::Engine;
use dbplus_core::models::Connection;

use crate::stores::ConnectionStore;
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
use crate::settings::{update_settings, Settings};
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::theme::Color;
use crate::ui::easing;
use crate::ui::hover_fade::{bg_towards, border_towards, HoverFadeExt as _};
use crate::ui::icon_names::AppIcon;
use crate::ui::keys::KEYS;
use crate::ui::loader::{self, LoaderSpec};
use crate::ui::{brand_mark, db_icon, icon, r};
use std::time::Duration;

mod connect;
mod parts;
mod profiles;

use parts::*;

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
    /// Keeps the list in step with the shared [`ConnectionStore`].
    _connections: Subscription,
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
        let store = ConnectionStore::global(cx);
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
            _connections: cx.observe(&store, |this: &mut Self, store, cx| {
                this.set_connections(store.read(cx).connections().to_vec(), cx)
            }),
        };
        screen.rebuild_header_menu(cx);
        screen.set_connections(store.read(cx).connections().to_vec(), cx);
        ConnectionStore::refresh(cx);
        window.focus(&screen.focus, cx);
        screen
    }

    pub fn set_connections(&mut self, connections: Vec<Connection>, cx: &mut Context<Self>) {
        self.connections = connections.clone();
        self.ranked = model::rank(connections);
        let prefs = Settings::get(cx);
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

        div()
            .id("welcome-root")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(hsla(t.bg_primary))
            .text_color(hsla(t.text_primary))
            .text_size(r(14.0))
            .key_context(crate::keymap::context::WELCOME)
            .on_action(
                cx.listener(|this, _: &crate::actions::popup::Confirm, window, cx| {
                    // Enter continues when nothing else has focus.
                    let hero = model::hero(&this.ranked).map(|h| h.connection.clone());
                    match hero {
                        Some(connection) if !this.connecting && this.focus.is_focused(window) => {
                            this.continue_with(connection, window, cx)
                        }
                        _ => cx.propagate(),
                    }
                }),
            )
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
