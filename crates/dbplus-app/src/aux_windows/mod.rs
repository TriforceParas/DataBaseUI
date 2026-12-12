//! The small auxiliary windows: error, credential prompt (vault and connection editor live in
//! their own modules).

mod credential_prompt;
mod error_window;

pub use credential_prompt::{needs_prompt, CredentialPrompt, CredentialPromptEvent};
pub use error_window::{open_error_window, ErrorWindow};
