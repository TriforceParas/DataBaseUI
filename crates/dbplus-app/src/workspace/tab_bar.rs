//! The tab strip (port of `layout/TabBar.tsx`): 40 px bar, 32 px tabs with kind icon, title
//! (italic for previews) and close button; drag to reorder, double click to pin, middle click to
//! close, mouse wheel scrolls sideways.

use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::tab_motion::{Slot, TabMotion};

/// Where the tabs are drawn now, in window pixels: the strip records each tab's layout box on
/// its scroll handle; the scroll offset moves them on screen.
pub fn slots(scroll: &ScrollHandle, count: usize) -> Vec<Slot> {
    let shift = f32::from(scroll.offset().x);
    (0..count)
        .filter_map(|i| scroll.bounds_for_item(i))
        .map(|b| Slot {
            left: f32::from(b.origin.x) + shift,
            width: f32::from(b.size.width),
        })
        .collect()
}
use super::tabs::{Tab, TabKind, Tabs};
use super::view::WorkspaceWindow;
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::theme::Color;
use crate::ui::easing;
use crate::ui::hover_fade::{fade_in, lerp, HoverFadeExt as _};
use crate::ui::icon_names::AppIcon;
use crate::ui::{icon, r, schema_icon};

pub const HEIGHT: f32 = 40.0;
const TAB_HOVER: std::time::Duration = std::time::Duration::from_millis(120);

/// Dragged tab: its index and where in it the pointer pressed (set when the drag starts).
#[derive(Clone)]
struct DragTab {
    index: usize,
    grab: std::rc::Rc<std::cell::Cell<f32>>,
}

/// The tab itself follows the pointer (as dnd-kit moves the tab), so the drag shows no copy.
struct NoGhost;

impl Render for NoGhost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

fn tab_icon(kind: TabKind, color: Hsla) -> AnyElement {
    match kind {
        TabKind::Query => icon(AppIcon::FaCode, 14.0, color).into_any_element(),
        TabKind::Logs => icon(AppIcon::PiPulse, 14.0, color).into_any_element(),
        TabKind::CreateTable => icon(AppIcon::RiAddLine, 14.0, color).into_any_element(),
        TabKind::SchemaDiagram => schema_icon(14.0, color).into_any_element(),
        TabKind::Table | TabKind::SchemaInfo => {
            icon(AppIcon::CiViewTable, 14.0, color).into_any_element()
        }
    }
}

/// `tag_color` gives a table tab its tag's colour (resolved by the caller from the sidebar data).
pub fn render(
    tabs: &Tabs,
    motion: &TabMotion,
    scroll: &ScrollHandle,
    tag_color: impl Fn(&Tab) -> Option<String>,
    window: &mut Window,
    cx: &mut Context<WorkspaceWindow>,
) -> impl IntoElement {
    let t = *cx.global::<AppTheme>().tokens();
    let now = std::time::Instant::now();
    if motion.is_animating(now) {
        window.request_animation_frame();
    }
    let dragged = motion.dragged();
    let active = tabs.active_id().map(str::to_string);
    let items: Vec<AnyElement> = tabs
        .all()
        .iter()
        .enumerate()
        .map(|(index, tab)| {
            let is_active = active.as_deref() == Some(tab.id.as_str());
            let color = tag_color(tab)
                .and_then(|c| Color::parse(&c))
                .map(hsla)
                .unwrap_or(hsla(t.text_primary));
            let (id, close_id, pin_id, middle_id) = (
                tab.id.clone(),
                tab.id.clone(),
                tab.id.clone(),
                tab.id.clone(),
            );
            let offset = motion.offset(index, &tab.id, now);
            h_flex()
                .id(SharedString::from(format!("tab-{}", tab.id)))
                .group("tab")
                .relative()
                .left(px(offset))
                .when(dragged == Some(index), |el| el.opacity(0.82))
                .flex_none()
                .items_center()
                .gap(r(7.0))
                .h(r(32.0))
                .pl(r(14.0))
                .pr(r(10.0))
                .rounded_t(r(6.0))
                .border_1()
                .border_b_0()
                .border_color(if is_active {
                    hsla(t.border_color)
                } else {
                    gpui_kit::transparent_black()
                })
                .text_size(r(13.6))
                .whitespace_nowrap()
                .cursor_pointer()
                .child(tab_icon(tab.kind, color))
                .child(
                    div()
                        .when(tab.preview, |el| el.italic())
                        .child(tab.title.clone()),
                )
                .child(
                    div()
                        .id(SharedString::from(format!("close-{}", tab.id)))
                        .size(r(18.0))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded(r(4.0))
                        .opacity(if is_active { 0.85 } else { 0.55 })
                        .group("tab-close")
                        .group_hover("tab", |s| s.opacity(0.85))
                        .hover(move |s| s.opacity(1.0).bg(hsla(t.error.with_alpha(0.18))))
                        // `.tabCloseBtn:hover { color: var(--error) }`
                        .child(
                            svg()
                                .path(AppIcon::RiCloseLine.path())
                                .size(r(12.0))
                                .flex_none()
                                .text_color(hsla(t.text_primary))
                                .group_hover("tab-close", move |s| s.text_color(hsla(t.error))),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.close_tab(&close_id, cx);
                        })),
                )
                .on_drag(
                    DragTab {
                        index,
                        grab: Default::default(),
                    },
                    |drag, offset, _, cx| {
                        drag.grab.set(f32::from(offset.x));
                        cx.new(|_| NoGhost)
                    },
                )
                .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                    if event.click_count() >= 2 {
                        this.pin_tab(&pin_id, cx);
                    } else {
                        this.activate_tab(&id, cx);
                    }
                }))
                .on_mouse_up(
                    MouseButton::Middle,
                    cx.listener(move |this, _, _, cx| this.close_tab(&middle_id, cx)),
                )
                // TR-02: `.tab` fades background and colour over 0.12 s.
                .hover_fade(TAB_HOVER, easing::ease, move |h, el| {
                    if is_active {
                        el.text_color(hsla(t.text_primary)).bg(hsla(t.bg_tertiary))
                    } else {
                        el.text_color(lerp(hsla(t.text_secondary), hsla(t.text_primary), h))
                            .bg(fade_in(hsla(t.bg_tertiary.with_alpha(0.55)), h))
                    }
                })
                .into_any_element()
        })
        .collect();
    h_flex()
        .h(r(HEIGHT))
        .flex_none()
        .items_stretch()
        .bg(hsla(t.bg_primary))
        .child(
            h_flex()
                .id("tabs")
                .flex_1()
                .min_w_0()
                .items_end()
                .gap(px(2.0))
                .px(r(8.0))
                .overflow_x_scroll()
                .track_scroll(scroll)
                .on_drag_move::<DragTab>(cx.listener(
                    |this, event: &DragMoveEvent<DragTab>, _, cx| {
                        let drag = event.drag(cx).clone();
                        let x = f32::from(event.event.position.x);
                        this.drag_tab(drag.index, drag.grab.get(), x, cx);
                    },
                ))
                .on_drop(cx.listener(|this, _: &DragTab, _, cx| this.finish_tab_drag(cx)))
                .border_b_1()
                .border_color(hsla(t.border_color))
                .on_scroll({
                    let scroll = scroll.clone();
                    move |event, _, _| {
                        let delta = event.delta.pixel_delta(px(16.0));
                        if delta.y != px(0.0) && delta.x == px(0.0) {
                            let mut offset = scroll.offset();
                            offset.x = (offset.x + delta.y).min(px(0.0));
                            scroll.set_offset(offset);
                        }
                    }
                })
                .children(items),
        )
}
