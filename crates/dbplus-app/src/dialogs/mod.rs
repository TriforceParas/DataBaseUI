//! In-app replacements for `alert` / `confirm` / `prompt` (see `CLAUDE.md`: never use the
//! browser equivalents; the same rule applies here, there are no native message boxes either).

mod host;
pub mod queue;

pub use host::{alert, confirm, typed_confirm, DialogHost};
pub use queue::DialogOptions;
