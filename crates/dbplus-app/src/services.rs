//! Process-wide services every window can reach through `cx.global::<Services>()`. Preferences
//! are the separate [`Settings`](crate::settings::Settings) global.

use std::path::Path;

use gpui_kit::Global;

use crate::backend::BackendHandle;
use crate::workspace::table_settings::TableSettingsStore;

pub struct Services {
    pub backend: BackendHandle,
    /// Hidden columns and auto-refresh per table (GPUI only).
    pub table_settings: TableSettingsStore,
}

impl Global for Services {}

impl Services {
    pub fn new(backend: BackendHandle, data_dir: &Path) -> Self {
        Self {
            backend,
            table_settings: TableSettingsStore::load(data_dir),
        }
    }
}
