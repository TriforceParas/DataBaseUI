//! ED-17 (AN-27): the query editor's caret and wheel scrolling as Monaco draws them with
//! `cursorSmoothCaretAnimation: 'on'`, `cursorBlinking: 'smooth'` and `smoothScrolling: true`.
//!
//! The editor component paints a hard-blinking caret; the query editor makes its caret invisible
//! and this layer, drawn over the editor from the same frame's layout, paints every caret
//! instead: 2 px in `editorCursor.foreground` (the accent), the primary one gliding 80 ms to a new
//! position (CSS `transition: all 80ms`, easing `ease`), all fading in and out (Monaco's
//! `monaco-cursor-smooth` keyframes: solid for 500 ms after a change, then twenty 500 ms
//! alternations, then solid). A mouse-wheel step scrolls over 125 ms (ease-out cubic);
//! trackpad (pixel) scrolling stays direct, as in Monaco.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::component::input::EditorState;
use gpui_kit::*;

use crate::ui::easing;

pub const CARET_WIDTH: f32 = 2.0;
pub const GLIDE: Duration = Duration::from_millis(80);
/// `ViewCursors.BLINK_INTERVAL`, and the length of one fade.
pub const BLINK: Duration = Duration::from_millis(500);
/// `animation: monaco-cursor-smooth 0.5s ease-in-out 0s 20 alternate`.
pub const BLINKS: u32 = 20;
pub const SCROLL: Duration = Duration::from_millis(125);

/// Caret opacity `since` its last change: solid for one interval, then the smooth blink.
pub fn blink_opacity(since: Duration) -> f32 {
    let Some(blinking) = since.checked_sub(BLINK) else {
        return 1.0;
    };
    let half = BLINK.as_secs_f32();
    let n = (blinking.as_secs_f32() / half) as u32;
    if n >= BLINKS {
        // An even number of alternations ends where it started: visible.
        return 1.0;
    }
    let mut p = (blinking.as_secs_f32() - n as f32 * half) / half;
    if n % 2 == 1 {
        p = 1.0 - p;
    }
    // Keyframes: 0%–20% opacity 1, 60%–100% opacity 0, eased in and out between.
    if p <= 0.2 {
        1.0
    } else if p >= 0.6 {
        0.0
    } else {
        1.0 - easing::ease_in_out((p - 0.2) / 0.4)
    }
}

/// What the blink needs next, `since` the last caret change.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum BlinkNext {
    /// Mid-fade: draw every frame.
    Frame,
    /// Holding solid or hidden: nothing changes until then.
    After(Duration),
    /// Done blinking: solid until the next change.
    Never,
}

pub fn blink_next(since: Duration) -> BlinkNext {
    let Some(blinking) = since.checked_sub(BLINK) else {
        return BlinkNext::After(BLINK - since);
    };
    let half = BLINK.as_secs_f32();
    let n = (blinking.as_secs_f32() / half) as u32;
    if n >= BLINKS {
        return BlinkNext::Never;
    }
    let into = blinking.as_secs_f32() - n as f32 * half;
    // Each half holds for its first and last parts (20% visible / 40% hidden, mirrored on odd
    // halves) and fades between 20% and 60%.
    let (fade_start, fade_end) = if n.is_multiple_of(2) {
        (0.2, 0.6)
    } else {
        (0.4, 0.8)
    };
    let p = into / half;
    if p < fade_start {
        BlinkNext::After(Duration::from_secs_f32((fade_start - p) * half))
    } else if p < fade_end {
        BlinkNext::Frame
    } else {
        // Hold to the end of this half, then the next half's hold follows.
        BlinkNext::After(Duration::from_secs_f32((1.0 - p) * half))
    }
}

/// Where the primary caret is drawn `elapsed` into a glide from `from` to `to`.
pub fn glide(from: Point<Pixels>, to: Point<Pixels>, elapsed: Duration) -> Point<Pixels> {
    let t = (elapsed.as_secs_f32() / GLIDE.as_secs_f32()).clamp(0.0, 1.0);
    let k = easing::ease(t);
    point(from.x + (to.x - from.x) * k, from.y + (to.y - from.y) * k)
}

/// Monaco's smooth-scroll curve.
pub fn ease_out_cubic(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// The editor style the `Editor` element sets each frame (gpui-component `input.rs`), but with an
/// invisible caret. The element re-applies its own during layout; the caret layer applies this one
/// in its prepaint, after the editor's prepaint and before its paint, which is where the caret
/// colour is read. (An alpha of exactly 0 would mean "use the theme's caret".)
pub fn caretless_style(cx: &App) -> gpui_base::input::InputEditorStyle {
    use gpui_kit::component::button::{Button, ButtonRounded, ButtonVariants as _};
    use gpui_kit::component::{ActiveTheme as _, IconName, Selectable as _, Sizable as _};
    let theme = cx.theme();
    let status = &theme.highlight_theme.style.status;
    gpui_base::input::InputEditorStyle {
        foreground: theme.foreground,
        muted_foreground: theme.muted_foreground,
        background: theme
            .highlight_theme
            .style
            .editor_background
            .unwrap_or_else(|| theme.input_background()),
        border: theme.border,
        selection: theme.selection,
        caret: Hsla {
            h: 0.0,
            s: 0.0,
            l: 0.0,
            a: f32::MIN_POSITIVE,
        },
        diagnostics: gpui_base::input::DiagnosticColors {
            error: status.error(cx),
            warning: status.warning(cx),
            info: status.info(cx),
            hint: status.hint(cx),
        },
        highlight_styles: theme.highlight_theme.clone(),
        editor_invisible: theme.highlight_theme.style.editor_invisible,
        editor_active_line: theme.highlight_theme.style.editor_active_line,
        editor_gutter_background: theme.highlight_theme.style.editor_gutter_background,
        fold_icon_renderer: Some(Rc::new(|ix, is_folded| {
            Button::new(("fold-icon", ix))
                .ghost()
                .icon(if is_folded {
                    IconName::ChevronRight
                } else {
                    IconName::ChevronDown
                })
                .xsmall()
                .rounded(ButtonRounded::Small)
                .size(px(14.))
                .selected(is_folded)
                .into_any_element()
        })),
    }
}

#[derive(Default)]
pub struct CaretState {
    /// Carets in content coordinates (so scrolling never animates them), primary first.
    target: Vec<Point<Pixels>>,
    /// The glide of the primary caret: from, started.
    glide: Option<(Point<Pixels>, Instant)>,
    /// Last change of any caret, for the blink.
    changed: Option<Instant>,
    /// The wheel animation: from y, to y, started.
    scroll: Option<(f64, f64, Instant)>,
    /// Frames the last wheel animation took.
    scroll_steps: u32,
    /// A wake-up at the end of a blink hold.
    wake: Option<(Instant, Task<()>)>,
}

pub type SharedCaret = Rc<RefCell<CaretState>>;

impl CaretState {
    /// How many carets are drawn, and whether the primary one is gliding.
    pub fn drawn(&self) -> (usize, bool) {
        (self.target.len(), self.glide.is_some())
    }

    /// Whether a wheel scroll is easing, and how many frames the last one has taken.
    pub fn scrolling(&self) -> (bool, u32) {
        (self.scroll.is_some(), self.scroll_steps)
    }
}

/// The primary caret's drawn position in content coordinates, at `now`.
fn primary_at(state: &CaretState, now: Instant) -> Option<Point<Pixels>> {
    let to = *state.target.first()?;
    Some(match state.glide {
        Some((from, started)) => glide(from, to, now - started),
        None => to,
    })
}

struct Prepaint {
    carets: Vec<Bounds<Pixels>>,
    opacity: f32,
    clip: Bounds<Pixels>,
    animating: bool,
    hitbox: Hitbox,
}

/// The caret layer and wheel handler, an absolute full-size child after the editor.
pub fn caret_layer(
    editor: Entity<EditorState>,
    caret: SharedCaret,
    colour: Hsla,
) -> impl IntoElement {
    let paint_editor = editor.clone();
    let paint_caret = caret.clone();
    canvas(
        move |bounds, window, cx| {
            let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
            let style = caretless_style(cx);
            editor.update(cx, |e, _| e.set_editor_style(style));
            let state = editor.read(cx);
            let focused = state.focus_handle(cx).is_focused(window) && window.is_window_active();
            let scroll = state.scroll_offset();
            let line_height = state.line_height().unwrap_or(px(21.0));
            // Carets never cover the gutter (text scrolled sideways under it).
            let text_left = bounds.origin.x + state.text_origin_offset().unwrap_or_default();
            let origin = bounds.origin + scroll;
            // Carets in content coordinates, the active selection's first.
            let heads: Vec<Point<Pixels>> = if focused {
                state
                    .selections()
                    .into_iter()
                    .filter_map(|(range, reversed)| {
                        let head = if reversed { range.start } else { range.end };
                        state
                            .range_to_bounds(&(head..head))
                            .map(|b| b.origin - origin)
                    })
                    .collect()
            } else {
                Vec::new()
            };
            let now = Instant::now();
            let reduce = cx.reduce_motion();
            let mut c = caret.borrow_mut();
            if heads != c.target {
                // The glide starts from wherever the primary caret is drawn now.
                let from = primary_at(&c, now);
                let moved = heads.first().is_some_and(|to| Some(*to) != from);
                c.glide = match from {
                    Some(from) if moved && !reduce => Some((from, now)),
                    _ => None,
                };
                c.target = heads;
                c.changed = Some(now);
            }
            if c.glide.is_some_and(|(_, started)| now - started >= GLIDE) {
                c.glide = None;
            }
            let since = c.changed.map_or(Duration::ZERO, |t| now - t);
            let opacity = if reduce { 1.0 } else { blink_opacity(since) };
            let blink = if reduce || c.target.is_empty() {
                BlinkNext::Never
            } else {
                blink_next(since)
            };
            // Through a hold, sleep until it ends rather than drawing every frame.
            if let BlinkNext::After(wait) = blink {
                let at = now + wait;
                // A pending wake-up that has passed, or comes later than needed, is replaced
                // (dropping its task cancels it).
                if c.wake
                    .as_ref()
                    .is_none_or(|(when, _)| *when <= now || *when > at)
                {
                    let task = window.spawn(cx, async move |cx| {
                        cx.background_executor().timer(wait).await;
                        let _ = cx.update(|window, _| window.refresh());
                    });
                    c.wake = Some((at, task));
                }
            }
            let primary = primary_at(&c, now);
            let carets = c
                .target
                .iter()
                .enumerate()
                .map(|(i, at)| {
                    let at = if i == 0 { primary.unwrap_or(*at) } else { *at };
                    Bounds::new(at + origin, size(px(CARET_WIDTH), line_height))
                })
                .collect();
            let clip =
                Bounds::from_corners(point(text_left, bounds.origin.y), bounds.bottom_right());
            Prepaint {
                carets,
                opacity,
                clip,
                animating: c.glide.is_some() || blink == BlinkNext::Frame || c.scroll.is_some(),
                hitbox,
            }
        },
        move |bounds, p, window, cx| {
            let scale = window.scale_factor();
            window.with_content_mask(Some(ContentMask { bounds: p.clip }), |window| {
                for caret in &p.carets {
                    // Crisp on the device grid, as the editor's own caret.
                    let x = (caret.origin.x * scale).round() / scale;
                    let bounds = Bounds::new(point(x, caret.origin.y), caret.size);
                    window.paint_quad(fill(bounds, colour.opacity(p.opacity)));
                }
            });
            if p.animating {
                window.request_animation_frame();
            }
            let editor = paint_editor.clone();
            let caret = paint_caret.clone();
            let hitbox = p.hitbox.clone();
            // ED-17 smooth scrolling: a wheel step (line delta) eases over 125 ms. Captured before
            // the editor's own handler, which then never sees it.
            window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                if phase != DispatchPhase::Capture
                    || !hitbox.is_hovered(window)
                    || cx.reduce_motion()
                {
                    return;
                }
                let ScrollDelta::Lines(lines) = event.delta else {
                    return;
                };
                if lines.y.abs() < lines.x.abs() || lines.y == 0.0 {
                    return;
                }
                let state = editor.read(cx);
                let line_height = state.line_height().unwrap_or(px(21.0));
                let dy = f64::from(f32::from(event.delta.pixel_delta(line_height).y));
                let current = state.scroll_y_f64();
                let lowest = -(state.content_height_f64()
                    - f64::from(f32::from(bounds.size.height)))
                .max(0.0);
                if lowest == 0.0 {
                    return; // Nothing to scroll: leave the wheel to what is around.
                }
                let mut c = caret.borrow_mut();
                // Steps during an animation add up from where it was heading.
                let base = c.scroll.map_or(current, |(_, to, _)| to);
                let to = (base + dy).clamp(lowest, 0.0);
                c.scroll = Some((current, to, Instant::now()));
                c.scroll_steps = 0;
                drop(c);
                cx.stop_propagation();
                window.refresh();
            });
            // Advance the wheel animation.
            let step = {
                let mut c = paint_caret.borrow_mut();
                let c = &mut *c;
                c.scroll.map(|(from, to, started)| {
                    c.scroll_steps += 1;
                    let t = (Instant::now() - started).as_secs_f32() / SCROLL.as_secs_f32();
                    if t >= 1.0 {
                        c.scroll = None;
                    }
                    from + (to - from) * f64::from(ease_out_cubic(t))
                })
            };
            if let Some(y) = step {
                let editor = paint_editor.clone();
                window.request_animation_frame();
                window.defer(cx, move |_, cx| {
                    editor.update(cx, |e, cx| {
                        let now = e.scroll_y_f64();
                        e.scroll_by_y_f64(y - now, cx);
                    });
                });
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::{blink_next, blink_opacity, ease_out_cubic, glide, BlinkNext, Duration};
    use gpui_kit::{point, px};

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn the_caret_is_solid_after_a_change_then_fades_smoothly() {
        assert_eq!(blink_opacity(ms(0)), 1.0);
        assert_eq!(blink_opacity(ms(499)), 1.0);
        assert_eq!(blink_opacity(ms(500 + 50)), 1.0, "first 20%");
        let mid = blink_opacity(ms(500 + 200));
        assert!(mid > 0.0 && mid < 1.0, "fading: {mid}");
        assert_eq!(blink_opacity(ms(500 + 400)), 0.0, "after 60%");
        // The next half runs backwards: hidden, then fading in.
        assert_eq!(blink_opacity(ms(1000 + 50)), 0.0);
        assert_eq!(blink_opacity(ms(1000 + 450)), 1.0);
        // After twenty alternations it stays visible.
        assert_eq!(blink_opacity(ms(500 + 20 * 500 + 300)), 1.0);
    }

    #[test]
    fn frames_are_drawn_only_while_the_caret_fades() {
        // Holds to the millisecond.
        let next = |t| match blink_next(t) {
            BlinkNext::After(d) => {
                BlinkNext::After(ms(d.as_secs_f64().mul_add(1000.0, 0.5) as u64))
            }
            other => other,
        };
        assert_eq!(next(ms(100)), BlinkNext::After(ms(400)));
        assert_eq!(next(ms(500 + 50)), BlinkNext::After(ms(50)));
        assert_eq!(next(ms(500 + 200)), BlinkNext::Frame);
        assert_eq!(next(ms(500 + 400)), BlinkNext::After(ms(100)));
        // The second half fades back in between 40% and 80%.
        assert_eq!(next(ms(1000 + 100)), BlinkNext::After(ms(100)));
        assert_eq!(next(ms(1000 + 300)), BlinkNext::Frame);
        assert_eq!(next(ms(500 + 20 * 500)), BlinkNext::Never);
        // Opacity agrees: constant in each hold.
        assert_eq!(blink_opacity(ms(1000 + 100)), 0.0);
        assert_eq!(blink_opacity(ms(1000 + 450)), 1.0);
    }

    #[test]
    fn the_primary_caret_glides_for_80_ms() {
        let (a, b) = (point(px(0.0), px(0.0)), point(px(100.0), px(21.0)));
        assert_eq!(glide(a, b, ms(0)), a);
        let mid = glide(a, b, ms(40));
        assert!(mid.x > px(0.0) && mid.x < px(100.0));
        assert_eq!(glide(a, b, ms(80)), b);
        assert_eq!(glide(a, b, ms(500)), b);
    }

    #[test]
    fn wheel_scrolling_eases_out() {
        assert_eq!(ease_out_cubic(0.0), 0.0);
        assert!(ease_out_cubic(0.5) > 0.5);
        assert_eq!(ease_out_cubic(1.0), 1.0);
        assert_eq!(ease_out_cubic(2.0), 1.0);
    }
}
