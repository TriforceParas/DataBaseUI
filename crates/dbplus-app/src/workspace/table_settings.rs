//! Per-table view settings that outlive the tab: hidden columns and the auto-refresh interval.
//! kept in `table_view_settings.json` next to
//! `settings.json` so the shared app store is not touched.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use gpui_kit::Global;
use serde::{Deserialize, Serialize};

pub const FILE: &str = "table_view_settings.json";

/// Auto-refresh choices in seconds, as offered by the Refresh menu.
pub const POLL_CHOICES: [u64; 5] = [5, 10, 30, 60, 300];

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableSettings {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hidden_columns: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub poll_seconds: Option<u64>,
}

impl TableSettings {
    fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Which table the settings belong to: connection, database (as the saved filters key it) and
/// table name.
pub fn key(connection_id: i64, database: &str, table: &str) -> String {
    format!("{connection_id}/{database}/{table}")
}

/// The label of an auto-refresh interval: "5 sec", "1 min".
pub fn poll_label(seconds: u64) -> String {
    if seconds >= 60 && seconds.is_multiple_of(60) {
        format!("{} min", seconds / 60)
    } else {
        format!("{seconds} sec")
    }
}

/// A global (installed by `app::install_globals`): `cx.global::<TableSettingsStore>()`.
pub struct TableSettingsStore {
    path: PathBuf,
    entries: BTreeMap<String, TableSettings>,
}

impl Global for TableSettingsStore {}

impl TableSettingsStore {
    /// Reads the file in `data_dir`; a missing or unreadable file starts empty.
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE);
        let entries = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Self { path, entries }
    }

    pub fn get(&self, key: &str) -> TableSettings {
        self.entries.get(key).cloned().unwrap_or_default()
    }

    /// Stores the settings and writes the file; default settings drop the entry.
    pub fn set(&mut self, key: &str, settings: TableSettings) {
        if settings.is_default() {
            if self.entries.remove(key).is_none() {
                return;
            }
        } else if self.entries.get(key) == Some(&settings) {
            return;
        } else {
            self.entries.insert(key.to_string(), settings);
        }
        if let Err(error) = self.write() {
            log::warn!("Could not save table view settings: {error}");
        }
    }

    /// Writes through a temporary file so a crash never leaves half a file behind.
    fn write(&self) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(&self.entries)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        let tmp = self.path.with_extension("json.tmp");
        std::fs::write(&tmp, text)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
        }
        std::fs::rename(&tmp, &self.path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "dbplus-table-settings-{}-{tag}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn settings_survive_a_reload_and_defaults_are_dropped() {
        let dir = dir("roundtrip");
        let k = key(3, "shop", "users");
        let mut store = TableSettingsStore::load(&dir);
        assert_eq!(store.get(&k), TableSettings::default());
        let settings = TableSettings {
            hidden_columns: vec!["email".into()],
            poll_seconds: Some(30),
        };
        store.set(&k, settings.clone());
        assert_eq!(TableSettingsStore::load(&dir).get(&k), settings);
        store.set(&k, TableSettings::default());
        let text = std::fs::read_to_string(dir.join(FILE)).unwrap();
        assert_eq!(text.trim(), "{}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_corrupt_file_starts_empty() {
        let dir = dir("corrupt");
        std::fs::write(dir.join(FILE), "not json").unwrap();
        let store = TableSettingsStore::load(&dir);
        assert_eq!(store.get("1/a/b"), TableSettings::default());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn keys_and_labels() {
        assert_eq!(key(1, "db", "t"), "1/db/t");
        let labels: Vec<String> = POLL_CHOICES.iter().map(|s| poll_label(*s)).collect();
        assert_eq!(labels, ["5 sec", "10 sec", "30 sec", "1 min", "5 min"]);
    }
}
