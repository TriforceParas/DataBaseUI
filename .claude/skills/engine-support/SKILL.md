---
name: engine-support
description: How to add or enable database-engine-specific behavior in DB+ across MySQL, PostgreSQL, SQLite, SQL Server (MSSQL/Tiberius) and Oracle — PoolWrapper match arms, dialect SQL in services/, identifier escaping, and the Capabilities in dbplus-core's features/engines.rs that gate the GPUI UI. Use this whenever work touches a specific engine or dialect: implementing a write path for MSSQL or Oracle, fixing an engine-specific query, adding a capability flag, a feature that "only works on Postgres", or adding a new database engine entirely.
---

# Engine-specific work

Engine behavior lives in two places that must agree, both in `dbplus-core`:

- **Backend**: `PoolWrapper` in `crates/dbplus-core/src/db/pool.rs` is an enum (`Mysql`, `Postgres`, `Sqlite` = sqlx pools; `Mssql` = `Arc<tokio::Mutex<SqlServerClient>>` (Tiberius); `Oracle` = `Arc<std::sync::Mutex<oracle::Connection>>`). The operations in `crates/dbplus-core/src/ops/` `match` on it.
- **Capabilities**: `crates/dbplus-core/src/features/engines.rs` defines `Engine`, one static `EngineDefinition` per engine (ports, labels, TLS modes, `runtime_requirement`) and its `Capabilities` (`grid_write`, `schema_write`, `database_management`, `tls_certificates`, `ssh_tunnel`, …). The GPUI app asks `connection.engine().supports(Capability::…)`; for writes it goes through `write_guard` in `crates/dbplus-app/src/workspace/model.rs`, which also enforces read-only connections.

The design is **fail closed**: an engine without an implementation returns `Err(CoreError::not_supported("…"))` from its match arm (the UI reads `ErrorKind::NotSupported`, never the text), and its capability is `false` so the UI never offers it. Keep both halves in sync: enabling a capability without a backend arm produces a visible error; implementing a backend arm without flipping the capability leaves dead code.

## Enabling a feature for an engine (e.g. MSSQL grid writes)

1. **Find every backend arm involved.** For a capability, list the operations that implement it and grep for the placeholder arms:
   ```bash
   grep -rn "PoolWrapper::Mssql(_)\|PoolWrapper::Oracle(_)" crates/dbplus-core/src/ops/
   ```
   `grid_write` spans `ops/crud.rs` (`update_record`, `delete_record`, `preview_batch_changes`, `apply_batch_changes`); `schema_write` spans `ops/db_ops/tables.rs` (`create_table`, `drop_table`, `truncate_table`, `duplicate_table`) plus `services/schema_sql.rs` and `services/ddl_sql.rs`; `database_management` covers `ops/db_ops/databases.rs` (`create_database` / `duplicate_database` / `delete_database`). Enable a capability only when **all** of its operations work.
2. **Put dialect SQL in `crates/dbplus-core/src/services/`**, taking an `Engine` (never a string id: get it from `connection.engine()` or `pool.engine()`, and `Engine::parse` for outside input), as pure functions returning `CoreResult` with unit tests. Examples: `filter_sql::build_where_clause(…, engine)`, `filter_sql::build_order_by(…, engine)`, `schema_sql::generate_create_table_sql(…, engine)`, `sql_split` (dialect-aware statement splitting). Operations should only execute what services produce.
3. **Escape identifiers with `crate::utils::escape_identifier(name, engine)`**: backticks (MySQL), `[]` (MSSQL), double quotes otherwise. If adding an engine, add its branch there and an injection test alongside the existing ones in `utils.rs`.
4. **Driver specifics**:
   - *Tiberius (MSSQL)*: parameters are `@P1, @P2…`; lock the client (`client.lock().await`) for the whole operation; results are converted via `mssql_rows_to_result` / `mssql_cell_to_string` in `ops/db_ops/rows.rs`.
   - *Oracle*: the `oracle` crate is **blocking**: run calls inside `tokio::task::spawn_blocking` holding the `std::sync::Mutex`, as `db/pool.rs` and `catalog.rs` do. Binds are `:1, :2…`. There's no database list; the "database" field is the service name. Users need Oracle Instant Client (`runtime_requirement`, shown in the connection editor).
   - *sqlx engines*: binds are `?` (MySQL/SQLite) vs `$1` (Postgres). Run statements with `pool.execute(sql, &args)` / `pool.execute_all(&statements)` rather than a bind block per engine. SQL built at run time is passed to sqlx through `crate::db::dynamic_sql(..)` (sqlx 0.9 rejects unmarked dynamic SQL); values still go in as binds.
5. **Respect session policy**: writes go through `get_write_connection(&state, &session_id)` (read-only enforcement) in `db/session.rs`; query paths respect `get_session_policy` limits (timeouts, row/byte budgets via `services::query_policy`). Errors from the driver convert into `CoreError` with `?` (the kind is classified for you); add a prefix with `.context("Failed to …")`, not `format!`.
6. **Flip the capability** in the engine's `EngineDefinition` and update the `write_workflows_are_off_for_sql_server_and_oracle` test in `engines.rs`, which asserts the current values and must change deliberately.
7. Update the README's "Broad Support" line if user-visible support changed.

## Adding a capability

Add a `Capability` variant and a `Capabilities` field (set it in `FULL_SQL` for the three original engines, then override per engine), map it in `Capabilities`' lookup, and gate the UI with `Engine::supports`; for writes extend `Write` / `write_guard` so read-only connections stay blocked.

## Adding a whole new engine

Touch, at minimum: `Engine` and `Engine::ALL`, a new `EngineDefinition` (port, labels, TLS modes, capabilities), a `PoolWrapper` variant + `engine_name()` + `new()` + `ping()` in `db/pool.rs`, every exhaustive `match` in `ops/` (the compiler will list them), `Engine::parse`, `escape_identifier`, the dialect branches in `services/`, connection-URL handling in `features/connection_url.rs` and `ops/credential.rs`, the engine icon in `dbplus-app` (`ui/db_icon.rs`), and `crates/dbplus-core/Cargo.toml` for the driver. Start with read-only capabilities (`browse`, `query`, `grid_read`, `schema_read`) and everything else `false`.

## Testing

No live databases run in CI, so correctness rests on `services/` unit tests: add cases per dialect for any SQL you generate. MySQL and Postgres changes can also be checked with the opt-in live suites (`tests/live_mysql.rs`, `tests/live_postgres.rs`; see the `verify` skill). Then use the `verify` skill.
