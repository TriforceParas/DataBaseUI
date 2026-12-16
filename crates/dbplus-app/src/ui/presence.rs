//! Enter and exit animation for things that appear and disappear: modals and dropdowns.
//!
//! A [`Presence`] is a level from 0 (gone) to 1 (fully shown). Showing eases it in (`ease-out`),
//! hiding eases it out (`ease-in`); reversing midway continues from where it is. Whatever owns the
//! modal or menu keeps drawing it while [`Presence::is_visible`], so the exit can play after the
//! menu has logically closed. With reduced motion the level jumps straight to its target.
//!
//! [`Lingering`] does the same for a view held elsewhere as an `Option` (it keeps the last value
//! while the exit plays), and the `*_style` functions apply a level to an element.

use std::time::{Duration, Instant};

use gpui_kit::*;

use super::easing;

/// Enter and exit durations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Motion {
    pub enter: Duration,
    pub exit: Duration,
}

/// Modals: fade and rise in over 180 ms, out over 140 ms.
pub const MODAL: Motion = Motion {
    enter: Duration::from_millis(180),
    exit: Duration::from_millis(140),
};

/// Dropdowns and menus: slide and fade in over 150 ms, out over 110 ms.
pub const DROPDOWN: Motion = Motion {
    enter: Duration::from_millis(150),
    exit: Duration::from_millis(110),
};

/// How far (CSS px) a modal rises while it fades in.
const MODAL_RISE: f32 = 14.0;
/// How far (CSS px) a dropdown slides from its trigger while it fades in.
const DROP_SLIDE: f32 = 8.0;

#[derive(Clone, Copy, Debug)]
pub struct Presence {
    motion: Motion,
    from: f32,
    to: f32,
    started: Option<Instant>,
}

impl Presence {
    /// Hidden, at rest.
    pub fn new(motion: Motion) -> Self {
        Self {
            motion,
            from: 0.0,
            to: 0.0,
            started: None,
        }
    }

    pub fn show(&mut self, now: Instant, reduce_motion: bool) {
        self.go(1.0, now, reduce_motion);
    }

    pub fn hide(&mut self, now: Instant, reduce_motion: bool) {
        self.go(0.0, now, reduce_motion);
    }

    fn go(&mut self, target: f32, now: Instant, reduce_motion: bool) {
        if reduce_motion {
            *self = Self {
                from: target,
                to: target,
                started: None,
                ..*self
            };
            return;
        }
        if (target - self.to).abs() < f32::EPSILON {
            return;
        }
        self.from = self.level(now);
        self.to = target;
        self.started = Some(now);
    }

    fn duration(&self) -> Duration {
        if self.to > self.from {
            self.motion.enter
        } else {
            self.motion.exit
        }
    }

    /// 0 (gone) to 1 (shown) at `now`.
    pub fn level(&self, now: Instant) -> f32 {
        let Some(started) = self.started else {
            return self.to;
        };
        let duration = self.duration().as_secs_f32();
        let t = now.saturating_duration_since(started).as_secs_f32() / duration.max(f32::EPSILON);
        if t >= 1.0 {
            return self.to;
        }
        let eased = if self.to > self.from {
            easing::ease_out(t)
        } else {
            easing::ease_in(t)
        };
        self.from + (self.to - self.from) * eased
    }

    /// Whether it is heading to shown (it may still be fading in).
    pub fn is_shown(&self) -> bool {
        self.to > 0.5
    }

    /// Whether anything of it is on screen: shown, or still fading out.
    pub fn is_visible(&self, now: Instant) -> bool {
        self.is_shown() || self.level(now) > 0.0
    }

    pub fn is_animating(&self, now: Instant) -> bool {
        self.started
            .is_some_and(|started| now.saturating_duration_since(started) < self.duration())
    }

    /// Asks for the next frame while the animation runs.
    pub fn keep_animating(&self, now: Instant, window: &mut Window) {
        if self.is_animating(now) {
            window.request_animation_frame();
        }
    }
}

/// Keeps showing the last value of an `Option` while its exit animation plays.
pub struct Lingering<T> {
    last: Option<T>,
    presence: Presence,
}

impl<T: Clone + PartialEq> Lingering<T> {
    pub fn new(motion: Motion) -> Self {
        Self {
            last: None,
            presence: Presence::new(motion),
        }
    }

    /// Follows `current` (what the owner holds now) and returns what to draw with its level.
    /// A new value replaces the shown one at once; `None` fades the last one out.
    pub fn sync(&mut self, current: Option<&T>, window: &mut Window, cx: &App) -> Option<(T, f32)> {
        let now = cx.background_executor().now();
        let reduce = cx.reduce_motion();
        match current {
            Some(value) => {
                if self.last.as_ref() != Some(value) {
                    self.last = Some(value.clone());
                }
                self.presence.show(now, reduce);
            }
            None => self.presence.hide(now, reduce),
        }
        if !self.presence.is_visible(now) {
            self.last = None;
        }
        self.presence.keep_animating(now, window);
        let level = self.presence.level(now);
        self.last.clone().map(|value| (value, level))
    }
}

/// A modal's backdrop at `level`: it fades with the modal.
pub fn backdrop_style<E: Styled>(element: E, level: f32) -> E {
    element.opacity(level)
}

/// A modal's panel at `level`: fades in while rising into place, and sinks a little as it leaves.
pub fn modal_style<E: Styled>(element: E, level: f32) -> E {
    element
        .opacity(level)
        .mt(super::r(MODAL_RISE * (1.0 - level)))
}

/// How far (CSS px) a dropdown at `level` still is from its resting place, towards its trigger.
/// For panels that already have a margin from their trigger: subtract it from that margin.
pub fn drop_shift(level: f32) -> f32 {
    DROP_SLIDE * (1.0 - level)
}

/// A dropdown's panel at `level`: slides out of its trigger (down, or up for one that opens
/// `above`) while it fades in, and back towards it while it fades out.
pub fn drop_style<E: Styled>(element: E, level: f32, above: bool) -> E {
    let shift = super::r(DROP_SLIDE * (1.0 - level));
    let element = element.opacity(level);
    if above {
        element.mb(shift)
    } else {
        element.mt(-shift)
    }
}

#[cfg(test)]
mod tests {
    use super::{Presence, DROPDOWN, MODAL};
    use std::time::{Duration, Instant};

    fn at(base: Instant, ms: u64) -> Instant {
        base + Duration::from_millis(ms)
    }

    #[test]
    fn it_eases_in_then_out_and_is_gone_after_the_exit() {
        let t0 = Instant::now();
        let mut p = Presence::new(DROPDOWN);
        assert!(!p.is_visible(t0));
        p.show(t0, false);
        assert!(p.is_shown());
        let early = p.level(at(t0, 30));
        assert!(early > 0.0 && early < 1.0);
        assert_eq!(p.level(at(t0, 150)), 1.0);
        p.hide(at(t0, 200), false);
        assert!(!p.is_shown());
        assert!(p.is_visible(at(t0, 250)), "still fading out");
        assert!(!p.is_visible(at(t0, 310)), "gone after 110 ms");
    }

    #[test]
    fn reversing_midway_continues_from_where_it_is() {
        let t0 = Instant::now();
        let mut p = Presence::new(MODAL);
        p.show(t0, false);
        let mid = p.level(at(t0, 60));
        p.hide(at(t0, 60), false);
        assert!((p.level(at(t0, 60)) - mid).abs() < 1e-4);
    }

    #[test]
    fn reduced_motion_jumps() {
        let t0 = Instant::now();
        let mut p = Presence::new(MODAL);
        p.show(t0, true);
        assert_eq!(p.level(t0), 1.0);
        assert!(!p.is_animating(t0));
        p.hide(t0, true);
        assert!(!p.is_visible(t0));
    }
}
