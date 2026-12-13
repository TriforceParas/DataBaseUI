//! The workspace window (one per connection) and its database session.

pub mod model;
pub mod navbar;
pub mod navbar_model;
mod session;
pub mod sidebar;
pub mod tabs;
mod view;

pub use navbar::{Navbar, NavbarEvent};
pub use session::{SessionEvent, WorkspaceSession};
pub use view::WorkspaceWindow;
