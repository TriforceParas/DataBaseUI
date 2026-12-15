//! Process-wide services every window can reach through `cx.global::<Services>()`.

use std::path::PathBuf;

use dbplus_core::prefs::Prefs;
use gpui_kit::Global;

use crate::backend::BackendHandle;
use crate::startup::Booted;
use crate::workspace::table_settings::TableSettingsStore;

pub struct Services {
    pub backend: BackendHandle,
    pub prefs: Prefs,
    prefs_path: PathBuf,
    /// Hidden columns and auto-refresh per table (GPUI only).
    pub table_settings: TableSettingsStore,
}

impl Global for Services {}

impl Services {
    pub fn new(booted: Booted) -> Self {
        let data_dir = booted
            .prefs_path
            .parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_default();
        Self {
            backend: booted.backend,
            prefs: booted.prefs,
            prefs_path: booted.prefs_path,
            table_settings: TableSettingsStore::load(&data_dir),
        }
    }

    /// Writes preferences; a failure is logged, never fatal.
    pub fn save_prefs(&self) {
        if let Err(error) = self.prefs.save(&self.prefs_path) {
            log::warn!("{error}");
        }
    }
}
