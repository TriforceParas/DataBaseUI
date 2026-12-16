//! The query tab: editor, run workflow and results pane.

pub mod brackets;
pub mod caret;
pub mod completion;
pub mod editing;
pub mod minimap;
pub mod model;
pub mod palette;
pub mod relaxed_dialog;
pub mod save_dialog;
pub mod snippet;
pub mod view;

pub use view::{bind_keys, QueryView, QueryViewEvent};
