---
name: verify
description: Run DB+'s full quality gate locally — the same checks CI runs (cargo fmt, Clippy with warnings denied, and the test suites of dbplus-core and dbplus-app, all in release mode) — and report failures grouped by tool. Use this before committing, before opening a PR, after any non-trivial change, or whenever the user says "check everything", "run the checks", "is CI going to pass", "verify", or asks if a change is done.
---

# Verify (mirror of CI)

CI (`.github/workflows/ci.yml`) runs these on Linux, Windows and macOS. Run them from the repo root, cheapest first, as separate commands so one failure doesn't hide the others:

```bash
export CARGO_TARGET_DIR=$HOME/.cache/databaseui-spike-target   # off the mounted drive
cargo fmt --all --check
cargo clippy --workspace --locked --release --all-targets -- -D warnings
cargo test --workspace --locked --release
```

Always use `--release`: debug GPUI builds are huge and the UI tests crawl in them.

- **`fmt` fails** → `cargo fmt --all`, then re-check. Formatting-only diffs are safe to apply without asking.
- **Clippy** denies warnings. Fix the lint; don't add `#[allow(...)]` unless the code already does so for the same pattern. Common ones here: no items after a `#[cfg(test)]` module; `single_range_in_vec_init` (write `std::iter::once(r).collect()`); `let_unit_value` on GPUI `update` calls that return `()`.
- **`use gpui_kit::*` in a test module** shadows `#[test]` and fails with "recursion limit reached while expanding #[test]". Import names explicitly in test modules.
- **Link errors about xkbcommon / wayland / vulkan / fontconfig / dbus** → missing system packages, not a code bug. CI's Ubuntu list is in `ci.yml`; on Fedora the `-devel` packages. Tell the user rather than installing with sudo.
- **`--locked` fails** → `Cargo.lock` is out of date: a dependency change wasn't locked. Run `cargo update -w` (or `-p <crate>`) only if the `Cargo.toml` change was intended.

## Optional live suites

They skip themselves unless their variables are set (see `docs/migration/TESTING_GUIDE.md`):

```bash
DBPLUS_TEST_MYSQL=root:root@127.0.0.1:3306 cargo test -p dbplus-app --release --test live_mysql -- --test-threads=1
DBPLUS_TEST_POSTGRES=postgres:pw@127.0.0.1:55432 cargo test -p dbplus-app --release --test live_postgres -- --test-threads=1
```

They create and drop their own `dbplus_test_…` databases.

## Running a subset

```bash
cargo test -p dbplus-core --release <name_filter>
cargo test -p dbplus-app --release --test query_view
cargo test -p dbplus-app --release --lib updater
```

## Report

Finish with a short per-check table: check, pass/fail, and for failures the first relevant error lines (file:line + message). State plainly which checks were skipped. Don't claim "CI will pass" if any check was skipped or failed, and remember CI also runs Windows and macOS, which a Linux run cannot prove.
