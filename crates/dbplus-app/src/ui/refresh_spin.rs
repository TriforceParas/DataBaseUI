//! Spin state of the refresh icon (port of `RefreshIcon.tsx`). One turn is 0.75 s with
//! `cubic-bezier(0.45, 0, 0.25, 1)`, anticlockwise. It always finishes the turn it is on, so a fast
//! refresh still shows a full rotation and never stops at an odd angle.

use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use super::easing::bezier;

pub const TURN: Duration = Duration::from_millis(750);

#[derive(Clone, Copy, Debug, Default)]
pub struct RefreshSpin {
    /// When the current run of turns began; `None` at rest.
    started: Option<Instant>,
    /// Absolute turn count at which a finished refresh comes to rest.
    stop_at: Option<f32>,
}

impl RefreshSpin {
    fn turns(&self, now: Instant) -> f32 {
        self.started.map_or(0.0, |s| {
            now.saturating_duration_since(s).as_secs_f32() / TURN.as_secs_f32()
        })
    }

    /// Tells the icon whether a refresh is running.
    pub fn set_spinning(&mut self, spinning: bool, now: Instant) {
        if spinning {
            self.stop_at = None;
            if self.started.is_none() {
                self.started = Some(now);
            }
        } else if self.started.is_some() && self.stop_at.is_none() {
            // Finish the turn in progress (at least one whole turn).
            self.stop_at = Some(self.turns(now).ceil().max(1.0));
        }
    }

    /// Rotation in radians (negative is anticlockwise). Call once per frame.
    pub fn angle(&mut self, now: Instant) -> f32 {
        let turns = self.turns(now);
        if self.stop_at.is_some_and(|end| turns >= end) {
            self.started = None;
            self.stop_at = None;
            return 0.0;
        }
        if self.started.is_none() {
            return 0.0;
        }
        -TAU * bezier(0.45, 0.0, 0.25, 1.0, turns.fract())
    }

    /// Needs animation frames while turning.
    pub fn is_animating(&self) -> bool {
        self.started.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(base: Instant, ms: u64) -> Instant {
        base + Duration::from_millis(ms)
    }

    #[test]
    fn rests_at_zero_until_a_refresh_starts() {
        let t0 = Instant::now();
        let mut spin = RefreshSpin::default();
        assert_eq!(spin.angle(t0), 0.0);
        assert!(!spin.is_animating());
    }

    #[test]
    fn a_very_fast_refresh_still_completes_one_full_turn() {
        let t0 = Instant::now();
        let mut spin = RefreshSpin::default();
        spin.set_spinning(true, t0);
        spin.set_spinning(false, at(t0, 50));
        assert!(spin.is_animating());
        assert!(spin.angle(at(t0, 400)) < 0.0, "still turning");
        assert_eq!(
            spin.angle(at(t0, 760)),
            0.0,
            "rests exactly at the end of the turn"
        );
        assert!(!spin.is_animating());
    }

    #[test]
    fn it_finishes_the_turn_it_is_on_not_the_next_one() {
        let t0 = Instant::now();
        let mut spin = RefreshSpin::default();
        spin.set_spinning(true, t0);
        spin.set_spinning(false, at(t0, 1_000)); // 1.33 turns in
        assert!(spin.angle(at(t0, 1_400)).abs() > 0.0);
        assert_eq!(spin.angle(at(t0, 1_500)), 0.0, "stops at turn 2 (1500 ms)");
    }

    #[test]
    fn restarting_before_the_turn_ends_cancels_the_stop() {
        let t0 = Instant::now();
        let mut spin = RefreshSpin::default();
        spin.set_spinning(true, t0);
        spin.set_spinning(false, at(t0, 100));
        spin.set_spinning(true, at(t0, 200));
        assert!(
            spin.angle(at(t0, 900)).abs() > 0.0,
            "keeps turning past the first boundary"
        );
    }

    #[test]
    fn a_turn_is_anticlockwise_and_stays_within_one_revolution() {
        let t0 = Instant::now();
        let mut spin = RefreshSpin::default();
        spin.set_spinning(true, t0);
        for ms in (10..740).step_by(10) {
            let angle = spin.angle(at(t0, ms));
            assert!((-TAU..=0.0).contains(&angle), "{ms}: {angle}");
        }
    }
}
