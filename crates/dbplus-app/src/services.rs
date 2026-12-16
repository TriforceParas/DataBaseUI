//! The backend handle every window reaches through `cx.global::<Services>()`. The other app-wide
//! state has its own global: [`Settings`](crate::settings::Settings) (preferences),
//! [`stores`](crate::stores) (connections, vault lists) and
//! [`TableSettingsStore`](crate::workspace::table_settings::TableSettingsStore).

use gpui_kit::Global;

use crate::backend::BackendHandle;

pub struct Services {
    pub backend: BackendHandle,
}

impl Global for Services {}
