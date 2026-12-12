//! Window chrome for the workspace window, which draws its own title bar.

mod close_confirm;
mod title_bar;
mod window_controls;

pub use close_confirm::{request as request_close, CloseConfirm};
pub use title_bar::{title_bar, HEIGHT as TITLE_BAR_HEIGHT};
pub use window_controls::WindowControls;
