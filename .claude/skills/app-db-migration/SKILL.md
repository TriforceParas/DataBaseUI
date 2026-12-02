---
name: app-db-migration
description: Safely change the schema of DB+'s own local SQLite store (app_data.db — connections, credentials metadata, ssh_keys, tls_certificates, tags, table_tags, saved_queries, saved_functions, filters, app events) via the inline migrations in src-tauri/src/db/app_store.rs init_db. Use this whenever a feature needs a new table, a new column, a changed constraint/foreign key, or new persisted app data — e.g. "save X per connection", "remember the user's Y", "add a field to connection profiles" — so existing users' installs upgrade without data loss.
---

# Migrating the app's local SQLite store

The app store is **not** the user's database — it's `app_data.db` in the Tauri app-data dir, created and migrated on every launch by `init_db` in `src-tauri/src/db/app_store.rs`. There are no migration files or version numbers: `init_db` is idempotent code that inspects the current schema and brings it forward. If `init_db` returns `Err`, the app refuses to start (fail closed), so a broken migration bricks every existing install.

Every change must work for **both** a fresh install and every older schema already in the wild.

## Pick the pattern

### New table
Add a `create_table_schema(&pool, "name", "CREATE TABLE IF NOT EXISTS …")` call in `init_db` **after** any table it references (FKs: `credentials` → `ssh_keys`/`tls_certificates` → `connections` → `tags` → `table_tags` …). Scope rows to a connection with `connection_id INTEGER … REFERENCES connections(id) ON DELETE CASCADE` and usually `database_name TEXT`, matching `tags`/`saved_queries`. Foreign keys are enforced (`PRAGMA foreign_keys = ON`).

### New nullable or defaulted column
Two edits, both required:
1. Add the column to the `CREATE TABLE IF NOT EXISTS` statement (fresh installs).
2. Add `"ALTER TABLE <t> ADD COLUMN <col> <type> [NOT NULL DEFAULT …]"` to the table's idempotent ALTER list (for `connections`, the `for migration in [...]` loop). The error from re-adding an existing column is deliberately ignored with `let _ =`.

SQLite requires a `DEFAULT` for `NOT NULL` columns added via `ALTER`.

### Changing a constraint, FK, or column type (table rebuild)
SQLite can't alter these in place. Follow the existing rebuild pattern (see `tags`, `table_tags`, `saved_queries`):
1. Detect the old shape: `SELECT sql FROM sqlite_master WHERE type='table' AND name='<t>'` and check for a distinguishing substring, or `pragma_table_info('<t>')` for a column.
2. `DROP TABLE IF EXISTS <t>_old`; `ALTER TABLE <t> RENAME TO <t>_old`.
3. `create_table_schema` the new shape.
4. `INSERT INTO <t> (…) SELECT … FROM <t>_old` — supply defaults for new columns.
5. `DROP TABLE <t>_old`.
Also add a `DROP TABLE IF EXISTS <t>_old` to the stale-cleanup block so a crash mid-migration self-heals next launch. Watch for tables whose FKs point at a renamed table (`…contains("connections_old")` checks exist for exactly this reason).

## Rules

- **Never store secrets here.** Passwords, SSH passphrases, private keys, TLS key material go to the OS keyring (`keyring` crate) keyed by an ID; this DB stores only the ID and non-secret metadata (`has_client_key INTEGER`, `is_encrypted INTEGER`). The file is permission-locked to 0600, but connection profile export must never contain secrets.
- **Only ignore errors (`let _ =`) for steps that are expected to fail on already-migrated DBs** (duplicate `ADD COLUMN`, `DROP … IF EXISTS`). `CREATE TABLE` must propagate errors with `?`.
- Keep the Rust model in `src-tauri/src/models.rs` (`#[derive(FromRow)]`) and any `SELECT` column lists in `commands/` in sync with the new column; then expose it through the command/API layer (see the `add-tauri-command` skill) and the TS type in `src/types`.
- Booleans are `INTEGER` 0/1; timestamps `DATETIME DEFAULT CURRENT_TIMESTAMP`.

## Testing

`init_db` needs an `AppHandle`, so test migration logic by extracting the SQL/detection into a function taking `&Pool<Sqlite>` and testing it in a `#[cfg(test)]` module with an in-memory pool (`sqlite::memory:`): create the **old** schema, insert a row, run the migration twice (idempotency), assert the row survived with the expected defaults. Then run the `verify` skill.

Manual check: launch the app (`bun run "tauri dev"`) against an existing app-data dir — on Linux `~/.local/share/com.dbplus.sqlmanager/app_data.db` (back it up first) — and confirm existing connections, tags and saved queries are intact.
