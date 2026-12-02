---
name: engine-support
description: How to add or enable database-engine-specific behavior in DB+ across MySQL, PostgreSQL, SQLite, SQL Server (MSSQL/Tiberius) and Oracle — PoolWrapper match arms, dialect SQL in services/, identifier escaping, and the frontend engineCapabilities.ts matrix that gates the UI. Use this whenever work touches a specific engine or dialect: implementing a write path for MSSQL or Oracle, fixing an engine-specific query, adding a capability flag, a feature that "only works on Postgres", or adding a new database engine entirely.
---

# Engine-specific work

Engine behavior lives in two places that must agree:

- **Backend**: `PoolWrapper` in `src-tauri/src/db/pool.rs` is an enum (`Mysql`, `Postgres`, `Sqlite` = sqlx pools; `Mssql` = `Arc<tokio::Mutex<tiberius::Client>>`; `Oracle` = `Arc<std::sync::Mutex<oracle::Connection>>`). Every command `match`es on it.
- **Frontend**: `src/features/connections/engineCapabilities.ts` declares per-engine capability flags (`gridWrite`, `schemaWrite`, `databaseManagement`, `tlsCertificates`, `sshTunnel`, …). The UI hides/disables features via `supportsEngineCapability(dbType, capability)`.

The design is **fail closed**: an engine without an implementation returns an `Err("… is not available for this database engine yet")` from its match arm, and its capability flag is `false` so the UI never offers it. Keep both halves in sync — enabling a flag without a backend arm produces a visible error; implementing a backend arm without flipping the flag leaves dead code.

## Enabling a feature for an engine (e.g. MSSQL grid writes)

1. **Find every backend arm involved.** For a capability, list the commands that implement it and grep for the placeholder arms:
   ```bash
   grep -n "PoolWrapper::Mssql(_)\|PoolWrapper::Oracle(_)" src-tauri/src/commands/*.rs
   ```
   `gridWrite` spans `crud.rs` (`update_record`, `delete_record`, `preview_batch_changes`, `apply_batch_changes`); `schemaWrite` spans `db_ops.rs` (`create_table`, `drop_table`, `truncate_table`, `duplicate_table`) plus `services/schema_sql.rs` and `services/ddl_sql.rs`; `databaseManagement` covers `create/duplicate/delete_database`. Enable a capability only when **all** of its commands work.
2. **Put dialect SQL in `src-tauri/src/services/`**, keyed by engine string (`"mysql" | "postgres" | "sqlite" | "mssql" | "oracle"`), as pure functions with unit tests. Existing examples: `filter_sql::build_where_clause(…, db_type)`, `build_order_by(…, db_type)`, `schema_sql::generate_create_table_sql`. Command handlers should only execute what services produce.
3. **Escape identifiers with `crate::utils::escape_identifier(name, engine)`** — it handles backticks (MySQL), `[]` (MSSQL) and double quotes. If adding an engine, add its branch there and an injection test alongside the existing ones in `utils.rs`.
4. **Driver specifics**:
   - *Tiberius (MSSQL)*: parameters are `@P1, @P2…`; lock the client (`client.lock().await`) for the whole operation; results are converted via `mssql_rows_to_result` / `mssql_cell_to_string` in `db_ops.rs`.
   - *Oracle*: the `oracle` crate is **blocking** — run calls inside `tokio::task::spawn_blocking` holding the `std::sync::Mutex`, as `execute_query` does. Binds are `:1, :2…`. There's no "database" list (`get_databases` returns `[]`); the "database" field is the service name.
   - *sqlx engines*: binds are `?` (MySQL/SQLite) vs `$1` (Postgres).
5. **Respect session policy**: writes go through `get_write_connection` (read-only enforcement); query paths respect `get_session_policy` limits (timeouts, row/byte budgets via `services::query_policy::account_query_result`).
6. **Flip the capability** in `ENGINE_DEFINITIONS` and update `engineCapabilities.test.ts` — the "fails closed for unsupported write workflows" test asserts the current `false` values and must change deliberately.
7. Update the README's "Broad Support" line if user-visible support changed.

## Adding a capability flag

Add it to the `EngineCapability` union and to `fullSqlCapabilities` (default for the three original engines), then override per engine. Gate UI with `supportsEngineCapability`, and also check `connection.read_only` for write features as `MainInterface.tsx` does.

## Adding a whole new engine

Touch, at minimum: `DbType` in `src/types/models.ts`, `ENGINE_DEFINITIONS` (port, labels, TLS modes, capabilities), a `PoolWrapper` variant + `engine_name()` + `new()` + `ping()` in `db/pool.rs`, every exhaustive `match pool` in `commands/` (the compiler will list them), `escape_identifier`, the dialect branches in `services/`, connection-string handling in `commands/credential.rs`, and `Cargo.toml` for the driver. Start with read-only capabilities (`browse`, `query`, `gridRead`, `schemaRead`) and everything else `false`.

## Testing

No live databases run in CI, so correctness rests on `services/` unit tests — add cases per dialect for any SQL you generate. Then use the `verify` skill.
