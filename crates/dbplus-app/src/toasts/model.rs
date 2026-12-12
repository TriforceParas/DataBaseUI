//! Toast lifecycle (port of `useToast.ts` and the timing in `Toast.tsx`), free of GPUI.
//!
//! A toast slides in over 300 ms, stays until 3 s after it appeared, then slides out over 300 ms
//! and is removed. Clicking it (or its close button) starts the exit early.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::ui::easing;

pub const SHOW_FOR: Duration = Duration::from_secs(3);
pub const TRANSITION: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ToastKind {
    #[default]
    Success,
    Error,
    Info,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToastSpec {
    pub title: String,
    pub message: String,
    /// When set, clicking the toast reveals this file in the system file manager.
    pub file_path: Option<PathBuf>,
    pub kind: ToastKind,
}

impl ToastSpec {
    pub fn new(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
            file_path: None,
            kind: ToastKind::Success,
        }
    }

    pub fn error(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            kind: ToastKind::Error,
            ..Self::new(title, message)
        }
    }

    pub fn info(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            kind: ToastKind::Info,
            ..Self::new(title, message)
        }
    }

    pub fn file(mut self, path: impl Into<PathBuf>) -> Self {
        self.file_path = Some(path.into());
        self
    }
}

#[derive(Clone, Debug)]
pub struct Toast {
    pub id: u64,
    pub spec: ToastSpec,
    created: Instant,
    exit: Option<Exit>,
}

#[derive(Clone, Copy, Debug)]
struct Exit {
    since: Instant,
    /// How far in the toast was when the exit began (1.0 when it had fully arrived).
    from_level: f32,
}

/// How a toast is drawn: `level` 1.0 is fully shown, 0.0 is hidden above its slot. Opacity follows
/// `level` and the toast is offset up by `(1 - level)` of its own height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Presentation {
    pub level: f32,
}

impl Toast {
    fn enter_level(&self, now: Instant) -> f32 {
        let t =
            now.saturating_duration_since(self.created).as_secs_f32() / TRANSITION.as_secs_f32();
        easing::ease(t)
    }

    pub fn presentation(&self, now: Instant) -> Presentation {
        let level = match self.exit {
            None => self.enter_level(now),
            Some(exit) => {
                let t = now.saturating_duration_since(exit.since).as_secs_f32()
                    / TRANSITION.as_secs_f32();
                exit.from_level * (1.0 - easing::ease(t))
            }
        };
        Presentation {
            level: level.clamp(0.0, 1.0),
        }
    }

    pub fn is_exiting(&self) -> bool {
        self.exit.is_some()
    }

    /// Still moving (entering or leaving), so the window needs animation frames.
    pub fn is_animating(&self, now: Instant) -> bool {
        match self.exit {
            Some(_) => true,
            None => now.saturating_duration_since(self.created) < TRANSITION,
        }
    }
}

#[derive(Default)]
pub struct ToastQueue {
    toasts: Vec<Toast>,
    next_id: u64,
}

impl ToastQueue {
    pub fn push(&mut self, spec: ToastSpec, now: Instant) -> u64 {
        self.next_id += 1;
        let id = self.next_id;
        self.toasts.push(Toast {
            id,
            spec,
            created: now,
            exit: None,
        });
        id
    }

    /// Starts the exit of toast `id` (auto-dismiss timer, click, or close button). Repeats are ignored.
    pub fn dismiss(&mut self, id: u64, now: Instant) {
        let Some(toast) = self.toasts.iter().position(|t| t.id == id) else {
            return;
        };
        if self.toasts[toast].exit.is_some() {
            return;
        }
        let from_level = self.toasts[toast].enter_level(now).min(1.0);
        self.toasts[toast].exit = Some(Exit {
            since: now,
            from_level,
        });
    }

    /// Drops toasts whose exit has finished. Returns whether anything was removed.
    pub fn prune(&mut self, now: Instant) -> bool {
        let before = self.toasts.len();
        self.toasts.retain(|toast| match toast.exit {
            Some(exit) => now.saturating_duration_since(exit.since) < TRANSITION,
            None => true,
        });
        self.toasts.len() != before
    }

    pub fn toasts(&self) -> &[Toast] {
        &self.toasts
    }

    pub fn get(&self, id: u64) -> Option<&Toast> {
        self.toasts.iter().find(|toast| toast.id == id)
    }

    pub fn is_empty(&self) -> bool {
        self.toasts.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(base: Instant, ms: u64) -> Instant {
        base + Duration::from_millis(ms)
    }

    #[test]
    fn a_new_toast_starts_hidden_and_is_fully_shown_after_300ms() {
        let t0 = Instant::now();
        let mut queue = ToastQueue::default();
        let id = queue.push(ToastSpec::new("Saved", "Done"), t0);
        let toast = queue.get(id).unwrap();
        assert_eq!(toast.presentation(t0).level, 0.0);
        let mid = toast.presentation(at(t0, 150)).level;
        assert!(
            mid > 0.5 && mid < 1.0,
            "ease is past halfway at 150 ms, got {mid}"
        );
        assert_eq!(toast.presentation(at(t0, 300)).level, 1.0);
        assert_eq!(toast.presentation(at(t0, 2_000)).level, 1.0);
    }

    #[test]
    fn dismissing_slides_it_out_over_300ms_then_prune_removes_it() {
        let t0 = Instant::now();
        let mut queue = ToastQueue::default();
        let id = queue.push(ToastSpec::new("Saved", ""), t0);
        queue.dismiss(id, at(t0, 3_000));
        assert!(queue.get(id).unwrap().is_exiting());
        assert_eq!(
            queue.get(id).unwrap().presentation(at(t0, 3_000)).level,
            1.0
        );
        assert!(!queue.prune(at(t0, 3_200)), "still sliding out at 200 ms");
        assert_eq!(
            queue.get(id).unwrap().presentation(at(t0, 3_300)).level,
            0.0
        );
        assert!(queue.prune(at(t0, 3_300)));
        assert!(queue.is_empty());
    }

    #[test]
    fn dismissing_twice_does_not_restart_the_exit() {
        let t0 = Instant::now();
        let mut queue = ToastQueue::default();
        let id = queue.push(ToastSpec::new("a", ""), t0);
        queue.dismiss(id, at(t0, 1_000));
        queue.dismiss(id, at(t0, 1_200));
        assert!(
            queue.prune(at(t0, 1_300)),
            "the first dismiss still controls the timing"
        );
    }

    #[test]
    fn dismissing_during_the_entrance_leaves_from_where_it_is() {
        let t0 = Instant::now();
        let mut queue = ToastQueue::default();
        let id = queue.push(ToastSpec::new("a", ""), t0);
        let at_dismiss = queue.get(id).unwrap().presentation(at(t0, 100)).level;
        queue.dismiss(id, at(t0, 100));
        let just_after = queue.get(id).unwrap().presentation(at(t0, 100)).level;
        assert!(
            (just_after - at_dismiss).abs() < 1e-4,
            "no jump when reversing"
        );
        assert!(queue.get(id).unwrap().presentation(at(t0, 250)).level < just_after);
    }

    #[test]
    fn ids_are_unique_and_unknown_ids_are_ignored() {
        let t0 = Instant::now();
        let mut queue = ToastQueue::default();
        let a = queue.push(ToastSpec::new("a", ""), t0);
        let b = queue.push(ToastSpec::new("b", ""), t0);
        assert_ne!(a, b);
        queue.dismiss(999, t0);
        assert!(queue.toasts().iter().all(|t| !t.is_exiting()));
        assert_eq!(queue.toasts().len(), 2);
    }

    #[test]
    fn it_only_needs_animation_frames_while_moving() {
        let t0 = Instant::now();
        let mut queue = ToastQueue::default();
        let id = queue.push(ToastSpec::new("a", ""), t0);
        assert!(queue.get(id).unwrap().is_animating(at(t0, 100)));
        assert!(!queue.get(id).unwrap().is_animating(at(t0, 1_000)));
        queue.dismiss(id, at(t0, 3_000));
        assert!(queue.get(id).unwrap().is_animating(at(t0, 3_100)));
    }

    #[test]
    fn builders_set_kind_and_file() {
        assert_eq!(ToastSpec::new("a", "b").kind, ToastKind::Success);
        assert_eq!(ToastSpec::error("a", "b").kind, ToastKind::Error);
        assert_eq!(ToastSpec::info("a", "b").kind, ToastKind::Info);
        assert_eq!(
            ToastSpec::new("a", "b")
                .file("/tmp/x.png")
                .file_path
                .as_deref(),
            Some(std::path::Path::new("/tmp/x.png"))
        );
    }
}
