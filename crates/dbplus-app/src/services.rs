//! Process-wide services every window can reach through `cx.global::<Services>()`.

use std::path::PathBuf;

use dbplus_core::prefs::Prefs;
use gpui_kit::Global;

use crate::backend::BackendHandle;
use crate::startup::Booted;

pub struct Services {
    pub backend: BackendHandle,
    pub prefs: Prefs,
    prefs_path: PathBuf,
}

impl Global for Services {}

impl Services {
    pub fn new(booted: Booted) -> Self {
        Self {
            backend: booted.backend,
            prefs: booted.prefs,
            prefs_path: booted.prefs_path,
        }
    }

    /// Writes preferences; a failure is logged, never fatal.
    pub fn save_prefs(&self) {
        if let Err(error) = self.prefs.save(&self.prefs_path) {
            log::warn!("{error}");
        }
    }
}
