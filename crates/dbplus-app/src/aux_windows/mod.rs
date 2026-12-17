//! The small auxiliary windows: error, credential prompt, update (vault and connection editor
//! live in their own modules).

mod credential_prompt;
mod error_window;
mod update_model;
mod update_window;

pub use credential_prompt::{needs_prompt, CredentialPrompt, CredentialPromptEvent};
pub use error_window::{open_error_window, ErrorWindow};
pub use update_model::{note_lines, progress_label, NoteLine, Phase};
pub use update_window::{UpdateEvent, UpdateWindow, RELEASES_URL};
