# DB+ SQL Manager

A modern, high-performance desktop SQL client built with Tauri, React, and Rust. Designed for safety, speed, and intuitive organization, featuring a unique "Changelog" system for pending edits and a powerful visual tagging system.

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
- **Schema Diagram & Management**: visual schema exploration (in progress) and table structure management.
- **SQL Editor**: Full-featured editor for running raw SQL commands.

---

## 💻 Tech Stack

- **Frontend**:
    - **Framework**: React 19 + TypeScript
    - **Build Tool**: Vite
    - **Styling**: CSS Modules (scoped & performant)
    - **UI Components**: Custom-built with `react-icons` and `@dnd-kit` for drag-and-drop interactions.

- **Backend (Desktop)**:
    - **Core**: Tauri (Rust)
- **Database Driver**: `sqlx` (Async, type-safe SQL)
- **Additional Drivers**: Tiberius for SQL Server and rust-oracle/OCI for Oracle
    - **Local Store**: SQLite (for app configuration, tags, and saved changes).

---

## 🚀 Getting Started

### Prerequisites

- Bun 1.3.14
- Rust (latest stable)
- Tauri's platform prerequisites for your operating system
- Oracle Instant Client 11.2 or newer when using Oracle connections (not required for the other engines)
- VS Code (Recommended) with Tauri + rust-analyzer extensions.

### Installation

1. Clone the repository:

    ```bash
    git clone https://github.com/TriforceParas/DataBaseUI.git
    cd DataBaseUI
    ```

2. Install frontend dependencies:

    ```bash
    bun install --frozen-lockfile
    ```

3. Run the desktop app in development:

    ```bash
    bun run tauri:dev:windows   # Windows and macOS
    bun run "tauri dev"         # Linux
    ```

    Both build the frontend first, because `tauri.conf.json` does not start Vite on its own (plain `bun tauri dev` would load a stale `dist/`). The Linux script also puts the frontend and Cargo output in `/tmp`, which avoids build failures when the repository is on a mounted drive.

4. Build for production:

    ```bash
    bun tauri build
    ```

### Quality checks

```bash
bun run verify
cd src-tauri
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

The frontend command checks Prettier, ESLint, TypeScript, Vitest, and the production bundle. The same checks run for pull requests and pushes to `main`.

## Architecture

- `src/api/` is the typed renderer-to-Tauri boundary. Direct `invoke` calls are restricted to its low-level client.
- `src/features/` owns domain models and scoped workspace providers.
- `src/hooks/` coordinates application workflows without embedding IPC command strings in components.
- Heavy Monaco, schema-diagram, table-creator, and auxiliary-window code is route/feature lazy-loaded.
- `src-tauri/src/commands/` keeps stable Tauri command contracts; `src-tauri/src/services/` owns testable query, filter, and schema policies.

## 📄 License

[MIT](LICENSE)

## Signed software updates

DB+ updates itself from GitHub Releases, at no cost: Actions minutes and Release downloads are free for public repositories.

- On launch, DB+ checks `latest.json` on the newest (non-pre-release) GitHub Release. Offline or failed checks are silent and never block startup.
- If a newer version exists, an update window shows the release notes with **Update and restart**, **Later**, or **Skip this version**. "Check for updates" on the start screen checks on demand.
- Every download is verified against the public key embedded in `src-tauri/tauri.conf.json` before it is installed. Windows installs the NSIS package silently in the background, macOS replaces the app bundle, and Linux updates the AppImage or, for `.deb`/`.rpm` installs, the package (your system asks for your password).

### Windows install

Windows users download the NSIS installer (`*_x64-setup.exe`) or the MSI from the release. Auto-updates use the NSIS package, so Add/Remove Programs and the uninstaller behave as usual.

### Publishing a release

1. One-time setup: add `TAURI_SIGNING_PRIVATE_KEY` (and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD`) to the repository's Actions secrets. They must match the public key in `tauri.conf.json`. Keep the private key safe: if it is lost, installed copies can no longer be updated.
2. Commit your changes on `main`, then bump the version, tag, and push:

    ```bash
    bun run version:sync 0.2.0   # package.json, tauri.conf.json, Cargo.toml, Cargo.lock
    git add package.json src-tauri/tauri.conf.json src-tauri/Cargo.toml src-tauri/Cargo.lock
    git commit -m "Release v0.2.0"
    git tag v0.2.0
    git push origin main v0.2.0
    ```

3. The tag starts **Signed desktop release** in GitHub Actions (it can also be started by hand from the Actions tab). It runs the quality gate, then builds, signs, and publishes Windows (NSIS and MSI), macOS (universal DMG), and Linux (AppImage, DEB, RPM) together with the `latest.json` the updater reads. Each platform uploads to the release on its own, so if one platform's build fails, check the run before announcing the release.

Versions with a suffix (`0.3.0-beta.1`) are published as pre-releases, which installed apps ignore. Builds are not code-signed by Apple or Microsoft (that costs money), so the first install shows a Gatekeeper or SmartScreen warning; updates afterwards install normally.
