//! The workspace's centred modals (save query, relaxed limits, duplicate table, database manager,
//! change errors): at most one of each kind, drawn over a dimmed backdrop in the order they opened.
//! The workspace subscribes to each modal's own events and closes it with [`ModalLayer::close`].
//! Opening fades the modal in as it rises into place; a closed modal stays drawn while it fades
//! out, but no longer counts as open.

use std::any::{Any, TypeId};

use gpui_kit::*;

use crate::ui::presence::{self, Presence};

struct Open {
    kind: TypeId,
    view: AnyView,
    /// The `Entity<V>` itself, so [`ModalLayer::get`] can hand out a typed reference.
    entity: Box<dyn Any>,
    presence: Presence,
}

#[derive(Default)]
pub struct ModalLayer {
    open: Vec<Open>,
}

impl ModalLayer {
    /// Shows `modal` on top, replacing an open modal of the same kind.
    pub fn show<V: Render>(&mut self, modal: Entity<V>, cx: &App) {
        self.close::<V>(cx);
        let mut presence = Presence::new(presence::MODAL);
        presence.show(cx.background_executor().now(), cx.reduce_motion());
        self.open.push(Open {
            kind: TypeId::of::<V>(),
            view: modal.clone().into(),
            entity: Box::new(modal),
            presence,
        });
    }

    /// Closes the modal of kind `V` (it fades out); returns whether one was open.
    pub fn close<V: 'static>(&mut self, cx: &App) -> bool {
        let (now, reduce) = (cx.background_executor().now(), cx.reduce_motion());
        let mut closed = false;
        for modal in &mut self.open {
            if modal.kind == TypeId::of::<V>() && modal.presence.is_shown() {
                modal.presence.hide(now, reduce);
                closed = true;
            }
        }
        closed
    }

    pub fn get<V: 'static>(&self) -> Option<&Entity<V>> {
        self.open
            .iter()
            .find(|m| m.kind == TypeId::of::<V>() && m.presence.is_shown())
            .and_then(|m| m.entity.downcast_ref())
    }

    pub fn is_open<V: 'static>(&self) -> bool {
        self.get::<V>().is_some()
    }

    /// The modals on screen, oldest first, each centred on its own backdrop. Forgets the ones
    /// whose exit has finished.
    pub fn render(&mut self, window: &mut Window, cx: &App) -> Vec<AnyElement> {
        let now = cx.background_executor().now();
        self.open.retain(|m| m.presence.is_visible(now));
        self.open
            .iter()
            .map(|m| {
                m.presence.keep_animating(now, window);
                animated_backdrop(m.view.clone(), m.presence.level(now))
            })
            .collect()
    }
}

/// A dimmed full-window layer centring `child`.
pub fn modal_backdrop(child: impl IntoElement) -> impl IntoElement {
    animated_backdrop(child, 1.0)
}

/// [`modal_backdrop`] at an animation `level`: the dimming fades and the child rises into place.
pub fn animated_backdrop(child: impl IntoElement, level: f32) -> AnyElement {
    div()
        .absolute()
        .inset_0()
        .child(presence::backdrop_style(
            div()
                .absolute()
                .inset_0()
                .bg(gpui_kit::black().opacity(0.5)),
            level,
        ))
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .occlude()
                .child(presence::modal_style(div(), level).child(child)),
        )
        .into_any_element()
}
