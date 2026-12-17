# DB+ SQL Manager

A modern, high-performance native desktop SQL client written in Rust with [GPUI](https://www.gpui.rs/). Designed for safety, speed, and intuitive organization, featuring a unique "Changelog" system for pending edits and a powerful visual tagging system.

## ✨ Key Features

### 🎨 Visual Organization & Navigation

- **Smart Tagging System**: Organize your tables not just alphabetically, but logically. Create custom colored tags and use **Drag & Drop** to assign tables to them.
- **Dual Sidebar Modes**: Toggle between a standard **A-Z** list and a **Tags** view to focus on relevant groups of tables.
- **Database-Aware Tabs**: Open multiple tables and queries simultaneously. Tabs are intelligently scoped to their specific database, ensuring no confusion between identical table names across different environments.
- **Preview & Pin**: Single-click to preview a table, double-click to pin it to your workspace.

### �️ Safe Data Editing (The Changelog System)

Never accidentally break production data again.

- **Pending Edits Queue**: Updates, Insertions, and Deletions are not applied immediately. They are queued as "Pending Changes".
- **Visual Diff**:
    - 🟥 **Deletes**: Rows marked for deletion are highlighted in red.
    - 🟨 **Updates**: Individual modified cells are highlighted in yellow.
    - 🟩 **Inserts**: New rows are clearly distinct.
- **Review & Commit**: Review every granular change in the dedicated **Changelog Sidebar** before confirming the transaction.

### � Saved Resources

- **Saved Queries**: Write complex SQL once and reuse it. Click a saved query in the sidebar to open it, or hover and press ▶ to run it immediately.

### 📊 Powerful Data Grid

- **Interactive Grid**: Sort, filter, and resize columns with ease.
- **Context Menu**: Right-click for quick actions like Copy, Export (CSV/JSON), or specialized table operations.
- **Pagination**: Efficiently handle large datasets with server-side pagination.

### 🔌 Connectivity & Multi-Database

- **Seamless Switching**: Switch between different databases within the same connection instantly via the sidebar dropdown.
- **Connection Isolation**: Workspace state is strictly scoped to the active database to prevent cross-contamination.
- **Broad Support**: Full existing workflows for PostgreSQL, MySQL, and SQLite, plus SQL Server and Oracle connectivity, metadata/schema browsing, paginated read grids, and SQL execution. Unsupported SQL Server/Oracle write workflows are capability-gated while their adapters are completed.
- **Secure Cloud Connections**: Use provider presets, verified TLS certificate profiles, vaulted credentials, SSH keys/passphrases, or SSH-agent authentication.
- **Supabase**: Paste the connection string from Supabase → Connect to fill in the profile. DB+ recognises direct, session-pooler, and transaction-pooler endpoints, disables prepared-statement caching on the transaction pooler, and walks you through adding Supabase's CA certificate for full TLS verification.
- **Connection Guardrails**: Per-profile environment labels, read-only enforcement, bounded timeouts/results, staged diagnostics, health checks, and reconnect backoff.
- **Safe Profile Sharing**: Import/export versioned connection metadata without secrets or vault IDs, with optional exact-name re-linking to vault items already on the local machine.

### 🛠️ Developer Tools

- **System Logs**: A dedicated log tab tracks every action, query execution, and error, with status filtering (e.g., "Hide Success") for easy debugging.
- **Schema Diagram & Management**: an interactive diagram of tables and relationships (pan, zoom, focus, minimap, save as PNG) and a table designer.
- **SQL Editor**: syntax colours, completion with snippets, a ▶ Run lens above each statement, bracket colouring, multi-cursor editing with Monaco's keys, a command palette (F1), a minimap, and dialect-aware statement splitting.

---

## 💻 Tech Stack

- **UI**: [GPUI](https://www.gpui.rs/) with `gpui-kit` components (native windows, GPU-rendered, no webview).
- **Backend**: `dbplus-core`, a plain Rust library: `sqlx` for PostgreSQL, MySQL and SQLite, Tiberius for SQL Server, rust-oracle/OCI for Oracle.
- **Local store**: SQLite (`app_data.db`) for connection metadata, tags, saved queries, filters and logs; secrets live in the operating system's keyring.
- **Packaging**: `cargo-packager` (NSIS, `.app`/DMG, `.deb`, AppImage) and `cargo-generate-rpm`; updates use the same signed `latest.json` format as the earlier Tauri builds.

---

## 🚀 Getting Started

### Prerequisites

- Rust 1.94 or newer (latest stable recommended)
- A C compiler (the bundled SQLite and the TLS library used by SQL Server connections are built from source)
- Linux: `libxkbcommon`, `libxkbcommon-x11`, Wayland, Vulkan, fontconfig, FreeType and D-Bus development packages (see `.github/workflows/ci.yml` for the Ubuntu list; on Fedora: `libxkbcommon-devel libxkbcommon-x11-devel wayland-devel vulkan-loader-devel fontconfig-devel freetype-devel dbus-devel`)
- Oracle Instant Client 11.2 or newer when using Oracle connections (not required for the other engines)

### Build and run

```bash
git clone https://github.com/TriforceParas/DataBaseUI.git
cd DataBaseUI
cargo run --release
```

Use release builds for day-to-day work: debug GPUI builds are large and render slowly.

### Quality checks

```bash
cargo fmt --all --check
cargo clippy --workspace --locked --release --all-targets -- -D warnings
cargo test --workspace --locked --release
```

CI runs the same checks on Linux, Windows and macOS. Optional live suites run against real servers: see `docs/migration/TESTING_GUIDE.md`.

## Architecture

- `crates/dbplus-core`: everything that is not UI. Engine pools and sessions, the catalog, SQL generation and query policy (`services/`), the app store and its migrations, the keyring vault, SSH tunnels, preferences and the updater manifest. No GPUI dependency.
- `crates/dbplus-app`: the GPUI app. `shell.rs` opens the windows; `welcome/`, `connection_editor/`, `vault/` and `aux_windows/` are the separate windows; `workspace/` is the connection window (sidebar, tabs, data grid, query editor, changelog, schema diagram, table designer); `theme/` and `ui/` hold tokens, fonts, icons and shared widgets.
- [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) maps the entities, app-wide state, windows and event flow; `CLAUDE.md` lists the conventions (actions and keymap, settings and stores, overlays, animation, task ownership).
- `docs/migration/` records how the app was moved from Tauri + React to GPUI, with the parity spec and tracker; `docs/REFACTOR_PLAN.md` the follow-up move to idiomatic GPUI.

## 📄 License

MIT: see [LICENSE](LICENSE).

## Signed software updates

DB+ updates itself from GitHub Releases.

- On launch, an installed copy checks `latest.json` on the newest (non-pre-release) GitHub Release. Offline or failed checks are silent and never block startup.
- If a newer version exists, an update window shows the release notes with **Update and restart**, **Later**, or **Skip this version**. "Check for updates" on the start screen checks on demand.
- Every download is verified against the public key built into the app before it is installed. Windows runs the NSIS installer passively, macOS replaces the app bundle, and Linux replaces the AppImage or, for `.deb`/`.rpm` installs, the package (your system asks for your password).
- Installs of the earlier Tauri builds use the same key and manifest, so they update to these builds, and settings, connections and saved passwords carry over.

### Publishing a release

See [docs/RELEASING.md](docs/RELEASING.md). In short: one-time, add `TAURI_SIGNING_PRIVATE_KEY` (and its password) to the repository's Actions secrets; then bump `version` under `[workspace.package]` in the root `Cargo.toml`, commit, and push a `v<version>` tag. Versions with a suffix (`1.0.0-Snapshot-1`) are published as pre-releases, which installed apps ignore. Builds are not code-signed by Apple or Microsoft, so the first install shows a Gatekeeper or SmartScreen warning.
