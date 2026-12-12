//! Finds the one instance of a view that belongs to a window (dialog host, toast host, close
//! confirmation), so any code holding a `&Window` can reach it.

use std::collections::HashMap;

use gpui_kit::WeakEntity;
use gpui_kit::{App, Context, Entity, Global, Window, WindowId};

struct Registry<T: 'static>(HashMap<WindowId, WeakEntity<T>>);

impl<T: 'static> Global for Registry<T> {}

/// Registers the view being created as the `T` of `window`, and forgets it when it is released.
pub fn register<T: 'static>(window: &Window, cx: &mut Context<T>) {
    let window_id = window.window_handle().window_id();
    let weak = cx.entity().downgrade();
    if !cx.has_global::<Registry<T>>() {
        cx.set_global(Registry::<T>(HashMap::new()));
    }
    cx.global_mut::<Registry<T>>().0.insert(window_id, weak);
    cx.on_release(move |_, cx| {
        if cx.has_global::<Registry<T>>() {
            cx.global_mut::<Registry<T>>().0.remove(&window_id);
        }
    })
    .detach();
}

/// The `T` registered for `window`, if it is still alive.
pub fn lookup<T: 'static>(window: &Window, cx: &App) -> Option<Entity<T>> {
    let id = window.window_handle().window_id();
    cx.try_global::<Registry<T>>()?.0.get(&id)?.upgrade()
}
