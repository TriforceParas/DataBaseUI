//! Transient notifications.

mod host;
pub mod model;

pub use host::{dismiss, show, ToastHost};
pub use model::{ToastKind, ToastSpec};
