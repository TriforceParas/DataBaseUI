//! Dropdown and context menus.

pub mod model;
mod view;

pub use model::{Entry, ItemSpec};
pub use view::{
    action, show_context_menu, toggle_on_click, Action, Align, ContextMenuHost, MenuButton,
    Placement,
};
