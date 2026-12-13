//! The workspace sidebar: database switcher, A-Z / Tags views, saved queries, tag management.

pub mod model;
pub mod tag_dialog;
mod view;

pub use tag_dialog::{TagDialog, TagDialogEvent};
pub use view::{Sidebar, SidebarEvent, WIDTH};
