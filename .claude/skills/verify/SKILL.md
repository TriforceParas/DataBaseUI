---
name: verify
description: Run DB+'s full quality gate locally — the same checks CI runs (Prettier, ESLint, tsc, Vitest, bundle-size build, cargo fmt, cargo test, clippy -D warnings) — and report failures grouped by tool. Use this before committing, before opening a PR, after any non-trivial change, or whenever the user says "check everything", "run the checks", "is CI going to pass", "verify", or asks if a change is done.
---

# Verify (mirror of CI)

CI (`.github/workflows/ci.yml`) has two jobs; both must pass. Run them in this order so the cheap checks fail first.

## Frontend (repo root)

Run the steps individually instead of `bun run verify` so one failure doesn't hide the others:

```bash
bun run format:check
bun run lint
bun run typecheck
bun run test --run
bun run build
```

- **`format:check` fails** → run `bun run format`, then re-check. Formatting-only diffs are safe to apply without asking.
- **`build` fails with "Startup bundle is … exceeding the 350 KiB budget"** → something heavy got statically imported into the startup path (`src/App.tsx` → `MainApplication`). The fix is to lazy-load it (`lazy(() => import(...))`), not to raise the budget in `scripts/check-bundle-size.mjs`. Ask before changing the budget.
- **Lint `no-restricted-imports` on `invoke`** → route the call through a typed client in `src/api/` (see the `add-tauri-command` skill).

## Rust (`src-tauri/`)

The repo sits on a mounted drive, where building into `src-tauri/target` is slow and build scripts may fail to execute. Use the same off-drive target dir as the dev script:

```bash
cd src-tauri
export CARGO_TARGET_DIR=/tmp/databaseui-tauri-target
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
```

- **`fmt` fails** → `cargo fmt`, then re-check.
- **Clippy** runs with warnings-as-errors. Fix the lint; don't add `#[allow(...)]` unless the existing code already does so for the same pattern (e.g. `too_many_arguments` on `PoolWrapper::new`).
- **Link errors about webkit2gtk / libsecret / ssl** → missing system packages, not a code bug. CI installs `libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev libsecret-1-dev libssl-dev`. Tell the user rather than trying to `sudo apt-get install`.
- `--locked` fails if `Cargo.lock` is out of date — that means a dependency change wasn't locked; run `cargo update -p <crate>` only if the user changed `Cargo.toml` intentionally.

## Running a subset

When only one side changed, it's fine to skip the other job, but say so in the report. Targeted forms:

```bash
bun run test --run path/to/file.test.ts
bun run test --run -t "test name"
cargo test --locked <name_filter>
```

## Report

Finish with a short per-check table: check, pass/fail, and for failures the first relevant error lines (file:line + message). State plainly which checks were skipped. Don't claim "CI will pass" if any check was skipped or failed.
