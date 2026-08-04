# DB+ Refactor Plan

## Goal

Keep security-sensitive behavior explicit while making feature work easier to review, test, and ship. Public Tauri command names and user workflows remain stable during the refactor.

## Current milestone

| Phase                      | Status   | Delivered                                                                                                                                                                                       |
| -------------------------- | -------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Quality baseline           | Complete | Prettier, ESLint, strict TypeScript, Vitest, production build, Rust formatting/tests/Clippy, and reusable package scripts.                                                                      |
| Typed IPC boundary         | Complete | Feature-scoped clients under `src/api/`; direct Tauri `invoke` is restricted to `client.ts`; table-driven contract tests cover command names and payloads.                                      |
| Frontend boundaries        | Complete | Scoped workspace contexts replace the 130-prop layout boundary; reusable sidebar interaction components and the toast/filter models live outside coordinator components.                        |
| Rust service layer         | Complete | Query budgets/read-only parsing, parameterized filter/sort construction, and schema SQL validation live in testable `services/` modules while Tauri command signatures remain unchanged.        |
| Loading performance        | Complete | Auxiliary windows and heavy Monaco/schema/table-creator features are lazy-loaded. The startup entry is about 254 kB raw instead of the former multi-megabyte entry and has a 350 KiB CI budget. |
| CI and regression coverage | Complete | Pull requests and `main` pushes run frontend and Rust gates; release verification uses the same frontend gate; filter, production-write, and IPC contracts have regression tests.               |

## Dependency direction

```text
React components
    -> feature hooks and domain models
        -> typed src/api clients
            -> stable Tauri commands
                -> Rust services
                    -> database/vault/platform adapters
```

UI components must not import Tauri's raw `invoke`. Rust command modules should validate the IPC request and delegate reusable policy/SQL construction to services. Values remain parameterized; structural SQL tokens remain allowlisted.

## Remaining follow-ups

These are useful later improvements, not blockers for this milestone:

1. Split the remaining large `MainInterface`, schema visualizer, table creator, and database-management coordinators by workflow.
2. Move additional inline styles into CSS modules so the production CSP can eventually remove `style-src 'unsafe-inline'`.
3. Split connection persistence/migration internals out of `db.rs` once migration-level integration fixtures exist.
4. Add Playwright/WebDriver desktop smoke coverage and PostgreSQL/MySQL/SQLite integration jobs.
5. Track lazy Monaco download/startup time separately; its large chunk should not be folded back into the budgeted startup entry.

## Verification

```bash
bun run verify
cd src-tauri
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

Manual desktop checks are maintained in `ideas/test.md`.
