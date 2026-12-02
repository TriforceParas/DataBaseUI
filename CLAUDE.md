# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

DB+ SQL Manager: a Tauri 2 desktop SQL client. React 19 + TypeScript (Vite) renderer in `src/`, Rust backend in `src-tauri/`. Package manager is **Bun** (`bun@1.3.14`).

## Commands

Frontend (run from repo root):

```bash
bun install --frozen-lockfile
bun run dev                  # Vite only, port 1420 (strictPort)
bun run typecheck            # tsc --noEmit
bun run lint                 # eslint src scripts vite.config.ts vitest.setup.ts
bun run format:check         # prettier (bun run format to write)
bun run test --run           # vitest once (bare `bun run test` watches)
bun run test --run src/api/api.contract.test.ts   # single file
bun run test --run -t "pattern"                   # single test by name
bun run build                # tsc + vite build + scripts/check-bundle-size.mjs (fails on bundle budget)
bun run verify               # format:check + lint + typecheck + tests + build (what CI runs)
```

Backend (run from `src-tauri/`), also enforced in CI:

```bash
cargo fmt --check
cargo test --locked                      # tests are inline #[cfg(test)] modules
cargo test --locked <name_filter>        # single test
cargo clippy --locked --all-targets -- -D warnings
```

Desktop app:

- `tauri.conf.json` has `beforeDevCommand: null` and no `devUrl`, so `bun tauri dev` loads the already-built `frontendDist` (`../dist`) and does **not** start Vite. Use a script that builds first: `bun run tauri:dev:windows` (Windows/macOS: `build:dev` then `tauri dev`) or the Linux script below.
- `bun run "tauri dev"` (script name contains a space) builds the frontend to `/tmp/databaseui-dist` and runs Tauri with `CARGO_TARGET_DIR=/tmp/databaseui-tauri-target` using `src-tauri/tauri.linux-dev.conf.json`. This exists because the repo lives on a mounted drive.
- `bun run version:sync` syncs the version across package.json, Cargo.toml and tauri.conf.json (used by the release workflow).
- Oracle connections need Oracle Instant Client at runtime; other engines don't.

## Architecture

### Renderer → backend boundary

- All IPC goes through `src/api/client.ts` (`invokeCommand`). ESLint forbids importing `invoke` from `@tauri-apps/api/core` anywhere else. Add new commands as typed functions in the matching feature client in `src/api/*.ts` (re-exported from `src/api/index.ts` / `commands.ts`), never as raw `invoke` calls in components or hooks.
- `src/api/api.contract.test.ts` pins command names and argument payloads for every client function. When you add or change a command, update this test.
- On the Rust side, each command must be listed in **three** places: the `COMMANDS` array in `src-tauri/build.rs` (which generates its `allow-<name>` permission), `tauri::generate_handler![...]` in `src-tauri/src/lib.rs`, and the `capabilities/*.json` of each window that calls it. Capabilities are least-privilege per window. Tauri converts camelCase JS argument keys to snake_case Rust parameters. The `add-tauri-command` skill has the full checklist.

### Frontend layout

- `src/App.tsx` routes on the URL query string: `?window=connection|vault|error|credential-prompt|update-notification` renders that auxiliary window, `?mode=loading` renders the screenshot progress window, and anything else renders `src/app/MainApplication.tsx`. Each Tauri window is the same bundle with a different query string. Heavy modules (Monaco, schema diagram, table creator, aux windows) are lazy-loaded to stay within the bundle-size budget.
- `src/hooks/` holds workflow hooks (tabs, session, table data, change manager, schema ops, and so on). `src/features/` holds domain models and providers:
    - `features/workspace/WorkspaceContext.tsx` splits the `MainLayout` prop surface into scoped contexts (shell, connection, …) so components don't prop-drill.
    - `features/connections/engineCapabilities.ts` is the per-engine capability matrix (`gridWrite`, `schemaWrite`, `sshTunnel`, …). The UI gates features on it; SQL Server and Oracle currently have write workflows disabled. Check capabilities here instead of branching on `dbType` ad hoc.
- Dropdown menus use `components/common/MenuButton` (owns its open state, closes on outside click/Escape). Don't hand-roll menus or thread open-menu state through props.
- Styling is CSS Modules (`src/styles/*.module.css`) with theme variables. Themes are JSON files in `src/themes/`, applied by `utils/themeUtils.ts`.
- Linux renders with WebKitGTK, which is far more sensitive than WebView2 to compositing hacks. Don't add `translateZ(0)`, `preserve-3d`, `will-change`, or `backdrop-filter`, and don't apply transforms to large containers when they would be no-ops (e.g. `scale(1)`). Removing these took grid scrolling in WebKitGTK from ~35 to 60 fps.
- Edits to grid data are not applied immediately. They are queued as pending changes (`useChangeManager`) and previewed and applied in a batch through `preview_batch_changes` / `apply_batch_changes`.
- **Never use `window.alert` / `confirm` / `prompt`** (ESLint enforces this). `tauri-plugin-dialog` replaces `window.confirm` with an async function, so `if (!confirm(...))` never cancels, and macOS WebKit does not implement `prompt`. Use `alertDialog`, `confirmDialog`, or `typedConfirmDialog` from `components/common/dialogService.ts`; `<DialogHost />` in `App.tsx` renders them in every window.

### Rust backend (`src-tauri/src/`)

- `commands/` holds the Tauri command handlers and their stable contracts. `services/` holds pure, unit-tested SQL-generation and policy code (`filter_sql`, `schema_sql`, `ddl_sql` for table/database DDL, `query_policy`, `cell_format` for grid display text, `cloud_postgres` for Supabase/Neon endpoint rules). Put dialect-specific SQL building in `services/` rather than in command handlers.
- `db/` (everything re-exported from `db/mod.rs`, so callers use `crate::db::…`):
    - `pool.rs`: `PoolWrapper` is an enum over the engine connections: sqlx pools for MySQL, Postgres and SQLite, a mutex-wrapped Tiberius client for MSSQL, and a mutex-wrapped `oracle::Connection`. Engine-specific behavior is a `match` on this enum, so adding engine support means touching each match arm. For the three sqlx engines, run statements with `pool.execute(sql, &args)` / `pool.execute_all(&statements)` (transactional on Postgres/SQLite) instead of writing a bind-and-execute block per engine.
    - `session.rs`: opaque `session:<uuid>` handles, `get_connection` / `get_write_connection`, and the per-session policy. `state.rs`: the Tauri-managed `AppState`.
    - `app_store.rs`: `init_db` creates and migrates the app's own local SQLite store (`app_data.db` in the app data dir, permissions 0700/0600). It holds connection metadata, tags, saved queries and functions, filters, and logs. Migrations are inline SQL in `init_db`, not migration files. Startup fails closed if it errors, so multi-step migrations run in a transaction and add-column steps ignore only "duplicate column" errors (`add_column_if_missing`).
- `catalog.rs` is the single source for listing tables and databases (system objects hidden, names sorted); the sidebar and `get_tables`/`get_databases` both use it.
- Transaction-mode poolers (Supabase port 6543, Neon `-pooler` hosts) get `statement_cache_capacity(0)` and cannot be used for read-only profiles, because session `SET`s do not survive between transactions. Detection uses the profile's real host/port (`cloud_postgres::is_transaction_pooler`), since through an SSH tunnel the pool only sees `127.0.0.1`.
- Secrets (DB passwords, SSH passphrases) live in the OS keyring (`keyring` crate) and are referenced by credential, SSH-key and TLS IDs. They are never stored in SQLite or exported in connection profiles. Use `Zeroizing` for secret strings.
- `main.rs` also serves as an OpenSSH askpass helper (`run_ssh_askpass`) when `DBPLUS_SSH_ASKPASS_KEY_ID` is set. In that case it answers the passphrase request and exits without starting Tauri.

## Releases

Release steps are in the README: `bun run version:sync <version>`, commit, tag `v<version>`, push. The tag (or a manual `workflow_dispatch` with a version) triggers `.github/workflows/release.yml`: a verify job (same gates as CI), then one `tauri-action` job per OS (Windows x64 NSIS+MSI, macOS universal, Linux AppImage/DEB/RPM) that syncs the version from the tag, refuses to run without `TAURI_SIGNING_PRIVATE_KEY` (must match the pubkey in `tauri.conf.json`), and publishes straight to the GitHub release with `updaterJsonPreferNsis`. Versions with a `-suffix` publish as pre-releases. The Windows updater uses Tauri's default `installMode` (passive: progress bar, no prompts). In the app, `utils/updateManager.ts` checks at launch (main window only) and on demand, honours "skip this version", and opens the `update-notification` window, which downloads, verifies, installs, and relaunches.

The custom Windows installer (`setup/`, "DB+ Setup") and `scripts/release.mjs` / `scripts/verify-updater-manifest.mjs` were lost to disk corruption in Nov 2026 and removed from the build config. Recovered fragments of `setup/` (Rust crate, `index.html`, `vite.config.ts`, `main.tsx`; not `SetupApp.tsx`, `api.ts`, `global.css`) are in `~/Backups/DataBaseUI-2026-12-02/recovered-setup/`.
