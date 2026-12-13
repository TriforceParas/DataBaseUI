//! Writing exports to disk (port of `saveExportFile` in `screenshotHelper.ts`): the default
//! directory is the configured one, else `Documents/SQL-UI`; names carry a UTC timestamp.

use std::path::{Path, PathBuf};

/// A file name safe to create inside the export directory: path separators and characters Windows
/// rejects become `_`, so a tab title can never point outside the directory.
pub fn sanitize_file_stem(title: &str) -> String {
    let cleaned: String = title
        .trim()
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                '_'
            } else {
                c
            }
        })
        .collect();
    let cleaned = cleaned.trim_matches('.').trim().to_string();
    if cleaned.is_empty() {
        "export".into()
    } else {
        cleaned
    }
}

/// `<title>_<YYYY-MM-DDTHH-MM-SS>.<ext>`
pub fn file_name(title: &str, now: chrono::DateTime<chrono::Utc>, extension: &str) -> String {
    format!(
        "{}_{}.{}",
        sanitize_file_stem(title),
        now.format("%Y-%m-%dT%H-%M-%S"),
        extension
    )
}

/// The configured directory, or `Documents/SQL-UI`.
pub fn export_directory(configured: &str) -> Result<PathBuf, String> {
    if !configured.trim().is_empty() {
        return Ok(PathBuf::from(configured.trim()));
    }
    dirs::document_dir()
        .map(|d| d.join("SQL-UI"))
        .ok_or_else(|| "Could not find the Documents folder".to_string())
}

/// Creates `directory` if needed and writes `content` to `directory/name`. Refuses to replace a
/// file that already exists (timestamps make that rare), and never follows `name` out of `directory`.
pub fn save(directory: &Path, name: &str, content: &str) -> Result<PathBuf, String> {
    if Path::new(name).components().count() != 1 {
        return Err("Invalid file name".into());
    }
    std::fs::create_dir_all(directory)
        .map_err(|e| format!("Could not create {}: {e}", directory.display()))?;
    let path = directory.join(name);
    use std::io::Write as _;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    file.write_all(content.as_bytes())
        .map_err(|e| format!("Could not write {}: {e}", path.display()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone as _;

    #[test]
    fn names_are_sanitised_and_stamped() {
        let now = chrono::Utc.with_ymd_and_hms(2026, 12, 13, 4, 5, 6).unwrap();
        assert_eq!(
            file_name("Orders / 2026", now, "csv"),
            "Orders _ 2026_2026-12-13T04-05-06.csv"
        );
        assert_eq!(
            file_name("..", now, "sql"),
            "export_2026-12-13T04-05-06.sql"
        );
        assert_eq!(sanitize_file_stem("a:b*c"), "a_b_c");
    }

    #[test]
    fn a_configured_directory_wins() {
        assert_eq!(
            export_directory(" /tmp/out ").unwrap(),
            PathBuf::from("/tmp/out")
        );
    }

    #[test]
    fn saving_creates_the_directory_and_never_overwrites_or_escapes() {
        let dir = std::env::temp_dir().join(format!("dbplus-export-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let nested = dir.join("a").join("b");
        let path = save(&nested, "x.csv", "id\n1").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "id\n1");
        assert!(save(&nested, "x.csv", "other").is_err(), "no overwrite");
        assert!(save(&nested, "../escape.csv", "x").is_err());
        assert!(save(&nested, "/abs.csv", "x").is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
