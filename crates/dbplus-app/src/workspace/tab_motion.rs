//! Tab drag motion (AN-24, port of dnd-kit's sortable tabs in `TabBar.tsx`): the dragged tab
//! follows the pointer along the strip at 0.82 opacity, the tabs it passes slide aside over
//! 250 ms (ease), and on release it settles into its new slot.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::ui::easing;
use crate::ui::transition::Transition;

const SLIDE: Duration = Duration::from_millis(250);

/// A tab's place in the strip, in window pixels along x.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slot {
    pub left: f32,
    pub width: f32,
}

impl Slot {
    fn centre(self) -> f32 {
        self.left + self.width / 2.0
    }
}

/// The slot the dragged tab is over: the one containing its centre, else the nearest.
pub fn target_index(slots: &[Slot], from: usize, dx: f32) -> usize {
    let Some(dragged) = slots.get(from) else {
        return from;
    };
    let centre = dragged.centre() + dx;
    slots
        .iter()
        .enumerate()
        .min_by(|(_, a), (_, b)| {
            let distance = |s: &Slot| {
                if centre < s.left {
                    s.left - centre
                } else if centre > s.left + s.width {
                    centre - s.left - s.width
                } else {
                    0.0
                }
            };
            distance(a).total_cmp(&distance(b))
        })
        .map_or(from, |(i, _)| i)
}

/// How far tab `i` moves aside while the tab from `from` is held over `over`; `step` is the
/// dragged tab's width plus the gap between tabs.
pub fn neighbour_shift(i: usize, from: usize, over: usize, step: f32) -> f32 {
    if from < over && i > from && i <= over {
        -step
    } else if over < from && i >= over && i < from {
        step
    } else {
        0.0
    }
}

struct Active {
    from: usize,
    over: usize,
    /// Pointer x within the dragged tab when it was pressed.
    grab: f32,
    pointer: f32,
    /// Where the tabs sat when the drag started.
    slots: Vec<Slot>,
}

/// Drag state of the strip, kept by the workspace window.
#[derive(Default)]
pub struct TabMotion {
    active: Option<Active>,
    /// Animated x offsets by tab id.
    shifts: HashMap<String, Transition>,
}

impl TabMotion {
    pub fn is_dragging(&self) -> bool {
        self.active.is_some()
    }

    pub fn dragged(&self) -> Option<usize> {
        self.active.as_ref().map(|a| a.from)
    }

    pub fn over(&self) -> Option<usize> {
        self.active.as_ref().map(|a| a.over)
    }

    /// The pointer moved during a drag of the tab at `from`, pressed `grab` px from its left.
    /// `drawn` are the tab boxes as last drawn, offsets included.
    pub fn drag_to(
        &mut self,
        ids: &[String],
        drawn: &[Slot],
        from: usize,
        grab: f32,
        pointer: f32,
        now: Instant,
    ) {
        if self.active.is_none() {
            // Natural places: what was drawn, minus any slide still running.
            let slots = drawn
                .iter()
                .zip(ids)
                .map(|(slot, id)| Slot {
                    left: slot.left - self.offset_of(id, now),
                    width: slot.width,
                })
                .collect();
            self.active = Some(Active {
                from,
                over: from,
                grab,
                pointer,
                slots,
            });
        }
        let Some(active) = self.active.as_mut() else {
            return;
        };
        active.pointer = pointer;
        let Some(dragged) = active.slots.get(active.from).copied() else {
            return;
        };
        let dx = pointer - dragged.left - active.grab;
        let over = target_index(&active.slots, active.from, dx);
        if over != active.over {
            active.over = over;
            let step = dragged.width + gap(&active.slots);
            for (i, id) in ids.iter().enumerate() {
                if i == active.from {
                    continue;
                }
                let target = neighbour_shift(i, active.from, over, step);
                self.shifts
                    .entry(id.clone())
                    .or_insert_with(|| Transition::new(SLIDE, easing::ease, 0.0))
                    .set_target(target, now);
            }
        }
    }

    /// Ends the drag. Returns the move to make (`from`, `to`) if the tab changed place; `ids`
    /// are the tab ids before the move. The dragged tab then glides from where it was dropped
    /// into its new slot; the others are already where they belong.
    pub fn finish(&mut self, ids: &[String], now: Instant) -> Option<(usize, usize)> {
        let active = self.active.take()?;
        let dragged = active.slots.get(active.from).copied()?;
        let drawn_left = active.pointer - active.grab;
        let new_left = if active.over <= active.from {
            active
                .slots
                .get(active.over)
                .map_or(dragged.left, |s| s.left)
        } else {
            active
                .slots
                .get(active.over)
                .map_or(dragged.left, |s| s.left + s.width - dragged.width)
        };
        self.shifts.clear();
        if let Some(id) = ids.get(active.from) {
            let mut glide = Transition::new(SLIDE, easing::ease, drawn_left - new_left);
            glide.set_target(0.0, now);
            self.shifts.insert(id.clone(), glide);
        }
        (active.over != active.from).then_some((active.from, active.over))
    }

    /// The x offset to draw tab `index` (id `id`) at.
    pub fn offset(&self, index: usize, id: &str, now: Instant) -> f32 {
        match &self.active {
            Some(active) if active.from == index => {
                let left = active.slots.get(index).map_or(0.0, |s| s.left);
                active.pointer - active.grab - left
            }
            _ => self.offset_of(id, now),
        }
    }

    fn offset_of(&self, id: &str, now: Instant) -> f32 {
        self.shifts.get(id).map_or(0.0, |t| t.level(now))
    }

    pub fn is_animating(&self, now: Instant) -> bool {
        self.active.is_some() || self.shifts.values().any(|t| t.is_animating(now))
    }
}

fn gap(slots: &[Slot]) -> f32 {
    match slots {
        [a, b, ..] => (b.left - a.left - a.width).max(0.0),
        _ => 0.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strip() -> Vec<Slot> {
        // Three 100 px tabs, 2 px apart.
        (0..3)
            .map(|i| Slot {
                left: i as f32 * 102.0,
                width: 100.0,
            })
            .collect()
    }

    #[test]
    fn the_target_is_the_slot_under_the_dragged_tabs_centre() {
        let slots = strip();
        assert_eq!(target_index(&slots, 0, 10.0), 0);
        assert_eq!(target_index(&slots, 0, 60.0), 1);
        assert_eq!(target_index(&slots, 0, 500.0), 2);
        assert_eq!(target_index(&slots, 2, -500.0), 0);
    }

    #[test]
    fn passed_tabs_move_aside_by_the_dragged_width_plus_gap() {
        assert_eq!(neighbour_shift(1, 0, 2, 102.0), -102.0);
        assert_eq!(neighbour_shift(2, 0, 2, 102.0), -102.0);
        assert_eq!(neighbour_shift(0, 2, 0, 102.0), 102.0);
        assert_eq!(neighbour_shift(2, 2, 0, 102.0), 0.0);
        assert_eq!(neighbour_shift(1, 0, 0, 102.0), 0.0);
    }

    #[test]
    fn a_drag_slides_neighbours_then_reports_the_move_and_glides_into_place() {
        let ids: Vec<String> = ["a", "b", "c"].map(String::from).to_vec();
        let mut motion = TabMotion::default();
        let drawn = strip();
        let start = Instant::now();
        // Pressed 20 px into tab a, dragged 110 px right (centre over b), then 210 px (over c).
        motion.drag_to(&ids, &drawn, 0, 20.0, 20.0, start);
        motion.drag_to(&ids, &drawn, 0, 20.0, 130.0, start);
        assert_eq!(motion.over(), Some(1));
        motion.drag_to(&ids, &drawn, 0, 20.0, 230.0, start);
        assert_eq!(motion.over(), Some(2));
        assert_eq!(motion.offset(0, "a", start), 210.0, "follows the pointer");
        let done = start + Duration::from_millis(300);
        assert_eq!(motion.offset(1, "b", done), -102.0);
        assert_eq!(motion.offset(2, "c", done), -102.0);
        let mid = start + Duration::from_millis(100);
        let partial = motion.offset(2, "c", mid);
        assert!(partial < 0.0 && partial > -102.0, "slides: {partial}");

        assert_eq!(motion.finish(&ids, done), Some((0, 2)));
        assert!(!motion.is_dragging());
        // Dropped at x 210, new slot at 204: glides the last 6 px.
        assert_eq!(motion.offset(2, "a", done), 6.0);
        assert_eq!(
            motion.offset(2, "a", done + Duration::from_millis(300)),
            0.0
        );
        assert_eq!(motion.offset(0, "b", done), 0.0);
    }

    #[test]
    fn dropping_in_place_is_not_a_move() {
        let ids: Vec<String> = ["a", "b"].map(String::from).to_vec();
        let mut motion = TabMotion::default();
        let drawn = strip()[..2].to_vec();
        let now = Instant::now();
        motion.drag_to(&ids, &drawn, 1, 10.0, 110.0, now);
        motion.drag_to(&ids, &drawn, 1, 10.0, 125.0, now);
        assert_eq!(motion.finish(&ids, now), None);
    }
}
