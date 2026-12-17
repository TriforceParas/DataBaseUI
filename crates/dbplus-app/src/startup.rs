//! Everything that must succeed before the first window opens. Failing closed here (rather than
//! starting a half-initialised app) matches the Tauri build: if the app database cannot be
//! created or migrated, no window that could touch it is shown.

use std::path::{Path, PathBuf};

use dbplus_core::db::{init_db, AppState};
use dbplus_core::prefs::{Prefs, SETTINGS_FILE};

use crate::backend::{build_runtime, BackendHandle};

pub struct Booted {
    pub backend: BackendHandle,
    pub prefs: Prefs,
    pub prefs_path: PathBuf,
}

/// Opens the app store in `data_dir`, loads preferences, and starts the backend runtime.
pub fn boot(data_dir: &Path) -> Result<Booted, String> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    boot_in(data_dir, home.as_deref())
}

/// [`boot`] with the home directory given (where macOS keeps the Tauri app's webview data), so
/// tests never read the real one.
pub fn boot_in(data_dir: &Path, home: Option<&Path>) -> Result<Booted, String> {
    let runtime = build_runtime()?;
    let pool = runtime.block_on(init_db(data_dir))?;
    let prefs_path = data_dir.join(SETTINGS_FILE);
    let prefs = if prefs_path.exists() {
        Prefs::load(&prefs_path)
    } else {
        // D-17: the first launch after the Tauri app picks up its preferences.
        let imported = runtime.block_on(import_tauri_prefs(data_dir, home));
        if let Some(prefs) = &imported {
            if let Err(error) = prefs.save(&prefs_path) {
                log::warn!("{error}");
            }
        }
        imported.unwrap_or_default()
    };
    let backend = BackendHandle::new(runtime, std::sync::Arc::new(AppState::new(pool)));
    Ok(Booted {
        backend,
        prefs,
        prefs_path,
    })
}

/// The Tauri app's preferences from its webview storage, if any file can be read.
async fn import_tauri_prefs(data_dir: &Path, home: Option<&Path>) -> Option<Prefs> {
    use dbplus_core::prefs_import::{candidate_files, from_items, read_items};
    for file in candidate_files(data_dir, home) {
        match read_items(&file).await {
            Ok(items) if !items.is_empty() => {
                log::info!("Imported preferences from {}", file.display());
                return Some(from_items(&items));
            }
            Ok(_) => {}
            Err(error) => log::warn!("Could not read {}: {error}", file.display()),
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::boot_in;

    fn boot(dir: &std::path::Path) -> Result<super::Booted, String> {
        boot_in(dir, None)
    }

    fn temp_dir() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("dbplus-boot-{}", uuid_like()))
    }

    fn uuid_like() -> String {
        format!("{}-{:?}", std::process::id(), std::time::Instant::now())
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect()
    }

    #[test]
    fn boots_creates_the_store_and_defaults() {
        let dir = temp_dir();
        let booted = boot(&dir).expect("boot succeeds in a fresh directory");
        assert!(dir.join("app_data.db").exists());
        assert_eq!(booted.prefs, dbplus_core::prefs::Prefs::default());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn the_data_directory_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir();
        boot(&dir).unwrap();
        let mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn fails_closed_when_the_store_cannot_be_created() {
        // A regular file where the data directory should be.
        let blocker = temp_dir();
        std::fs::write(&blocker, b"not a directory").unwrap();
        assert!(boot(&blocker).is_err());
        let _ = std::fs::remove_file(blocker);
    }

    #[test]
    fn the_first_launch_imports_the_tauri_preferences_once() {
        let dir = temp_dir();
        let storage = dir.join("localstorage");
        std::fs::create_dir_all(&storage).unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        runtime.block_on(async {
            use sqlx::sqlite::SqliteConnectOptions;
            use sqlx::ConnectOptions;
            let mut c = SqliteConnectOptions::new()
                .filename(storage.join("tauri_localhost_0.localstorage"))
                .create_if_missing(true)
                .connect()
                .await
                .unwrap();
            sqlx::query("CREATE TABLE ItemTable (key TEXT UNIQUE, value BLOB NOT NULL)")
                .execute(&mut c)
                .await
                .unwrap();
            let utf16: Vec<u8> = "nord".encode_utf16().flat_map(u16::to_le_bytes).collect();
            sqlx::query("INSERT INTO ItemTable VALUES ('app-theme', ?)")
                .bind(utf16)
                .execute(&mut c)
                .await
                .unwrap();
        });
        let first = boot(&dir).unwrap();
        assert_eq!(first.prefs.theme, "nord");
        assert!(
            dir.join("settings.json").exists(),
            "saved, so it happens once"
        );

        // Later changes win over the old storage.
        let mut prefs = first.prefs.clone();
        prefs.theme = "midnight-blue".into();
        prefs.save(&first.prefs_path).unwrap();
        drop(first);
        assert_eq!(boot(&dir).unwrap().prefs.theme, "midnight-blue");
        let _ = std::fs::remove_dir_all(dir);
    }
}
