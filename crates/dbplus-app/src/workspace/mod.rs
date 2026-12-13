//! The workspace window (one per connection) and its database session.

pub mod changelog;
pub mod changelog_model;
pub mod changes;
pub mod database_manager;
pub mod diagram_export;
pub mod diagram_model;
pub mod display_preview;
pub mod duplicate_dialog;
pub mod edit_pane;
pub mod edit_pane_model;
pub mod error_summary;
pub mod export;
pub mod filter_edit;
pub mod filter_modal;
pub mod grid;
pub mod logs_model;
pub mod logs_view;
pub mod model;
pub mod navbar;
pub mod navbar_model;
pub mod preferences;
pub mod query;
pub mod schema_diagram;
pub mod schema_info;
mod session;
pub mod sidebar;
mod tab_bar;
pub mod table_creator;
mod table_view;
pub mod tabs;
mod view;

pub use navbar::{Navbar, NavbarEvent};
pub use session::{SessionEvent, WorkspaceSession};
pub use table_view::{TableView, TableViewEvent};
pub use view::{TableOp, WorkspaceWindow};
