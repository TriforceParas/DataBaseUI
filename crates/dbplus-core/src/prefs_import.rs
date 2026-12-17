//! D-17: carries the Tauri app's preferences over on the first GPUI launch.
//!
//! The React renderer kept them in the webview's `localStorage` (`app-theme`, `app-zoom`,
//! `app-enable-changelog`, `app-default-export-path`, `dbplus.update.skippedVersion`,
//! `dbplus.workspace.<id>.tabs` / `.restore`). WebKit (Linux, macOS) stores an origin's
//! localStorage as SQLite: `ItemTable(key TEXT, value BLOB)` with UTF-16LE values. The import reads
//! that file read-only, once, when no `settings.json` exists yet. WebView2 (Windows) keeps it in
//! LevelDB, which is not read: Windows users start with defaults, as before.
//!
//! Best effort throughout: anything missing or unreadable is skipped, never an error.

use crate::{CoreError, CoreResult};
use std::path::{Path, PathBuf};

use crate::prefs::{Prefs, RememberedTab, WorkspaceMemory, MAX_REMEMBERED_TABS};

/// The production origin's file in WebKit's older layout (`tauri://localhost`).
const LEGACY_FILE: &str = "tauri_localhost_0.localstorage";

/// Where WebKit may have kept the Tauri app's localStorage, most likely first. `data_dir` is the
/// app data directory (WebKitGTK's base on Linux); `home` is the user's home (macOS keeps
/// WebKit data under `~/Library/WebKit/<identifier>`).
pub fn candidate_files(data_dir: &Path, home: Option<&Path>) -> Vec<PathBuf> {
    let mut roots = vec![data_dir.to_path_buf()];
    if let Some(home) = home {
        let webkit = home
            .join("Library/WebKit")
            .join(crate::paths::APP_IDENTIFIER)
            .join("WebsiteData");
        roots.push(webkit);
    }
    let mut files = Vec::new();
    for root in roots {
        // Two spellings of one folder: on a case-insensitive file system (Windows, macOS) both
        // name the same file, so take the first that exists.
        if let Some(legacy) = ["localstorage", "LocalStorage"]
            .iter()
            .map(|dir| root.join(dir).join(LEGACY_FILE))
            .find(|file| file.is_file())
        {
            files.push(legacy);
        }
        // Newer WebKit: <root>/{storage,Default}/<salt>/<origin>/LocalStorage/localstorage.sqlite3,
        // with the origin spelled out in an `origin` file beside it.
        for base in ["storage", "Default"] {
            for origin_dir in two_levels(&root.join(base)) {
                let file = origin_dir.join("LocalStorage/localstorage.sqlite3");
                if file.is_file() && is_tauri_origin(&origin_dir.join("origin")) {
                    files.push(file);
                }
            }
        }
    }
    files
}

fn two_levels(dir: &Path) -> Vec<PathBuf> {
    let children = |d: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(d)
            .map(|it| {
                it.filter_map(Result::ok)
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .collect()
            })
            .unwrap_or_default()
    };
    children(dir).iter().flat_map(|d| children(d)).collect()
}

fn is_tauri_origin(origin: &Path) -> bool {
    std::fs::read(origin).is_ok_and(|bytes| {
        let text = String::from_utf8_lossy(&bytes);
        text.contains("tauri") && text.contains("localhost")
    })
}

/// A WebKit localStorage value: always UTF-16LE. An odd-length blob cannot be UTF-16 and is read
/// as UTF-8 instead.
pub fn decode_value(blob: &[u8]) -> String {
    if blob.len().is_multiple_of(2) {
        let units: Vec<u16> = blob
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(blob).into_owned()
    }
}

/// Reads every `(key, value)` of a WebKit localStorage file, read-only.
pub async fn read_items(path: &Path) -> CoreResult<Vec<(String, String)>> {
    use sqlx::sqlite::SqliteConnectOptions;
    use sqlx::{ConnectOptions, Row};
    let mut connection = SqliteConnectOptions::new()
        .filename(path)
        .read_only(true)
        .connect()
        .await
        .map_err(CoreError::from)?;
    let rows = sqlx::query("SELECT key, value FROM ItemTable")
        .fetch_all(&mut connection)
        .await
        .map_err(CoreError::from)?;
    Ok(rows
        .iter()
        .filter_map(|row| {
            let key: String = row.try_get(0).ok()?;
            let value: Vec<u8> = row.try_get(1).ok()?;
            Some((key, decode_value(&value)))
        })
        .collect())
}

/// Preferences from the React app's localStorage items, as the React app read them.
pub fn from_items(items: &[(String, String)]) -> Prefs {
    let mut prefs = Prefs::default();
    for (key, value) in items {
        match key.as_str() {
            "app-theme" if !value.is_empty() => prefs.theme = value.clone(),
            "app-zoom" => {
                if let Ok(zoom) = value.trim().parse::<f64>() {
                    if zoom.is_finite() {
                        prefs.zoom = zoom;
                    }
                }
            }
            "app-enable-changelog" => prefs.enable_change_log = value != "false",
            "app-default-export-path" => prefs.default_export_path = value.clone(),
            "dbplus.update.skippedVersion" if !value.is_empty() => {
                prefs.skipped_update_version = Some(value.clone())
            }
            _ => {
                if let Some((id, field)) = workspace_key(key) {
                    let memory = prefs.workspaces.entry(id).or_default();
                    match field {
                        "tabs" => memory.tabs = remembered_tabs(value),
                        "restore" => memory.restore_requested = value == "1",
                        _ => {}
                    }
                }
            }
        }
    }
    prefs
        .workspaces
        .retain(|_, m| *m != WorkspaceMemory::default());
    // Out-of-range values are repaired the same way as a hand-edited settings.json.
    prefs.sanitized()
}

fn workspace_key(key: &str) -> Option<(String, &str)> {
    let rest = key.strip_prefix("dbplus.workspace.")?;
    let (id, field) = rest.split_once('.')?;
    id.parse::<i64>().ok()?;
    Some((id.to_string(), field))
}

/// `[{kind: "table", title, databaseName?} | {kind: "saved-query", title, savedQueryId}]`.
fn remembered_tabs(json: &str) -> Vec<RememberedTab> {
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str(json) else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let title = item.get("title")?.as_str()?.to_string();
            if title.is_empty() {
                return None;
            }
            match item.get("kind")?.as_str()? {
                "table" => Some(RememberedTab::Table {
                    title,
                    database_name: item
                        .get("databaseName")
                        .and_then(|d| d.as_str())
                        .map(str::to_string),
                }),
                "saved-query" => Some(RememberedTab::SavedQuery {
                    title,
                    saved_query_id: item.get("savedQueryId")?.as_i64()?,
                }),
                _ => None,
            }
        })
        .take(MAX_REMEMBERED_TABS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{candidate_files, decode_value, from_items, read_items};
    use crate::prefs::{Prefs, RememberedTab};

    fn items(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn utf16(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn values_decode_from_utf16() {
        assert_eq!(decode_value(&utf16("midnight-blue")), "midnight-blue");
        assert_eq!(decode_value(&utf16("")), "");
        assert_eq!(
            decode_value(&utf16("/home/zoë/exports")),
            "/home/zoë/exports"
        );
        assert_eq!(decode_value(b"abc"), "abc");
    }

    #[test]
    fn the_react_keys_become_preferences() {
        let prefs = from_items(&items(&[
            ("app-theme", "nord"),
            ("app-zoom", "1.2"),
            ("app-enable-changelog", "false"),
            ("app-default-export-path", "/home/me/exports"),
            ("dbplus.update.skippedVersion", "0.2.0"),
            (
                "dbplus.workspace.3.tabs",
                r#"[{"kind":"table","title":"users","databaseName":"shop"},
                    {"kind":"saved-query","title":"Report","savedQueryId":7},
                    {"kind":"query","title":"unsaved"},{"kind":"table","title":""}]"#,
            ),
            ("dbplus.workspace.3.restore", "1"),
            ("dbplus.workspace.9.tabs", "not json"),
            ("unrelated", "x"),
        ]));
        assert_eq!(prefs.theme, "nord");
        assert!((prefs.zoom - 1.2).abs() < 1e-9);
        assert!(!prefs.enable_change_log);
        assert_eq!(prefs.default_export_path, "/home/me/exports");
        assert_eq!(prefs.skipped_update_version.as_deref(), Some("0.2.0"));
        let memory = &prefs.workspaces["3"];
        assert!(memory.restore_requested);
        assert_eq!(
            memory.tabs,
            vec![
                RememberedTab::Table {
                    title: "users".into(),
                    database_name: Some("shop".into())
                },
                RememberedTab::SavedQuery {
                    title: "Report".into(),
                    saved_query_id: 7
                },
            ]
        );
        assert!(
            !prefs.workspaces.contains_key("9"),
            "nothing usable, no entry"
        );
    }

    #[test]
    fn missing_and_bad_values_keep_the_defaults() {
        assert_eq!(from_items(&[]), Prefs::default());
        let prefs = from_items(&items(&[("app-zoom", "NaN"), ("app-theme", "")]));
        assert_eq!(prefs, Prefs::default());
        assert_eq!(
            from_items(&items(&[("app-zoom", "9")])).zoom,
            2.0,
            "clamped"
        );
    }

    #[tokio::test]
    async fn a_webkit_file_is_found_and_read() {
        let dir = std::env::temp_dir().join(format!("dbplus-import-{}", uuid::Uuid::new_v4()));
        let storage = dir.join("localstorage");
        std::fs::create_dir_all(&storage).unwrap();
        // A dev-server origin is ignored; only the packaged app's origin counts.
        std::fs::write(storage.join("http_127.0.0.1_1430.localstorage"), b"").unwrap();
        let file = storage.join("tauri_localhost_0.localstorage");
        {
            use sqlx::sqlite::SqliteConnectOptions;
            use sqlx::ConnectOptions;
            let mut c = SqliteConnectOptions::new()
                .filename(&file)
                .create_if_missing(true)
                .connect()
                .await
                .unwrap();
            sqlx::query("CREATE TABLE ItemTable (key TEXT UNIQUE ON CONFLICT REPLACE, value BLOB NOT NULL ON CONFLICT FAIL)")
                .execute(&mut c)
                .await
                .unwrap();
            for (k, v) in [("app-theme", "nord"), ("app-zoom", "1.1")] {
                sqlx::query("INSERT INTO ItemTable VALUES (?, ?)")
                    .bind(k)
                    .bind(utf16(v))
                    .execute(&mut c)
                    .await
                    .unwrap();
            }
        }
        assert_eq!(candidate_files(&dir, None), vec![file.clone()]);
        let prefs = from_items(&read_items(&file).await.unwrap());
        assert_eq!(prefs.theme, "nord");
        assert!((prefs.zoom - 1.1).abs() < 1e-9);
        let _ = std::fs::remove_dir_all(dir);
    }
}
