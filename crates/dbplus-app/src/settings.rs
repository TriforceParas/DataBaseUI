//! The user's preferences (`settings.json`) as a GPUI global.
//!
//! Read with [`Settings::get`]; change with [`update_settings`], which saves the file and notifies
//! `cx.observe_global::<Settings>` observers. `app.rs` has the one observer that applies theme,
//! zoom and font changes, so a view only records the choice.

use std::path::PathBuf;

use dbplus_core::prefs::Prefs;
use gpui_kit::{App, BorrowAppContext as _, Global};

pub struct Settings {
    prefs: Prefs,
    path: PathBuf,
}

impl Global for Settings {}

impl Settings {
    pub fn new(prefs: Prefs, path: PathBuf) -> Self {
        Self { prefs, path }
    }

    pub fn get(cx: &App) -> &Prefs {
        &cx.global::<Settings>().prefs
    }

    /// `None` before startup has installed the globals (the startup-error window).
    pub fn try_get(cx: &App) -> Option<&Prefs> {
        cx.try_global::<Settings>().map(|settings| &settings.prefs)
    }
}

/// Changes the preferences, writes them (atomically; a failure is logged, never fatal) and
/// notifies observers.
pub fn update_settings<R>(cx: &mut App, change: impl FnOnce(&mut Prefs) -> R) -> R {
    cx.update_global::<Settings, R>(|settings, _| {
        let result = change(&mut settings.prefs);
        if let Err(error) = settings.prefs.save(&settings.path) {
            log::warn!("{error}");
        }
        result
    })
}
