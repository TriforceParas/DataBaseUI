//! DB+ core: everything below the UI. Shared by the Tauri app (until it is removed) and the GPUI app.

pub mod catalog;
pub mod db;
pub mod features;
pub mod filter;
pub mod models;
pub mod ops;
pub mod paths;
pub mod prefs;
pub mod prefs_import;
pub mod services;
pub mod utils;
