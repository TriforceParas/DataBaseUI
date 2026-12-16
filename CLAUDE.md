# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

DB+ SQL Manager: a native desktop SQL client written in Rust with GPUI (via `gpui-kit` 0.13). It is a Cargo workspace with two crates: `crates/dbplus-core` (everything that is not UI) and `crates/dbplus-app` (the GPUI app, binary `dbplus-app`). It replaced a Tauri 2 + React app; the last commit with that app is tagged `tauri-final`, and `docs/migration/` records the port.

## Commands

Run from the repo root. Always build and test in **release**: debug GPUI builds are huge and render and test very slowly. The repo usually sits on a mounted NTFS drive, so keep build output off it:

```bash
export CARGO_TARGET_DIR=$HOME/.cache/databaseui-spike-target
cargo run --release                                                    # the app
cargo fmt --all --check
cargo clippy --workspace --locked --release --all-targets -- -D warnings
cargo test --workspace --locked --release
cargo test -p dbplus-core --release <name_filter>                     # one crate / filter
cargo test -p dbplus-app --release --test query_view                  # one integration test file
```

CI (`.github/workflows/ci.yml`) runs fmt, Clippy and tests on Ubuntu 22.04, Windows and macOS. The `verify` skill mirrors it. Opt-in live suites run against real servers (`DBPLUS_TEST_MYSQL`, `DBPLUS_TEST_POSTGRES`; see `docs/migration/TESTING_GUIDE.md`); they create and drop their own `dbplus_test_…` databases.

Linux builds need the xkbcommon (incl. x11), Wayland, Vulkan, fontconfig, FreeType and D-Bus development packages. Oracle connections need Oracle Instant Client at run time; other engines need nothing extra.

## Architecture

`docs/ARCHITECTURE.md` maps the entities, globals, windows and event flow; `docs/REFACTOR_PLAN.md` records the move from the Tauri-shaped port to these conventions.

### `dbplus-core` (no GPUI dependency)

- `db/`: `pool.rs` `PoolWrapper` is an enum over the engine connections (sqlx pools for MySQL, Postgres, SQLite; a mutex-wrapped Tiberius client for SQL Server; a mutex-wrapped `oracle::Connection`). Engine-specific behaviour is a `match` on it, so engine support touches every arm. For the sqlx engines use `pool.execute(sql, &args)` / `pool.execute_all(&statements)`; SQL built at run time goes to sqlx through `db::dynamic_sql` (sqlx 0.9 rejects unmarked dynamic SQL), with values as bind parameters. `session.rs` holds the `SessionId` handles (`session:<uuid>`), `get_connection` / `get_write_connection` (both take `&SessionId`; `ops::connection::open_session` opens or reuses one) and the per-session policy; `state.rs` the shared `AppState`; `app_store.rs` `init_db` creates and migrates the app's own SQLite store (see the `app-db-migration` skill).
- `ops/`: the operations the UI calls (connections, credentials/vault, CRUD, DDL, filters, saved queries, tags, logging, SSH, TLS). `services/`: pure, unit-tested SQL generation and policy (`filter_sql`, `schema_sql`, `ddl_sql`, `query_policy`, `cell_format`, `cloud_postgres`, `sql_split`, `sql_format`). Put dialect-specific SQL in `services/`, not in `ops/`.
- `error.rs`: `CoreError` (an `ErrorKind` plus the message the user sees) and `CoreResult<T>`; everything in the core returns it. Conversions from sqlx, Tiberius, oracle, keyring and I/O errors classify the kind (foreign key, unique, connection, timeout, …); add a prefix with `.context("Failed to …")` rather than `format!`, so the kind survives. Use the constructors (`invalid`, `not_found`, `blocked`, `not_supported`, `timeout`, `cancelled`) for errors raised in the core. The UI decides on `kind()`, never on message text.
- `catalog.rs` is the single source for listing tables and databases (system objects hidden, names sorted).
- `features/`: domain models shared with the UI. `engines.rs` is the per-engine capability table (`grid_write`, `schema_write`, `ssh_tunnel`, …); gate features on `Engine::supports`, never on ad-hoc `db_type` checks. Dialect code takes an `Engine`, not a string id: `connection.engine()`, `pool.engine()`, `Engine::parse` for outside input. SQL Server and Oracle have write workflows disabled. `completion*.rs` is the SQL completion model, `updater.rs` the release manifest and signature check.
- `prefs.rs`: `settings.json` (theme, zoom, fonts, change-log switch, remembered tabs), fail-open; `prefs_import.rs` imports the Tauri app's webview preferences on the first launch.
- Transaction-mode poolers (Supabase port 6543, Neon `-pooler` hosts) get `statement_cache_capacity(0)` and cannot be used for read-only profiles. Detection uses the profile's real host/port (`cloud_postgres::is_transaction_pooler`), since through an SSH tunnel the pool only sees `127.0.0.1`.

### `dbplus-app` (GPUI)

- `main.rs` first acts as an OpenSSH askpass helper when `DBPLUS_SSH_ASKPASS_KEY_ID` is set (answers and exits without opening a window). `app.rs` boots (`startup::boot`: app store, preferences, tokio runtime; fails closed), applies the theme and fonts, binds global keys and opens the main window.
- `shell.rs` opens and tracks the separate OS windows (`windows.rs` `WindowKind`: main/welcome, workspace per connection, connection editor, vault, credential prompt, error, update). Every window root hosts dialogs, toasts, loaders and context menus.
- App-wide state is in globals set up by `app::install_globals`: `Services` (the backend handle), `settings::Settings` (preferences; change them with `update_settings`, and the observer in `app.rs` applies theme, zoom and fonts), `stores` (`ConnectionStore`, `VaultStore`: entities that views `cx.observe`; call `refresh` after a change) and `TableSettingsStore`.
- `backend.rs` bridges to the tokio runtime: `services.backend.call(|state| async { … })` returns a future to await in `cx.spawn`. Never block the UI thread on `block_on`. Dropping the future aborts the work: a read-only load stores its `Task` on the view (cancelled by a newer load or by closing the view); writes stay detached on purpose so they run to completion.
- `workspace/`: the connection window (sidebar, tab bar, data grid, query editor in `query/`, changelog and pending changes, filter modal, schema diagram, table designer, database manager, logs, preferences).
- `theme/` (tokens from the JSON themes in `assets/themes/`, embedded by `build.rs`), `ui/` (fonts, icons, easing/motion, hover transitions, loaders, buttons). Sizes go through `ui::r(px)` so the whole UI follows the zoom setting.
- `updater.rs`: launch and on-demand update checks, download, verify, install, relaunch. `packaging/`: installer config and scripts (see `docs/RELEASING.md`).

### Conventions

- Grid edits are queued as pending changes (`workspace/changes.rs`) and previewed and applied in a batch through the changelog, unless the change log is switched off.
- Keys: actions are declared in `actions.rs` (by area), default bindings in `keymap.rs` (scoped by key context, Ctrl vs Cmd per platform). A view sets `.key_context(keymap::context::…)` and handles actions with `.on_action`; don't match raw keystrokes in `on_key_down`. A handler that leaves the key to an outer view calls `cx.propagate()`.
- Confirmations and prompts go through `dialogs::alert` / `confirm` / `typed_confirm`; notices through `toasts::show`; dropdowns through `menu::MenuButton` and the themed `select`; the workspace's centred modals through `workspace/modal_layer.rs` (`modals.show(entity, cx)` / `close::<V>(cx)`). Don't hand-roll overlays.
- Callbacks that run inside a widget's own update (a select's `on_change`, a menu item's action) are deferred with `window.defer`: handlers often write back into the same widget, and updating an entity inside its own update panics ("already being updated").
- Animations check `cx.reduce_motion()` (`ui/motion.rs` sets it from the OS) and use `cx.background_executor().now()`, not `Instant::now()`, so tests can drive the clock. Hover transitions use `ui::hover_fade::Fade`; things that appear and disappear (modals, dropdowns) use `ui::presence` (`Presence`, `Lingering`, `modal_style`, `drop_style`), which keeps a closed one drawn until its exit has played.
- Icons are SVGs in `assets/app-icons/` named by the `AppIcon` enum (`ui/icon_names.rs`); add a glyph by adding both.
- GPUI gotchas: `use gpui_kit::*` inside a test module shadows `#[test]` (import names explicitly); absolute overlay layers, including `canvas` layers that measure bounds, need `.top_0().left_0()` (without them the layer lands below its siblings and measures the wrong box); `overflow_hidden` clips to a rectangle, so a child with its own background inside a rounded panel rounds its own corners; a container that scrolls on one axis turns wheel movement on the other axis into its own unless it has `.restrict_scroll_to_axis()`; `stop_propagation` on a mouse-down inside a clickable element also stops that element's click; no items after a `#[cfg(test)]` module (Clippy); integration tests need `dbplus_app::app::bind_global_keys` for key bindings and `window.activate_window()` before focus-dependent assertions.

### Security rules

- Secrets (database passwords, SSH passphrases and keys, TLS key material) live only in the OS keyring (`keyring` crate), referenced by IDs. Never store them in SQLite, `settings.json`, logs or exported profiles. Use `Zeroizing` for secret strings.
- Tests must never touch the real keyring (use `keyring::mock`) or the real app data folder (use temp dirs; `startup::boot_in(dir, None)`).
- `ideas/SECURITY_AUDIT.md` (local, gitignored) holds the audit and open findings.

## Releases

`docs/RELEASING.md`. In short: bump `version` under `[workspace.package]` in the root `Cargo.toml`, `cargo update -w`, commit, push a `v<version>` tag. `.github/workflows/release.yml` runs CI, builds NSIS (Windows), universal `.app`/DMG (macOS, unsigned), `.deb`/`.rpm`/AppImage (Linux), signs the updater files with `TAURI_SIGNING_PRIVATE_KEY` (the Tauri app's key, so its installs update to these builds) and writes `latest.json`. Versions with a `-suffix` are pre-releases, which the updater ignores. A manual run from the Actions tab creates a draft.
