# DB+ SQL Manager

A modern, high-performance desktop SQL client built with Tauri, React, and Rust. Designed for safety, speed, and intuitive organization, featuring a unique "Changelog" system for pending edits and a powerful visual tagging system.

## ✨ Key Features

### 🎨 Visual Organization & Navigation

- **Smart Tagging System**: Organize your tables not just alphabetically, but logically. Create custom colored tags and use **Drag & Drop** to assign tables to them.
- **Dual Sidebar Modes**: Toggle between a standard **A-Z** list and a **Tags** view to focus on relevant groups of tables.
- **Database-Aware Tabs**: Open multiple tables, queries, and functions simultaneously. Tabs are intelligently scoped to their specific database, ensuring no confusion between identical table names across different environments.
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

- **Saved Queries**: Write complex SQL once and save it for repeated use. Accessible directly from the sidebar.
- **Saved Functions**: Manage and execute stored database functions with a dedicated runner interface.

### 📊 Powerful Data Grid

- **Interactive Grid**: Sort, filter, and resize columns with ease.
- **Context Menu**: Right-click for quick actions like Copy, Export (CSV/JSON), or specialized table operations.
- **Pagination**: Efficiently handle large datasets with server-side pagination.

### 🔌 Connectivity & Multi-Database

- **Seamless Switching**: Switch between different databases within the same connection instantly via the sidebar dropdown.
- **Connection Isolation**: Workspace state is strictly scoped to the active database to prevent cross-contamination.
- **Broad Support**: Full existing workflows for PostgreSQL, MySQL, and SQLite, plus SQL Server and Oracle connectivity, metadata/schema browsing, paginated read grids, and SQL execution. Unsupported SQL Server/Oracle write workflows are capability-gated while their adapters are completed.
- **Secure Cloud Connections**: Use provider presets, verified TLS certificate profiles, vaulted credentials, SSH keys/passphrases, or SSH-agent authentication.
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

3. Run the development server:

    ```bash
    bun tauri dev
    ```

4. Build for production:

    ```bash
    bun tauri build
    ```

    On Linux when the repository is on a mounted drive, use `bun run desktop:dev:linux`.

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

See [the refactor plan](docs/REFACTOR_PLAN.md) for the completed milestone and the remaining low-risk follow-ups.

## 📄 License

[MIT](LICENSE)

## Signed software updates

DB+ checks the latest stable GitHub Release once when the desktop application launches. Updates are downloaded through Tauri's updater, verified against the public key embedded in `src-tauri/tauri.conf.json`, installed, and followed by an application relaunch. Offline update checks fail quietly and never block startup.

To publish an update:

1. Add `TAURI_SIGNING_PRIVATE_KEY` and, when used, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` to the repository's GitHub Actions secrets. The private key must match the updater public key committed in `tauri.conf.json`.
2. Open **Actions → Signed desktop release → Run workflow**.
3. Enter a new semantic version such as `0.2.0`. The workflow synchronizes the frontend, Cargo, and Tauri versions, runs tests/lints, builds each OS bundle, signs updater artifacts, creates tag `v0.2.0`, and publishes `latest.json` in the GitHub Release.
4. Use the pre-release option for staging; GitHub's stable `releases/latest` endpoint will not offer that build to normal clients.

Code-signing/notarization secrets for Windows and macOS are separate from the mandatory Tauri updater signing key and should also be configured before public distribution.
