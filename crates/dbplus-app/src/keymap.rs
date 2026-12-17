//! The default key bindings, bound once at startup by `app::bind_global_keys`.
//!
//! Bindings are scoped by the key context a view declares (`.key_context(..)`), so the same key
//! means different things in the grid, a menu or the editor. Ctrl on Linux and Windows, Cmd on
//! macOS. Bindings added later take precedence over these, so a user keymap file can be layered
//! on top without changing this table.

use gpui_kit::{App, KeyBinding};

use crate::actions::{app, grid, popup, query_editor as editor};

/// The key contexts the app's views declare.
pub mod context {
    pub const WORKSPACE: &str = "Workspace";
    pub const WELCOME: &str = "Welcome";
    pub const GRID: &str = "Grid";
    pub const QUERY_EDITOR: &str = "QueryEditor";
    /// The F1 palette; its bindings also apply while its filter field has focus.
    pub const COMMAND_PALETTE: &str = "CommandPalette";
    /// The prompt dialogs (`dialogs::alert`, `confirm`, `typed_confirm`).
    pub const DIALOG: &str = "Dialog";
    /// The workspace modals (filter, save query, database manager, ...): Escape closes them.
    pub const MODAL: &str = "Modal";
    /// Dropdown and context menus.
    pub const POPUP: &str = "Popup";
    /// The themed select.
    pub const PICKER: &str = "Picker";
}

#[cfg(target_os = "macos")]
macro_rules! secondary {
    ($key:literal) => {
        concat!("cmd-", $key)
    };
}
#[cfg(not(target_os = "macos"))]
macro_rules! secondary {
    ($key:literal) => {
        concat!("ctrl-", $key)
    };
}

pub fn bind(cx: &mut App) {
    cx.bind_keys(app_bindings());
    cx.bind_keys(popup_bindings());
    cx.bind_keys(grid_bindings());
    cx.bind_keys(editor_bindings());
}

fn app_bindings() -> Vec<KeyBinding> {
    vec![
        KeyBinding::new(secondary!("="), app::ZoomIn, None),
        KeyBinding::new(secondary!("+"), app::ZoomIn, None),
        KeyBinding::new(secondary!("-"), app::ZoomOut, None),
        KeyBinding::new(secondary!("0"), app::ZoomReset, None),
    ]
}

fn popup_bindings() -> Vec<KeyBinding> {
    use context::*;
    let palette = "CommandPalette > Input";
    vec![
        // Escape closes the innermost thing that is open.
        KeyBinding::new("escape", popup::Cancel, Some(WORKSPACE)),
        KeyBinding::new("escape", popup::Cancel, Some(MODAL)),
        KeyBinding::new("escape", popup::Cancel, Some(DIALOG)),
        KeyBinding::new("escape", popup::Cancel, Some(POPUP)),
        KeyBinding::new("escape", popup::Cancel, Some(PICKER)),
        KeyBinding::new("escape", popup::Cancel, Some(COMMAND_PALETTE)),
        // The palette's filter field would take these for itself.
        KeyBinding::new("escape", popup::Cancel, Some(palette)),
        KeyBinding::new("up", popup::SelectPrevious, Some(palette)),
        KeyBinding::new("down", popup::SelectNext, Some(palette)),
        // Enter on the welcome screen continues with the suggested connection.
        KeyBinding::new("enter", popup::Confirm, Some(WELCOME)),
        // Dialogs: Tab cycles the buttons (and field); Enter or Space presses the focused button.
        KeyBinding::new("tab", popup::FocusNext, Some(DIALOG)),
        KeyBinding::new("shift-tab", popup::FocusPrevious, Some(DIALOG)),
        KeyBinding::new("enter", popup::Confirm, Some(DIALOG)),
        KeyBinding::new("space", popup::Confirm, Some(DIALOG)),
        // Menus.
        KeyBinding::new("enter", popup::Confirm, Some(POPUP)),
        KeyBinding::new("space", popup::Confirm, Some(POPUP)),
        KeyBinding::new("down", popup::SelectNext, Some(POPUP)),
        KeyBinding::new("up", popup::SelectPrevious, Some(POPUP)),
        KeyBinding::new("home", popup::SelectFirst, Some(POPUP)),
        KeyBinding::new("end", popup::SelectLast, Some(POPUP)),
        // The select: Up/Down open it, then move; Tab closes it and moves on.
        KeyBinding::new("enter", popup::Confirm, Some(PICKER)),
        KeyBinding::new("space", popup::Confirm, Some(PICKER)),
        KeyBinding::new("down", popup::SelectNext, Some(PICKER)),
        KeyBinding::new("up", popup::SelectPrevious, Some(PICKER)),
        KeyBinding::new("tab", popup::Dismiss, Some(PICKER)),
        KeyBinding::new("shift-tab", popup::Dismiss, Some(PICKER)),
    ]
}

fn grid_bindings() -> Vec<KeyBinding> {
    use context::GRID;
    let mut bindings = vec![
        KeyBinding::new(secondary!("c"), grid::CopySelection, Some(GRID)),
        KeyBinding::new(secondary!("v"), grid::Paste, Some(GRID)),
        KeyBinding::new("enter", grid::EditCell, Some(GRID)),
        KeyBinding::new("escape", popup::Cancel, Some(GRID)),
        KeyBinding::new("up", grid::MoveUp, Some(GRID)),
        KeyBinding::new("down", grid::MoveDown, Some(GRID)),
        KeyBinding::new("left", grid::MoveLeft, Some(GRID)),
        KeyBinding::new("right", grid::MoveRight, Some(GRID)),
        KeyBinding::new("shift-up", grid::MoveUp, Some(GRID)),
        KeyBinding::new("shift-down", grid::MoveDown, Some(GRID)),
        KeyBinding::new("shift-left", grid::MoveLeft, Some(GRID)),
        KeyBinding::new("shift-right", grid::MoveRight, Some(GRID)),
        KeyBinding::new(secondary!("up"), grid::JumpUp, Some(GRID)),
        KeyBinding::new(secondary!("down"), grid::JumpDown, Some(GRID)),
        KeyBinding::new(secondary!("left"), grid::JumpLeft, Some(GRID)),
        KeyBinding::new(secondary!("right"), grid::JumpRight, Some(GRID)),
    ];
    // On macOS the grid has always taken Ctrl as well as Cmd.
    if cfg!(target_os = "macos") {
        bindings.extend([
            KeyBinding::new("ctrl-c", grid::CopySelection, Some(GRID)),
            KeyBinding::new("ctrl-v", grid::Paste, Some(GRID)),
            KeyBinding::new("ctrl-up", grid::JumpUp, Some(GRID)),
            KeyBinding::new("ctrl-down", grid::JumpDown, Some(GRID)),
            KeyBinding::new("ctrl-left", grid::JumpLeft, Some(GRID)),
            KeyBinding::new("ctrl-right", grid::JumpRight, Some(GRID)),
        ]);
    }
    bindings
}

/// The query editor. Ctrl/Cmd+Enter arrives as the editor's own `PressEnter { secondary }`
/// event, so Run Statement has no binding here.
fn editor_bindings() -> Vec<KeyBinding> {
    use context::QUERY_EDITOR as CX;
    // Shift+Alt+arrows add cursors on Linux (as in Monaco there), so copying lines moves to
    // Ctrl+Shift+Alt+arrows on Linux only.
    #[cfg(target_os = "linux")]
    let (copy_up, copy_down) = ("ctrl-shift-alt-up", "ctrl-shift-alt-down");
    #[cfg(not(target_os = "linux"))]
    let (copy_up, copy_down) = ("shift-alt-up", "shift-alt-down");
    vec![
        KeyBinding::new(secondary!("shift-enter"), editor::RunAll, Some(CX)),
        KeyBinding::new(secondary!("s"), editor::SaveQuery, Some(CX)),
        KeyBinding::new("shift-alt-f", editor::FormatSql, Some(CX)),
        // ED-16: Monaco's default editing keys the editor component lacks.
        KeyBinding::new(secondary!("d"), editor::AddNextOccurrence, Some(CX)),
        KeyBinding::new(
            secondary!("shift-l"),
            editor::SelectAllOccurrences,
            Some(CX),
        ),
        KeyBinding::new(secondary!("/"), editor::ToggleLineComment, Some(CX)),
        KeyBinding::new(secondary!("shift-k"), editor::DeleteLines, Some(CX)),
        KeyBinding::new("f1", editor::ShowCommandPalette, Some(CX)),
        KeyBinding::new("alt-up", editor::MoveLinesUp, Some(CX)),
        KeyBinding::new("alt-down", editor::MoveLinesDown, Some(CX)),
        KeyBinding::new(copy_up, editor::CopyLinesUp, Some(CX)),
        KeyBinding::new(copy_down, editor::CopyLinesDown, Some(CX)),
    ]
}
