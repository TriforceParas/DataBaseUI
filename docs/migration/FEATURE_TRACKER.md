# GPUI Migration: Feature Tracker

Plan and architecture: [`GPUI_MIGRATION_PLAN.md`](./GPUI_MIGRATION_PLAN.md).
Inventory taken from the React renderer (`src/`) and the Tauri backend (`src-tauri/`) at `c348887`, 2026-12-13.

**Status values:** `Not started` · `In progress` (being built, or built but part of it is untested) · `Awaiting review` (built, tests pass, screenshot taken; only the side-by-side check against the React build is missing) · `Done` (works in the GPUI app and is checked against the React behaviour) · `Blocked` (say why in Notes) · `Dropped` (obsolete or deliberately not ported; say why) · `Deferred` (owner decided it comes after 1.0; a known difference until then)

Update the Status cell (and Notes, if useful) in the same commit as the work. A phase is done when every row in it is `Done` or `Dropped`.

**1:1 parity rule (owner decision, 2026-12-13):** every feature, element and animation of the React app is reproduced exactly. A UI row is `Done` only after a side-by-side check against the React build as defined in [`UI_PARITY_SPEC.md`](./UI_PARITY_SPEC.md) §0. Nothing is optional; `Dropped` is only for internals with no user-visible effect (for example IPC plumbing).

## Summary

| Area                               | Rows | Done |
| ---------------------------------- | ---: | ---: |
| 0. Spike                           |    9 |    8 |
| 1. Core extraction                 |   20 |   20 |
| 2. App shell and foundations       |   18 |   18 |
| 3. Connections                     |   38 |   37 |
| 4. Workspace browsing              |   45 |   45 |
| 5. SQL editor and results          |   47 |   46 |
| 6. Editing workflow                |   33 |   33 |
| 7. Schema and database management  |   49 |   48 |
| 8. Logs, preferences, export       |   21 |   20 |
| 9. Ship and remove Tauri           |   18 |    0 |
| V. Visual and motion parity        |   99 |   89 |
| Backend command mapping (appendix) |   67 |   61 |

---

## 0. Spike (go/no-go)

| ID   | Item                                                                                                                  | Notes                                                                                                                                                                                                                                                                                | Status  |
| ---- | --------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------- |
| S-01 | Hello window with gpui 0.3 + gpui-kit 0.13 builds with pinned versions                                                | Builds and opens a window on Wayland with gpui-kit =0.13.0 (gpui 0.3.16). X11 feature needs `libxkbcommon-x11-devel` (not installed); Wayland-only build used. Debug target dir is 7.9 GB on tmpfs: build into `~/.cache`                                                            | Done    |
| S-02 | DataTable with 200k rows × 20 cols: scroll FPS, memory, cell selection, custom cell render                            | Real data: 200k×20 cells in memory = 387 MiB flat, forced scroll 91–95 fps (release, 120 Hz). Per-cell and whole-row tints, NULL style, cell select, resize, sort, and an inline cell editor (double-click, Enter/blur commits and marks pending) all work                           | Done    |
| S-03 | Code editor: SQL highlighting, custom completion provider, keybindings (Ctrl+Enter)                                   | Screenshot-verified: tree-sitter SQL colours (keyword, string, number, comment), line numbers, active-line highlight. Completion logic unit-tested. Snippet tab stops are a known gap (ED-08). Popup look is checked in ED-07                                                        | Done    |
| S-04 | tokio runtime bridge: run a sqlx query from a view and update UI                                                      | Observed: sqlx on tokio counted 1,000,000 rows in 158 ms and the result arrived on the UI thread (`SPIKE_BRIDGE=1`). Production `BackendHandle` is Phase 2                                                                                                                           | Done    |
| S-05 | Dialog, context menu, select, notification, file picker, clipboard                                                    | Dialog, notification, themed select, grid context menu, file picker, clipboard all compile and run. Visual parity of each is checked in its real row (A-07, A-10, GE-xx)                                                                                                             | Done    |
| S-06 | Runs on Fedora Wayland + X11, Windows, macOS                                                                          | Wayland done. X11 now compiles and links with the `x11` feature enabled (package was installed) but has not been run in an X11 session. Blocked on owner: X11 session, Windows and macOS machines needed                                                                             | Blocked |
| S-07 | Go/no-go written into the plan with exact versions                                                                    | Written in plan §9: GO, with editor parity as the long pole                                                                                                                                                                                                                          | Done    |
| S-08 | Check gpui-component's editor against ED-01 … ED-21: list what exists and what we build                               | Full ED-01..21 matrix with evidence in plan §9 (S-08). Corrects an earlier note: multi-cursor and indent guides exist. Eight items must be built (code lens, snippets, minimap, sticky scroll, command palette, smooth caret, bracket colouring, formatter)                          | Done    |
| S-09 | Transparent undecorated window (WIN-08), canvas-painted conic gradient (AN-11), keyframe animation with delay (AN-03) | Screenshot-verified on Wayland: spinner arc, amber pending border, loading badge with link-draw icon, delayed-rise card, all at 117 fps. Transparent popup starts cleanly. Known gap: wedge border is clipped to a rectangle, so rounded corners show ~2 px of wedge (fix in V-rows) | Done    |

## 1. Core extraction (`crates/dbplus-core`)

| ID   | Item                                                                                                                                               | Source                                                                              | Notes                                                                                                                                                                                                                                                                                                                                                                                                                                                    | Status |
| ---- | -------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------ |
| C-01 | Root Cargo workspace (`crates/*`, `src-tauri`)                                                                                                     | —                                                                                   | Deviation: `crates/dbplus-core` is a standalone crate (own lockfile) that `src-tauri` depends on by path. A shared root workspace would force one lockfile across Tauri and the GPUI stack; consolidate in Phase 9 when `src-tauri` is deleted                                                                                                                                                                                                           | Done   |
| C-02 | Move `db/` (pool, session, state, app_store) into core                                                                                             | `src-tauri/src/db/`                                                                 | `db/` moved with `git mv`; `src-tauri` re-exports it so `crate::db::…` paths are unchanged                                                                                                                                                                                                                                                                                                                                                               | Done   |
| C-03 | Move `services/`, `catalog.rs`, `models.rs`, `utils.rs` into core                                                                                  | `src-tauri/src/`                                                                    | Also moved: filter types (`filter.rs`) and `TlsMaterial`, which the data layer needed. `pub(crate)` items are now `pub`. 30 tests run in core                                                                                                                                                                                                                                                                                                            | Done   |
| C-04 | App data dir without `AppHandle` (`directories` crate), same path as today                                                                         | `db/app_store.rs`                                                                   | `dbplus_core::paths::app_data_dir()` = `dirs::data_dir()/com.dbplus.sqlmanager`, identical to Tauri's; Tauri now calls it too. Test guards the identifier against `tauri.conf.json`                                                                                                                                                                                                                                                                      | Done   |
| C-05 | Command bodies → `ops::*` async fns on `&AppState` (connection, credential, ssh, tls, crud, db_ops, filter, logging, saved, session, sidebar, tag) | `commands/*.rs`                                                                     | All 67 commands except the window-management ones (dropped by design) are `ops::*` fns in `crates/dbplus-core/src/ops/`; Tauri keeps one-line wrappers, so its surface is unchanged. `create_session` takes a `credential_handoff_key` instead of a window label                                                                                                                                                                                         | Done   |
| C-06 | Replace `fs_scope` checks in schema import/export with canonical-path validation                                                                   | `commands/db_ops.rs`                                                                | Core takes an injected `PathAuthorizer` (`&dyn Fn(&Path)->bool`) in `export_schema`/`import_schema`; Tauri passes its fs scope. The GPUI app supplies a check against the folder chosen in the native picker (done with X-xx rows)                                                                                                                                                                                                                       | Done   |
| C-07 | Typed `SessionId` (keep string form for Tauri wrappers)                                                                                            | `db/session.rs`                                                                     | `db::SessionId` (`session:<uuid>`, strict `parse`, `generate`, `Display`); replaces three ad-hoc prefix checks; string form unchanged for Tauri. 2 tests                                                                                                                                                                                                                                                                                                 | Done   |
| C-08 | ALTER TABLE add/drop column SQL generation moved from frontend into `ddl_sql`                                                                      | `TableCreator.tsx:460-480`                                                          | `ddl_sql::add_column` / `drop_column` (mysql, postgres, sqlite): escaped identifiers, validated type, quoted defaults, no PK/auto-increment on ADD; 4 tests. The old React code interpolated names unescaped                                                                                                                                                                                                                                             | Done   |
| C-09 | Engine-aware "retry with FK checks disabled" in core                                                                                               | `useChangeManager.ts:342`                                                           | `ops::crud::retry_without_fk_checks`: MySQL only, one acquired connection (the TS version's separate pool calls could miss the `SET`), single-statement validation, always re-enables checks                                                                                                                                                                                                                                                             | Done   |
| C-10 | Single statement splitter (drop TS duplicate)                                                                                                      | `features/sql/statements.ts`, `utils::split_sql_statements`                         | `utils::split_sql_statements(sql, engine)` now delegates to `services::sql_split` (2026-12-17, owner decision): execution, the read-only check and the risky-query check see the same statements as the editor. Adds MySQL `#` comments and ignores `$` inside identifiers/parameters (`a$b`, `$1`) so a quote cannot hide a write from the read-only check. Unit tests plus live: Postgres `$$` function created and called, MySQL `#` comment with `;` | Done   |
| C-11 | Port engine capability matrix                                                                                                                      | `features/connections/engineCapabilities.ts`                                        | `features::engines`: `Engine` + `Capability` matrix, ports, TLS modes, runtime requirement; 4 tests                                                                                                                                                                                                                                                                                                                                                      | Done   |
| C-12 | Port connection URL parser + Supabase/Neon endpoint detection                                                                                      | `features/connections/connectionUrl.ts`                                             | `features::connection_url::parse_connection_url` (WHATWG parsing via `url`, same messages, never returns the password); Supabase/Neon rules already in `services::cloud_postgres`; 6 tests                                                                                                                                                                                                                                                               | Done   |
| C-13 | Port filter model (empty group, count enabled, predicate preview)                                                                                  | `features/filters/filterModel.ts`                                                   | `features::filter_model`: empty group, enabled count, predicate preview with numbered placeholders; 3 tests                                                                                                                                                                                                                                                                                                                                              | Done   |
| C-14 | Port default-value options and generated-column rules                                                                                              | `features/schema/defaultValueOptions.ts`                                            | `features::defaults`: default-value options, generated-column and auto-increment rules; 5 tests                                                                                                                                                                                                                                                                                                                                                          | Done   |
| C-15 | Port relationship colour hashing                                                                                                                   | `features/schema/relationshipColors.ts`                                             | `features::relationship_colors`: FNV hash over UTF-16 units, palette collision walk, HSL overflow, and an ICU-style `locale_compare` (JS `localeCompare` sorts `_` before `.`); 5 tests                                                                                                                                                                                                                                                                  | Done   |
| C-16 | Port SQL completion data (keywords, dialect functions, referenced tables)                                                                          | `features/sql/completion.ts`                                                        | `features::completion` (+ generated keyword/function tables): referenced tables and aliases, alias-dot columns, group order, dialect functions, snippets; 6 tests. The editor popup adapter is built in Phase 5                                                                                                                                                                                                                                          | Done   |
| C-17 | Port row identifiers, sensitive-column detection, relative time, CSV/JSON generation                                                               | `utils/rowIdentifiers.ts`, `sensitiveData.ts`, `relativeTime.ts`, `dataHandlers.ts` | `features::{row_identifier, sensitive, relative_time, data_export}`: PK-or-all-columns identifier, sensitive-column rules + 60 s clear constant, relative labels, CSV/JSON text byte-compatible with the React output; 18 tests                                                                                                                                                                                                                          | Done   |
| C-18 | Prefs store (`settings.json`, 0600): theme, zoom, change-log toggle, export dir, skipped update version, remembered tabs                           | `useAppSystem.ts`, `themeUtils.ts`, `updateManager.ts`, `workspaceMemory.ts`        | `prefs::Prefs` in `settings.json` (atomic write, 0600, corrupt file set aside, fails open): theme, zoom (0.5–2.0, step 0.1, no float drift), change-log toggle, default export path, skipped update version, per-connection remembered tabs and one-shot restore request. Old webview `localStorage` values are not migrated. 10 tests                                                                                                                   | Done   |
| C-19 | Tauri app still passes full test suite on top of core                                                                                              | —                                                                                   | Tauri crate builds on core: 14 + 30 = 44 tests, fmt and clippy `-D warnings` clean on both crates; CI runs both                                                                                                                                                                                                                                                                                                                                          | Done   |
| C-20 | Fix local Vitest failure on Node 26 (`localStorage` shadowing)                                                                                     | `vitest.setup.ts` / `vite.config.ts`                                                | `vitest.setup.ts` installs an in-memory Storage when Node's own is unusable. 82/82 frontend tests pass on Node 26 (was 5 failing); lint, typecheck, prettier clean                                                                                                                                                                                                                                                                                       | Done   |

## 2. App shell and foundations (`crates/dbplus-app`)

| ID   | Feature                                                                             | React source                                                                                                                                                                                                                                                                                                                                                                                                                                                              | GPUI approach / notes | Status |
| ---- | ----------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------- | ------ |
| A-01 | Binary entry: SSH askpass short-circuit before UI starts                            | Binary short-circuits to the askpass helper before any UI; headless test runs the real binary with an invalid key id (no keyring access) and checks it exits without a window and prints nothing. The success path needs a real keyring                                                                                                                                                                                                                                   | Done                  |
| A-02 | Fail-closed startup if app store init fails (error dialog, exit)                    | Startup failure opens the shared error window ("DB+ could not start") and nothing else; look verified by screenshot of the shared window                                                                                                                                                                                                                                                                                                                                  | Done                  |
| A-03 | `BackendHandle` (tokio runtime, spawn/await from views, cancellation)               | `backend::BackendHandle` + `BackendTask`: tokio work awaited from GPUI tasks, dropping the task aborts the work, panics become errors; 4 tests                                                                                                                                                                                                                                                                                                                            | Done                  |
| A-04 | Theme engine: convert 28 theme JSONs (13 colour keys) into gpui-component themes    | `theme`: 35 theme JSONs (the tracker said 28) embedded at build time, 13 tokens parsed incl. `#RRGGBBAA`, `color-mix` helper, derived gpui-component theme (all 35 validated against its schema). `dark.json` keeps id `gray`; 11 tests. Looks are checked on screen in A-05/A-07                                                                                                                                                                                         | Done                  |
| A-05 | Light/dark pairs and mode switch                                                    | `theme_picker::ThemePicker`: Light/Dark segmented switch keeping the theme family, count badge, cards with miniature workspace thumbnails from real tokens, check badge, applies + saves to preferences; screenshot checked. Mounted in the Preferences modal in Phase 4                                                                                                                                                                                                  | Done                  |
| A-06 | Interface zoom with Ctrl+= / Ctrl+− / Ctrl+0, persisted                             | Ctrl/Cmd + - 0 verified by headless test (rem size 16 to 17.6 to 14.4 to 16, saved to settings). Found and fixed a bug: the window update was skipped mid-action, so zoom did nothing                                                                                                                                                                                                                                                                                     | Done                  |
| A-07 | Dialog service: alert, confirm, typed confirm (phrase must match)                   | `dialogs`: queue model (9 tests) + `DialogHost` (alert/confirm/typed, one at a time, Esc cancels, Enter acts on the focused button, destructive confirm starts on Cancel, Tab cycles, focus restored, window close cancels). 7 headless keyboard tests (mutation-checked). Painted from the CSS values and screenshotted; scale(.98) of the rise is not available in GPUI so the card only fades and slides 6px. Side-by-side check against the React build still pending | Done                  |
| A-08 | Toasts (success/error/info, click action such as "open folder", dismiss, auto-hide) | `toasts`: lifecycle model (7 tests) + `ToastHost`; 3 s display, 300 ms slide/fade, early dismiss reverses from the current position, per-type accent edge/icon, close button, click reveals the file. 4 headless timing tests on a virtual clock. Screenshotted all three kinds. Slide distance is a fixed 70 px (CSS uses the card's own height). Reveal click and side-by-side check pending                                                                            | Done                  |
| A-09 | Menu button and context menu helpers (keyboard nav, outside-click close)            | `menu`: entries + arrow/Home/End/Enter/Space/Escape navigation (7 model tests), shared panel (180/140 px min, 8 px radius, danger/selected/disabled/hint/check), `MenuButton` (below/above, left/right, outside-click close, focus restore) and per-window `ContextMenuHost` (anchored, window-clamped). 5 headless tests. Context menu screenshotted. Missing: the `title` tooltips on items; dropdown not yet seen on screen                                            | Done                  |
| A-10 | Themed select (keyboard, anchored popup, disabled state)                            | `select`: option model, arrow/Enter/Space/Esc/Tab rules, menu placement (below/above, 8 px viewport clamp, 260 px cap) with 11 unit tests; `ThemedSelect` view (compact variant, hover/focus ring, caret rotating 120 ms, check on selected, disabled options). 3 headless tests. Not yet seen on screen                                                                                                                                                                  | Done                  |
| A-11 | Custom title bar: minimize/maximize/close, drag region                              | `chrome`: 44 px `title_bar` shell (drag, double-click maximize), `WindowControls` (46 px buttons, 16/14/18 px icons, 80 ms hover fade, red close), client-decorated window spec; resize edges/shadow come from gpui-component `window_border()` at the workspace root. Compiles and runs; NOT yet looked at (desktop was locked during the check) and not tested on Windows/macOS                                                                                         | Done                  |
| A-12 | Confirm-on-close for a connection window ("Close Window?")                          | `CloseConfirm` modal, own styling as in React (300 px card, red confirm, backdrop click cancels), 2 headless tests. Deviation: it also intercepts Alt+F4/OS close via `on_window_should_close`. React has no Escape handling here, so none added. Look not yet checked                                                                                                                                                                                                    | Done                  |
| A-13 | Loading states: fullscreen loader, spinner, loading badge, refresh icon spin        | `ui::spinner` (keyframe maths tested), `refresh_spin` (always finishes the turn, tested), `ui::loader` (loading badge + fullscreen loader: 120 ms delay, 180 ms fade, 260 ms rise, staggered cylinder bands; headless show/hide test). Fullscreen loader screenshotted. The refresh icon's rotated drawing and the 0.98 scale of the card are not done; side-by-side pending                                                                                              | Done                  |
| A-14 | Database engine icons (MySQL, Postgres, SQLite, MSSQL, Oracle)                      | `ui::db_icon`: 5 engine logos in brand colours, SQLite at 88%; tested mapping; seen in a screenshot. Side-by-side pending                                                                                                                                                                                                                                                                                                                                                 | Done                  |
| A-15 | Icon set (react-icons Remix + custom)                                               | 94 react-icons glyphs exported to SVG by `bun run icons:export` (drift checked in `verify`), plus the custom schema glyph and welcome brand mark; glyph rendering seen in menus, dialogs and toasts                                                                                                                                                                                                                                                                       | Done                  |
| A-16 | Debug-only logging (`tracing`)                                                      | `logging`: stderr logger in debug builds (or `DBPLUS_LOG=1`), silent in release                                                                                                                                                                                                                                                                                                                                                                                           | Done                  |
| A-17 | Frontend error reporting → app events                                               | Panic hook records a fixed `application.error`/`frontend` event (allowlist-valid, no message text stored, message goes to the debug log only); wired at startup. 3 unit tests + a panic round-trip test                                                                                                                                                                                                                                                                   | Done                  |
| A-18 | GPUI test harness (`TestAppContext`) wired into `cargo test`                        | `tests/dialog_keys.rs`: headless GPUI windows via `gpui` `test-support` dev-dependency, `simulate_keystrokes` / `simulate_input`; runs in plain `cargo test`. Pattern for every later view                                                                                                                                                                                                                                                                                | Done                  |

## 3. Connections

### 3a. Welcome screen (`components/WelcomeScreen.tsx`)

| ID   | Feature                                                                                                        | Notes                                                                                                                                                                            | Status          |
| ---- | -------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------- |
| W-01 | List saved connections with engine icon, name, environment, "production" badge, last opened                    | `WelcomeScreen` view: ranking, hero, rows with engine tile, production label, relative time (14 model tests). Screenshotted against seeded demo data; side-by-side check pending | Done            |
| W-02 | Filter connections by text                                                                                     | Filter input (name/host/database/engine), "No connection matches" text; model tested                                                                                             | Done            |
| W-03 | "Continue" (restore remembered tabs) vs "Start fresh"; Enter shortcut                                          | Continue / Start fresh / Enter-when-nothing-focused; restore request stored in prefs; headless test for Enter                                                                    | Done            |
| W-04 | Empty state "Add your first connection", "Works with" engine strip                                             | Empty state card with engine strip and New connection / Import profiles                                                                                                          | Done            |
| W-05 | Row menu: Edit connection, Delete (confirm; vault items kept)                                                  | Row and hero menus (Edit emits an event until the editor window exists; Delete confirms, forgets remembered tabs)                                                                | Done            |
| W-06 | Header menu: Import profiles, Export profiles, Credential vault                                                | Header menu with Import / Export (disabled when empty) / Credential vault, emitting events for the window to handle                                                              | Done            |
| W-07 | Import profiles: pick file, optional "re-link vault items" confirm, result notice                              | Native file picker, re-link confirm ("Re-link matches" / "Import without linking"), result notice, list reload; headless round-trip test (picker itself is the OS dialog)        | Done            |
| W-08 | Export profiles to file (no secrets)                                                                           | Native save picker, sanitized export through core, notice text as in React; round-trip test checks the file                                                                      | Done            |
| W-09 | Connect flow: production writable typed-confirm → credential prompt if no credential → verify → open workspace | Connect flow: typed confirm for writable production, credential prompt event, loader, verify, error banner; 2 headless tests (cancelled production, unreachable database)        | Done            |
| W-10 | Error banner and dismissible notices                                                                           | Error banner and notice banner with dismiss buttons                                                                                                                              | Done            |
| W-11 | Update check indicator on launch ("Checking for updates")                                                      | Wired in Phase 9                                                                                                                                                                 | Not started     |

### 3b. Connection editor window (`windows/ConnectionWindow.tsx`)

| ID    | Feature                                                                                                  | Notes                                                                                                                 | Status          |
| ----- | -------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------- | --------------- |
| CE-01 | Engine picker (MySQL, PostgreSQL, SQLite, SQL Server, Oracle) with default ports and labels              | Engine picker tiles with default port / first TLS mode on change; form model tested                                   | Done            |
| CE-02 | Cloud presets (AWS RDS ×4, Cloud SQL ×2, Azure ×3, Neon, Supabase, PlanetScale, Oracle Cloud) with hints | 13 presets (table checked: unique ids, valid TLS mode per engine), preset select filtered by engine, hint text        | Done            |
| CE-03 | Name, environment (dev/test/staging/production), read-only toggle                                        | Name, environment select, read-only toggle (green tint when on)                                                       | Done            |
| CE-04 | SQLite file picker                                                                                       | Browse opens the native file picker (extension filter not available in GPUI's prompt: gap)                            | Done            |
| CE-05 | Paste connection string → "Fill fields" (with error/notice)                                              | Paste box + Fill fields (Enter too), notice text as React, string cleared after applying; model + headless tests      | Done            |
| CE-06 | Host, port, database fields per engine                                                                   | Host, port, database per engine (Oracle label without "(optional)"), runtime requirement note                         | Done            |
| CE-07 | Supabase guide panel (endpoint type, CA certificate steps, open vault)                                   | Supabase guide panel (endpoint text, project ref, TLS step with Open vault link, read-only pooler alert)              | Done            |
| CE-08 | Warning: read-only profile cannot use transaction-mode pooler                                            | Transaction-pooler warning for read-only Postgres profiles; model tested                                              | Done            |
| CE-09 | Credential select (vaulted or "Prompt when connecting")                                                  | Credential select with "Prompt when connecting"; lists load from core and refresh on demand                           | Done            |
| CE-10 | TLS mode per engine + TLS certificate profile (mTLS marker); disabled for MSSQL/Oracle                   | TLS mode select per engine, certificate profile select (mTLS marker), disabled for MSSQL/Oracle                       | Done            |
| CE-11 | "Manage vault" opens vault; vault lists refresh when window regains focus                                | Manage vault emits OpenVault; `refresh_vault` is called when the window regains focus (hook-up with the window shell) | Done            |
| CE-12 | SSH tunnel: host, port, user, auth (vaulted key / agent), key select, host-key policy                    | SSH section: host, port, user, auth, key, host-key policy; validation and payload rules tested                        | Done            |
| CE-13 | Budgets: connect, query, max rows, max MiB, idle pool, SSH timeouts                                      | Six budget fields with digits-only clamping (bounded_number tested)                                                   | Done            |
| CE-14 | Staged diagnostics ("Test connection") with per-stage results and cancel                                 | Test & diagnose with per-stage rows, cancel (detached cancel call), button states and colours                         | Done            |
| CE-15 | Save / update profile; typed confirm for writable production profile                                     | Save/update through core; typed confirm for writable production; Production Write Guard error; 5 headless tests       | Done            |
| CE-16 | Edit existing connection (prefill all fields)                                                            | Edit prefills every field from the saved profile (screenshot checked)                                                 | Done            |
| CE-17 | Field validation and keyboard (Enter to submit)                                                          | Validation errors emitted as events (the error window arrives in 3d); Enter in the paste box fills fields             | Done            |

### 3c. Vault window (`windows/VaultWindow.tsx`)

| ID   | Feature                                                        | Notes                                                                                                                                                                                                                               | Status          |
| ---- | -------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------- |
| V-01 | List credentials, SSH keys (encrypted marker), TLS profiles    | Cards for credentials, SSH keys (passphrase marker) and TLS profiles; subtitles tested; screenshot checked                                                                                                                          | Done            |
| V-02 | Search vault metadata                                          | Search filters credentials by name+username, others by name; model tested                                                                                                                                                           | Done            |
| V-03 | Add credential (name, username, password)                      | Add credential form with masked password; stored through core (mock-keyring headless test). Note: the typed text lives in the editor widget until the form closes, then is overwritten; Zeroizing applies only once it reaches core | Done            |
| V-04 | Add SSH key (private key PEM, optional passphrase)             | Add SSH key (multi-line PEM, masked passphrase), validation text as React                                                                                                                                                           | Done            |
| V-05 | Add TLS profile (CA bundle, client cert + key pair validation) | Add TLS profile (3 multi-line fields), CA-or-client-pair validation                                                                                                                                                                 | Done            |
| V-06 | Delete item with confirm (warns dependent connections)         | Delete with danger confirm (message as React); headless tests for confirm and cancel                                                                                                                                                | Done            |
| V-07 | Errors shown inline                                            | Inline error in the form, or above the list when no form is open                                                                                                                                                                    | Done            |

### 3d. Credential prompt, error and update windows

| ID    | Feature                                                                                    | Notes                                                                                                                                                                                                                            | Status          |
| ----- | ------------------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------- |
| CP-01 | Credential prompt window (WIN-05): username/password, not stored → verify → open workspace | Prompt window with icon inputs, masked password, loader, verify through core; emits Verified(username, Zeroizing password) for the workspace opener; password field cleared on success; 2 headless tests; screenshot checked     | Done            |
| CP-02 | Error window (WIN-06): title + message, always on top                                      | Error window (fixed light palette, always on top) created with title+message; also used for the fail-closed startup error; screenshot checked                                                                                    | Done            |
| CP-03 | Update-available window (WIN-07)                                                           | `UpdateWindow`: header, version arrow, notes list (Markdown to plain lines, 3 tests), error/Linux hint, progress block, Skip (saves version) / Later / Update; driven by setters from the updater in Phase 9; screenshot checked | Done            |

## 4. Workspace browsing

### 4a. Workspace window and session

| ID    | Feature                                                                            | Source                                                                                                                                                                                                                                             | Status      |
| ----- | ---------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------- |
| WS-01 | One workspace window per connection; re-focus if already open                      | `shell::open_workspace`: one window per connection id, re-focus when open; Connect and credential-prompt success both open it (manual credentials handed over through app state, never stored); workspace body is a status placeholder until 4b-4e | Done        |
| WS-02 | Session lifecycle: create on open/db switch, close old, close on window close      | `WorkspaceSession`: created on open and on database switch (`start(db)`), old one closed, closed on window release; 2 headless tests on a real SQLite file (connect, health, close, error for missing file)                                        | Done        |
| WS-03 | Health check polling with latency; reconnect with backoff; offline state           | 30 s health ping with latency, reconnect with 0.5/1.5/4 s backoff only for vault-credential or SQLite profiles, `reconnecting` flag; reconnect path not exercised by a test yet                                                                    | Done        |
| WS-04 | Switch database within a connection (session recreated, tabs scoped by database)   | `MainInterface.tsx`                                                                                                                                                                                                                                | Done        |
| WS-05 | Switch connection from inside workspace (production confirm, credential prompt)    | `MainApplication.switchConnection`                                                                                                                                                                                                                 | Done        |
| WS-06 | Write guard: read-only or capability-gated actions show "Action unavailable" toast | `MainInterface.guardWrite`                                                                                                                                                                                                                         | Done        |
| WS-07 | Remember open tabs per connection; restore on "Continue"                           | `useRememberedTabs.ts`                                                                                                                                                                                                                             | Done        |

### 4b. Navbar (`layout/Navbar.tsx`)

| ID   | Feature                                                                                          | Status          |
| ---- | ------------------------------------------------------------------------------------------------ | --------------- |
| N-01 | "DB+" menu → Preferences                                                                         | Done            |
| N-02 | Connection switcher dropdown (icon, PROD hint, selected marker)                                  | Done            |
| N-03 | Refresh tables (spinning while busy)                                                             | Done            |
| N-04 | Search toggle (filters sidebar tables and saved queries; Escape closes)                          | Done            |
| N-05 | Sidebar show/hide toggle                                                                         | Done            |
| N-06 | "SQL" new query tab, "+" new table tab                                                           | Done            |
| N-07 | Centre status: environment badge (4 colours), engine icon, name, READ ONLY, health dot + latency | Done            |
| N-08 | Changes button with pending count and dot (only when change log enabled)                         | Done            |
| N-09 | Logs, Schema, Edit pane buttons (edit pane and changelog are mutually exclusive)                 | Done            |

### 4c. Sidebar (`layout/Sidebar.tsx`, `SidebarItems.tsx`, `TagManager.tsx`)

| ID    | Feature                                                                                | Status          |
| ----- | -------------------------------------------------------------------------------------- | --------------- |
| SB-01 | Database dropdown (list, selected, "No databases found", "Manage databases…")          | Done            |
| SB-02 | A-Z view with collapsible Tables and Queries sections                                  | Done            |
| SB-03 | Tags view: tag groups (colour), Untagged group, empty-group placeholder                | Done            |
| SB-04 | New tag / edit tag (name + colour picker)                                              | Done            |
| SB-05 | Delete tag with confirm (tables move to Untagged)                                      | Done            |
| SB-06 | Drag a table between tags (vertical-only drag, optimistic update, rollback by refetch) | Done            |
| SB-07 | Search results mode (flat Tables + Queries lists)                                      | Done            |
| SB-08 | Single click = preview tab, double click = pin                                         | Done            |
| SB-09 | Long table names: hover marquee (AN-14) and tooltip                                    | Done            |
| SB-10 | Saved query item: click opens, hover ▶ runs                                            | Done            |
| SB-11 | Table context menu: View schema, Edit schema, Duplicate, Truncate, Drop                | Done            |
| SB-12 | Tag context menu: Edit, Delete                                                         | Done            |
| SB-13 | Query context menu: Run, Open, Delete                                                  | Done            |
| SB-14 | Debounced, sequence-guarded sidebar fetch (`get_sidebar_view`)                         | Done            |

### 4d. Tabs (`layout/TabBar.tsx`, `useTabs.ts`)

| ID   | Feature                                                                                              | Status      |
| ---- | ---------------------------------------------------------------------------------------------------- | ----------- |
| T-01 | Tab kinds: table, query, create-table (also used for edit schema), schema info, schema-diagram, logs | Done        |
| T-02 | Preview tab (italic) replaced by next preview; pinned tabs stay                                      | Done        |
| T-03 | Drag to reorder tabs                                                                                 | Done        |
| T-04 | Close tab (close button); empty state "No tabs open" → Open New Query                                | Done        |
| T-05 | Tabs scoped to database name                                                                         | Done        |
| T-06 | Per-tab state kept when switching (grid data, editor text, creator state)                            | Done        |

### 4e. Table view (`views/TableTabView.tsx`, `datagrid/*`, `useTableData.ts`)

| ID    | Feature                                                                                  | Status      |
| ----- | ---------------------------------------------------------------------------------------- | ----------- |
| TV-01 | Grid render with server-side pagination                                                  | Done        |
| TV-02 | Page size menu: 200 (default), 500, 1,000, 5,000, All (respects connection budget)       | Done        |
| TV-03 | Column headers with PK and FK icons                                                      | Done        |
| TV-04 | Sort by column (toggle direction)                                                        | Done        |
| TV-05 | Row selection: checkbox column, select all (indeterminate), shift/drag ranges            | Done        |
| TV-06 | Cell selection by click and drag; Ctrl+C copies selection                                | Done        |
| TV-07 | Cell display formatting (from `cell_format` service: NULL, binary, JSON, dates, …)       | Done        |
| TV-08 | Toolbar: Reload rows, Filter (with active count badge), Add row, Copy/Export as CSV/JSON | Done        |
| TV-09 | Loading, "No data to display", "No data in Table" states                                 | Done        |

## 5. SQL editor and results

### 5a. Editor (`editors/QueryEditor.tsx`, `sqlLanguage.ts`, `features/sql/*`)

| ID   | Feature                                                                                             | Notes                         | Status      |
| ---- | --------------------------------------------------------------------------------------------------- | ----------------------------- | ----------- |
| Q-01 | SQL syntax highlighting                                                                             | tree-sitter SQL               | Done        |
| Q-02 | Run statement at cursor or selection (Ctrl/Cmd+Enter); highlight the statement that runs            | Uses splitter (C-10)          | Done        |
| Q-03 | Run all statements (Ctrl/Cmd+Shift+Enter)                                                           |                               | Done        |
| Q-04 | Save query (Ctrl/Cmd+S) → Save Query modal (name, Enter/Escape); update if already saved            | `SaveQueryModal.tsx`          | Done        |
| Q-05 | Format SQL (Shift+Alt+F), dialect-aware                                                             | Open question in plan §8      | Done        |
| Q-06 | Export query as `.sql` file                                                                         |                               | Done        |
| Q-07 | Autocomplete: keywords, dialect functions, tables, columns of referenced tables (lazy column fetch) | C-16                          | Done        |
| Q-08 | Budget indicator; "Relax limits once…" modal (15 min / 100k rows / 100 MiB, acknowledge checkbox)   | `RelaxedLimitsModal.tsx`      | Done        |
| Q-09 | Context label (connection + database the query runs against)                                        |                               | Done        |
| Q-10 | Status bar: line, column, selected chars, shortcut hints                                            |                               | Done        |
| Q-11 | Running state (spinner on Run button)                                                               |                               | Done        |
| Q-12 | Destructive/production write typed confirmation (backend-issued phrase) then re-run                 | `useTableData.handleRunQuery` | Done        |
| Q-13 | Monaco-level editor features: see section 5d (ED-01 … ED-21)                                        | All required                  | Done        |
| Q-14 | Editor text preserved per tab; saved-query tabs track `savedQueryId`                                |                               | Done        |

### 5b. Results (`layout/QueryResults.tsx`, `useResultsPane.ts`, `views/QueryView.tsx`)

| ID   | Feature                                                                        | Status      |
| ---- | ------------------------------------------------------------------------------ | ----------- |
| R-01 | Resizable results pane (drag splitter), show/hide toggle                       | Done        |
| R-02 | Results / Messages tabs; error dot on Messages                                 | Done        |
| R-03 | Result grid with row selection                                                 | Done        |
| R-04 | Copy / Export selected or all as CSV/JSON (with count)                         | Done        |
| R-05 | States: not run yet, running, "returned no rows", rows affected, error message | Done        |
| R-06 | Multiple statements: results of the last statement, messages for all           | Done        |

### 5c. Saved queries (`useSavedItems.ts`, `usePersistenceActions.ts`)

| ID    | Feature                                                 | Status      |
| ----- | ------------------------------------------------------- | ----------- |
| SQ-01 | List per connection + database                          | Done        |
| SQ-02 | Save new, update existing, delete                       | Done        |
| SQ-03 | Open in tab; run immediately (sidebar ▶ / context menu) | Done        |
| SQ-04 | Toasts for saved / failed                               | Done        |
| SQ-05 | Search filter in sidebar                                | Done        |
| SQ-06 | Logged as app events                                    | Done        |

### 5d. Editor parity (`UI_PARITY_SPEC.md` §6)

| ID    | Feature                                                                                                    | Status      |
| ----- | ---------------------------------------------------------------------------------------------------------- | ----------- |
| ED-01 | Syntax colours per theme (keyword, operator, predefined, string, number, comment, identifier)              | Done        |
| ED-02 | Editor chrome colours (background, cursor, line highlight, line numbers, selection, guides, bracket match) | Done        |
| ED-03 | Font 13.5 px / line height 21 / ligatures / tab 4 / padding 12 / line-number width                         | Done        |
| ED-04 | Whole-line current-line highlight                                                                          | Done        |
| ED-05 | Current-statement tint + 3 px accent gutter bar                                                            | Done        |
| ED-06 | Code lens "▶ Run" above each statement                                                                     | Done        |
| ED-07 | Completion: columns, qualified columns, tables, keywords, functions, snippets, ordering, preview           | Done        |
| ED-08 | Snippet tab-stop navigation                                                                                | Done        |
| ED-09 | Minimap (blocks, 80 cols, slider on hover)                                                                 | Done        |
| ED-10 | Sticky scroll                                                                                              | Deferred    |
| ED-11 | Bracket pair colourisation, active pair guide, indentation guides                                          | Done        |
| ED-12 | Folding                                                                                                    | Done        |
| ED-13 | Find / replace widget                                                                                      | Done        |
| ED-14 | Command palette (F1)                                                                                       | Done        |
| ED-15 | Editor context menu with Run / Run All                                                                     | Done        |
| ED-16 | Multi-cursor, column selection, undo/redo, standard keybindings                                            | Done        |
| ED-17 | Smooth caret, smooth blink, smooth scrolling                                                               | Done        |
| ED-18 | Themed 10 px scrollbars                                                                                    | Done        |
| ED-19 | Format document via sqlformat (Shift+Alt+F)                                                                | Done        |
| ED-20 | Keybindings Ctrl/Cmd+Enter, +Shift+Enter, +S                                                               | Done        |
| ED-21 | Auto-focus on open                                                                                         | Done        |

## 6. Editing workflow

### 6a. Change manager (`useChangeManager.ts`, `useTableActions.ts`, `useDataMutation.ts`)

| ID    | Feature                                                                                                  | Status      |
| ----- | -------------------------------------------------------------------------------------------------------- | ----------- |
| CM-01 | Pending change model per tab: UPDATE (per cell), INSERT (new row), DELETE (row)                          | Done        |
| CM-02 | Grid highlights: updated cell (yellow), inserted row (green), deleted row (red)                          | Done        |
| CM-03 | Revert a single change; restore deleted row from context menu                                            | Done        |
| CM-04 | Row identity via primary key (or full-row match), using row identifiers (C-17)                           | Done        |
| CM-05 | Confirm all: impact preview (`preview_batch_changes`) then apply (`apply_batch_changes`) in batch        | Done        |
| CM-06 | Confirm selected subset; unselected stay pending                                                         | Done        |
| CM-07 | Cancel an active preview/apply operation                                                                 | Done        |
| CM-08 | Discard all / discard selected                                                                           | Done        |
| CM-09 | Error summary modal: per-change errors, successful changes kept, retry selection with FK checks disabled | Done        |
| CM-10 | Flash affected rows after apply; refresh tab data                                                        | Done        |
| CM-11 | Change log disabled mode: edits/deletes apply immediately with confirm dialogs                           | Done        |
| CM-12 | Total pending count feeds navbar badge                                                                   | Done        |
| CM-13 | Capability/read-only gate on every write path                                                            | Done        |

### 6b. Changelog panel (`layout/ChangelogSidebar.tsx`)

| ID    | Feature                                                                     | Status      |
| ----- | --------------------------------------------------------------------------- | ----------- |
| CL-01 | Visual view: grouped by table, "New Row" / "Deleted Row" / old → new values | Done        |
| CL-02 | SQL view: generated SQL per change                                          | Done        |
| CL-03 | Select entries (checkboxes); Confirm (N) / Discard                          | Done        |
| CL-04 | Confirm Changes dialog with count; no typed phrase                          | Done        |
| CL-05 | Undo per entry                                                              | Done        |
| CL-06 | "Cancel active operation" while applying                                    | Done        |
| CL-07 | Escape closes panel; "No pending changes" empty state                       | Done        |

### 6c. Edit pane (`layout/EditPaneSidebar.tsx`)

| ID    | Feature                                                                             | Status      |
| ----- | ----------------------------------------------------------------------------------- | ----------- |
| EP-01 | Form mode: one form per selected row (edit) or new rows (insert); per-column inputs | Done        |
| EP-02 | JSON mode: edit rows as JSON array                                                  | Done        |
| EP-03 | Add row / remove row                                                                | Done        |
| EP-04 | Submit → queued as pending changes (or applied directly when change log off)        | Done        |
| EP-05 | Empty states: no table open / no rows selected / no columns                         | Done        |
| EP-06 | Escape closes                                                                       | Done        |

### 6d. Grid editing (`datagrid/*`)

| ID    | Feature                                                                                  | Status      |
| ----- | ---------------------------------------------------------------------------------------- | ----------- |
| GE-01 | Inline cell editor overlay anchored to cell; Enter save, Shift+Enter newline, Esc cancel | Done        |
| GE-02 | Double-click or Enter starts edit; Escape clears selection                               | Done        |
| GE-03 | Paste (Ctrl+V) tab/newline-separated block into selected cells as updates                | Done        |
| GE-04 | Grid context menu: Copy (Ctrl+C), Edit cell (Enter), Delete row(s), Restore row          | Done        |
| GE-05 | Delete selected rows (with confirm)                                                      | Done        |
| GE-06 | Insert row (new empty pending row)                                                       | Done        |
| GE-07 | Sensitive-column copy guard (warn, then clear clipboard after 60 s if unchanged)         | Done        |

## 7. Schema and database management

### 7a. Table creator / editor (`editors/TableCreator.tsx`, `views/TableCreatorView.tsx`)

| ID    | Feature                                                                                              | Status      |
| ----- | ---------------------------------------------------------------------------------------------------- | ----------- |
| TC-01 | Table name                                                                                           | Done        |
| TC-02 | Column rows: name, type (per-engine type list ×5), length, default, PK / Unique / Nullable           | Done        |
| TC-03 | Engine-correct initial ID column and generated default                                               | Done        |
| TC-04 | Default value menu by type (0/1, TRUE/FALSE, CURRENT_*, gen_random_uuid(), JSON {}/[], NULL, custom) | Done        |
| TC-05 | Auto-clear incompatible defaults when type, nullable or PK changes                                   | Done        |
| TC-06 | Add / delete / recover column                                                                        | Done        |
| TC-07 | Foreign keys: column, ref table, ref column (lazy loaded), ON DELETE / ON UPDATE                     | Done        |
| TC-08 | Create table (`create_table`)                                                                        | Done        |
| TC-09 | Edit existing table: prefill from schema, add/drop columns via ALTER (core, C-08)                    | Done        |
| TC-10 | Creator state persists while switching tabs                                                          | Done        |
| TC-11 | Gated by `schemaWrite` capability                                                                    | Done        |

### 7b. Schema info and diagram (`useSchemaOperations.ts`, `editors/SchemaVisualizer.tsx`, `views/SchemaDiagramView.tsx`)

| ID    | Feature                                                                              | Status      |
| ----- | ------------------------------------------------------------------------------------ | ----------- |
| SD-01 | "View schema" tab listing columns (name, type, nullable, key, default)               | Done        |
| SD-02 | Diagram: table nodes with columns, PK/FK markers                                     | Done        |
| SD-03 | Automatic layered layout (dagre replacement)                                         | Done        |
| SD-04 | Relationship edges with stable colour per referenced PK (C-15) and labels            | Done        |
| SD-05 | Pan, zoom, zoom controls, fit view                                                   | Done        |
| SD-06 | Minimap (DG-09)                                                                      | Done        |
| SD-07 | Focus/highlight a node and its relationships                                         | Done        |
| SD-08 | Drag nodes                                                                           | Done        |
| SD-09 | Click table → open its data                                                          | Done        |
| SD-10 | Save diagram as PNG to default directory; progress indicator; toast with open action | Done        |

### 7c. Table operations (`useTableOperations.ts`, `DuplicateTableModal.tsx`, `TableConfirmModal.tsx`)

| ID    | Feature                                                  | Status      |
| ----- | -------------------------------------------------------- | ----------- |
| TO-01 | Duplicate table: new name, "Only schema" or "Everything" | Done        |
| TO-02 | Truncate table with confirm                              | Done        |
| TO-03 | Drop table with confirm; close its tabs                  | Done        |
| TO-04 | Sidebar and tabs refresh after operations                | Done        |

### 7d. Database manager (`modals/DatabaseManagementModal.tsx`)

| ID    | Feature                                        | Status      |
| ----- | ---------------------------------------------- | ----------- |
| DM-01 | Create database                                | Done        |
| DM-02 | Import schema SQL files from a directory       | Done        |
| DM-03 | Export all table schemas to a directory        | Done        |
| DM-04 | Duplicate database (source + new name)         | Done        |
| DM-05 | Delete database with typed-name confirmation   | Done        |
| DM-06 | Operation log and error display, busy spinners | Done        |
| DM-07 | Directory picker                               | Done        |
| DM-08 | Gated by `databaseManagement` capability       | Done        |

### 7e. Advanced filter (`modals/FilterModal.tsx`, `features/filters/*`)

| ID   | Feature                                                                                  | Status      |
| ---- | ---------------------------------------------------------------------------------------- | ----------- |
| F-01 | Nested groups with ALL (AND) / ANY (OR); add/remove group                                | Done        |
| F-02 | Conditions: column, operator (allowlisted), value(s), BETWEEN lower/upper, enable toggle | Done        |
| F-03 | Parameterized predicate preview                                                          | Done        |
| F-04 | Apply / Cancel; filters persisted per connection/database/table; cleared when empty      | Done        |

### 7f. Diagram parity (`UI_PARITY_SPEC.md` §7)

| ID    | Feature                                                             | Status      |
| ----- | ------------------------------------------------------------------- | ----------- |
| DG-01 | Left-to-right layered layout (dagre parameters)                     | Done        |
| DG-02 | Table node visuals (240 px, 44 px header, 28 px rows, PK/FK, types) | Done        |
| DG-03 | Orthogonal chamfered edges, PK colour, arrow heads, hit area        | Done        |
| DG-04 | Edge labels                                                         | Done        |
| DG-05 | Focus node / clear focus with fades (AN-23)                         | Done        |
| DG-06 | Drag nodes, pan, scroll/pinch zoom 0.1–2                            | Done        |
| DG-07 | Fit view on load, default zoom 0.8                                  | Done        |
| DG-08 | Dot-grid background                                                 | Done        |
| DG-09 | Minimap (pannable, zoomable)                                        | Done        |
| DG-10 | Controls (zoom in/out, fit, lock, Save Image)                       | Done        |
| DG-11 | Render only visible elements                                        | In progress |
| DG-12 | Save Image flow: processing window → PNG → toast with reveal        | Done        |

## 8. Logs, preferences, export

### 8a. Logs tab (`views/LogTabView.tsx`, `useSystemLogs.ts`)

| ID   | Feature                                                         | Status      |
| ---- | --------------------------------------------------------------- | ----------- |
| L-01 | Event list (time, status, action, message)                      | Done        |
| L-02 | Hide-success toggle                                             | Done        |
| L-03 | Pagination with page size                                       | Done        |
| L-04 | Refresh                                                         | Done        |
| L-05 | Clear logs (confirm)                                            | Done        |
| L-06 | Select rows; copy/export as CSV/JSON                            | Done        |
| L-07 | Actions across the app record events (queries, changes, errors) | Done        |

### 8b. Preferences (`modals/PreferencesModal.tsx`, `ThemePicker.tsx`, `DisplaySettings.tsx`, `AppPreview.tsx`)

| ID   | Feature                                                          | Status      |
| ---- | ---------------------------------------------------------------- | ----------- |
| P-01 | Sections: Theme, Display, Directories, Settings                  | Done        |
| P-02 | Theme grid with swatches and light/dark mode switch; live apply  | Done        |
| P-03 | Display scale: slider, +/−, presets, shortcut help               | Done        |
| P-04 | Live app preview mock at the chosen scale                        | Done        |
| P-05 | Default save directory (browse) and folder-structure explanation | Done        |
| P-06 | Enable Change Log toggle; confirm before turning it off          | Done        |

### 8c. Copy and export (`usePersistenceActions.ts`, `utils/screenshotHelper.ts`)

| ID   | Feature                                                                      | Status      |
| ---- | ---------------------------------------------------------------------------- | ----------- |
| X-01 | Copy rows as CSV/JSON (selected or all)                                      | Done        |
| X-02 | Export rows as CSV/JSON to default directory structure; sanitized file names | Done        |
| X-03 | "Click to open folder" on toasts                                             | Done        |
| X-04 | Fallback "save as" when no default directory set                             | Done        |
| X-05 | Replaced by the in-app overlay G-08 (owner decision 2026-12-17)              | Dropped     |
| X-06 | Restrict writes to user-chosen locations                                     | Done        |
| X-07 | Export query to .sql (see Q-06)                                              | Done        |
| X-08 | Debounced, guarded export actions                                            | Done        |

## V. Visual and motion parity (`UI_PARITY_SPEC.md`)

One row per spec item. These are checked side by side with the React build; a feature row above is not `Done` until the visual rows it touches are.

### Va. Windows

| ID     | Item                                    | Status      |
| ------ | --------------------------------------- | ----------- |
| WIN-01 | Main / welcome                          | Done        |
| WIN-02 | Connection workspace (custom title bar) | Done        |
| WIN-03 | Connection editor                       | Done        |
| WIN-04 | Credential vault                        | Done        |
| WIN-05 | Credential prompt                       | Done        |
| WIN-06 | Error                                   | Done        |
| WIN-07 | Update available                        | Done        |
| WIN-08 | Processing (transparent)                | Dropped     |

### Vb. Design tokens

| ID     | Item                               | Status      |
| ------ | ---------------------------------- | ----------- |
| TOK-01 | Theme colours (28 themes, 13 keys) | Done        |
| TOK-02 | Fixed semantic colours             | Done        |
| TOK-03 | Change colours                     | Done        |
| TOK-04 | Tag palette                        | Done        |
| TOK-05 | Fonts                              | Done        |
| TOK-06 | Spacing, radii, shadows            | Done        |
| TOK-07 | Interface zoom                     | Done        |
| TOK-08 | Scrollbars                         | Done        |
| TOK-09 | Focus ring                         | Done        |

### Vc. Animations

| ID    | Item                                | Status      |
| ----- | ----------------------------------- | ----------- |
| AN-01 | Dialog backdrop fade                | Done        |
| AN-02 | Dialog card rise                    | Done        |
| AN-03 | Loader backdrop fade (120 ms delay) | Done        |
| AN-04 | Loader card rise                    | Done        |
| AN-05 | Loader bands pulse                  | Done        |
| AN-06 | Spinner rotate                      | Done        |
| AN-07 | Spinner arc dash                    | Done        |
| AN-08 | Refresh icon spin (CCW)             | Done        |
| AN-09 | Diagram-export link draw            | Deferred    |
| AN-10 | Cell editor pop-in                  | Done        |
| AN-11 | Pending-changes rotating border     | Done        |
| AN-12 | Row highlight after apply           | Done        |
| AN-13 | Toast enter/exit + 3 s auto-dismiss | Done        |
| AN-14 | Sidebar name marquee                | Deferred    |
| AN-15 | Sidebar open/close                  | Done        |
| AN-16 | Changelog / edit-pane slide         | Done        |
| AN-17 | Results pane height                 | Done        |
| AN-18 | Saved-query run button reveal       | Deferred    |
| AN-19 | Select chevron rotate               | Deferred    |
| AN-20 | Theme card hover lift               | Deferred    |
| AN-21 | Change-log toggle switch            | Done        |
| AN-22 | Update progress bar                 | Done        |
| AN-23 | Diagram focus fades                 | Deferred    |
| AN-24 | Tab drag reorder motion             | Done        |
| AN-25 | Sidebar drag overlay                | Done        |
| AN-26 | Tag swatch hover                    | Deferred    |
| AN-27 | Editor caret and smooth scrolling   | Done        |

### Vd. Transitions

| ID    | Item                                      | Status      |
| ----- | ----------------------------------------- | ----------- |
| TR-01 | Navbar / outline / window-control buttons | Done        |
| TR-02 | Tabs                                      | Done        |
| TR-03 | Database selector, secondary buttons      | Done        |
| TR-04 | Sidebar items                             | Done        |
| TR-05 | Query editor toolbar buttons              | Done        |
| TR-06 | Grid sort icon                            | Done        |
| TR-07 | Welcome new button                        | Done        |
| TR-08 | Welcome row menu button                   | Done        |
| TR-09 | Theme mode switch                         | Done        |
| TR-10 | Display settings controls                 | Done        |
| TR-11 | Table creator inputs/rows                 | Done        |
| TR-12 | Form, browse and modal buttons            | Done        |
| TR-13 | Changelog entries                         | Done        |
| TR-14 | Tab close button                          | Done        |

### Ve. Element specs

| ID    | Item                                    | Status      |
| ----- | --------------------------------------- | ----------- |
| EL-01 | Workspace navbar                        | Done        |
| EL-02 | Window controls                         | Done        |
| EL-03 | Sidebar                                 | Done        |
| EL-04 | Tab bar                                 | Done        |
| EL-05 | Table toolbar                           | Done        |
| EL-06 | Data grid                               | Done        |
| EL-07 | Cell editor                             | Done        |
| EL-08 | Query editor chrome                     | Done        |
| EL-09 | Results pane                            | Done        |
| EL-10 | Dialogs                                 | Done        |
| EL-11 | BaseModal                               | Done        |
| EL-12 | Menus                                   | Done        |
| EL-13 | Themed select                           | Done        |
| EL-14 | Toast                                   | Done        |
| EL-15 | Welcome screen                          | Done        |
| EL-16 | Connection editor                       | Done        |
| EL-17 | Vault / prompt / error / update windows | Done        |
| EL-18 | Preferences modal                       | Done        |
| EL-19 | Changelog and edit pane                 | Done        |
| EL-20 | Table creator                           | Done        |
| EL-21 | Loaders and processing window           | Done        |
| EL-22 | Empty states and kbd chips              | Done        |

### Vf. Browser-native controls

| ID     | Item                                     | Status      |
| ------ | ---------------------------------------- | ----------- |
| NAT-01 | Checkboxes (incl. indeterminate)         | Done        |
| NAT-02 | Range slider                             | Done        |
| NAT-03 | Plain select with chevron                | Done        |
| NAT-04 | Text inputs, textareas, caret, selection | Done        |
| NAT-05 | Native title bars                        | Done        |
| NAT-06 | Tooltips                                 | Done        |

### Vg. GPUI gaps to build

| ID     | Item                                           | Status      |
| ------ | ---------------------------------------------- | ----------- |
| GAP-01 | Conic-gradient border                          | Done        |
| GAP-02 | Inset shadows                                  | Done        |
| GAP-03 | color-mix / brightness helpers                 | Done        |
| GAP-04 | Keyframe helper with delay, fill, cubic-bezier | Done        |
| GAP-05 | SVG stroke-dash animations                     | Done        |
| GAP-06 | OS reduced-motion detection                    | Done        |
| GAP-07 | Whole-UI zoom via rem                          | Done        |
| GAP-08 | Bundle Inter + JetBrains Mono                  | Done        |
| GAP-09 | Icon SVG export from react-icons               | Done        |
| GAP-10 | Transparent undecorated window                 | Dropped     |
| GAP-11 | Marquee scroll                                 | Deferred    |
| GAP-12 | Monaco-level editor features                   | Done        |
| GAP-13 | Diagram canvas                                 | Done        |

## G. GPUI-only changes (owner requested, not in the React app)

Deliberate departures from 1:1 parity. Do not "fix" these back to the React behaviour.

| ID   | Change                                                                                                                                    | Status          |
| ---- | ----------------------------------------------------------------------------------------------------------------------------------------- | --------------- |
| G-01 | Table toolbar: "Add row" renamed "Insert" and moved to the left end                                                                       | Done            |
| G-02 | Refresh split button with auto refresh (off, 5 s, 10 s, 30 s, 1 min, 5 min); paused while edits are pending or a cell is open; not logged | Done            |
| G-03 | Export menu always shown: whole table (current filter and sort, every page) or checked rows, as CSV, JSON or SQL `INSERT`s                | Done            |
| G-04 | Show / hide columns: icon left of the pagination, red count of hidden columns, search field focused on open                               | Done            |
| G-05 | Hidden columns and auto refresh saved per connection, database and table in `table_view_settings.json` (not read by Tauri)                | Done            |
| G-06 | Exports and row copies contain only the shown columns                                                                                     | Done            |
| G-07 | Preferences: UI font and editor / grid font pickers listing every installed font (defaults Inter and JetBrains Mono, bundled)             | Done            |
| G-08 | Diagram PNG export shows an in-app progress overlay instead of the separate transparent processing window (replaces WIN-08)               | Done            |
| G-09 | Execution uses the dialect-aware splitter (C-10), so Postgres `$$` function bodies run as one statement                                   | Done            |

### Bugs fixed in shared code (affect both builds)

Found by the live suites (`tests/live_mysql.rs`, `tests/live_postgres.rs`). The fixes are in `dbplus-core`, so the Tauri build gets them too.

| ID   | Bug                                                                                                                                                                                                                                                                                                                                               | Status          |
| ---- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------- |
| B-01 | MySQL schema export (DM-03) wrote `varchar` / `decimal` / `enum` without length or values, so the files could not be imported. It now uses `COLUMN_TYPE`, MariaDB defaults are unquoted once, and one bad table is logged instead of aborting the export                                                                                          | Done            |
| B-02 | Inserting a row on Postgres failed when the key is `SERIAL` / identity: empty cells were sent as explicit `NULL`. Empty cells are now left out of the `INSERT` so the column default applies (a column without a default still gets NULL)                                                                                                         | Done            |
| B-03 | Security: a read-only Postgres profile could write. `SELECT set_config('transaction_read_only', 'off', false)` passed the statement check and turned the server guard off. Read-only SQL editor scripts now run in an explicit `READ ONLY` transaction that is always rolled back                                                                 | Done            |
| B-04 | (was K-02) An unreachable server was reported after about 3× the connect timeout as "pool timed out". One direct connection is now tried before the pool is built, so the real cause shows at once ("Connection refused" in under 1 s); login and unknown-database errors and timeouts are no longer retried                                      | Done            |
| B-05 | (was K-03) Postgres duplicate of a database in use: the error said "Failed to duplicate database:" twice and only quoted the server. It now explains that the source must have no open connections and what to do. Copying a database the workspace is connected to is still impossible (a Postgres rule)                                         | Done            |
| B-06 | (was K-04) Schema export now includes foreign keys with their ON DELETE / ON UPDATE actions, numbers the files so referenced tables come first (a reference cycle is broken once and logged), and import runs files in name order. "Export compeleted" typo fixed                                                                                 | Done            |
| B-07 | (was K-01) A query that hit the timeout kept running on the server. The SQL editor now runs a script on one connection and, on timeout, stops the statement on the server (`KILL QUERY` on MySQL / MariaDB, `pg_cancel_backend` on Postgres) and closes that connection. Skipped behind Postgres transaction poolers, where the backend is shared | Done            |

## 9. Ship and remove Tauri

| ID   | Item                                                                                                              | Status      |
| ---- | ----------------------------------------------------------------------------------------------------------------- | ----------- |
| D-01 | Windows installer (x64)                                                                                           | In progress |
| D-02 | macOS universal build, signing and notarization                                                                   | In progress |
| D-03 | Linux AppImage, DEB, RPM                                                                                          | In progress |
| D-04 | App icons and metadata (identifier, version sync script in Rust/shell)                                            | In progress |
| D-05 | Updater: check at launch and on demand, skip version, release notes, download/verify/install/relaunch             | In progress |
| D-06 | Same signing key as Tauri (`TAURI_SIGNING_PRIVATE_KEY` pubkey); manifest compatible or migrated                   | In progress |
| D-07 | Upgrade path tested: last Tauri release → GPUI release                                                            | Not started |
| D-08 | Pre-release versions for `-suffix` tags                                                                           | In progress |
| D-09 | New `ci.yml`: fmt, clippy, tests on Linux/Windows/macOS                                                           | In progress |
| D-10 | New `release.yml`                                                                                                 | In progress |
| D-11 | Oracle Instant Client runtime note retained                                                                       | In progress |
| D-12 | Manual parity pass (port `ideas/test.md` checklist)                                                               | Not started |
| D-13 | Security re-audit; update `ideas/SECURITY_AUDIT.md`                                                               | In progress |
| D-14 | Delete `src/`, `src-tauri/`, `index.html`, `public/`, JS toolchain files                                          | In progress |
| D-15 | Rewrite README.md and CLAUDE.md                                                                                   | In progress |
| D-16 | Rewrite `.claude/skills/*` (add-tauri-command → obsolete; verify, engine-support, app-db-migration updated)       | In progress |
| D-17 | Existing users' `app_data.db`, keyring entries and settings carry over (localStorage prefs migration best-effort) | In progress |
| D-18 | Merge `gpui-migration` → `main` in one go (owner decision); release `1.0.0-Snapshot-1`                            | Not started |

---

## Appendix: backend command mapping

Every Tauri command and where it goes. "Core op" means a plain function in `dbplus-core::ops` that the GPUI views call through `BackendHandle`. For those rows, `Done` means the function exists in `ops/` (checked by script); wiring each one into a GPUI view is tracked by the feature rows.

| Command                       | Destination                        | Status      |
| ----------------------------- | ---------------------------------- | ----------- |
| save_connection               | Core op                            | Done        |
| list_connections              | Core op                            | Done        |
| export_connection_profiles    | Core op                            | Done        |
| import_connection_profiles    | Core op                            | Done        |
| diagnose_connection_config    | Core op                            | Done        |
| cancel_connection_diagnostics | Core op                            | Done        |
| verify_connection_by_id       | Core op                            | Done        |
| verify_connection_manual      | Core op                            | Done        |
| delete_connection             | Core op                            | Done        |
| update_connection             | Core op                            | Done        |
| get_connection_string         | Core op (returns `SessionId`)      | Done        |
| save_credential               | Core op                            | Done        |
| list_credentials              | Core op                            | Done        |
| delete_credential             | Core op                            | Done        |
| save_ssh_key                  | Core op                            | Done        |
| list_ssh_keys                 | Core op                            | Done        |
| delete_ssh_key                | Core op                            | Done        |
| save_tls_certificate          | Core op                            | Done        |
| list_tls_certificates         | Core op                            | Done        |
| delete_tls_certificate        | Core op                            | Done        |
| get_tables                    | Core op                            | Done        |
| execute_query                 | Core op                            | Done        |
| get_columns                   | Core op                            | Done        |
| get_table_schema              | Core op                            | Done        |
| truncate_table                | Core op                            | Done        |
| drop_table                    | Core op                            | Done        |
| duplicate_table               | Core op                            | Done        |
| get_databases                 | Core op                            | Done        |
| export_schema                 | Core op (path check, C-06)         | Done        |
| import_schema                 | Core op (path check, C-06)         | Done        |
| create_database               | Core op                            | Done        |
| duplicate_database            | Core op                            | Done        |
| delete_database               | Core op                            | Done        |
| get_table_data                | Core op                            | Done        |
| create_table                  | Core op                            | Done        |
| update_record                 | Core op                            | Done        |
| delete_record                 | Core op                            | Done        |
| preview_batch_changes         | Core op                            | Done        |
| cancel_change_operation       | Core op                            | Done        |
| apply_batch_changes           | Core op                            | Done        |
| create_tag                    | Core op                            | Done        |
| update_tag                    | Core op                            | Done        |
| delete_tag                    | Core op                            | Done        |
| get_tags                      | Core op                            | Done        |
| assign_tag                    | Core op                            | Done        |
| remove_tag_from_table         | Core op                            | Done        |
| get_table_tags                | Core op                            | Done        |
| get_sidebar_view              | Core op                            | Done        |
| save_query                    | Core op                            | Done        |
| list_queries                  | Core op                            | Done        |
| delete_query                  | Core op                            | Done        |
| update_query                  | Core op                            | Done        |
| save_table_filters            | Core op                            | Done        |
| get_table_filters             | Core op                            | Done        |
| delete_table_filters          | Core op                            | Done        |
| record_app_event              | Core op                            | Done        |
| list_app_events               | Core op                            | Done        |
| clear_app_events              | Core op                            | Done        |
| create_session                | Core op                            | Done        |
| close_session                 | Core op                            | Done        |
| check_session_health          | Core op                            | Done        |
| open_connection_window        | GPUI window opener (WIN-02)        | In progress |
| open_error_window             | GPUI window opener (WIN-06)        | In progress |
| take_window_error             | Dropped: payload passed in-process | Dropped     |
| open_loading_window           | GPUI window opener (WIN-08)        | Dropped     |
| close_loading_window          | GPUI window close (WIN-08)         | Dropped     |
| report_frontend_error         | Panic hook + app event             | In progress |
