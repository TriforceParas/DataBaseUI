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
    let runtime = build_runtime()?;
    let pool = runtime.block_on(init_db(data_dir))?;
    let prefs_path = data_dir.join(SETTINGS_FILE);
    let prefs = Prefs::load(&prefs_path);
    let backend = BackendHandle::new(runtime, std::sync::Arc::new(AppState::new(pool)));
    Ok(Booted {
        backend,
        prefs,
        prefs_path,
    })
}

#[cfg(test)]
mod tests {
    use super::boot;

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
}
