//! Menu panel and the two ways to open it.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::v_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::model::{key_outcome, Entry, KeyOutcome, MenuKey, NavKey};
use crate::actions::popup;
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::ui::presence::{self, Presence};
use crate::ui::{icon, r};

/// What choosing an item runs.
pub type Action = Rc<dyn Fn(&mut Window, &mut App)>;

/// An item action from a closure.
pub fn action(f: impl Fn(&mut Window, &mut App) + 'static) -> Action {
    Rc::new(f)
}

/// The panel (`.panel`): items and separators, `active` drawn highlighted (keyboard focus).
/// `pick` is called with the chosen item's index.
fn panel<T: 'static>(
    entries: &[Entry<Action>],
    active: Option<usize>,
    min_width: f32,
    cx: &mut Context<T>,
    pick: fn(&mut T, usize, &mut Window, &mut Context<T>),
) -> Div {
    let t = *cx.global::<AppTheme>().tokens();
    let rows = entries.iter().enumerate().map(|(i, entry)| match entry {
        Entry::Separator => div()
            .h(r(1.0))
            .mx(r(2.0))
            .my(r(4.0))
            .bg(hsla(t.border_color))
            .into_any_element(),
        Entry::Section(text) => div()
            .px(r(10.0))
            .pt(r(6.0))
            .pb(r(4.0))
            .text_size(r(10.88))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(hsla(t.text_muted))
            .child(text.to_uppercase())
            .into_any_element(),
        Entry::Empty(text) => div()
            .px(r(10.0))
            .py(r(6.0))
            .text_size(r(12.8))
            .italic()
            .text_color(hsla(t.text_muted))
            .child(text.clone())
            .into_any_element(),
        Entry::Item(item) => {
            let (fg, icon_fg) = if item.danger {
                (t.error, t.error)
            } else if item.selected == Some(true) {
                (t.accent_primary, t.text_secondary)
            } else {
                (t.text_primary, t.text_secondary)
            };
            let hover_bg = if item.danger {
                t.error.with_alpha(0.12)
            } else {
                t.bg_tertiary
            };
            let enabled = !item.disabled;
            div()
                .id(("menu-item", i))
                .w_full()
                .flex()
                .items_center()
                .gap(r(8.0))
                .px(r(8.0))
                .py(r(6.0))
                .rounded(r(5.0))
                .text_color(hsla(fg))
                .whitespace_nowrap()
                .when(active == Some(i) && enabled, |el| el.bg(hsla(hover_bg)))
                .when(enabled, |el| {
                    el.cursor_pointer()
                        .hover(move |style| style.bg(hsla(hover_bg)))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            pick(this, i, window, cx);
                        }))
                })
                .when(!enabled, |el| el.opacity(0.45).cursor_not_allowed())
                .child(
                    div()
                        .w(r(16.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .children(item.icon.map(|glyph| icon(glyph, 14.0, hsla(icon_fg)))),
                )
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(item.label.clone()),
                )
                .children(item.hint.clone().map(|hint| {
                    div()
                        .ml(r(12.0))
                        .text_size(r(12.0))
                        .text_color(hsla(t.text_secondary))
                        .child(hint)
                }))
                .when(item.selected == Some(true), |el| {
                    el.child(
                        svg()
                            .path("app-art/menu-check.svg")
                            .size(r(14.0))
                            .flex_none()
                            .text_color(hsla(t.accent_primary)),
                    )
                })
                .into_any_element()
        }
    });
    v_flex()
        .min_w(r(min_width))
        .p(r(4.0))
        .text_color(hsla(t.text_primary))
        .text_size(r(13.44))
        .bg(hsla(t.bg_secondary))
        .border_1()
        .border_color(hsla(t.border_color))
        .rounded(r(8.0))
        .shadow(vec![BoxShadow {
            color: gpui_kit::black().opacity(0.25),
            offset: point(px(0.), px(10.)),
            blur_radius: px(30.),
            spread_radius: px(0.),
            inset: false,
        }])
        .children(rows)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Align {
    #[default]
    Left,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Placement {
    #[default]
    Below,
    Above,
}

type TriggerFn = Rc<dyn Fn(bool, &crate::theme::Tokens) -> AnyElement>;

/// A button that opens a small menu. Owns its open state; closes on outside click, Escape or
/// selection; arrow keys move the highlight.
pub struct MenuButton {
    id: SharedString,
    /// Builds the trigger's content from `open`; the chevron is appended unless hidden.
    trigger: TriggerFn,
    entries: Vec<Entry<Action>>,
    align: Align,
    placement: Placement,
    disabled: bool,
    hide_chevron: bool,
    open: bool,
    active: Option<usize>,
    focus: FocusHandle,
    restore_focus: Option<FocusHandle>,
    trigger_bounds: Rc<Cell<Bounds<Pixels>>>,
    /// When an outside press last closed the menu: the same press may be on the trigger, and its
    /// click must then not open the menu again.
    closed_by_press: Option<std::time::Instant>,
    skip_click: bool,
    /// Drop-down / fold-up animation of the panel.
    presence: Presence,
}

impl MenuButton {
    pub fn new(
        id: impl Into<SharedString>,
        trigger: impl Fn(bool) -> AnyElement + 'static,
        entries: Vec<Entry<Action>>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::themed(id, move |open, _| trigger(open), entries, cx)
    }

    /// Like `new`, with the theme tokens available to the trigger.
    pub fn themed(
        id: impl Into<SharedString>,
        trigger: impl Fn(bool, &crate::theme::Tokens) -> AnyElement + 'static,
        entries: Vec<Entry<Action>>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            id: id.into(),
            trigger: Rc::new(trigger),
            entries,
            align: Align::Left,
            placement: Placement::Below,
            disabled: false,
            hide_chevron: false,
            open: false,
            active: None,
            focus: cx.focus_handle(),
            restore_focus: None,
            trigger_bounds: Rc::new(Cell::new(Bounds::default())),
            closed_by_press: None,
            skip_click: false,
            presence: Presence::new(presence::DROPDOWN),
        }
    }

    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    pub fn placement(mut self, placement: Placement) -> Self {
        self.placement = placement;
        self
    }

    pub fn hide_chevron(mut self) -> Self {
        self.hide_chevron = true;
        self
    }

    pub fn set_disabled(&mut self, disabled: bool, cx: &mut Context<Self>) {
        self.disabled = disabled;
        if disabled {
            self.open = false;
            self.presence
                .hide(cx.background_executor().now(), cx.reduce_motion());
        }
        cx.notify();
    }

    pub fn set_entries(&mut self, entries: Vec<Entry<Action>>, cx: &mut Context<Self>) {
        self.entries = entries;
        cx.notify();
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Whether the panel is on screen: open, or still folding up after closing.
    pub fn is_panel_drawn(&self, cx: &App) -> bool {
        self.presence.is_visible(cx.background_executor().now())
    }

    /// A press on a trigger: remembers whether this very press just closed the menu (an outside
    /// press, for triggers that are not the menu's own), so its click does not reopen it.
    pub fn press(&mut self) {
        self.skip_click = self
            .closed_by_press
            .take()
            .is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(100));
    }

    /// A click on a trigger: closes an open menu, opens a closed one.
    pub fn clicked(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.skip_click) {
            // The press that began this click already closed the menu.
        } else if self.open {
            self.close(false, window, cx);
        } else {
            self.open(window, cx);
        }
    }

    pub fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open = true;
        self.presence
            .show(cx.background_executor().now(), cx.reduce_motion());
        self.active = super::model::initial_focus(&self.entries);
        self.restore_focus = window.focused(cx);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn close(&mut self, restore: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.open = false;
        self.presence
            .hide(cx.background_executor().now(), cx.reduce_motion());
        if restore {
            if let Some(handle) = self.restore_focus.take() {
                window.focus(&handle, cx);
            }
        }
        cx.notify();
    }

    fn pick(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        // A panel that is fading out has already closed.
        if !self.open {
            return;
        }
        let Some(Entry::Item(item)) = self.entries.get(index) else {
            return;
        };
        if item.disabled {
            return;
        }
        let run = item.action.clone();
        self.close(true, window, cx);
        // Run after this menu's update: an action may rebuild this very menu (auto refresh
        // moves its check mark), and updating an entity from inside its own update panics.
        window.defer(cx, move |window, cx| run(window, cx));
    }
}

impl Render for MenuButton {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let bounds = self.trigger_bounds.clone();
        let content = (self.trigger)(self.open, &t);
        let trigger = div()
            .id(SharedString::from(format!("{}-trigger", self.id)))
            .relative()
            .flex()
            .items_center()
            .gap(r(4.0))
            .when(self.disabled, |el| el.opacity(0.5).cursor_not_allowed())
            .when(!self.disabled, |el| {
                el.cursor_pointer()
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _, _, cx| {
                            this.press();
                            // The press is the menu's: a title bar behind it must not take it
                            // as a drag or a double-click to maximise.
                            cx.stop_propagation();
                        }),
                    )
                    .on_click(cx.listener(|this, _, window, cx| {
                        // Menus inside clickable cards must not trigger the card.
                        cx.stop_propagation();
                        this.clicked(window, cx);
                    }))
            })
            .child(content)
            .when(!self.hide_chevron, |el| {
                el.child(
                    svg()
                        .path("app-art/menu-chevron.svg")
                        .size(r(12.0))
                        .flex_none()
                        .text_color(hsla(t.text_primary)),
                )
            })
            // Records where the trigger is so a click on it is not treated as "outside".
            .child(
                canvas(move |b, _, _| bounds.set(b), |_, _, _, _| {})
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            );

        let now = cx.background_executor().now();
        self.presence.keep_animating(now, window);
        let (level, above) = (self.presence.level(now), self.placement == Placement::Above);
        let menu = self.presence.is_visible(now).then(|| {
            let trigger_bounds = self.trigger_bounds.clone();
            let panel = panel(
                &self.entries,
                self.active,
                140.0,
                cx,
                |this: &mut Self, i, window, cx| this.pick(i, window, cx),
            )
            .id(SharedString::from(format!("{}-menu", self.id)))
            .track_focus(&self.focus)
            .absolute()
            // Slides out of the trigger (down, or up when above) while it fades in.
            .opacity(level)
            .when(!above, |el| {
                el.top(relative(1.0))
                    .mt(r(4.0 - presence::drop_shift(level)))
            })
            .when(above, |el| {
                el.bottom(relative(1.0))
                    .mb(r(4.0 - presence::drop_shift(level)))
            })
            .when(self.align == Align::Left, |el| el.left_0())
            .when(self.align == Align::Right, |el| el.right_0())
            .on_mouse_down_out(cx.listener(
                move |this, event: &MouseDownEvent, window, cx| {
                    if !trigger_bounds.get().contains(&event.position) {
                        this.closed_by_press = Some(std::time::Instant::now());
                        this.close(false, window, cx);
                    }
                },
            ));
            let panel = on_menu_keys(
                panel,
                cx,
                |this: &mut Self, key, window, cx| match key_outcome(
                    &this.entries,
                    this.active,
                    key,
                ) {
                    KeyOutcome::Ignored => cx.propagate(),
                    KeyOutcome::Close => this.close(true, window, cx),
                    KeyOutcome::Highlight(next) => {
                        this.active = next;
                        cx.notify();
                    }
                    KeyOutcome::Pick(i) => this.pick(i, window, cx),
                },
            );
            deferred(panel).with_priority(100)
        });
        div().relative().flex().child(trigger).children(menu)
    }
}

/// Right-click menu at the pointer (`ContextMenu`): stays inside the window, closes on an outside
/// click, a second right-click or Escape.
pub struct ContextMenuHost {
    /// The menu on screen; kept while it fades out after closing.
    state: Option<ContextState>,
    focus: FocusHandle,
    restore_focus: Option<FocusHandle>,
    presence: Presence,
}

struct ContextState {
    position: Point<Pixels>,
    entries: Vec<Entry<Action>>,
    active: Option<usize>,
}

impl ContextMenuHost {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::ui::per_window::register::<Self>(window, cx);
        Self {
            state: None,
            focus: cx.focus_handle(),
            restore_focus: None,
            presence: Presence::new(presence::DROPDOWN),
        }
    }

    pub fn is_open(&self) -> bool {
        self.state.is_some() && self.presence.is_shown()
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_open() {
            self.presence
                .hide(cx.background_executor().now(), cx.reduce_motion());
            if let Some(handle) = self.restore_focus.take() {
                window.focus(&handle, cx);
            }
            cx.notify();
        }
    }

    fn pick(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_open() {
            return;
        }
        let run = match self.state.as_ref().and_then(|s| s.entries.get(index)) {
            Some(Entry::Item(item)) if !item.disabled => item.action.clone(),
            _ => return,
        };
        self.close(window, cx);
        // Run after this menu's update: an action may rebuild this very menu (auto refresh
        // moves its check mark), and updating an entity from inside its own update panics.
        window.defer(cx, move |window, cx| run(window, cx));
    }
}

/// Opens a context menu of `entries` at `position` (window coordinates).
pub fn show_context_menu(
    window: &mut Window,
    cx: &mut App,
    position: Point<Pixels>,
    entries: Vec<Entry<Action>>,
) {
    let Some(host) = crate::ui::per_window::lookup::<ContextMenuHost>(window, cx) else {
        log::error!("A context menu was requested in a window without a ContextMenuHost");
        return;
    };
    let restore = window.focused(cx);
    host.update(cx, |host, cx| {
        let active = super::model::navigate(&entries, None, super::model::NavKey::Home);
        host.state = Some(ContextState {
            position,
            entries,
            active,
        });
        host.restore_focus = restore;
        host.presence
            .show(cx.background_executor().now(), cx.reduce_motion());
        window.focus(&host.focus, cx);
        cx.notify();
    });
}

impl Render for ContextMenuHost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = cx.background_executor().now();
        if !self.presence.is_visible(now) {
            self.state = None;
        }
        self.presence.keep_animating(now, window);
        let (level, shown) = (self.presence.level(now), self.presence.is_shown());
        let Some(state) = &self.state else {
            return div().into_any_element();
        };
        let (position, active) = (state.position, state.active);
        let entries = state.entries.clone();
        let menu = panel(
            &entries,
            active,
            180.0,
            cx,
            |this: &mut Self, i, window, cx| this.pick(i, window, cx),
        )
        .id("context-menu")
        .track_focus(&self.focus)
        .occlude();
        let menu = on_menu_keys(menu, cx, |this: &mut Self, key, window, cx| {
            let Some(state) = this.state.as_mut() else {
                cx.propagate();
                return;
            };
            match key_outcome(&state.entries, state.active, key) {
                KeyOutcome::Ignored => cx.propagate(),
                KeyOutcome::Close => this.close(window, cx),
                KeyOutcome::Highlight(next) => {
                    state.active = next;
                    cx.notify();
                }
                KeyOutcome::Pick(i) => this.pick(i, window, cx),
            }
        });
        // The backdrop swallows clicks so the first outside click only closes the menu.
        div()
            .id("context-menu-backdrop")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            // While it fades out the window behind is usable again.
            .when(shown, |el| {
                el.occlude()
                    .on_click(cx.listener(|this, _, window, cx| this.close(window, cx)))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|this, _, window, cx| this.close(window, cx)),
                    )
            })
            .child(
                deferred(
                    anchored()
                        .position(position)
                        .snap_to_window_with_margin(px(6.0))
                        .child(presence::drop_style(div(), level, false).child(menu)),
                )
                .with_priority(200),
            )
            .into_any_element()
    }
}

/// Makes `trigger` (a button that is not the menu's own trigger) toggle `menu` on click, without
/// reopening it when the press that closed it landed on the same button.
pub fn toggle_on_click<E>(trigger: E, menu: &Entity<MenuButton>) -> E
where
    E: InteractiveElement + StatefulInteractiveElement,
{
    let (down, click) = (menu.clone(), menu.clone());
    trigger
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            down.update(cx, |m, _| m.press())
        })
        .on_click(move |_, window, cx| click.update(cx, |m, cx| m.clicked(window, cx)))
}

/// Puts the menu key context on a menu panel and routes the popup actions to `handle`.
fn on_menu_keys<E: InteractiveElement, T: 'static>(
    panel: E,
    cx: &mut Context<T>,
    handle: fn(&mut T, MenuKey, &mut Window, &mut Context<T>),
) -> E {
    let key = |key: MenuKey| {
        move |this: &mut T, window: &mut Window, cx: &mut Context<T>| handle(this, key, window, cx)
    };
    let (cancel, confirm) = (key(MenuKey::Cancel), key(MenuKey::Confirm));
    let (next, previous) = (
        key(MenuKey::Nav(NavKey::Down)),
        key(MenuKey::Nav(NavKey::Up)),
    );
    let (first, last) = (
        key(MenuKey::Nav(NavKey::Home)),
        key(MenuKey::Nav(NavKey::End)),
    );
    panel
        .key_context(crate::keymap::context::POPUP)
        .on_action(cx.listener(move |this, _: &popup::Cancel, w, cx| cancel(this, w, cx)))
        .on_action(cx.listener(move |this, _: &popup::Confirm, w, cx| confirm(this, w, cx)))
        .on_action(cx.listener(move |this, _: &popup::SelectNext, w, cx| next(this, w, cx)))
        .on_action(cx.listener(move |this, _: &popup::SelectPrevious, w, cx| previous(this, w, cx)))
        .on_action(cx.listener(move |this, _: &popup::SelectFirst, w, cx| first(this, w, cx)))
        .on_action(cx.listener(move |this, _: &popup::SelectLast, w, cx| last(this, w, cx)))
}
