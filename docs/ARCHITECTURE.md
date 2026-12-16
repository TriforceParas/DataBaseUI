# Architecture

How the GPUI app is put together: which entities own what, and how a change travels between them.
`CLAUDE.md` has the conventions and commands; this is the map.

## Two crates

```
dbplus-app  (GPUI: windows, views, keymap, theme)
   │  services.backend.call(|state| async { dbplus_core::ops::… })
   ▼
dbplus-core (no GPUI: engines, sessions, SQL generation, app store, keyring, prefs, updater)
```

`dbplus-core` speaks in typed values (`Engine`, `SessionId`, `CoreError` with an `ErrorKind`) and
builds and tests without GPUI. The app reaches it only through `backend.rs`.

## The backend bridge

sqlx and Tiberius need tokio; GPUI has its own executor. `BackendHandle` owns a tokio runtime and
the shared `AppState` (pools, sessions, policies). `backend.call(|state| async { … })` runs the work
on tokio and returns a `BackendTask`, a future the UI awaits inside `cx.spawn`. Dropping a
`BackendTask` aborts the tokio work, so a view that stores its `Task` cancels its backend calls by
being dropped or by starting a newer load.

Read-only loads (table pages, the sidebar, logs, database lists, designer lookups) are stored on
their view. Writes (query runs, grid applies, table and database operations, saves) are detached on
purpose: aborting a write midway would leave its outcome unknown.

## Globals

Installed once by `app::install_globals` (tests call it too):

| Global | What it holds | How it changes |
| --- | --- | --- |
| `Services` | the `BackendHandle` | never |
| `Settings` | `Prefs` (`settings.json`) | `update_settings(cx, \|prefs\| …)` saves and notifies; `app.rs` observes it and applies theme, zoom and fonts to every window |
| `Stores` | the `ConnectionStore` and `VaultStore` entities | `Store::refresh(cx)` after a change re-reads the list; observers re-render |
| `TableSettingsStore` | hidden columns and auto-refresh per table | `set(key, settings)` saves |
| `AppTheme` | the resolved theme tokens | `gpui_theme::apply` (from the `Settings` observer) |

## Windows

`shell.rs` opens every OS window with a `WindowRoot`: the content view plus the window's overlay
layer (context menus, prompt dialogs, toasts, the blocking loader). Code that has a `&Window` reaches
those through `ui::per_window` (`dialogs::confirm`, `toasts::show`, `loader::set`,
`menu::show_context_menu`).

| Window (`WindowKind`) | Content | Reads |
| --- | --- | --- |
| Main | `WelcomeScreen` | `ConnectionStore` |
| ConnectionEditor | `ConnectionEditor` | `VaultStore` |
| Vault | `VaultWindow` | `VaultStore` |
| Workspace (one per connection) | `WorkspaceWindow` | `ConnectionStore` (navbar switcher) |
| CredentialPrompt, Error, UpdateNotification | `aux_windows/` | — |

Windows do not call into each other. They emit events to `shell.rs` (`WelcomeEvent`,
`EditorEvent`, `CredentialPromptEvent`), which opens or focuses the right window, and they share
data through the stores. Saving a connection in the editor refreshes `ConnectionStore`, and the
welcome screen and every workspace switcher update by observation.

## The workspace window

```
WorkspaceWindow
├── WorkspaceSession       the database session: start, health monitor, reconnect
├── Navbar                 → NavbarEvent (switch connection, toggle panels, search, preferences)
├── Sidebar                → SidebarEvent (open table or query, table operations, switch database)
├── tabs
│   ├── TableView          → TableViewEvent (insert, delete, edit cell, filter, export)
│   │   ├── DataGrid       → GridEvent
│   │   └── ColumnPicker
│   ├── QueryView          → QueryViewEvent (logged run, save, relax limits, export)
│   ├── TableCreator, SchemaDiagram, LogsView, schema grids
├── Changelog / EditPane   right-hand panels (pending changes, row editor)
├── ModalLayer             save query, relaxed limits, duplicate, database manager, change errors
├── Preferences, filter builder, tag dialog
└── CloseConfirm
```

- **Events up.** Children emit typed events; `WorkspaceWindow` subscribes and does the work
  (`view/events.rs`, `editing.rs`, `queries.rs`, `table_ops.rs`, `changelog_flow.rs`,
  `filtering.rs`, `tabs.rs`).
- **Observation across.** `WorkspaceSession` emits `SessionEvent::Changed` when a session id
  becomes usable; the sidebar refetches and a table view that has not loaded yet loads.
- **Pending changes.** Grid edits queue in the table view's `ChangeSet` (`workspace/changes.rs`)
  and show as marks in the grid. The changelog previews and applies them as one batch, unless the
  change log is switched off in Preferences.

## Commands and keys

Every command is an action (`actions.rs`: `app`, `popup`, `grid`, `query_editor`, …). `keymap.rs`
binds the defaults once per platform (Ctrl on Linux and Windows, Cmd on macOS), scoped by key
context (`keymap::context`: `Workspace`, `Grid`, `QueryEditor`, `Dialog`, `Modal`, `Popup`,
`Picker`, …). A view sets `.key_context(..)` and handles actions with `.on_action`; a handler that
leaves the key to an outer view calls `cx.propagate()`.

## Overlays and motion

- Prompt dialogs, toasts and the loader belong to the window root (above).
- The workspace's centred modals go through `ModalLayer` (`show`, `close::<V>`, `get::<V>`): one
  of each kind, each on its own backdrop.
- `ui/presence.rs` animates things that appear and disappear: modals fade and rise in and sink out;
  dropdowns (menus, context menus, selects, the column picker, the filter builder) slide out of
  their trigger and fold back. A closed modal or menu stays drawn until its exit has played but no
  longer counts as open and ignores input. Reduced motion skips the animation.

## Dropdowns

- `menu::MenuButton` and `menu::show_context_menu` for menus; `select::ThemedSelect` for value
  pickers. Both run their item action or change handler deferred (`window.defer`), after their own
  update, because handlers often write back into the same menu or select.
- A menu trigger stops the mouse-down from propagating, so a press on it never reaches a title bar
  (window drag, double-click to maximise) or a clickable card behind it.
