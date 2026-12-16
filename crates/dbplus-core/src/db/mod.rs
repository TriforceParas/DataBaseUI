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

/// SQL text built at run time, handed to sqlx.
///
/// sqlx 0.9 refuses non-literal SQL unless it is marked as reviewed. Running SQL the user wrote,
/// or that the app generates for a table they picked, is what DB+ is for. The rules that make it
/// safe live elsewhere: values travel as bind parameters, identifiers go through the dialect's
/// escaping in `services/`, and writes go through the session's policy. Every such call site goes
/// through this function so they are easy to find.
pub fn dynamic_sql(sql: impl Into<String>) -> sqlx::AssertSqlSafe<String> {
    sqlx::AssertSqlSafe(sql.into())
}
