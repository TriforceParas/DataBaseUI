//! The workspace window (one per connection) and its database session.

pub mod changes;
pub mod export;
pub mod grid;
pub mod model;
pub mod navbar;
pub mod navbar_model;
pub mod preferences;
pub mod query;
mod session;
pub mod sidebar;
mod tab_bar;
mod table_view;
pub mod tabs;
mod view;

pub use navbar::{Navbar, NavbarEvent};
pub use session::{SessionEvent, WorkspaceSession};
pub use table_view::{TableView, TableViewEvent};
pub use view::WorkspaceWindow;
