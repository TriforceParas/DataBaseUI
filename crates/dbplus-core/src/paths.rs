//! Where DB+ keeps its own data. Must match what the Tauri build used
//! (`dirs::data_dir()/<bundle identifier>`) so upgrading keeps connections, tags and saved queries.

use crate::CoreError;
use crate::CoreResult;
use std::path::PathBuf;

/// Bundle identifier of the shipped app (unchanged from the Tauri builds); also the data folder name.
pub const APP_IDENTIFIER: &str = "com.dbplus.sqlmanager";

/// The app data directory: Linux `~/.local/share/<id>`, macOS `~/Library/Application Support/<id>`,
/// Windows `%APPDATA%\<id>`.
pub fn app_data_dir() -> CoreResult<PathBuf> {
    dirs::data_dir()
        .map(|dir| dir.join(APP_IDENTIFIER))
        .ok_or_else(|| CoreError::other("Could not determine the application data directory"))
}

#[cfg(test)]
mod tests {
    use super::{app_data_dir, APP_IDENTIFIER};

    #[test]
    fn data_dir_ends_with_the_bundle_identifier() {
        let dir = app_data_dir().expect("a data directory exists in the test environment");
        assert!(dir.is_absolute());
        assert_eq!(
            dir.file_name().and_then(|n| n.to_str()),
            Some(APP_IDENTIFIER)
        );
    }
}
