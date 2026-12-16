# GPUI Migration: Owner Test Checklist

> **Tauri has been removed (Phase 9).** The React app is no longer in the tree. To run it as a
> reference, check out the last commit that has it into a separate folder:
> `git worktree add ../DataBaseUI-tauri tauri-final`, then follow that folder's `CLAUDE.md`
> (`bun install --frozen-lockfile`, `bun run "tauri dev"`). Remove it with
> `git worktree remove ../DataBaseUI-tauri`.
>
> The demo examples (`cargo run --example …_demo`) were removed as well: test with the real app
> (`cargo run --release`) and your own connections. They are in `tauri-final` and earlier commits.

Everything below is built and covered by headless tests, but **nothing has been looked at on screen yet**. Work through it with the React build open beside it. When a row matches the React behaviour and looks the same, tell me and I flip its tracker row to `Done`. When it does not, send me the item ID and what differs.

IDs refer to [`FEATURE_TRACKER.md`](./FEATURE_TRACKER.md); visual targets are in [`UI_PARITY_SPEC.md`](./UI_PARITY_SPEC.md).

## 0. Setup

| What                        | Command (repo root unless noted)                                                                                           |
| --------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| React reference (Linux)     | `bun run "tauri dev"`                                                                                                      |
| GPUI workspace on a demo DB | `cd crates/dbplus-app && DEMO_TABLE=users cargo run --release --example workspace_demo`                                    |
| Welcome screen              | `DEMO=empty cargo run --release --example welcome_demo` (also `DEMO=full`)                                                 |
| Connection editor           | `DEMO=new cargo run --release --example editor_demo` (`edit`, `sqlite`, `ssh`)                                             |
| Credential vault            | `DEMO=list cargo run --release --example vault_demo` (`form`)                                                              |
| Credential prompt / error   | `DEMO=prompt cargo run --release --example aux_demo` (`error`)                                                             |
| Dialogs, toasts, loader     | `DEMO=alert cargo run --release --example shell_demo` (`confirm danger typed queue toast`)                                 |
| Theme picker                | `cargo run --release --example theme_demo`                                                                                 |
| Query editor                | `cargo run --release --example editor_demo` is the connection editor; the SQL editor is in the workspace demo (SQL button) |

- The demos use a throw-away app store and an in-memory keyring, so they never touch your real data. The workspace demo database has `users`, `orders` (foreign key to `users`) and `products`.
- The real `cargo run --release` binary uses your real app store and OS keyring. Back up `app_data.db` before pointing it at real connections, and test destructive items (drop, truncate, apply changes) on a throw-away database only.
- Use the same theme and zoom in both apps when comparing.

## 1. Windows and shell (WIN-01…07, EL-02, EL-10, EL-14, AN-01/02/13)

- [ ] Welcome window: title, list, empty state with "Works with" strip, filter, row and header menus.
- [ ] Workspace window: custom title bar, minimise / maximise / close buttons, close confirm when changes are pending.
- [ ] Connection editor, vault, credential prompt, error and update windows open as separate windows with the right size and always-on-top rules (error only).
- [ ] Dialogs: alert, confirm, danger, typed-confirm; backdrop fade and card rise; Escape and Enter; queueing of several dialogs.
- [ ] Toasts: enter / exit animation, 3 s auto-dismiss, "Click to open folder" on file toasts.
- [ ] Loader (connecting): 120 ms delay, bands pulse, spinner.
- [ ] Reduced-motion setting of the OS turns the animations off.

## 2. Connections (3a–3d)

- [ ] W-01…W-11: list, filter, Continue / Start fresh, Enter shortcut, row menu (Edit, Delete confirm), import / export profiles, update-check indicator (not wired yet, Phase 9).
- [ ] Connect flow: production writable asks for the typed name; missing credential shows the prompt; unreachable database shows the error banner.
- [ ] Connection editor: every engine form, URL parsing, SSH tunnel fields, TLS, tags, environment, read-only, test connection, save, vault pickers.
- [ ] Vault: list, add / edit / delete credentials, SSH keys, TLS certificates; nothing secret is shown or exported.

## 3. Workspace browsing (4a–4e)

- [ ] Navbar: DB+ menu, search, sidebar toggle, SQL and + buttons, centre status, Changes badge, Logs, Schema, Edit pane buttons.
- [ ] Sidebar: tables, database switcher, search, tags, saved queries and functions, context menus, drag to reorder, open / close animation.
- [ ] Tabs: open, preview tab, close, reorder by drag, remembered tabs restore on reconnect.
- [ ] Table tab: Refresh spins, sort by header, paging and page-size menu, Filter badge, Add row, checkbox selection, copy and export.
- [ ] Grid: keyboard navigation, cell and range selection, double-click edit, paste, NULL display, sensitive-column masking on copy, context menu.

## 4. SQL editor and results (5a–5d)

- [ ] Run (Ctrl/Cmd+Enter), run all (Shift), save (S), format (Shift+Alt+F), current-statement tint and gutter bar.
- [ ] Syntax colours in several themes; completion lists (columns, tables, keywords, functions, snippets) and their order.
- [ ] Find / replace, folding, context menu with Run / Run All, scrollbars.
- [ ] Results: several result sets, row budget chip, risky-query typed confirmation, cancel, error display, copy and export, resize and collapse of the pane.
- [ ] Saved queries: save new, update, run button reveal on hover, delete.
- [ ] Run lens (ED-06): "▶ Run" above each statement runs that statement only.
- [ ] Brackets (ED-11, ED-02): nested parentheses colour by depth (Monaco's colours, light and dark), the pair at the caret is boxed, unmatched ones are red, an indent guide marks the enclosing pair; strings and comments are skipped.
- [ ] Snippets (ED-08): accept `sel`, `cnt`, `join` from completion; Tab / Shift+Tab walk the stops, typing replaces the selected stop, Escape leaves; `COUNT(` puts the caret inside.
- [ ] Multi-cursor and editing keys (ED-16): Ctrl/Cmd+D, Ctrl+Shift+L, Ctrl+/, Alt+Up/Down, copy lines (Ctrl+Shift+Alt+Up/Down on Linux, Shift+Alt+Up/Down elsewhere), Ctrl+Shift+K, Alt+click, Shift+Alt drag; each is one undo step.
- [ ] Command palette (ED-14): F1, filter, arrows, Enter runs, Escape or click outside closes; shortcuts shown.
- [ ] Caret and scrolling (ED-17): accent caret glides between positions, blinks smoothly, hides when the window is inactive; mouse-wheel steps scroll smoothly (off with reduced motion).
- [ ] Minimap (ED-09): right of the text; slider on hover, click centres, drag and wheel scroll.
- [ ] **Known gap (deferred):** ED-10 sticky scroll.

## 5. Editing workflow (6a–6d)

- [ ] Edit a cell, insert a row, delete rows: each is queued and highlighted (orange, green, red) with the rotating pending border.
- [ ] Changelog panel: visual and SQL views, select entries, Confirm (N), Discard, per-entry undo, slide animation, Escape closes, empty state.
- [ ] Confirm applies in a batch; failed rows go to the error summary; the foreign-key retry (MySQL) works.
- [ ] Switching the change log off in Preferences applies edits immediately (after the confirm).
- [ ] Edit pane: form and JSON modes, add / remove row, submit, empty states. Changelog and edit pane are mutually exclusive.
- [ ] Read-only and production connections block writes with the explanatory toast.

## 6. Schema and database management (7a–7f)

- [ ] **New table** designer: engine types, defaults, auto-increment rules, foreign keys, Create Table. Button is gated by schema-write capability.
- [ ] **Edit schema**: add a column (green row), drop one (red row, Recover), Save Changes; the ALTERs appear in the changelog as "+C" / "−C" and run behind a typed risky-query confirmation. The apply path has no headless test, so check it carefully.
- [ ] View schema tab lists the columns.
- [ ] Table operations: Duplicate (Only Schema / Everything), Truncate, Drop with the right confirm texts; drop closes the table's tabs.
- [ ] Database manager: create, import, export, duplicate, delete (typed name), system databases protected, log colours.
- [ ] Filter builder: nested ALL/ANY groups, every operator, saved per table, active count badge.
- [ ] Schema diagram: card layout, relationship lines and colours, pan, wheel zoom, drag cards, click to focus, "N More Columns", minimap, controls, Save Image (PNG in `Pictures/SQL-UI`).
- [ ] **Known differences:** card layout is my own layered layout, not dagre; edge hover state and the 140 ms focus fades (AN-23) are not built; no processing window while the PNG renders (WIN-08 / X-05).

## 7. Logs, preferences, export (8a–8c)

- [ ] Logs tab: events appear after running queries, Hide Success, paging and page size, Refresh spin, Clear logs confirm, copy / export CSV and JSON.
- [ ] Preferences: Theme grid and Light / Dark switch with live apply, Display slider (drag), +/− buttons, presets, live preview, default save directory (browse), change-log switch with confirm.
- [ ] Exports land in the chosen directory (or `Documents/SQL-UI`), file names are sanitised, toast opens the folder.

## 8. Visual and motion pass (section V)

- [ ] Theme colours for several light and dark themes (TOK-01), interface zoom 50–200 % (TOK-07), scrollbars (TOK-08).
- [ ] Fonts: Inter and JetBrains Mono are bundled (TOK-05); the Preferences font pickers list installed fonts and apply live.
- [ ] Element specs EL-01…22 and transitions TR-01…14: compare hover, focus and pressed states side by side.

## 9. Updates and installers (D-01…D-10)

- [ ] Welcome footer: "Check for updates" spins, then says "Up to date", "Update available" or "Couldn’t check for updates" (expected until a full release has a `latest.json`).
- [ ] Installed copies check once at launch (quietly; a skipped version stays quiet); `cargo run` builds do not.
- [ ] End to end on Linux, see `docs/RELEASING.md` "Trying an update locally": the update window shows the notes, Update downloads with progress, the AppImage is replaced and relaunches as the new version.
- [ ] Installers from a `GPUI release` run (draft): AppImage, .deb and .rpm install and start; the Windows setup installs per user and the app starts; the macOS .dmg opens (unsigned: right-click, then Open).

## 10. What to send back

For each failed item: the ID (for example `DG-06`), what React does, what GPUI does, and a screenshot if you can. I will fix only what you report and keep everything else stable until you finish.
