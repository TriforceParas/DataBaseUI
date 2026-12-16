//! The shared hover transition (`ui::hover_fade`): the level eases in over the duration when the
//! pointer enters, eases back out when it leaves, and jumps when motion is reduced.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use dbplus_app::ui::easing;
use dbplus_app::ui::hover_fade::HoverFadeExt as _;
use gpui::{
    div, point, px, Context, IntoElement, Modifiers, ParentElement as _, Render, Styled as _,
    TestAppContext, Window,
};
use gpui::{InteractiveElement as _, VisualTestContext};

struct Probe {
    level: Rc<Cell<f32>>,
}

impl Render for Probe {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let level = self.level.clone();
        div().size_full().child(
            div()
                .id("faded")
                .absolute()
                .left(px(100.0))
                .top(px(100.0))
                .w(px(100.0))
                .h(px(40.0))
                .hover_fade(Duration::from_millis(100), easing::ease_out, move |h, d| {
                    level.set(h);
                    d
                }),
        )
    }
}

fn frame(cx: &mut VisualTestContext, ms: u64) {
    cx.executor().advance_clock(Duration::from_millis(ms));
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
}

fn open(cx: &mut TestAppContext) -> (Rc<Cell<f32>>, &mut VisualTestContext) {
    let level = Rc::new(Cell::new(-1.0));
    let probe = level.clone();
    let (_, vcx) = cx.add_window_view(move |_, _| Probe { level: probe });
    frame(vcx, 0);
    (level, vcx)
}

#[gpui::test]
fn hovering_eases_the_level_in_and_out(cx: &mut TestAppContext) {
    let (level, cx) = open(cx);
    assert_eq!(level.get(), 0.0, "rests at 0 before any hover");

    cx.simulate_mouse_move(point(px(150.0), px(120.0)), None, Modifiers::none());
    frame(cx, 50);
    let mid = level.get();
    assert!(mid > 0.0 && mid < 1.0, "half-way in: {mid}");
    frame(cx, 100);
    assert_eq!(level.get(), 1.0, "fully in after the duration");

    cx.simulate_mouse_move(point(px(20.0), px(20.0)), None, Modifiers::none());
    frame(cx, 50);
    let out = level.get();
    assert!(out > 0.0 && out < 1.0, "half-way out: {out}");
    frame(cx, 100);
    assert_eq!(level.get(), 0.0, "fully out after the duration");
}

#[gpui::test]
fn reduced_motion_jumps(cx: &mut TestAppContext) {
    cx.update(|cx| cx.set_reduce_motion(true));
    let (level, cx) = open(cx);
    cx.simulate_mouse_move(point(px(150.0), px(120.0)), None, Modifiers::none());
    frame(cx, 1);
    assert_eq!(level.get(), 1.0);
    cx.simulate_mouse_move(point(px(20.0), px(20.0)), None, Modifiers::none());
    frame(cx, 1);
    assert_eq!(level.get(), 0.0);
}
