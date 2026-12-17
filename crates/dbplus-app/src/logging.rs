//! Debug-only logging (replaces `tauri-plugin-log`). Release builds stay silent.

use log::{LevelFilter, Log, Metadata, Record};

struct StderrLogger;

impl Log for StderrLogger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.target().starts_with("dbplus") || metadata.level() <= log::Level::Warn
    }

    fn log(&self, record: &Record<'_>) {
        if self.enabled(record.metadata()) {
            eprintln!(
                "[{:5}] {}: {}",
                record.level(),
                record.target(),
                record.args()
            );
        }
    }

    fn flush(&self) {}
}

pub fn init() {
    if cfg!(debug_assertions) || std::env::var_os("DBPLUS_LOG").is_some() {
        let _ = log::set_logger(&StderrLogger);
        log::set_max_level(LevelFilter::Debug);
    }
}
