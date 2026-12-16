//! The workspace's centred modals (save query, relaxed limits, duplicate table, database manager,
//! change errors): at most one of each kind, drawn over a dimmed backdrop in the order they opened.
//! The workspace subscribes to each modal's own events and closes it with [`ModalLayer::close`].

use std::any::{Any, TypeId};

use gpui_kit::*;

struct Open {
    kind: TypeId,
    view: AnyView,
    /// The `Entity<V>` itself, so [`ModalLayer::get`] can hand out a typed reference.
    entity: Box<dyn Any>,
}

#[derive(Default)]
pub struct ModalLayer {
    open: Vec<Open>,
}

impl ModalLayer {
    /// Shows `modal` on top, replacing an open modal of the same kind.
    pub fn show<V: Render>(&mut self, modal: Entity<V>) {
        self.close::<V>();
        self.open.push(Open {
            kind: TypeId::of::<V>(),
            view: modal.clone().into(),
            entity: Box::new(modal),
        });
    }

    /// Closes the modal of kind `V`; returns whether one was open.
    pub fn close<V: 'static>(&mut self) -> bool {
        let before = self.open.len();
        self.open.retain(|m| m.kind != TypeId::of::<V>());
        self.open.len() != before
    }

    pub fn get<V: 'static>(&self) -> Option<&Entity<V>> {
        self.open
            .iter()
            .find(|m| m.kind == TypeId::of::<V>())
            .and_then(|m| m.entity.downcast_ref())
    }

    pub fn is_open<V: 'static>(&self) -> bool {
        self.get::<V>().is_some()
    }

    /// The open modals, oldest first, each centred on its own backdrop.
    pub fn render(&self) -> impl Iterator<Item = AnyElement> + '_ {
        self.open
            .iter()
            .map(|m| modal_backdrop(m.view.clone()).into_any_element())
    }
}

/// A dimmed full-window layer centring `child`.
pub fn modal_backdrop(child: impl IntoElement) -> impl IntoElement {
    div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(gpui_kit::black().opacity(0.5))
        .occlude()
        .child(child)
}
