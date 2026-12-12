//! The dialog queue (port of `dialogService.ts`), free of GPUI so it is unit-tested.
//!
//! Dialogs are shown one at a time. Each request owns a reply channel: confirming sends `true`,
//! cancelling (button, Escape, or closing the window) sends `false`. Alerts reply `false` only
//! when dismissed by Escape, which callers ignore.

use std::collections::VecDeque;

use tokio::sync::oneshot;

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct DialogOptions {
    pub title: String,
    pub message: String,
    pub confirm_label: Option<String>,
    pub cancel_label: Option<String>,
    /// Styles the confirm button as destructive and focuses Cancel first.
    pub danger: bool,
}

impl DialogOptions {
    pub fn new(title: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            message: message.into(),
            ..Default::default()
        }
    }

    pub fn confirm_label(mut self, label: impl Into<String>) -> Self {
        self.confirm_label = Some(label.into());
        self
    }

    pub fn cancel_label(mut self, label: impl Into<String>) -> Self {
        self.cancel_label = Some(label.into());
        self
    }

    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DialogKind {
    Alert,
    Confirm,
    /// The user must type exactly this text before the confirm button enables.
    Typed {
        expected: String,
    },
}

/// Which control takes focus when the dialog opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InitialFocus {
    Input,
    Cancel,
    Confirm,
}

pub struct Request {
    pub id: u64,
    pub kind: DialogKind,
    pub options: DialogOptions,
    reply: Option<oneshot::Sender<bool>>,
}

impl Request {
    pub fn confirm_label(&self) -> &str {
        match (&self.options.confirm_label, &self.kind) {
            (Some(label), _) => label,
            (None, DialogKind::Alert) => "OK",
            (None, DialogKind::Typed { .. }) => "Continue",
            (None, DialogKind::Confirm) => "Confirm",
        }
    }

    pub fn cancel_label(&self) -> &str {
        self.options.cancel_label.as_deref().unwrap_or("Cancel")
    }

    pub fn has_cancel_button(&self) -> bool {
        self.kind != DialogKind::Alert
    }

    /// Typed dialogs need an exact match; the others are always confirmable.
    pub fn can_confirm(&self, typed: &str) -> bool {
        match &self.kind {
            DialogKind::Typed { expected } => typed == expected,
            _ => true,
        }
    }

    pub fn initial_focus(&self) -> InitialFocus {
        match &self.kind {
            DialogKind::Typed { .. } => InitialFocus::Input,
            DialogKind::Confirm if self.options.danger => InitialFocus::Cancel,
            _ => InitialFocus::Confirm,
        }
    }
}

#[derive(Default)]
pub struct DialogQueue {
    queue: VecDeque<Request>,
    next_id: u64,
}

impl DialogQueue {
    /// Queues a dialog and returns the receiver that resolves when it is settled.
    pub fn push(&mut self, kind: DialogKind, options: DialogOptions) -> oneshot::Receiver<bool> {
        let (reply, receiver) = oneshot::channel();
        self.next_id += 1;
        self.queue.push_back(Request {
            id: self.next_id,
            kind,
            options,
            reply: Some(reply),
        });
        receiver
    }

    /// The dialog currently on screen.
    pub fn front(&self) -> Option<&Request> {
        self.queue.front()
    }

    /// Resolves and removes dialog `id`. A second call for the same id (a double click, or
    /// Enter and click together) does nothing, so a result is never delivered twice.
    pub fn settle(&mut self, id: u64, result: bool) -> bool {
        let Some(position) = self.queue.iter().position(|request| request.id == id) else {
            return false;
        };
        if let Some(mut request) = self.queue.remove(position) {
            if let Some(reply) = request.reply.take() {
                let _ = reply.send(result);
            }
        }
        true
    }

    /// Cancels everything still queued (the window is closing).
    pub fn cancel_all(&mut self) {
        while let Some(id) = self.queue.front().map(|request| request.id) {
            self.settle(id, false);
        }
    }

    pub fn len(&self) -> usize {
        self.queue.len()
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(expected: &str) -> DialogKind {
        DialogKind::Typed {
            expected: expected.to_string(),
        }
    }

    #[test]
    fn confirm_resolves_true_and_cancel_false() {
        let mut queue = DialogQueue::default();
        let mut first = queue.push(
            DialogKind::Confirm,
            DialogOptions::new("Delete key?", "Gone."),
        );
        let id = queue.front().unwrap().id;
        assert!(queue.settle(id, false));
        assert_eq!(first.try_recv(), Ok(false));

        let mut second = queue.push(
            DialogKind::Confirm,
            DialogOptions::new("Delete key?", "Gone."),
        );
        let id = queue.front().unwrap().id;
        queue.settle(id, true);
        assert_eq!(second.try_recv(), Ok(true));
        assert!(queue.is_empty());
    }

    #[test]
    fn dialogs_show_one_at_a_time_in_order() {
        let mut queue = DialogQueue::default();
        let _a = queue.push(DialogKind::Alert, DialogOptions::new("First", ""));
        let _b = queue.push(DialogKind::Alert, DialogOptions::new("Second", ""));
        assert_eq!(queue.front().unwrap().options.title, "First");
        let id = queue.front().unwrap().id;
        queue.settle(id, true);
        assert_eq!(queue.front().unwrap().options.title, "Second");
        assert_eq!(queue.len(), 1);
    }

    #[test]
    fn settling_twice_delivers_once() {
        let mut queue = DialogQueue::default();
        let mut receiver = queue.push(DialogKind::Confirm, DialogOptions::new("t", ""));
        let id = queue.front().unwrap().id;
        assert!(queue.settle(id, true));
        assert!(!queue.settle(id, false), "second settle is a no-op");
        assert_eq!(receiver.try_recv(), Ok(true));
    }

    #[test]
    fn settling_an_unknown_id_changes_nothing() {
        let mut queue = DialogQueue::default();
        let _r = queue.push(DialogKind::Alert, DialogOptions::new("t", ""));
        assert!(!queue.settle(999, true));
        assert_eq!(queue.len(), 1);
    }

    #[test]
    fn typed_confirmation_needs_the_exact_phrase() {
        let mut queue = DialogQueue::default();
        let _r = queue.push(
            typed("prod-db"),
            DialogOptions::new("Production", "Live data"),
        );
        let request = queue.front().unwrap();
        assert!(!request.can_confirm(""));
        assert!(!request.can_confirm("prod"));
        assert!(!request.can_confirm("Prod-db"), "case matters");
        assert!(!request.can_confirm("prod-db "), "so does whitespace");
        assert!(request.can_confirm("prod-db"));
    }

    #[test]
    fn non_typed_dialogs_are_always_confirmable() {
        let mut queue = DialogQueue::default();
        let _a = queue.push(DialogKind::Alert, DialogOptions::new("a", ""));
        let _b = queue.push(DialogKind::Confirm, DialogOptions::new("b", ""));
        assert!(queue.front().unwrap().can_confirm(""));
    }

    #[test]
    fn default_labels_follow_the_dialog_kind() {
        let mut queue = DialogQueue::default();
        let _a = queue.push(DialogKind::Alert, DialogOptions::new("a", ""));
        let _b = queue.push(DialogKind::Confirm, DialogOptions::new("b", ""));
        let _c = queue.push(typed("x"), DialogOptions::new("c", ""));
        let _d = queue.push(
            DialogKind::Confirm,
            DialogOptions::new("d", "")
                .confirm_label("Delete")
                .cancel_label("Keep"),
        );
        let labels: Vec<_> = queue
            .queue
            .iter()
            .map(|r| (r.confirm_label().to_string(), r.cancel_label().to_string()))
            .collect();
        assert_eq!(labels[0].0, "OK");
        assert_eq!(labels[1], ("Confirm".into(), "Cancel".into()));
        assert_eq!(labels[2].0, "Continue");
        assert_eq!(labels[3], ("Delete".into(), "Keep".into()));
        assert!(!queue.queue[0].has_cancel_button());
        assert!(queue.queue[1].has_cancel_button());
    }

    #[test]
    fn initial_focus_is_cancel_only_for_destructive_confirms() {
        let mut queue = DialogQueue::default();
        let _a = queue.push(DialogKind::Confirm, DialogOptions::new("a", "").danger());
        let _b = queue.push(DialogKind::Confirm, DialogOptions::new("b", ""));
        let _c = queue.push(DialogKind::Alert, DialogOptions::new("c", "").danger());
        let _d = queue.push(typed("x"), DialogOptions::new("d", "").danger());
        let focus: Vec<_> = queue.queue.iter().map(Request::initial_focus).collect();
        assert_eq!(
            focus,
            [
                InitialFocus::Cancel,
                InitialFocus::Confirm,
                InitialFocus::Confirm,
                InitialFocus::Input
            ]
        );
    }

    #[test]
    fn closing_the_window_cancels_everything_queued() {
        let mut queue = DialogQueue::default();
        let mut a = queue.push(DialogKind::Confirm, DialogOptions::new("a", ""));
        let mut b = queue.push(DialogKind::Confirm, DialogOptions::new("b", ""));
        queue.cancel_all();
        assert_eq!(a.try_recv(), Ok(false));
        assert_eq!(b.try_recv(), Ok(false));
        assert!(queue.is_empty());
    }
}
