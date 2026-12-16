//! CSS-style hover transitions (`transition: background 0.08s ease-out` and friends).
//!
//! GPUI's `.hover(|s| ...)` switches styles instantly. [`Fade`] wraps a `Stateful<Div>` and eases
//! a hover level from 0 to 1 (and back) over the given duration; a style closure receives that
//! level at layout time and sets whatever it blends (background, border, colour, opacity, children).
//!
//! The wrapper is transparent: it has the inner div's id, layout and hitbox, and it passes
//! through `Styled`, `InteractiveElement` and `ParentElement`, so builder chains such as
//! `.on_click(...)` or `.child(...)` keep working on it. It does not use `on_hover`, which an
//! element may only have once; it reads the div's own hitbox instead.
//!
//! Reduced motion (GAP-06) makes the level jump, as `global.css` collapses transitions.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::*;

use super::transition::Transition;

/// `transition: … 0.2s` (form, browse and modal buttons, TR-12; changelog entries, TR-13).
pub const TR_200: Duration = Duration::from_millis(200);

/// Blends two colours per sRGB channel, alpha included (`color-mix(in srgb, …)`, §0 rule 4).
/// `t = 0` gives `from`, `t = 1` gives `to`.
pub fn lerp(from: Hsla, to: Hsla, t: f32) -> Hsla {
    let t = t.clamp(0.0, 1.0);
    if t <= 0.0 {
        return from;
    }
    if t >= 1.0 {
        return to;
    }
    // Browsers interpolate premultiplied: from or to fully transparent, only the alpha moves.
    if from.a <= 0.0 {
        return fade_in(to, t);
    }
    if to.a <= 0.0 {
        return fade_in(from, 1.0 - t);
    }
    let (a, b) = (Rgba::from(from), Rgba::from(to));
    let mix = |x: f32, y: f32| x + (y - x) * t;
    Rgba {
        r: mix(a.r, b.r),
        g: mix(a.g, b.g),
        b: mix(a.b, b.b),
        a: mix(a.a, b.a),
    }
    .into()
}

/// A colour fading in from transparent (`background: transparent` → `color`). Browsers
/// interpolate premultiplied, so only the alpha ramps.
pub fn fade_in(color: Hsla, t: f32) -> Hsla {
    Hsla {
        a: color.a * t.clamp(0.0, 1.0),
        ..color
    }
}

/// The element's background as set so far (transparent when none).
pub fn current_bg(div: &mut Stateful<Div>) -> Hsla {
    div.style()
        .background
        .as_ref()
        .and_then(|fill| fill.color())
        .and_then(|bg| bg.as_solid())
        .unwrap_or_else(transparent_black)
}

/// Blends the background set so far towards `to`. Because the fade closure runs after the whole
/// builder chain, a caller's `.bg(...)` (an active state, a primary button) is the starting point,
/// as the `:hover` rule wins over the base rule in CSS.
pub fn bg_towards(mut div: Stateful<Div>, to: Hsla, t: f32) -> Stateful<Div> {
    let from = current_bg(&mut div);
    div.bg(lerp(from, to, t))
}

/// Blends the border colour set so far towards `to`.
pub fn border_towards(mut div: Stateful<Div>, to: Hsla, t: f32) -> Stateful<Div> {
    let from = div.style().border_color.unwrap_or_else(transparent_black);
    div.border_color(lerp(from, to, t))
}

/// Blends the text colour set so far towards `to`.
pub fn text_towards(mut div: Stateful<Div>, to: Hsla, t: f32) -> Stateful<Div> {
    let Some(from) = div.style().text.color else {
        return if t >= 0.5 { div.text_color(to) } else { div };
    };
    div.text_color(lerp(from, to, t))
}

/// `filter: brightness(x)` on hover (§0 rule 5), applied to the background set so far.
pub fn brighten_bg(mut div: Stateful<Div>, amount: f32, t: f32) -> Stateful<Div> {
    let from = current_bg(&mut div);
    div.bg(lerp(from, brightness(from, amount), t))
}

/// `filter: brightness(x)`: multiplies the sRGB channels, clamped.
pub fn brightness(color: Hsla, amount: f32) -> Hsla {
    let c = Rgba::from(color);
    Rgba {
        r: (c.r * amount).min(1.0),
        g: (c.g * amount).min(1.0),
        b: (c.b * amount).min(1.0),
        a: c.a,
    }
    .into()
}

type Late = Box<dyn FnOnce(f32, Stateful<Div>) -> Stateful<Div>>;

type FocusCheck = Box<dyn Fn(&Window, &App) -> bool>;

/// See the module docs.
pub struct Fade {
    div: Stateful<Div>,
    duration: Duration,
    ease: fn(f32) -> f32,
    style: Vec<Late>,
    /// `None`: driven by hover. `Some`: driven by this focus check (`:focus`, `:focus-within`).
    focus: Option<FocusCheck>,
}

pub trait HoverFadeExt {
    /// Eases a hover level over `duration` and lets `style` apply it. Put every hover-dependent
    /// style (and any children that depend on it) in `style`, not in `.hover(...)`.
    fn hover_fade(
        self,
        duration: Duration,
        ease: fn(f32) -> f32,
        style: impl FnOnce(f32, Stateful<Div>) -> Stateful<Div> + 'static,
    ) -> Fade;

    /// Like [`HoverFadeExt::hover_fade`], driven by focus instead: `focused` is asked at layout
    /// (focus changes redraw the window), e.g. whether an input inside has focus.
    fn focus_fade(
        self,
        focused: impl Fn(&Window, &App) -> bool + 'static,
        duration: Duration,
        ease: fn(f32) -> f32,
        style: impl FnOnce(f32, Stateful<Div>) -> Stateful<Div> + 'static,
    ) -> Fade;
}

impl HoverFadeExt for Stateful<Div> {
    fn hover_fade(
        self,
        duration: Duration,
        ease: fn(f32) -> f32,
        style: impl FnOnce(f32, Stateful<Div>) -> Stateful<Div> + 'static,
    ) -> Fade {
        Fade {
            div: self,
            duration,
            ease,
            style: vec![Box::new(style)],
            focus: None,
        }
    }

    fn focus_fade(
        self,
        focused: impl Fn(&Window, &App) -> bool + 'static,
        duration: Duration,
        ease: fn(f32) -> f32,
        style: impl FnOnce(f32, Stateful<Div>) -> Stateful<Div> + 'static,
    ) -> Fade {
        Fade {
            focus: Some(Box::new(focused)),
            ..self.hover_fade(duration, ease, style)
        }
    }
}

impl Fade {
    /// Replaces the hover styling (a variant that hovers differently from its base button).
    pub fn restyle(
        mut self,
        style: impl FnOnce(f32, Stateful<Div>) -> Stateful<Div> + 'static,
    ) -> Self {
        self.style.clear();
        self.style.push(Box::new(style));
        self
    }

    /// Another closure that receives the same hover level (after the first one).
    pub fn also(
        mut self,
        style: impl FnOnce(f32, Stateful<Div>) -> Stateful<Div> + 'static,
    ) -> Self {
        self.style.push(Box::new(style));
        self
    }
}

/// Per-element state: the transition and the hover state the last frame was painted with.
pub struct State {
    transition: Transition,
    hovered: bool,
}

impl Styled for Fade {
    fn style(&mut self) -> &mut StyleRefinement {
        self.div.style()
    }
}

impl InteractiveElement for Fade {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.div.interactivity()
    }
}

impl StatefulInteractiveElement for Fade {}

impl ParentElement for Fade {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.div.extend(elements)
    }
}

impl Element for Fade {
    type RequestLayoutState = (
        <Stateful<Div> as Element>::RequestLayoutState,
        Rc<RefCell<State>>,
    );
    type PrepaintState = <Stateful<Div> as Element>::PrepaintState;

    fn id(&self) -> Option<ElementId> {
        Element::id(&self.div)
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        Element::source_location(&self.div)
    }

    fn a11y_role(&self) -> Option<accesskit::Role> {
        Element::a11y_role(&self.div)
    }

    fn write_a11y_info(&self, node: &mut accesskit::Node) {
        Element::write_a11y_info(&self.div, node)
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let state = self.state(id, window);
        let now = cx.background_executor().now();
        if let Some(focused) = &self.focus {
            let focused = focused(window, cx);
            let mut state = state.borrow_mut();
            if state.hovered != focused {
                state.hovered = focused;
                state
                    .transition
                    .set_target(if focused { 1.0 } else { 0.0 }, now);
            }
        }
        let level = {
            let state = state.borrow();
            if cx.reduce_motion() {
                if state.hovered {
                    1.0
                } else {
                    0.0
                }
            } else {
                if state.transition.is_animating(now) {
                    window.request_animation_frame();
                }
                state.transition.level(now)
            }
        };
        let mut div = std::mem::replace(&mut self.div, div().id("hover-fade-taken"));
        for style in self.style.drain(..) {
            div = style(level, div);
        }
        // A hitbox is needed to know whether the pointer is over the element; a mouse-move
        // listener makes the div insert one without changing what it does.
        if self.focus.is_none() {
            div.interactivity().on_mouse_move(|_, _, _| {});
        }
        self.div = div;
        let (layout_id, inner) = self.div.request_layout(id, inspector_id, window, cx);
        (layout_id, (inner, state))
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.div
            .prepaint(id, inspector_id, bounds, &mut request_layout.0, window, cx)
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let (inner, state) = request_layout;
        self.div
            .paint(id, inspector_id, bounds, inner, prepaint, window, cx);
        if self.focus.is_some() {
            return;
        }
        let Some(hitbox) = prepaint.clone() else {
            return;
        };
        let hovered = hitbox.is_hovered(window);
        {
            let mut state = state.borrow_mut();
            if state.hovered != hovered {
                state.hovered = hovered;
                let now = cx.background_executor().now();
                state
                    .transition
                    .set_target(if hovered { 1.0 } else { 0.0 }, now);
                // The level was laid out before the hover changed: draw again from here.
                window.request_animation_frame();
            }
        }
        // Redraw when the pointer enters or leaves, as a `.hover()` style would.
        window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, _| {
            if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) != hovered {
                window.refresh();
            }
        });
    }
}

impl Fade {
    fn state(&self, id: Option<&GlobalElementId>, window: &mut Window) -> Rc<RefCell<State>> {
        let (duration, ease) = (self.duration, self.ease);
        let make = move || {
            Rc::new(RefCell::new(State {
                transition: Transition::new(duration, ease, 0.0),
                hovered: false,
            }))
        };
        match id {
            Some(id) => window.with_element_state(id, |state: Option<Rc<RefCell<State>>>, _| {
                let state = state.unwrap_or_else(make);
                (state.clone(), state)
            }),
            None => make(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{fade_in, lerp};
    use gpui_kit::{hsla, transparent_black, Rgba};

    #[test]
    fn lerp_blends_every_channel_and_clamps() {
        let black = hsla(0.0, 0.0, 0.0, 1.0);
        let white = hsla(0.0, 0.0, 1.0, 1.0);
        assert_eq!(lerp(black, white, 0.0), black);
        assert_eq!(lerp(black, white, 2.0), white);
        let mid = Rgba::from(lerp(black, white, 0.5));
        assert!((mid.r - 0.5).abs() < 0.01 && (mid.a - 1.0).abs() < 0.01);
    }

    #[test]
    fn lerp_from_transparent_keeps_the_target_colour() {
        let red = hsla(0.0, 1.0, 0.5, 1.0);
        let half = lerp(transparent_black(), red, 0.5);
        assert_eq!((half.h, half.s, half.l), (red.h, red.s, red.l));
        assert!((half.a - 0.5).abs() < 1e-6);
        let out = lerp(red, transparent_black(), 0.25);
        assert!((out.a - 0.75).abs() < 1e-6 && out.l == red.l);
    }

    #[test]
    fn fade_in_ramps_only_the_alpha() {
        let red = hsla(0.0, 1.0, 0.5, 0.8);
        assert_eq!(fade_in(red, 0.0).a, 0.0);
        assert!((fade_in(red, 0.5).a - 0.4).abs() < 1e-6);
        assert_eq!(fade_in(red, 1.0), red);
    }
}
