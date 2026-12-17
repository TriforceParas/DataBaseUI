//! A CSS-style `transition`: when the target changes, move from the current value to the new one
//! over a fixed duration, so reversing mid-way does not jump.

use std::time::{Duration, Instant};

use super::easing;

#[derive(Clone, Copy, Debug)]
pub struct Transition {
    duration: Duration,
    ease: fn(f32) -> f32,
    from: f32,
    to: f32,
    started: Option<Instant>,
}

impl Transition {
    /// Rests at `value` (0.0 or 1.0 for a hover fade).
    pub fn new(duration: Duration, ease: fn(f32) -> f32, value: f32) -> Self {
        Self {
            duration,
            ease,
            from: value,
            to: value,
            started: None,
        }
    }

    /// An 80 ms `ease-out` fade, the hover transition of the window controls.
    pub fn quick(value: f32) -> Self {
        Self::new(Duration::from_millis(80), easing::ease_out, value)
    }

    pub fn level(&self, now: Instant) -> f32 {
        let Some(started) = self.started else {
            return self.to;
        };
        if self.duration.is_zero() {
            return self.to;
        }
        let t = now.saturating_duration_since(started).as_secs_f32() / self.duration.as_secs_f32();
        if t >= 1.0 {
            return self.to;
        }
        self.from + (self.to - self.from) * (self.ease)(t)
    }

    pub fn is_animating(&self, now: Instant) -> bool {
        self.started
            .is_some_and(|started| now.saturating_duration_since(started) < self.duration)
    }

    /// Heads for `target`, starting from wherever it is now. Repeating the same target is a no-op.
    pub fn set_target(&mut self, target: f32, now: Instant) {
        if (target - self.to).abs() < f32::EPSILON {
            return;
        }
        self.from = self.level(now);
        self.to = target;
        self.started = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(base: Instant, ms: u64) -> Instant {
        base + Duration::from_millis(ms)
    }

    #[test]
    fn rests_until_told_otherwise() {
        let t0 = Instant::now();
        let transition = Transition::quick(0.0);
        assert_eq!(transition.level(at(t0, 500)), 0.0);
        assert!(!transition.is_animating(t0));
    }

    #[test]
    fn fades_in_over_80ms() {
        let t0 = Instant::now();
        let mut transition = Transition::quick(0.0);
        transition.set_target(1.0, t0);
        assert!(transition.is_animating(at(t0, 40)));
        let mid = transition.level(at(t0, 40));
        assert!(
            mid > 0.5 && mid < 1.0,
            "ease-out is past halfway at half time, got {mid}"
        );
        assert_eq!(transition.level(at(t0, 80)), 1.0);
        assert!(!transition.is_animating(at(t0, 80)));
    }

    #[test]
    fn reversing_mid_way_starts_from_the_current_value() {
        let t0 = Instant::now();
        let mut transition = Transition::quick(0.0);
        transition.set_target(1.0, t0);
        let before = transition.level(at(t0, 30));
        transition.set_target(0.0, at(t0, 30));
        assert!(
            (transition.level(at(t0, 30)) - before).abs() < 1e-5,
            "no jump"
        );
        assert!(transition.level(at(t0, 60)) < before);
        assert_eq!(transition.level(at(t0, 200)), 0.0);
    }

    #[test]
    fn repeating_a_target_does_not_restart_it() {
        let t0 = Instant::now();
        let mut transition = Transition::quick(0.0);
        transition.set_target(1.0, t0);
        transition.set_target(1.0, at(t0, 50));
        assert_eq!(
            transition.level(at(t0, 80)),
            1.0,
            "still finishes on the first schedule"
        );
    }
}
