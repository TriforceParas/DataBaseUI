//! Every action the app's own views handle, by area. The default key bindings are in
//! [`keymap`](crate::keymap); a view declares a key context and handles the actions with
//! `.on_action(cx.listener(..))`.
//!
//! An action handler stops the action by default; it calls `cx.propagate()` when it leaves the
//! key to an outer view (the next handler of the same action up the tree, then the next binding).

/// Application-wide: interface zoom.
pub mod app {
    gpui_kit::actions!(app, [ZoomIn, ZoomOut, ZoomReset, Quit]);
}

/// Lists, menus, dialogs and modals: moving the highlight, choosing, cancelling, moving focus.
pub mod popup {
    gpui_kit::actions!(
        popup,
        [
            /// Escape: closes the popup, menu or modal (in the workspace, the open side panel).
            Cancel,
            /// Enter (and Space in menus and dialogs): chooses the highlighted entry or presses
            /// the focused button.
            Confirm,
            SelectNext,
            SelectPrevious,
            SelectFirst,
            SelectLast,
            /// Tab in a dialog: the next button or field.
            FocusNext,
            FocusPrevious,
            /// Tab on an open dropdown: closes it and lets focus move on.
            Dismiss,
        ]
    );
}

/// The data grid (table tabs and query results).
pub mod grid {
    gpui_kit::actions!(
        grid,
        [
            CopySelection,
            Paste,
            EditCell,
            MoveUp,
            MoveDown,
            MoveLeft,
            MoveRight,
            /// Ctrl/Cmd+arrow: to the first or last row or column.
            JumpUp,
            JumpDown,
            JumpLeft,
            JumpRight,
        ]
    );
}

/// The SQL editor of query tabs.
pub mod query_editor {
    gpui_kit::actions!(
        query_editor,
        [
            RunStatement,
            RunAll,
            SaveQuery,
            FormatSql,
            AddNextOccurrence,
            SelectAllOccurrences,
            ToggleLineComment,
            MoveLinesUp,
            MoveLinesDown,
            CopyLinesUp,
            CopyLinesDown,
            DeleteLines,
            ShowCommandPalette,
        ]
    );
}
