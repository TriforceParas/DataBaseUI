# Refactor plan: an idiomatic GPUI codebase

The GPUI app was written as a 1:1 port of the Tauri + React client, so its structure still follows
the old one: a string-and-JSON backend API shaped for IPC, click handlers instead of actions,
shared state refreshed by hand across windows, React "hosts" in every window, and comments that
point at deleted `.tsx` files. With Tauri gone (tag `tauri-final`), this plan moves the code to the
conventions GPUI applications use (Zed being the reference), in small steps that keep the app
working and looking the same.

## Principles

- **Entities own state; views render it.** Shared state is an `Entity` or a `Global` that views
  `observe`, never copied into each window and refreshed by hand.
- **Actions, key contexts, one keymap.** Every command is an action (`actions!(area, [...])`).
  Buttons, menus, shortcuts and the command palette dispatch the same action; keys are bound in one
  place per platform, scoped by `key_context`.
- **Events up, observation across.** Child views emit typed events (`EventEmitter`); parents
  subscribe. Siblings and windows share entities rather than calling each other.
- **Tasks are owned.** Async work runs in `cx.spawn` / the background executor and its `Task` is
  stored on the entity, so closing a view cancels its work.
- **Typed core API.** `dbplus-core` speaks in Rust types (`Engine`, `SessionId`, `CoreError`), not
  strings shaped for a webview.
- **Components are `RenderOnce` builders**: `Button::new(id, label).icon(..).on_click(..)`, as in
  Zed's `ui` crate, instead of free functions taking many arguments.

## Non-goals

- No visible change to layout, colours, animations or behaviour unless a step says so and the owner
  agreed. The look approved in the migration is the spec.
- The tokio bridge (`backend.rs`) stays: sqlx and Tiberius need tokio, GPUI has its own executor.
- `dbplus-core` and `dbplus-app` stay separate crates (the core builds and tests without GPUI and the
  compiler keeps UI out of the database layer).

## Where the code is now

| Area | Today | Target |
| --- | --- | --- |
| Core API | 116 `Result<_, String>`, 14 `db_type: &str`, `"session:<uuid>"` strings | `CoreError`, `Engine`, `SessionId` |
| Dependencies | duplicated in both `Cargo.toml`s; sqlx 0.8 / tiberius 0.12 with open RustSec findings | `[workspace.dependencies]`; sqlx 0.9 / tiberius 0.13 |
| Commands | 2 `actions!`, 16 `on_action`, 172 `on_click`, 31 raw keystroke matches, 17 `KeyBinding::new` in views | actions per area, `keymap.rs`, key contexts |
| Preferences | `Services` global mutated in 14 places, saved by hand in 13 | `Settings` global: `update_settings(cx, \|s\| ..)` saves and notifies observers |
| Connections / vault | `shell.rs` `Open` registry and `refresh_*` calls between windows | `ConnectionStore` / `VaultStore` entities with change events |
| Overlays | dialog, toast, loader and menu hosts built per window root | one overlay layer per window with a small API (`open_modal::<V>`, `toast(..)`) |
| Big views | `query/view.rs` 2086 lines, welcome 1406, connection editor 1360, table view 1279, workspace view 1257, grid 1203 | child entities and `RenderOnce` parts, each under ~600 lines |
| Comments | 66 "port of `X.tsx`", 37 CSS references | describe what the code does |

## Phases

Each step is its own commit (or a few), with `cargo fmt --all --check`, Clippy (`-D warnings`)
and `cargo test --workspace --locked --release` green, and the live MySQL / Postgres suites for
anything touching `dbplus-core`.

### R0. Hygiene (no behaviour change)

1. `[workspace.package]` (version, edition, rust-version, license) and `[workspace.dependencies]`
   for the shared crates; both members inherit. One version bump per release.
2. Remove public API that only the removed demos used (narrow `pub` to `pub(crate)` and let the
   compiler's dead-code warnings list it; keep what integration tests use on purpose).
3. Rewrite module docs and comments that cite deleted React/CSS files to describe behaviour.
   Keep `UI_PARITY_SPEC.md` references where a value (timing, size) needs a source.

### R1. Core API and dependency upgrades

1. `CoreError` (`thiserror`): `Connection`, `Auth`, `ReadOnly`, `Policy { .. }`, `Cancelled`,
   `Timeout`, `NotSupported { engine, feature }`, `Store`, `Keyring`, `Io`, `Sql { code, message }`.
   `Display` keeps today's user-facing messages, so toasts read the same.
   The app's `error_summary.rs` matches variants instead of message text.
2. `Engine` instead of `db_type: &str` through `ops/` and `services/`; `Connection.db_type` parses
   once at the edge (`Engine::from_id`), unknown engines fail there.
3. `SessionId` newtype (keeps the random UUID and opaque `Display`).
4. Upgrade `sqlx` 0.8 → 0.9 (fixes GSEC-07, makes `rsa` optional) and `tiberius` 0.12 → 0.13
   with rustls 0.23 (fixes GSEC-06). Re-run `cargo audit`; update `ideas/SECURITY_AUDIT.md`.
5. The app stops using `sqlx` directly (`main.rs`, `backend.rs`, `startup.rs`): anything it needs
   becomes a core function.
6. Split the largest core modules by responsibility (`ops/db_ops.rs` 1875 lines: query execution,
   table operations, database operations; `ops/connection.rs` 1508: connect/test, profiles,
   import/export).

### R2. App-wide state

1. `Settings` global wrapping `Prefs` with `Settings::get(cx)` and
   `update_settings(cx, |prefs| ..)`, which saves atomically and notifies; theme, zoom and fonts
   apply from one `observe_global::<Settings>` in `app.rs`. Replaces `global_mut` + `save_prefs`.
2. `ConnectionStore` entity (list, ranking, last-opened) emitting `Added / Updated / Removed`;
   welcome, connection editor, workspace switcher and vault observe it. Replaces `refresh_welcome`
   and the `refresh_vault` calls that `shell.rs` makes into open editors.
3. `TableSettingsStore` and remembered tabs move behind the same pattern.
4. `Services` shrinks to the backend handle; window bookkeeping (`Open`) stays only for "focus the
   existing window".

### R3. Actions and keymap

1. One `actions.rs` per area (`workspace`, `grid`, `editor`, `sidebar`, `tabs`, `welcome`,
   `dialog`) with `actions!` (and `#[action]` structs where a payload is needed).
2. `keymap.rs` with the default bindings per platform (Ctrl on Linux/Windows, Cmd on macOS), bound
   once at startup with key contexts (`Workspace`, `Grid`, `Editor`, `Sidebar`, `Welcome`, `Modal`).
   Removes the 17 `KeyBinding::new` calls in views and the 31 raw keystroke matches.
3. Buttons and menu items dispatch actions (`window.dispatch_action(..)` / `.on_click` sending the
   action), so a command has one handler.
4. The F1 palette lists every action available in the focused context, with its binding.
5. Tests drive commands with `cx.dispatch_action` as well as keystrokes.

### R4. Views and components

1. Split the big views into child entities with their own `Render` and events:
   - `query/view.rs`: editor pane, results pane, toolbar, run controller.
   - `workspace/view.rs`: tab host, navbar, changelog panel controller.
   - `welcome/view.rs`, `connection_editor/view.rs`, `table_view.rs`, `grid/view.rs`.
2. `ui/` becomes a component kit of `RenderOnce` builders (`Button`, `IconButton`, `Checkbox`,
   `Badge`, `Kbd`, `Modal`, `Spinner`, `EmptyState`) used everywhere instead of ad-hoc `div()`
   chains and free functions.
3. Animations use one small helper over GPUI's `with_animation` plus `Fade` for hovers; drop CSS
   emulation that GPUI now covers.

### R5. Overlays and windows

1. One overlay layer per window: modals (`open_modal::<V>(window, cx, |..| V::new(..))`, dismissed
   by a `DismissEvent`), toasts and the blocking loader, replacing the four separate hosts.
2. The error, credential-prompt and update windows stay separate OS windows (D1); each gets the
   same overlay layer for its own dialogs and toasts.

### R6. Async hygiene

1. Every long-running operation stores its `Task` on the entity (cancel on drop or on a new run);
   no detached work that outlives its view except deliberate fire-and-forget (logging).
2. Blocking file and process work (exports, PNG encoding, installers) runs on the background
   executor; `Rc<RefCell<..>>` shared state becomes entities where it crosses views.

### R7. Docs and tooling

`CLAUDE.md`, `README.md` and the skills follow each phase (actions/keymap and settings sections in
`CLAUDE.md` after R2/R3). Add a short `docs/ARCHITECTURE.md` with the entity map and event flow.

## Order

R0 → R1 → R2 → R3 → R4 → R5 → R6, with R7 alongside. R1 goes first among the big steps because the
upgrades and typed errors touch the same core code; R2 before R3 because actions read and write the
shared state; R4 is easier once commands are actions. The owner checks the app after R2, R3 and R5.

## Owner decisions (answered 2026-12-16)

| ID | Question | Decision |
| --- | --- | --- |
| D1 | Error / credential prompt / update: separate windows or in-window modals? | Keep separate windows |
| D2 | User-editable keymap file? | Not now; design the keymap so it can be added |
| D3 | Split `dbplus-app` further? | No; only if build times grow |
| D4 | Rename crates? | No |

## Progress

Finished 2026-12-16. Besides the steps below, the owner's UI review on that day led to fixes for a
dropdown crash, the title-bar connection switcher, table loading while connecting, grid scrolling,
the filter and column menus, Preferences and Database Manager layout, and new open/close animations
(commits `f892ac4` to `770f052`).

| Step | Status |
| --- | --- |
| R0 Hygiene | Done |
| R1 Core API and upgrades | Done (`CoreError` is a kind plus message rather than one variant per case; the UI decides on `kind()`) |
| R2 App-wide state | Done (stores notify observers with `cx.notify()` rather than Added/Updated/Removed events; owner check pending) |
| R3 Actions and keymap | Done, except: buttons still call the same view method as the action rather than dispatching it (dispatching from a click needs focus inside the view); the F1 palette still lists the editor commands only, since listing every action is a visible change for the owner to decide. Owner check pending |
| R4 Views and components | Done except the visual part: the big views are split into files by responsibility, and animations share one helper (`ui/presence.rs` for modals and dropdowns, `hover_fade` for hovers). The `RenderOnce` component kit and shorter `render` bodies are left for the owner's own UI work (they change styling code and need checking on screen) |
| R5 Overlays and windows | Done: `WindowRoot` is the one overlay layer per window (context menus, dialogs, toasts, loader as named fields); the workspace's centred modals go through `workspace/modal_layer.rs` (one of each kind, stacked in opening order) instead of a field and a render branch each. Modals keep their own events rather than a shared `DismissEvent` |
| R6 Async hygiene | Done: read-only loads store their `Task` (table page load, logs reload, database list, table designer lookups; the sidebar and table polling already did), so a new load or closing the view cancels them through `BackendTask`'s drop. Query runs, grid applies, table/database operations and saves stay detached on purpose: aborting a write midway would leave its outcome unknown. Blocking file, PNG and installer work already ran on the background executor; the remaining `Rc<RefCell>`/`Rc<Cell>` are element-local (layout bounds, hover state) or gpui-kit provider state inside the editor, none shared across views |
| R7 Docs and tooling | Done: `docs/ARCHITECTURE.md` (entity map, globals, windows, event flow, overlays and motion); `CLAUDE.md` conventions for task ownership, deferred widget callbacks, `ModalLayer`, `ui::presence` and the GPUI layout/scroll gotchas found while fixing the UI; the `engine-support` skill moved to `Engine`, `CoreError` and the split `ops/db_ops/`; README links the new docs |
