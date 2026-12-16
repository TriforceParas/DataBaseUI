//! The workspace navbar: DB+ menu, connection switcher, refresh, search, sidebar toggle, SQL / +
//! buttons, centre status, Changes, Logs, Schema, Edit pane and the window controls. It holds only
//! presentation state and reports what was clicked.

use std::time::Instant;

use dbplus_core::features::engines::Engine;
use dbplus_core::models::Connection;
use dbplus_core::ops::session::SessionHealth;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, tooltip::Tooltip};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::navbar_model as model;
use crate::chrome::WindowControls;
use crate::menu::{action, Entry, ItemSpec, MenuButton};
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::ui::buttons::{icon_button, icon_button_with, outline_button, vertical_divider};
use crate::ui::hover_fade::HoverFadeExt as _;
use crate::ui::icon_names::AppIcon;
use crate::ui::refresh_spin::RefreshSpin;
use crate::ui::{db_icon, icon, r, schema_icon};

pub enum NavbarEvent {
    Preferences,
    SwitchConnection(Box<Connection>),
    Refresh,
    SearchChanged(String),
    ToggleSidebar,
    NewQuery,
    NewTable,
    ToggleChangelog,
    OpenLogs,
    OpenSchema,
    ToggleEditPane,
}

impl EventEmitter<NavbarEvent> for Navbar {}

pub struct Navbar {
    connection: Connection,
    saved: Vec<Connection>,
    health: Option<SessionHealth>,
    reconnecting: bool,
    sidebar_open: bool,
    show_changelog: bool,
    show_edit_pane: bool,
    total_changes: usize,
    /// When the pending-changes sweep started turning (its phase).
    sweep_start: Instant,
    change_log_enabled: bool,
    refreshing: bool,
    spin: RefreshSpin,
    search_active: bool,
    search: Entity<InputState>,
    db_menu: Entity<MenuButton>,
    connection_menu: Entity<MenuButton>,
    controls: Entity<WindowControls>,
}

impl Navbar {
    pub fn new(connection: Connection, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search..."));
        cx.subscribe(&search, |_, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                cx.emit(NavbarEvent::SearchChanged(
                    state.read(cx).value().to_string(),
                ));
            }
        })
        .detach();
        let db_menu = cx.new(|cx| {
            MenuButton::themed(
                "db-menu",
                |_, t| db_plus_logo(*t).into_any_element(),
                vec![Entry::Item(
                    ItemSpec::new("Preferences", action(|_, _| {})).icon(AppIcon::RiSettings3Line),
                )],
                cx,
            )
            .hide_chevron()
        });
        let this = cx.entity().downgrade();
        db_menu.update(cx, |menu, cx| {
            menu.set_entries(
                vec![Entry::Item(
                    ItemSpec::new(
                        "Preferences",
                        action(move |_, cx| {
                            let _ = this.update(cx, |_, cx| cx.emit(NavbarEvent::Preferences));
                        }),
                    )
                    .icon(AppIcon::RiSettings3Line),
                )],
                cx,
            )
        });
        let engine_icon = Engine::from_id(&connection.db_type);
        let connection_menu = cx.new(|cx| {
            MenuButton::themed(
                "connection-menu",
                move |_, t| switcher_trigger(engine_icon, t).into_any_element(),
                Vec::new(),
                cx,
            )
            .hide_chevron()
        });
        let mut navbar = Self {
            connection,
            saved: Vec::new(),
            health: None,
            reconnecting: false,
            sidebar_open: true,
            show_changelog: false,
            show_edit_pane: false,
            total_changes: 0,
            sweep_start: Instant::now(),
            change_log_enabled: true,
            refreshing: false,
            spin: RefreshSpin::default(),
            search_active: false,
            search,
            db_menu,
            connection_menu,
            controls: cx.new(|_| WindowControls::new()),
        };
        navbar.rebuild_connection_menu(cx);
        navbar
    }

    fn rebuild_connection_menu(&mut self, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        let mut entries = vec![Entry::Section("Connections".into())];
        if self.saved.is_empty() {
            entries.push(Entry::Empty("No saved connections".into()));
        }
        for saved in &self.saved {
            let target = Box::new(saved.clone());
            let this = this.clone();
            let mut spec = ItemSpec::new(
                saved.name.clone(),
                action(move |_, cx| {
                    let target = target.clone();
                    let _ = this.update(cx, |_, cx| cx.emit(NavbarEvent::SwitchConnection(target)));
                }),
            )
            .selected(saved.id == self.connection.id);
            if let Some(engine) = Engine::from_id(&saved.db_type) {
                spec = spec.icon(db_icon::glyph(engine));
            }
            if saved.environment == "production" {
                spec = spec.hint("PROD");
            }
            entries.push(Entry::Item(spec));
        }
        self.connection_menu
            .update(cx, |menu, cx| menu.set_entries(entries, cx));
    }

    pub fn set_saved_connections(&mut self, saved: Vec<Connection>, cx: &mut Context<Self>) {
        self.saved = saved;
        self.rebuild_connection_menu(cx);
        cx.notify();
    }

    pub fn set_health(
        &mut self,
        health: Option<SessionHealth>,
        reconnecting: bool,
        cx: &mut Context<Self>,
    ) {
        self.health = health;
        self.reconnecting = reconnecting;
        cx.notify();
    }

    pub fn set_sidebar_open(&mut self, open: bool, cx: &mut Context<Self>) {
        self.sidebar_open = open;
        cx.notify();
    }

    pub fn set_panes(
        &mut self,
        show_changelog: bool,
        show_edit_pane: bool,
        cx: &mut Context<Self>,
    ) {
        self.show_changelog = show_changelog;
        self.show_edit_pane = show_edit_pane;
        cx.notify();
    }

    pub fn set_changes(&mut self, total: usize, enabled: bool, cx: &mut Context<Self>) {
        self.total_changes = total;
        self.change_log_enabled = enabled;
        cx.notify();
    }

    /// The refresh icon turns while a refresh runs (and finishes its turn afterwards).
    pub fn set_refreshing(&mut self, refreshing: bool, cx: &mut Context<Self>) {
        self.refreshing = refreshing;
        self.spin.set_spinning(refreshing, Instant::now());
        cx.notify();
    }

    /// Search button: opens the field, or closes it and clears the filter.
    pub fn toggle_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search_active = !self.search_active;
        if self.search_active {
            self.search.update(cx, |s, cx| s.focus(window, cx));
        } else {
            self.search
                .update(cx, |s, cx| s.set_value(String::new(), window, cx));
            cx.emit(NavbarEvent::SearchChanged(String::new()));
        }
        cx.notify();
    }
}

fn db_plus_logo(t: crate::theme::Tokens) -> impl IntoElement {
    h_flex()
        .text_color(hsla(t.text_primary))
        .items_center()
        .gap(r(4.0))
        .font_weight(FontWeight::BLACK)
        .text_size(r(19.2))
        .child(
            div()
                .rounded(r(4.0))
                .px(r(4.0))
                .child("DB")
                .bg(hsla(t.accent_primary))
                .text_color(gpui_kit::white()),
        )
        .child("+")
}

fn switcher_trigger(engine: Option<Engine>, t: &crate::theme::Tokens) -> impl IntoElement {
    h_flex()
        .id("switcher")
        .w(r(58.0))
        .h(r(32.0))
        .items_center()
        .justify_between()
        .gap(r(6.0))
        .py(r(4.0))
        .pl(r(4.0))
        .pr(r(8.0))
        .rounded(r(6.0))
        .child(
            div()
                .size(r(24.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded(r(4.0))
                .bg(hsla(t.bg_tertiary))
                .children(engine.map(|e| db_icon::db_icon(e, 18.0, None))),
        )
        .child(
            div()
                .opacity(0.7)
                .child(icon(AppIcon::RiArrowDownSLine, 12.0, gpui_kit::white())),
        )
}

impl Render for Navbar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let now = Instant::now();
        let angle = self.spin.angle(now);
        if self.spin.is_animating() {
            window.request_animation_frame();
        }
        let connection = self.connection.clone();
        let health_title = model::health_title(self.health.as_ref(), self.reconnecting);
        let label = model::health_label(self.health.as_ref(), self.reconnecting);
        let dot = hsla(model::health_color(self.health.as_ref(), self.reconnecting));
        let env = connection.environment.clone();
        let engine = Engine::from_id(&connection.db_type);
        let emit = |event: fn() -> NavbarEvent| cx.listener(move |_, _, _, cx| cx.emit(event()));
        let searching = self.search_active;

        let refresh = icon_button_with(
            &t,
            "refresh",
            svg()
                .path(AppIcon::LuRefreshCcw.path())
                .size(r(16.0))
                .flex_none()
                .text_color(hsla(t.text_primary))
                .with_transformation(Transformation::rotate(radians(angle))),
            "Refresh tables",
        )
        .on_click(emit(|| NavbarEvent::Refresh));

        let left = h_flex()
            .items_center()
            .gap(r(8.0))
            .flex_shrink(1.0)
            .min_w_0()
            .overflow_hidden()
            .child(
                h_flex()
                    .w(r(259.0))
                    .flex_none()
                    .items_center()
                    .justify_between()
                    .gap(r(8.0))
                    .when(!searching, |el| el.child(div().child(self.db_menu.clone())))
                    .child(
                        h_flex()
                            .items_center()
                            .gap(r(8.0))
                            .when(searching, |el| el.flex_1().min_w_0())
                            .when(!searching, |el| {
                                el.child(self.connection_menu.clone()).child(refresh)
                            })
                            .child(if searching {
                                h_flex()
                                    .flex_1()
                                    .items_center()
                                    .gap(r(2.0))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .h(r(28.0))
                                            .flex()
                                            .items_center()
                                            .px(r(8.0))
                                            .rounded(r(4.0))
                                            .border_1()
                                            .border_color(hsla(t.border_color))
                                            .bg(hsla(t.bg_tertiary))
                                            .text_size(r(13.6))
                                            .child(
                                                Input::new(&self.search)
                                                    .appearance(false)
                                                    .bordered(false),
                                            ),
                                    )
                                    .child(
                                        icon_button(
                                            &t,
                                            "search-close",
                                            AppIcon::RiCloseLine,
                                            16.0,
                                            "Close Search",
                                        )
                                        .on_click(
                                            cx.listener(|this, _, window, cx| {
                                                this.toggle_search(window, cx)
                                            }),
                                        ),
                                    )
                                    .into_any_element()
                            } else {
                                icon_button(&t, "search", AppIcon::IoSearchOutline, 16.0, "Search")
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.toggle_search(window, cx)
                                    }))
                                    .into_any_element()
                            })
                            .child(
                                icon_button(
                                    &t,
                                    "sidebar-toggle",
                                    if self.sidebar_open {
                                        AppIcon::TbLayoutSidebarLeftCollapse
                                    } else {
                                        AppIcon::TbLayoutSidebarLeftExpand
                                    },
                                    16.0,
                                    if self.sidebar_open {
                                        "Hide Sidebar"
                                    } else {
                                        "Show Sidebar"
                                    },
                                )
                                .on_click(emit(|| NavbarEvent::ToggleSidebar)),
                            )
                            .child(vertical_divider(&t, 0.0)),
                    ),
            )
            .child(
                outline_button(&t, "new-query", "New SQL Query")
                    .ml(r(8.0))
                    .child("SQL")
                    .text_size(r(14.0))
                    .on_click(emit(|| NavbarEvent::NewQuery)),
            )
            .child(
                outline_button(&t, "new-table", "New Table")
                    .size(r(26.0))
                    .px(r(0.0))
                    .child(icon(AppIcon::RiAddLine, 14.0, hsla(t.text_primary)))
                    .on_click(emit(|| NavbarEvent::NewTable)),
            );

        let status = h_flex()
            .id("status")
            .items_center()
            .gap(r(7.0))
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .tooltip({
                let text = model::status_tooltip(
                    &env,
                    &connection.name,
                    connection.read_only,
                    &health_title,
                );
                move |window, cx| Tooltip::new(text.clone()).build(window, cx)
            })
            .child(
                div()
                    .flex_none()
                    .px(r(6.0))
                    .py(r(2.0))
                    .rounded(r(4.0))
                    .bg(hsla(model::environment_color(&env)))
                    .text_color(gpui_kit::white())
                    .text_size(r(10.4))
                    .font_weight(FontWeight(750.0))
                    .child(env.to_uppercase()),
            )
            .children(engine.map(|e| db_icon::db_icon(e, 16.0, None)))
            .child(
                div()
                    .overflow_hidden()
                    .text_ellipsis()
                    .text_size(r(14.4))
                    .text_color(hsla(t.text_secondary.with_alpha(0.7)))
                    .child(connection.name.clone()),
            )
            .when(connection.read_only, |el| {
                el.child(
                    div()
                        .flex_none()
                        .text_size(r(10.4))
                        .font_weight(FontWeight(750.0))
                        .text_color(hsla(crate::theme::palette::READ_ONLY))
                        .child("READ ONLY"),
                )
            })
            .child(
                h_flex()
                    .flex_none()
                    .items_center()
                    .gap(r(4.0))
                    .text_size(r(11.2))
                    .text_color(hsla(t.text_secondary.with_alpha(0.85)))
                    .child(div().size(r(6.0)).rounded_full().bg(dot))
                    .child(label),
            );

        let light = cx.global::<AppTheme>().0.mode == crate::theme::Mode::Light;
        let reduce_motion = cx.reduce_motion();
        let changes = (self.change_log_enabled).then(|| {
            let pending = self.total_changes > 0;
            let amber = model::pending_amber(light);
            if pending && !reduce_motion {
                // The amber sweep turns for as long as changes are pending.
                window.request_animation_frame();
            }
            let rotation = model::sweep_rotation(now.saturating_duration_since(self.sweep_start));
            h_flex()
                .id("changes")
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .relative()
                .h(r(28.0))
                .flex_none()
                .items_center()
                .gap(r(8.0))
                .px(r(9.6))
                .py(r(4.0))
                .mr(r(8.0))
                .rounded(r(6.0))
                .border_1()
                .border_color(hsla(if pending {
                    // Without motion the whole border carries the colour instead of the sweep.
                    amber.mix(if reduce_motion { 100.0 } else { 40.0 }, t.border_color)
                } else {
                    t.border_color
                }))
                .cursor_pointer()
                // Pending: a faint amber wash and glow, whatever the hover or panel state.
                .when(pending, |el| {
                    el.bg(hsla(amber.mix(10.0, t.bg_secondary)))
                        .shadow(vec![BoxShadow {
                            color: hsla(amber).opacity(0.28),
                            offset: point(px(0.0), px(0.0)),
                            blur_radius: px(8.0),
                            spread_radius: px(0.0),
                            inset: false,
                        }])
                })
                .when(!pending && self.show_changelog, |el| {
                    el.bg(hsla(t.bg_tertiary))
                })
                // TR-01: `.iconBtn` background 0.08 s ease-out; pending pins it (`!important`).
                .hover_fade(
                    crate::ui::buttons::NAV_HOVER,
                    crate::ui::easing::ease_out,
                    move |h, d| {
                        if pending {
                            d
                        } else {
                            crate::ui::hover_fade::bg_towards(d, hsla(t.bg_tertiary), h)
                        }
                    },
                )
                .when(pending && !reduce_motion, |el| {
                    el.child(changes_sweep(rotation, amber))
                })
                .child(
                    div()
                        .text_size(r(13.6))
                        .font_weight(FontWeight::MEDIUM)
                        .child("Changes"),
                )
                .when(pending, |el| {
                    // The count as an amber badge (it replaces the status dot).
                    let (badge, ink) = model::pending_badge(light);
                    el.child(
                        div()
                            .min_w(r(18.0))
                            .px(r(5.0))
                            .rounded_full()
                            .bg(hsla(badge))
                            .text_color(hsla(ink))
                            .text_size(r(11.5))
                            .font_weight(FontWeight::BOLD)
                            .text_center()
                            .child(self.total_changes.to_string()),
                    )
                })
                .when(!pending, |el| {
                    el.child(
                        div()
                            .size(r(6.0))
                            .rounded_full()
                            .bg(hsla(crate::theme::Color::parse("#10b981").expect("colour"))),
                    )
                })
                .on_click(emit(|| NavbarEvent::ToggleChangelog))
        });

        let right = h_flex()
            .h_full()
            .flex_none()
            .items_center()
            .children(changes)
            .child(vertical_divider(&t, 0.0))
            .child(
                h_flex()
                    .h_full()
                    .flex_none()
                    .items_center()
                    .gap(r(8.0))
                    .px(r(4.0))
                    .child(
                        icon_button(&t, "logs", AppIcon::PiPulse, 16.0, "Logs")
                            .on_click(emit(|| NavbarEvent::OpenLogs)),
                    )
                    .child(
                        icon_button_with(
                            &t,
                            "schema",
                            schema_icon(16.0, hsla(t.text_primary)),
                            "Schema",
                        )
                        .on_click(emit(|| NavbarEvent::OpenSchema)),
                    )
                    .child(
                        icon_button(
                            &t,
                            "edit-pane",
                            AppIcon::RiListCheck2,
                            16.0,
                            if self.show_edit_pane {
                                "Close Edit Pane"
                            } else {
                                "Open Edit Pane"
                            },
                        )
                        .when(self.show_edit_pane, |el| el.bg(hsla(t.bg_tertiary)))
                        .on_click(emit(|| NavbarEvent::ToggleEditPane)),
                    ),
            )
            .child(vertical_divider(&t, 0.0))
            .child(self.controls.clone());

        crate::chrome::title_bar(
            h_flex()
                .size_full()
                .items_center()
                .gap(r(8.0))
                .child(left)
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .overflow_hidden()
                        .justify_center()
                        .child(status),
                ),
            right,
            window,
            cx,
        )
    }
}

/// The rotating amber gradient just inside the Changes button's border (`.changesBtnPending`):
/// a 1 px ring whose opacity follows the turning conic gradient.
/// The comet that runs around the Changes button: 2 px wide, bright at its head and fading along
/// a tail of half the border.
fn changes_sweep(rotation: f32, amber: crate::theme::Color) -> impl IntoElement {
    let amber = hsla(amber);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let unit = f32::from(window.rem_size()) / 16.0;
            const STROKE: f32 = 2.0;
            let (w, h) = (
                f32::from(bounds.size.width) - STROKE,
                f32::from(bounds.size.height) - STROKE,
            );
            if w <= 0.0 || h <= 0.0 {
                return;
            }
            let (cx, cy) = (w / 2.0, h / 2.0);
            for (x, y) in model::rounded_outline(w, h, 6.0 * unit - STROKE, 1.0) {
                let alpha = model::comet_alpha(model::sweep_alpha(x - cx, y - cy, rotation));
                if alpha <= 0.01 {
                    continue;
                }
                window.paint_quad(fill(
                    Bounds::new(
                        point(bounds.origin.x + px(x), bounds.origin.y + px(y)),
                        size(px(STROKE), px(STROKE)),
                    ),
                    amber.opacity(alpha),
                ));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}
