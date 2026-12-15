# DB+ Migration Plan: Tauri 2 + React → GPUI

Branch: `gpui-migration` (cut from `stable-snapshot-2026-12-02` @ `c348887`)
Started: 2026-12-13
Feature-by-feature status lives in [`FEATURE_TRACKER.md`](./FEATURE_TRACKER.md). The exact visual and motion reference is [`UI_PARITY_SPEC.md`](./UI_PARITY_SPEC.md). This file is the strategy; the tracker is the source of truth for progress.

## 1. Goal

Replace the Tauri 2 shell and the React/TypeScript renderer with a native Rust UI built on [GPUI](https://github.com/zed-industries/gpui) (Zed's GPU-accelerated UI framework), keeping every user-facing feature and the existing security guarantees, then delete `src/`, `src-tauri/`, Bun, Vite and the webview entirely.

**Parity requirement (owner, 2026-12-13): 1:1.** Every feature, element and animation of the React app is reproduced exactly: same windows, layout, sizes, colours, states and motion. `UI_PARITY_SPEC.md` defines what "exactly" means and how it is checked.

Non-goals for this migration: new database engines, enabling MSSQL/Oracle write paths, any redesign or "while we're here" UI change. Internal improvements (moving SQL generation into Rust, for example) are fine when they change nothing the user sees.

## 2. Baseline (2026-12-13, before any change)

| Check                                  | Result                                                                                                                                                                                                                                               |
| -------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `cargo fmt --check`, `cargo test`      | Pass (44 tests)                                                                                                                                                                                                                                      |
| `bun run typecheck`, `bun run lint`    | Pass                                                                                                                                                                                                                                                 |
| `bun run test --run`                   | **5 failures** in `src/utils/workspaceMemory.test.ts`. Node 26's built-in `localStorage` global (no `--localstorage-file`) shadows jsdom's. Passes with `NODE_OPTIONS=--no-experimental-webstorage`. CI is unaffected (older Node). Local-env issue. |
| Size                                   | Renderer ≈ 21.9k lines TS/TSX (≈ 120 files); backend ≈ 9.9k lines Rust                                                                                                                                                                               |
| Local toolchain                        | rustc 1.100.1, Bun 1.4.5 (repo pins 1.3.14), Node 26.15                                                                                                                                                                                              |
| GPUI ecosystem (crates.io, 2026-12-13) | `gpui` 0.3.0 (own repo since 2026-12-09, Apache-2.0); `gpui-kit` / `gpui-component` / `gpui-base` 0.13.0 (Longbridge)                                                                                                                                |

## 3. What we are migrating

### 3.1 Backend: mostly reusable

The Rust backend is cleanly layered and only loosely coupled to Tauri:

- `db/` (pool, session, state, app_store), `services/` (filter/schema/ddl SQL, query policy, cell format, cloud postgres), `catalog.rs`, `models.rs`, `utils.rs`: **pure logic, keep as-is.**
- `commands/*.rs`: handlers take `tauri::State<AppState>` and return `Result<T, String>`. Their bodies move into a core crate as plain `async fn(&AppState, …)`.
- Real Tauri coupling is small:
    - `db/app_store.rs` uses `AppHandle` only to resolve the app data dir. Replace with the `directories`/`dirs` crate.
    - `commands/db_ops.rs` uses `tauri_plugin_fs::FsExt::fs_scope` to revalidate picker scope for schema import/export. Replace with explicit canonical-path checks against the path the user picked.
    - `commands/window.rs` (open connection/error/loading windows, take_window_error, report_frontend_error): replaced by in-process GPUI window openers. **All eight windows stay separate OS windows with the same sizes and flags** (UI_PARITY_SPEC §1), including the error, credential-prompt, update and transparent processing windows. Only the cross-window payload handoff (`take_window_error`) goes away.
    - `lib.rs` plugin setup (fs, opener, dialog, log, updater, process): replaced (see §5).
    - `main.rs` SSH askpass mode (`DBPLUS_SSH_ASKPASS_KEY_ID`): keep, runs before GPUI starts.

### 3.2 Renderer: full rewrite

Everything in `src/` is rewritten as GPUI views. Inventory: 7 window/route types, ~14 modals, 6 tab kinds, a virtualized-ish data grid with a pending-change overlay, a Monaco SQL editor, a React Flow + dagre schema diagram, 28 themes, and ~15 workflow hooks. Every one is listed in the tracker.

Some logic in the renderer belongs in the core and should move to Rust anyway:

- `TableCreator.tsx` builds `ALTER TABLE … ADD/DROP COLUMN` strings in the frontend → move to `services/ddl_sql.rs`.
- `useChangeManager.retryWithFKDisabled` sends raw `SET FOREIGN_KEY_CHECKS=0/1` (MySQL-only) via `execute_query` → engine-aware core function.
- `features/sql/statements.ts` (statement splitting) duplicates `utils::split_sql_statements` → use one Rust implementation.
- `features/filters/filterModel.ts`, `features/schema/defaultValueOptions.ts`, `relationshipColors.ts`, `features/connections/connectionUrl.ts`, `engineCapabilities.ts`, `utils/rowIdentifiers.ts`, `sensitiveData.ts`, `relativeTime.ts`, `dataHandlers.ts` (CSV/JSON), `workspaceMemory.ts`: pure functions → port to Rust **with their Vitest cases converted to `#[test]`**.

### 3.3 Security model changes

Tauri's IPC boundary (opaque session handles, per-window capabilities, CSP, fs scopes, read-once error/credential state) existed to contain a compromised webview. With no webview, that whole class goes away:

- **Obsolete:** CSP, `capabilities/*.json`, `build.rs` command manifest, `permissions/`, `api.contract.test.ts`, window-label-bound credential handoff, error-window payload store.
- **Kept, and still mandatory:** OS-keyring secrets with `Zeroizing`; secrets never in SQLite or profile exports; parameterized values and escaped identifiers; query/result/time budgets; read-only enforcement in backend and DB session; destructive-query and production typed-confirmation gates (backend-enforced); SSH hardening and askpass; app-data permissions 0700/0600; fail-closed startup; signed updates; sensitive-column clipboard warning plus 60 s auto-clear.
- Session handles can become a typed `SessionId(Uuid)` instead of `session:<uuid>` strings, but sessions stay owned by `AppState`, not by views.
- `ideas/SECURITY_AUDIT.md` gets a new section once the GPUI app ships, describing the new trust boundary.

## 4. Target architecture

```
Cargo.toml                    # new root workspace
crates/
  dbplus-core/                # extracted from src-tauri/src: db/, services/, catalog, models, utils,
                              #   ops/ (former command bodies as plain async fns on &AppState),
                              #   prefs (settings.json), updater-verify, ported TS pure logic
  dbplus-app/                 # GPUI binary: windows, views, theme, backend bridge
    src/
      main.rs                 # askpass short-circuit, then gpui::Application
      backend.rs              # tokio runtime + BackendHandle (see below)
      theme/                  # 28 converted themes → gpui-component Theme
      windows/                # welcome, workspace, connection_editor, vault
      workspace/              # navbar, sidebar, tabs, table_view, query_view, schema views, panels
      components/             # dialog service, toasts, menu helpers, data grid wrapper
src-tauri/                    # stays buildable on dbplus-core until Phase 9, then deleted
src/                          # React renderer, frozen except for fixes; deleted in Phase 9
```

### 4.1 Async bridge (most important technical decision)

GPUI has its own executor and is **not** a tokio runtime; sqlx, Tiberius and the SSH tunnel code all need tokio. `dbplus-app` owns one multi-threaded tokio runtime, started before `gpui::Application::run`, wrapped as a cloneable `BackendHandle` (a GPUI `Global`):

```rust
backend.run(|state| async move { core::ops::get_tables(&state, session).await })  // -> oneshot receiver
// in a view:
cx.spawn(async move |this, cx| { let tables = task.await?; this.update(cx, |v, cx| { …; cx.notify() }) })
```

Oracle (`oracle` crate is blocking) keeps running via `spawn_blocking` as today. UI code never touches tokio directly. Cancellation (query cancel, diagnostics cancel, change-operation cancel) goes through the existing cancellation registries in `AppState`.

### 4.2 Library choices

| Need                             | React today                                              | GPUI plan                                                                                                                   |
| -------------------------------- | -------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| UI framework                     | React 19                                                 | `gpui` 0.3                                                                                                                  |
| Component kit                    | hand-rolled + CSS Modules                                | `gpui-component` 0.13 (via `gpui-kit`): inputs, select, menus, dialogs, notifications, dock/tabs, virtual list, DataTable   |
| Data grid                        | custom `<table>` (DataGrid.tsx)                          | gpui-component DataTable (virtual scroll, resizable columns, cell selection) + custom cell render for pending-change states |
| SQL editor                       | Monaco                                                   | gpui-component code editor (tree-sitter SQL highlighting, completion provider) + Rust port of `completion.ts`               |
| SQL formatter                    | `sql-formatter`                                          | `sqlformat` crate (decided 2026-12-13). Narrower dialect coverage is accepted                                               |
| Schema diagram                   | React Flow + dagre + html-to-image                       | custom GPUI canvas view (pan/zoom/drag), layered layout in Rust; PNG export by rendering an SVG of the layout with `resvg`  |
| Drag & drop                      | @dnd-kit                                                 | GPUI native `on_drag` / `on_drop`                                                                                           |
| File pickers / reveal / open URL | tauri-plugin-dialog / opener / fs                        | GPUI `cx.prompt_for_paths` / `prompt_for_new_path` / `reveal_path` / `open_url` (fallback `rfd` / `open` crates)            |
| Clipboard                        | navigator.clipboard                                      | `cx.write_to_clipboard` / `read_from_clipboard`                                                                             |
| Preferences (theme, zoom, …)     | localStorage                                             | `settings.json` in app data dir (0600), owned by `dbplus-core::prefs`                                                       |
| Remembered tabs                  | localStorage                                             | same `settings.json` (or an `app_store` table; decide in Phase 2)                                                           |
| Logging                          | tauri-plugin-log                                         | `tracing` + `tracing-subscriber` (debug builds only, as today)                                                              |
| Updater                          | tauri-plugin-updater + process                           | Phase 9 decision: `cargo-packager-updater` or custom (latest.json + `minisign-verify` + per-OS installer launch)            |
| Packaging                        | tauri-action (NSIS/MSI, universal dmg, AppImage/deb/rpm) | Phase 9 decision: `cargo-packager` (evaluate) or per-OS scripts                                                             |

Versions must be **pinned exactly** (`=0.3.0`, `=0.13.0`): both crates are pre-1.0 and move fast. `gpui-kit` pins its matching GPUI; use its re-export rather than a separate `gpui` dependency if the two would otherwise conflict.

### 4.3 Things that get simpler

- No WebKitGTK performance hacks (the CSS compositing rules in CLAUDE.md stop applying).
- No bundle-size budget, lazy loading, query-string routing or one-bundle-per-window.
- No contract test pinning command names; the compiler checks calls.
- Window drag regions and custom title-bar controls come from GPUI's client-side decorations.

## 5. Phases

Each phase ends with: workspace builds, `cargo fmt --check`, `cargo clippy --all-targets -D warnings`, `cargo test` green, the tracker updated, and a commit on `gpui-migration`. Build with `CARGO_TARGET_DIR=/tmp/…` (repo is on a mounted drive).

### Phase 0: Spike and go/no-go (small, throwaway)

Build a scratch `dbplus-app` that opens a window with a 200k-row DataTable, a SQL code editor with highlighting, a menu, a dialog, and a file picker. Run it on **Fedora (Wayland and X11), Windows and macOS**. Measure scroll FPS and memory. Confirm the tokio bridge works.
Also: list which Monaco features (UI_PARITY_SPEC §6) the gpui-component editor already has, and prove the hardest visuals (transparent window, conic-gradient border, delayed keyframe animation).
**Exit:** written go/no-go in this file, with exact crate versions pinned. If the DataTable or editor cannot do what we need, that is where we find out, before investing in Phases 1 to 8.

### Phase 1: Extract `dbplus-core` (no user-visible change)

Create the root workspace and `crates/dbplus-core`. Move `db/`, `services/`, `catalog`, `models`, `utils` unchanged; move command bodies into `ops/` as `async fn(&AppState, …)`. Replace `AppHandle` path lookup and `fs_scope` with plain Rust. `src-tauri` becomes thin `#[tauri::command]` wrappers over `dbplus-core`, so **the shipping Tauri app keeps working throughout**. Move the frontend-only SQL (ALTER builder, FK-check toggle) into core. Port TS pure-logic modules + tests to Rust.
**Exit:** Tauri app behaves identically; all Rust and Vitest tests pass; CI green. Stays on `gpui-migration` (no early merge, see §7).

### Phase 2: App shell and foundations

`dbplus-app` skeleton: `BackendHandle`, `init_db` fail-closed startup, prefs store, theme conversion (28 JSON → gpui-component themes, light/dark pairing), app-wide actions and keymap, dialog service (alert/confirm/typed-confirm), toasts, menu/context-menu helpers, window chrome, zoom (Ctrl +/−/0), error reporting.

### Phase 3: Connections

Welcome screen (recent connections, continue/start fresh, filter, import/export profiles, delete), connection editor window (all engines, cloud presets, URL paste, TLS, SSH, budgets, staged diagnostics with cancel, production typed-confirm), vault window (credentials, SSH keys, TLS profiles), credential prompt, production-write confirmation, opening a workspace window per connection.

### Phase 4: Workspace browsing (read path)

Navbar (DB+ menu, connection switcher, refresh, search, sidebar toggle, environment/health badge, changes/logs/schema/edit-pane buttons), sidebar (database switcher, A-Z/Tags, tag CRUD, drag tables between tags, saved queries, context menus), tab bar (preview vs pinned, reorder, close), table view (grid, pagination/page sizes, sort, PK/FK markers, advanced filter builder with persisted filters, row selection), session health and reconnect.

### Phase 5: SQL editor and results

Code editor (run statement at cursor/selection, run all, save, format, export .sql, relaxed-limits run, completion for keywords/functions/tables/columns, cursor status bar), results pane (resizable, Results/Messages tabs, copy/export), saved queries (open/run/update/delete), destructive-query typed confirmation.

### Phase 6: Editing workflow

Change manager (pending updates/inserts/deletes per tab, highlight states, revert), changelog panel (visual/SQL views, select subset, confirm with impact preview, discard, cancel running operation, error summary with FK-disabled retry), edit pane (form/JSON multi-row insert and edit), inline cell editor, grid copy/paste, delete rows, the "change log disabled" direct-apply path, sensitive-column copy guard.

### Phase 7: Schema and database management

Table creator and alter-table, schema info tab, schema diagram (layout, stable relationship colours, focus, minimap/zoom, click to open table, PNG export), table operations (duplicate schema/everything, truncate, drop with confirm), database manager (create, duplicate, delete with typed name, schema import/export to a directory).

### Phase 8: Logs, preferences, export

Logs tab (list, hide-success filter, paging, refresh, clear, copy/export), preferences (theme picker with mode switch, display scale with live preview, default save directory, change-log toggle with confirm), CSV/JSON export to default directory with "open folder" toasts, remembered tabs restore.

### Phase 9: Ship and remove Tauri

Packaging for Windows/macOS/Linux, signed updater compatible with the release flow, new `ci.yml` and `release.yml` (cargo only; GPUI Linux deps), full manual parity pass (port `ideas/test.md` into a GPUI checklist), security re-audit, then delete `src/`, `src-tauri/`, `package.json`, `bun.lock`, Vite/ESLint/Prettier/Vitest config, and rewrite `README.md`, `CLAUDE.md` and `.claude/skills/*` for the new layout. Merge `gpui-migration` to `main` in one go and release `1.0.0-Snapshot-1` (§7).

## 6. Risks

| Risk                                                                                             | Mitigation                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| ------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| GPUI and gpui-component are pre-1.0 with breaking releases; GPUI only just moved to its own repo | Exact version pins; upgrade deliberately, one PR at a time; keep our own wrappers (grid, dialogs, menus) thin so churn stays local                                                                                                                                                                                                                                                                                                                     |
| DataTable may not support our pending-change overlay, inline editor, or 100k+ row budgets        | Proven in Phase 0; fallback is our own grid on `uniform_list` (GPUI's virtual list)                                                                                                                                                                                                                                                                                                                                                                    |
| 1:1 Monaco parity (minimap, sticky scroll, code lens, snippets, command palette, smooth caret)   | Largest single piece of work. Phase 0 lists what gpui-component's editor already does; the rest is built as editor extensions. Tracked row by row (ED-01 … ED-21)                                                                                                                                                                                                                                                                                      |
| 1:1 React Flow parity (schema diagram)                                                           | Custom canvas element; dagre's layered layout ported; tracked as DG-01 … DG-12                                                                                                                                                                                                                                                                                                                                                                         |
| Pixel-level differences from fonts and text shaping                                              | Bundle Inter and JetBrains Mono (GAP-08) so every OS renders the intended fonts; compare side by side per UI_PARITY_SPEC §0                                                                                                                                                                                                                                                                                                                            |
| Updater and installer continuity: existing Tauri users must receive the GPUI build               | The last Tauri release must be able to update to the GPUI build. Keep the same update endpoint and signing key, ship the GPUI app as an installer the Tauri updater can run, test the upgrade path explicitly                                                                                                                                                                                                                                          |
| Platform gaps (Wayland quirks, Windows IME, macOS notarization)                                  | Phase 0 runs on all three OSes; CI builds all three from Phase 2                                                                                                                                                                                                                                                                                                                                                                                       |
| Long-lived branch drifts from `main` (everything merges once, at the end)                        | Merge `main` into `gpui-migration` regularly (never the reverse until Phase 9). Backend fixes made on `main` land in `src-tauri/src/…` and must be carried to `crates/dbplus-core/…` after Phase 1 moves the files; git's rename detection handles most, and every merge runs the full test suite                                                                                                                                                      |
| `1.0.0-Snapshot-1` is a pre-release                                                              | The release workflow publishes any `-suffix` version as a GitHub pre-release, and the updater reads `releases/latest/…/latest.json`, which skips pre-releases. Existing Tauri users will **not** be auto-updated to the snapshot; testers install it manually. Updating everyone needs a non-pre-release version later. Windows MSI only accepts numeric pre-release identifiers, so the snapshot ships as NSIS (and MSI from the first plain `1.0.0`) |
| Loss of the custom Windows installer (`setup/`, Nov 2026 corruption)                             | Not a dependency; Phase 9 picks fresh packaging                                                                                                                                                                                                                                                                                                                                                                                                        |

## 7. Decisions log

| Date       | Decision                                                                                                                                                                                                                                                                          | Why                                                                |
| ---------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ |
| 2026-12-13 | Migrate on branch `gpui-migration`; keep the Tauri app on `main` shippable until the merge                                                                                                                                                                                        | Users keep getting fixes while the rewrite happens                 |
| 2026-12-13 | Extract a `dbplus-core` crate first                                                                                                                                                                                                                                               | Backend is ~90% reusable; both shells consume it during transition |
| 2026-12-13 | Use gpui-component (via gpui-kit) rather than hand-building every widget                                                                                                                                                                                                          | Table, editor, dock, dialogs and menus already exist               |
| 2026-12-13 | **1:1 parity** with the React UI: every feature, element and animation                                                                                                                                                                                                            | Owner requirement                                                  |
| 2026-12-13 | Keep the current window model: all eight windows stay separate OS windows                                                                                                                                                                                                         | Owner: "keep same"                                                 |
| 2026-12-13 | SQL formatting via the `sqlformat` crate                                                                                                                                                                                                                                          | Owner accepted narrower dialect coverage                           |
| 2026-12-13 | First GPUI release is `1.0.0-Snapshot-1`                                                                                                                                                                                                                                          | Owner choice (pre-release; see risks)                              |
| 2026-12-13 | Everything stays on `gpui-migration`; one merge to `main` when the whole migration is done                                                                                                                                                                                        | Owner choice                                                       |
| 2026-12-17 | Editor features required for 1.0: ▶ Run code lens (ED-06), bracket colours and guides (ED-11), minimap (ED-09), multi-cursor and column select (ED-16), command palette (ED-14), snippet tab-stops (ED-08), smooth caret and scrolling (ED-17). Sticky scroll (ED-10) is deferred | Owner choice                                                       |
| 2026-12-17 | Polish: only the noticeable set for 1.0 (all design tokens, native-style controls, one hover/press transition pass, and animations AN-10/11/15/17/21/24/25). AN-09/14/18/19/20/23/26 deferred as known differences                                                                | Owner accepted the proposed set                                    |
| 2026-12-17 | Fonts: Preferences gets two pickers (UI font, editor and grid font) listing every installed font; defaults Inter and JetBrains Mono, bundled                                                                                                                                      | Owner wants free font choice, not only the shipped fonts           |
| 2026-12-17 | Main window title: "DB+ SQL Manager"                                                                                                                                                                                                                                              | "SQL UI" in `tauri.conf.json` is a leftover                        |
| 2026-12-17 | C-10: execution and the read-only / risky-query checks switch to the dialect-aware `services::sql_split`                                                                                                                                                                          | Fixes Postgres `$$` bodies; one splitter for editor and execution  |
| 2026-12-17 | 1.0 ships on Linux, Windows and macOS; each needs one manual run first (S-06). macOS ships unsigned until an Apple Developer account exists                                                                                                                                       | Owner choice                                                       |
| 2026-12-17 | Existing Tauri users update seamlessly through the built-in updater (same signing key, compatible manifest); data, keyring entries and settings carry over (D-05/06/07/17)                                                                                                        | Owner choice                                                       |
| 2026-12-17 | WIN-08: the diagram PNG export shows an in-app progress overlay instead of a separate transparent window                                                                                                                                                                          | Owner choice; avoids transparent-window issues on Wayland          |
| 2026-12-17 | Tauri / frontend checks are no longer run during the migration; only the GPUI crates and the live suites                                                                                                                                                                          | Owner: the app is moving to GPUI                                   |

## 8. Open questions for the owner

None open. Everything asked so far is answered in §7 (latest round 2026-12-17).

## 9. Phase 0 findings (running notes, 2026-12-13)

| Question                            | Finding                                                                                                                                                                                                                                                                                                                                                            |
| ----------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| Do the pinned crates build and run? | Yes: `gpui-kit =0.13.0` (brings `gpui-pre 0.3.16`) builds and opens a window on Fedora Wayland. X11 needs `libxkbcommon-x11-devel`, which this machine lacks; X11 untested                                                                                                                                                                                         |
| Build cost                          | Debug target = 7.9 GB (864 MB binary); release = 4 min 40 s clean, 115 MB binary. Do **not** build into RAM-backed `/tmp`: it hit the disk quota. Use `~/.cache/...` for `CARGO_TARGET_DIR`                                                                                                                                                                        |
| Grid performance (S-02)             | Release: 52–115 fps under a forced worst-case scroll on a 120 Hz display, 113 MiB RSS. Debug build is unusable (≈8 fps), so all UI work must be judged on release builds                                                                                                                                                                                           |
| Editor gap (S-08)                   | Present: completion, hover, diagnostics, folding, search/replace, line decorations, overview ruler. Absent from the crate source: minimap, code lens, bracket-pair colours, smooth caret, multi-cursor, snippets, command palette. Crate docs state ~50K-line capacity and "not a full-featured code editor". 1:1 Monaco parity means building these as extensions |
| Go/no-go                            | Not yet decided: S-03, S-05, S-06 and S-09 outstanding                                                                                                                                                                                                                                                                                                             |
| Gotcha: `#[test]`                   | `use gpui_kit::*` imports GPUI's own `test` macro and breaks `#[test]` in the same scope ("recursion limit reached"). Import explicitly in `#[cfg(test)]` modules                                                                                                                                                                                                  |

### S-07 Go / no-go (2026-12-13)

**Decision: GO**, with the pinned stack `gpui-kit =0.13.0` (gpui-pre 0.3.16, gpui-component 0.13.0), Rust 1.100.

Evidence:

- Window, dialogs, notifications, select, context menu, file picker, clipboard all work on Wayland.
- Grid: 200k rows × 20 cols holds 70-100 fps under forced scrolling in a release build at a flat ~113 MiB. Debug builds are unusable (~8 fps), so all visual work is verified in release.
- Backend bridge: sqlx on a tokio runtime returns to the UI over a oneshot channel.
- Hard visuals (spinner, rotating border, delayed rise, link draw, transparent popup) are all paintable; no conic gradient exists, so it is built from wedges.
- SQL grammar parses and colours; completion logic ports cleanly.

Known costs, accepted:

1. **Editor parity is the long pole.** Minimap, code lens, bracket-pair colouring, smooth caret, multi-cursor, snippet tab stops and the command palette do not exist in gpui-component and must be built (ED-xx rows). Budget Phase 5 accordingly.
2. Rounded clipping of the rotating border is rectangular only (~2 px of wedge at corners); needs a mask quad or custom path clip.
3. Linux cannot render a window to an image, so visual parity needs a human side-by-side check on every UI row.
4. Not yet verified: X11 (needs `libxkbcommon-x11-devel`), Windows, macOS. The Windows and macOS builds have to be checked on those machines before Phase 9.
5. `use gpui_kit::*` shadows `#[test]`; import explicitly in test modules.

Spike rows stay "In progress" only where a human visual check or another OS is outstanding. Phase 1 starts now.

### Findings from Phase 1 (existing behaviour, not yet changed)

- **Two statement splitters disagree.** `utils::split_sql_statements` (execution, read-only policy) ignores Postgres `$$ … $$` bodies, so a function definition containing `;` is split mid-body when it reaches `execute_query`. The editor-side splitter handles it. Decide whether to switch the execution path to `services::sql_split` (fixes that, but changes what is policy-checked and executed).
- **FK-bypass retry could silently not apply.** The React retry issues `SET FOREIGN_KEY_CHECKS=0` and the statements as separate pool calls. Fixed in core by using one connection.
- **ALTER TABLE SQL from React used unescaped identifiers.** The core version escapes them.

### S-08: Monaco parity matrix against gpui-base 0.13 editor

Checked by searching the editor source (`gpui-base-0.13.0/src/input`). **Have** = present in the base editor, still needs styling and wiring. **Build** = does not exist; we write it in Phase 5 on top of the editor's decoration and overlay hooks. This corrects an earlier note: multi-cursor and indent guides do exist.

| ID    | Feature                      | Base editor                                                 | Work                                                                 |
| ----- | ---------------------------- | ----------------------------------------------------------- | -------------------------------------------------------------------- |
| ED-01 | Syntax colours per theme     | Have: tree-sitter SQL, `HighlightTheme` (test passes)       | Map the 7 token classes per theme                                    |
| ED-02 | Chrome colours               | Have: theme colours                                         | Derive from the 13 tokens                                            |
| ED-03 | Font, line height, tab, pad  | Have: font size, tab size, line numbers                     | Set values; ligatures only via font features (check Inter/JetBrains) |
| ED-04 | Whole-line current highlight | Have: active-line highlight                                 | Match colour and full-width extent                                   |
| ED-05 | Current-statement tint + bar | Have: line decorations                                      | Build the statement range from `services::sql_split`                 |
| ED-06 | Code lens "Run"              | Missing                                                     | Build: overlay element above the statement's first line              |
| ED-07 | Completion list and preview  | Have: provider API, popup                                   | Adapter written in spike; match ordering, icons, preview pane        |
| ED-08 | Snippet tab stops            | Missing: text is inserted verbatim                          | Build: expansion plus tab-stop navigation                            |
| ED-09 | Minimap                      | Missing                                                     | Build: downscaled block renderer, hover slider                       |
| ED-10 | Sticky scroll                | Missing                                                     | Build: pinned header of enclosing statement                          |
| ED-11 | Bracket pairs, guides        | Partial: indent guides and auto-closing pairs exist         | Build bracket-pair colouring and active-pair guide                   |
| ED-12 | Folding                      | Have: `FoldRange`                                           | Provide ranges, style the gutter                                     |
| ED-13 | Find / replace               | Have: search panel with replace                             | Restyle to match Monaco's widget                                     |
| ED-14 | Command palette (F1)         | Missing                                                     | Build: list of editor actions with fuzzy filter                      |
| ED-15 | Editor context menu          | Have: context menu hooks                                    | Add Run / Run All entries                                            |
| ED-16 | Multi-cursor, undo/redo      | Have: add cursor above/below, undo manager; column select ? | Verify column selection, Alt+click; fill gaps                        |
| ED-17 | Smooth caret and blink       | Partial: blink exists, no smooth caret animation            | Build caret glide and smooth blink                                   |
| ED-18 | 10 px themed scrollbars      | Have: scrollbar                                             | Restyle                                                              |
| ED-19 | Format document              | Missing: no formatter                                       | `sqlformat` crate plus Shift+Alt+F action                            |
| ED-20 | Run keybindings              | Have: actions and keymap                                    | Bind Ctrl/Cmd+Enter, +Shift+Enter, +S                                |
| ED-21 | Auto-focus                   | Have: focus handle                                          | Focus on tab open                                                    |

Net: 8 items to build from nothing (ED-06, 08, 09, 10, 14, 17, plus the bracket and format parts of ED-11 and ED-19), the rest are configuration and restyling. Capped by the crate's own "about 50K lines" guidance; the SQL editor tab is typically far smaller, but a large-file guard is needed.
