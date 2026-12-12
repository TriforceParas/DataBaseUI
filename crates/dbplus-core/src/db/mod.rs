//! Database layer. Split by responsibility; everything is re-exported so callers keep using
//! `crate::db::…` paths.

mod app_store;
mod pool;
mod session;
mod state;

pub use app_store::init_db;
pub use pool::*;
pub use session::*;
pub use state::*;
