//! DB+ core: everything below the UI (connections, sessions, SQL generation, policy, the app
//! store). No UI toolkit dependency.

pub mod catalog;
pub mod db;
pub mod error;
pub mod features;
pub mod filter;
pub mod models;
pub mod ops;
pub mod paths;
pub mod prefs;
pub mod prefs_import;
pub mod services;
pub mod utils;

pub use error::{CoreError, CoreResult, ErrorKind};
