//! The workspace window (one per connection) and its database session.

pub mod model;
mod session;
mod view;

pub use session::{SessionEvent, WorkspaceSession};
pub use view::WorkspaceWindow;
