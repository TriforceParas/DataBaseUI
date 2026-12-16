//! User preferences (`settings.json` in the app data directory). Replaces the renderer's
//! `localStorage` keys (`app-theme`, `app-zoom`, `app-enable-changelog`, `app-default-export-path`,
//! `dbplus.update.skippedVersion`, `dbplus.workspace.<id>.*`).
//!
//! Preferences fail open: a missing or unreadable file means defaults, never a refused start.
//! (The app's own database, by contrast, fails closed.) Values from earlier Tauri builds lived in
//! the webview's storage; `prefs_import` carries them over on the first launch (D-17).

use crate::{CoreError, CoreResult};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const SETTINGS_FILE: &str = "settings.json";
pub const DEFAULT_THEME: &str = "midnight-blue";
pub const ZOOM_MIN: f64 = 0.5;
pub const ZOOM_MAX: f64 = 2.0;
pub const ZOOM_STEP: f64 = 0.1;
pub const MAX_REMEMBERED_TABS: usize = 12;
/// Longest font family name kept; anything longer is not a real family.
pub const MAX_FONT_NAME: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum RememberedTab {
    Table {
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        database_name: Option<String>,
    },
    SavedQuery {
        title: String,
        saved_query_id: i64,
    },
}

impl RememberedTab {
    fn is_valid(&self) -> bool {
        match self {
            RememberedTab::Table { title, .. } | RememberedTab::SavedQuery { title, .. } => {
                !title.is_empty()
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WorkspaceMemory {
    pub tabs: Vec<RememberedTab>,
    pub restore_requested: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub theme: String,
    pub zoom: f64,
    pub enable_change_log: bool,
    pub default_export_path: String,
    pub skipped_update_version: Option<String>,
    /// Interface font family; empty means the bundled default (Inter).
    pub ui_font: String,
    /// Font family for the SQL editor and other code text; empty means the bundled default
    /// (JetBrains Mono).
    pub code_font: String,
    /// Keyed by connection id.
    pub workspaces: BTreeMap<String, WorkspaceMemory>,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            theme: DEFAULT_THEME.to_string(),
            zoom: 1.0,
            enable_change_log: true,
            default_export_path: String::new(),
            skipped_update_version: None,
            ui_font: String::new(),
            code_font: String::new(),
            workspaces: BTreeMap::new(),
        }
    }
}

impl Prefs {
    /// Reads `path`, repairing anything out of range. A corrupt file is moved aside and ignored.
    pub fn load(path: &Path) -> Prefs {
        let Ok(text) = std::fs::read_to_string(path) else {
            return Prefs::default();
        };
        match serde_json::from_str::<Prefs>(&text) {
            Ok(prefs) => prefs.sanitized(),
            Err(error) => {
                log::warn!("Ignoring unreadable preferences file: {error}");
                let _ = std::fs::rename(path, path.with_extension("json.corrupt"));
                Prefs::default()
            }
        }
    }

    pub(crate) fn sanitized(mut self) -> Prefs {
        self.zoom = clamp_zoom(self.zoom);
        self.ui_font = clean_font_name(&self.ui_font);
        self.code_font = clean_font_name(&self.code_font);
        for memory in self.workspaces.values_mut() {
            memory.tabs.retain(RememberedTab::is_valid);
            memory.tabs.truncate(MAX_REMEMBERED_TABS);
        }
        self
    }

    /// Atomic write (temp file then rename), owner-only on Unix.
    pub fn save(&self, path: &Path) -> CoreResult<()> {
        let json = serde_json::to_vec_pretty(self).map_err(CoreError::from)?;
        let temp: PathBuf = path.with_extension("json.tmp");
        write_private(&temp, &json)
            .map_err(|e| CoreError::from(e).context("Could not save preferences"))?;
        std::fs::rename(&temp, path)
            .map_err(|e| CoreError::from(e).context("Could not save preferences"))
    }

    // ---- fonts (Preferences > Fonts)

    pub fn set_ui_font(&mut self, family: &str) {
        self.ui_font = clean_font_name(family);
    }

    pub fn set_code_font(&mut self, family: &str) {
        self.code_font = clean_font_name(family);
    }

    // ---- zoom (Ctrl +, Ctrl -, Ctrl 0)

    pub fn zoom_by(&mut self, delta: f64) {
        self.zoom = clamp_zoom(self.zoom + delta);
    }

    pub fn reset_zoom(&mut self) {
        self.zoom = 1.0;
    }

    // ---- remembered tabs per connection ("Continue" on the welcome screen)

    pub fn remember_tabs(&mut self, connection_id: i64, tabs: Vec<RememberedTab>) {
        let mut tabs: Vec<RememberedTab> =
            tabs.into_iter().filter(RememberedTab::is_valid).collect();
        tabs.truncate(MAX_REMEMBERED_TABS);
        let key = connection_id.to_string();
        if tabs.is_empty() {
            if let Some(memory) = self.workspaces.get_mut(&key) {
                memory.tabs.clear();
            }
            self.prune(&key);
        } else {
            self.workspaces.entry(key).or_default().tabs = tabs;
        }
    }

    pub fn recall_tabs(&self, connection_id: i64) -> Vec<RememberedTab> {
        self.workspaces
            .get(&connection_id.to_string())
            .map(|memory| memory.tabs.clone())
            .unwrap_or_default()
    }

    /// Asks the next workspace window for this connection to reopen the remembered tabs.
    pub fn request_tab_restore(&mut self, connection_id: i64) {
        self.workspaces
            .entry(connection_id.to_string())
            .or_default()
            .restore_requested = true;
    }

    /// Returns whether a restore was requested and clears the request so it applies once.
    pub fn take_tab_restore_request(&mut self, connection_id: i64) -> bool {
        let key = connection_id.to_string();
        let requested = self
            .workspaces
            .get_mut(&key)
            .map(|memory| std::mem::take(&mut memory.restore_requested))
            .unwrap_or(false);
        self.prune(&key);
        requested
    }

    pub fn forget_workspace(&mut self, connection_id: i64) {
        self.workspaces.remove(&connection_id.to_string());
    }

    fn prune(&mut self, key: &str) {
        if self.workspaces.get(key) == Some(&WorkspaceMemory::default()) {
            self.workspaces.remove(key);
        }
    }
}

/// A font family name as stored: trimmed, without control characters, and empty (meaning the
/// default) when it is too long to be a real family.
pub fn clean_font_name(name: &str) -> String {
    let name: String = name.trim().chars().filter(|c| !c.is_control()).collect();
    if name.chars().count() > MAX_FONT_NAME {
        String::new()
    } else {
        name
    }
}

pub fn clamp_zoom(zoom: f64) -> f64 {
    if !zoom.is_finite() {
        return 1.0;
    }
    // Round to two places so repeated +0.1 steps do not drift (1.2000000000000002).
    ((zoom.clamp(ZOOM_MIN, ZOOM_MAX)) * 100.0).round() / 100.0
}

#[cfg(unix)]
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(bytes)
}

#[cfg(not(unix))]
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, bytes)
}

#[cfg(test)]
mod tests {
    use super::{Prefs, RememberedTab, MAX_REMEMBERED_TABS};

    fn dir() -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("dbplus-prefs-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn table(title: &str) -> RememberedTab {
        RememberedTab::Table {
            title: title.into(),
            database_name: Some("shop".into()),
        }
    }

    #[test]
    fn defaults_match_the_react_defaults() {
        let prefs = Prefs::default();
        assert_eq!(prefs.theme, "midnight-blue");
        assert_eq!(prefs.zoom, 1.0);
        assert!(prefs.enable_change_log);
        assert!(prefs.default_export_path.is_empty());
        assert!(prefs.skipped_update_version.is_none());
    }

    #[test]
    fn missing_file_gives_defaults() {
        assert_eq!(Prefs::load(&dir().join("settings.json")), Prefs::default());
    }

    #[test]
    fn round_trips_through_disk() {
        let path = dir().join("settings.json");
        let mut prefs = Prefs {
            theme: "oxblood".into(),
            enable_change_log: false,
            skipped_update_version: Some("1.2.3".into()),
            ..Prefs::default()
        };
        prefs.remember_tabs(7, vec![table("orders")]);
        prefs.save(&path).unwrap();
        assert_eq!(Prefs::load(&path), prefs);
    }

    #[cfg(unix)]
    #[test]
    fn the_file_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let path = dir().join("settings.json");
        Prefs::default().save(&path).unwrap();
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    #[test]
    fn a_corrupt_file_is_set_aside_and_defaults_are_used() {
        let folder = dir();
        let path = folder.join("settings.json");
        std::fs::write(&path, "{ not json").unwrap();
        assert_eq!(Prefs::load(&path), Prefs::default());
        assert!(folder.join("settings.json.corrupt").exists());
    }

    #[test]
    fn partial_files_fill_in_defaults_and_bad_zoom_is_repaired() {
        let path = dir().join("settings.json");
        std::fs::write(&path, r#"{"theme":"light","zoom":9.0}"#).unwrap();
        let prefs = Prefs::load(&path);
        assert_eq!(prefs.theme, "light");
        assert_eq!(prefs.zoom, 2.0);
        assert!(prefs.enable_change_log);
    }

    #[test]
    fn zoom_steps_clamp_and_do_not_drift() {
        let mut prefs = Prefs::default();
        for _ in 0..3 {
            prefs.zoom_by(0.1);
        }
        assert_eq!(prefs.zoom, 1.3);
        for _ in 0..30 {
            prefs.zoom_by(0.1);
        }
        assert_eq!(prefs.zoom, 2.0);
        for _ in 0..40 {
            prefs.zoom_by(-0.1);
        }
        assert_eq!(prefs.zoom, 0.5);
        prefs.reset_zoom();
        assert_eq!(prefs.zoom, 1.0);
    }

    #[test]
    fn remembered_tabs_are_capped_validated_and_cleared() {
        let mut prefs = Prefs::default();
        let many: Vec<_> = (0..20).map(|n| table(&format!("t{n}"))).collect();
        prefs.remember_tabs(1, many);
        assert_eq!(prefs.recall_tabs(1).len(), MAX_REMEMBERED_TABS);
        prefs.remember_tabs(1, vec![table("")]);
        assert!(prefs.recall_tabs(1).is_empty());
        assert!(
            prefs.workspaces.is_empty(),
            "empty workspace entries are pruned"
        );
    }

    #[test]
    fn restore_request_applies_once() {
        let mut prefs = Prefs::default();
        assert!(!prefs.take_tab_restore_request(3));
        prefs.request_tab_restore(3);
        assert!(prefs.take_tab_restore_request(3));
        assert!(!prefs.take_tab_restore_request(3));
    }

    #[test]
    fn forgetting_a_workspace_drops_tabs_and_request() {
        let mut prefs = Prefs::default();
        prefs.remember_tabs(
            5,
            vec![RememberedTab::SavedQuery {
                title: "Weekly".into(),
                saved_query_id: 9,
            }],
        );
        prefs.request_tab_restore(5);
        prefs.forget_workspace(5);
        assert!(prefs.recall_tabs(5).is_empty());
        assert!(!prefs.take_tab_restore_request(5));
    }

    #[test]
    fn font_choices_are_cleaned_and_survive_a_reload() {
        let dir = dir();
        let path = dir.join(super::SETTINGS_FILE);
        let mut prefs = Prefs::default();
        prefs.set_ui_font("  Noto Sans\n");
        prefs.set_code_font(&"x".repeat(super::MAX_FONT_NAME + 1));
        assert_eq!(prefs.ui_font, "Noto Sans");
        assert_eq!(
            prefs.code_font, "",
            "an absurd name falls back to the default"
        );
        prefs.save(&path).unwrap();
        assert_eq!(Prefs::load(&path).ui_font, "Noto Sans");

        std::fs::write(&path, r#"{"code_font":"  Fira Code\u0007 "}"#).unwrap();
        let loaded = Prefs::load(&path);
        assert_eq!(loaded.code_font, "Fira Code");
        assert_eq!(loaded.ui_font, "");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
