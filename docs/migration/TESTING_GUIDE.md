# GPUI Migration: How to Test Everything Before Phase 9

> **Tauri has been removed (Phase 9).** The React app is no longer in the tree. To run it as a
> reference, check out the last commit that has it into a separate folder:
> `git worktree add ../DataBaseUI-tauri tauri-final`, then follow that folder's `CLAUDE.md`
> (`bun install --frozen-lockfile`, `bun run "tauri dev"`). Remove it with
> `git worktree remove ../DataBaseUI-tauri`.
>
> The demo examples (`cargo run --example …_demo`) were removed as well: test with the real app
> (`cargo run --release`) and your own connections. They are in `tauri-final` and earlier commits.

Phase 9 deletes `src/`, `src-tauri/` and the Tauri config. Once that happens you can no longer run the old app beside the new one. This guide shows how to prove the GPUI build matches the old one first.

- **What to test:** [`TEST_CHECKLIST.md`](./TEST_CHECKLIST.md) lists the items and [`FEATURE_TRACKER.md`](./FEATURE_TRACKER.md) holds the IDs.
- **How to test:** this guide covers the order to work in, the setup, the exact steps and what counts as a pass.

---

## The four layers

| Layer                     | What it proves                                                     | Who runs it     | Time       |
| ------------------------- | ------------------------------------------------------------------ | --------------- | ---------- |
| 1. Automated gates        | The code builds, passes lint, and ~all logic tests pass headless   | You or me       | ~10 min    |
| 2. Demo windows           | Each window looks and behaves right, on throw-away data            | You             | ~1–2 hours |
| 3. Real app, test DBs     | End-to-end flows against real MySQL / Postgres / SQLite            | You             | ~1 day     |
| 4. Real app, your data    | Your existing connections, tags and saved queries carry over       | You             | ~30 min    |

Do them in this order. A layer-1 failure makes everything after it unreliable, and layer 4 is the only one that touches your real data.

---

## Step 0: Safety first (do this once, before anything else)

The GPUI build and the Tauri build share the **same data folder** and the **same OS keyring entries**. Two things follow from that:

- Anything you change in one app (delete a connection, a tag, a saved query) also changes in the other.
- Deleting a connection also removes its password from the keyring.

1. Close both apps completely.
2. Back up the data folder:

    ```bash
    cp -a ~/.local/share/com.dbplus.sqlmanager ~/Backups/dbplus-data-before-gpui-test-$(date +%F)
    ```

3. To restore later: close both apps, then

    ```bash
    rm -rf ~/.local/share/com.dbplus.sqlmanager
    cp -a ~/Backups/dbplus-data-before-gpui-test-<date> ~/.local/share/com.dbplus.sqlmanager
    ```

4. Rules for the whole test run:
    - Run destructive tests (drop, truncate, delete rows, delete database, delete connection) **only** on the test databases from Step 2 and on connections you created for testing.
    - Never point "Apply changes" at a production database while testing.
    - The demo windows (layer 2) use a temporary folder and an in-memory keyring, so nothing you do in them can harm your data.

---

## Step 1: Automated gates (layer 1)

Run these from the repo root. The shared target dir keeps the build cache off the mounted drive.

```bash
export CARGO_TARGET_DIR=$HOME/.cache/databaseui-spike-target

cd crates/dbplus-core
cargo fmt --check && cargo clippy --release --all-targets -- -D warnings && cargo test --release

cd ../dbplus-app
cargo fmt --check && cargo clippy --release --all-targets -- -D warnings && cargo test --release
```

**Pass:** every command finishes, the `test result:` lines all say `0 failed`, and clippy prints no warnings.
**Fail:** send me the first error block.

What these tests cover:

- **`dbplus-core`:** SQL building per dialect, filters, DDL, query policy (read-only, risky queries), app-store migrations, keyring handling (mock keyring), SSH and URL parsing, catalog listing, and CRUD on SQLite.
- **`dbplus-app/tests/*.rs`:** headless UI flows. Examples: `changelog_flow` (queue, confirm, discard, preview tabs), `table_edit`, `table_view`, `query_view`, `welcome`, `connection_editor`, `vault`, `credential_prompt`, `close_confirm`, `dialog_keys`, `menus`, `preferences`, `zoom`, `toast_lifecycle`.

What they **cannot** cover:

- How things look: colours, spacing, fonts, animations.
- Real MSSQL or Oracle servers (MySQL and Postgres are covered by the opt-in live suites below).
- Window-manager behaviour.
- Your real data.

Layers 2–4 exist to cover those gaps.

### Live MySQL / MariaDB and Postgres suites (opt-in)

`crates/dbplus-app/tests/live_mysql.rs` drives the real GPUI views against a running server. It skips itself unless you set `DBPLUS_TEST_MYSQL`:

```bash
cd crates/dbplus-app
DBPLUS_TEST_MYSQL=root:root@127.0.0.1:3306 cargo test --release --test live_mysql -- --test-threads=1 --nocapture

# Postgres in a throw-away container (podman or docker):
podman run -d --name dbplus-test-pg -e POSTGRES_PASSWORD=dbplus_test -p 127.0.0.1:55432:5432 docker.io/library/postgres:16
DBPLUS_TEST_POSTGRES=postgres:dbplus_test@127.0.0.1:55432 \
DBPLUS_TEST_PSQL="podman exec -i dbplus-test-pg psql -U postgres -h 127.0.0.1" \
  cargo test --release --test live_postgres -- --test-threads=1 --nocapture
```

`DBPLUS_TEST_PSQL` is only needed when `psql` is not installed on the host.

- **Isolation:** each test creates its own `dbplus_test_<name>_<pid>` database and drops it, along with any `dbplus_test_<name>_<pid>_*` copies it made, even when it fails. No other database is touched.
- **No real app data:** the app store goes in a temporary folder, and the login is handed to the session in memory, so neither your app store nor your OS keyring is touched.
- **Requirement:** the `mariadb` / `mysql` client (or `psql`) must be on `PATH`. The tests use it to seed data and to check results independently of the app.
- **Coverage:**
  - browsing: paging, sorting, filters, an empty table;
  - a wrong password and an unreachable port;
  - batch edit, insert and delete with quotes, backslashes and Unicode;
  - the foreign-key error summary and the MySQL retry (on Postgres, all-or-nothing per table);
  - the change log turned off;
  - read-only connections, both in the app and on the server;
  - adding and dropping columns through the typed confirmation;
  - the table designer;
  - duplicating, truncating and dropping tables;
  - the database manager: create, duplicate, schema export (then re-imported), and delete with the typed name;
  - the SQL editor: multiple result sets, syntax errors, the risky-query cancel and confirm, and the query timeout (including that the statement is stopped on the server);
  - whole-table CSV, JSON and SQL export of 12,000 rows, with the SQL export loaded back and checked against the original by checksum (Postgres adds JSONB, UUID, arrays, BYTEA and TIMESTAMPTZ);
  - on Postgres, a read-only profile cannot be switched to writing with `set_config`;
  - auto refresh.

---

## Step 2: Set up test databases (once)

You need throw-away servers. Docker or Podman both work; swap `docker` for `podman` if you prefer.

### MySQL 8

```bash
docker run -d --name dbplus-test-mysql -p 33060:3306 \
  -e MYSQL_ROOT_PASSWORD=testpass -e MYSQL_DATABASE=shop mysql:8
```

### PostgreSQL 16

```bash
docker run -d --name dbplus-test-pg -p 54320:5432 \
  -e POSTGRES_PASSWORD=testpass -e POSTGRES_DB=shop postgres:16
```

Wait about 20 s for them to start. Then load the seed data below into each one. It is the same schema everywhere: `users`, `orders` (foreign key to `users`), `products` (with NULLs, JSON and a long text column) and `events` (10 000 rows, for paging and performance).

### MySQL seed

```bash
docker exec -i dbplus-test-mysql mysql -uroot -ptestpass shop <<'SQL'
CREATE TABLE users (id INT AUTO_INCREMENT PRIMARY KEY, name VARCHAR(100) NOT NULL,
  email VARCHAR(200) UNIQUE, password_hash VARCHAR(200), created_at DATETIME DEFAULT CURRENT_TIMESTAMP);
CREATE TABLE products (id INT AUTO_INCREMENT PRIMARY KEY, name VARCHAR(100), price DECIMAL(10,2),
  meta JSON NULL, notes TEXT NULL);
CREATE TABLE orders (id INT AUTO_INCREMENT PRIMARY KEY, user_id INT NOT NULL, product_id INT,
  qty INT DEFAULT 1, FOREIGN KEY (user_id) REFERENCES users(id), FOREIGN KEY (product_id) REFERENCES products(id));
CREATE TABLE events (id INT AUTO_INCREMENT PRIMARY KEY, user_id INT, kind VARCHAR(20), created_at DATETIME);
INSERT INTO users (name,email,password_hash) VALUES ('Ada','ada@example.com','x1'),('Linus','linus@example.com','x2'),
  ('Grace','grace@example.com','x3'),('Ken',NULL,NULL),('Margaret','margaret@example.com','x5');
INSERT INTO products (name,price,meta,notes) VALUES ('Keyboard',49.90,'{"color":"black"}',NULL),
  ('Mouse',19.50,NULL,'Wireless'),('Monitor',199.00,'{"size":27}',REPEAT('long text ',200));
INSERT INTO orders (user_id,product_id,qty) VALUES (1,1,1),(1,2,2),(2,3,1),(3,1,5),(5,2,1);
SET SESSION cte_max_recursion_depth = 20000;
INSERT INTO events (user_id,kind,created_at)
  WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM seq WHERE n < 10000)
  SELECT 1 + n % 5, ELT(1 + n % 3,'login','view','buy'), NOW() - INTERVAL n MINUTE FROM seq;
SQL
```

### Postgres seed

```bash
docker exec -i dbplus-test-pg psql -U postgres shop <<'SQL'
CREATE TABLE users (id SERIAL PRIMARY KEY, name VARCHAR(100) NOT NULL, email VARCHAR(200) UNIQUE,
  password_hash VARCHAR(200), created_at TIMESTAMP DEFAULT now());
CREATE TABLE products (id SERIAL PRIMARY KEY, name VARCHAR(100), price NUMERIC(10,2), meta JSONB, notes TEXT);
CREATE TABLE orders (id SERIAL PRIMARY KEY, user_id INT NOT NULL REFERENCES users(id),
  product_id INT REFERENCES products(id), qty INT DEFAULT 1);
CREATE TABLE events (id SERIAL PRIMARY KEY, user_id INT, kind VARCHAR(20), created_at TIMESTAMP);
INSERT INTO users (name,email,password_hash) VALUES ('Ada','ada@example.com','x1'),('Linus','linus@example.com','x2'),
  ('Grace','grace@example.com','x3'),('Ken',NULL,NULL),('Margaret','margaret@example.com','x5');
INSERT INTO products (name,price,meta,notes) VALUES ('Keyboard',49.90,'{"color":"black"}',NULL),
  ('Mouse',19.50,NULL,'Wireless'),('Monitor',199.00,'{"size":27}',repeat('long text ',200));
INSERT INTO orders (user_id,product_id,qty) VALUES (1,1,1),(1,2,2),(2,3,1),(3,1,5),(5,2,1);
INSERT INTO events (user_id,kind,created_at)
  SELECT 1 + n % 5, (ARRAY['login','view','buy'])[1 + n % 3], now() - n * interval '1 minute'
  FROM generate_series(1,10000) n;
CREATE TABLE empty_table (id INT, label TEXT);
SQL
```

### SQLite

The workspace demo creates a SQLite file with `users`, `orders` and `products` in `/tmp/dbplus-ws-demo-<pid>/shop.sqlite`. It is deleted on the next demo run, so copy it somewhere stable while the demo is open:

```bash
cp /tmp/dbplus-ws-demo-*/shop.sqlite ~/dbplus-test-shop.sqlite
```

### Reset between runs

```bash
docker rm -f dbplus-test-mysql dbplus-test-pg   # then re-run the docker run + seed commands
```

### Connections to create (in both apps, for comparing)

| Name               | Engine     | Host / file                  | Port  | User     | Password   | Extra                      | Used for                          |
| ------------------ | ---------- | ---------------------------- | ----- | -------- | ---------- | -------------------------- | --------------------------------- |
| `T MySQL`          | MySQL      | 127.0.0.1                    | 33060 | root     | testpass   | Environment: development   | Normal editing, FK retry          |
| `T PG`             | PostgreSQL | 127.0.0.1                    | 54320 | postgres | testpass   | Environment: staging       | Normal editing, schema edit       |
| `T PG prod`        | PostgreSQL | 127.0.0.1                    | 54320 | postgres | testpass   | Environment: **production**| Typed-name confirm on connect     |
| `T PG readonly`    | PostgreSQL | 127.0.0.1                    | 54320 | postgres | testpass   | **Read-only** on           | Writes are blocked                |
| `T PG nopass`      | PostgreSQL | 127.0.0.1                    | 54320 | postgres | *(don't save)* |                        | Credential prompt window          |
| `T Broken`         | PostgreSQL | 127.0.0.1                    | 1     | postgres | x          |                            | Error banner / error window       |
| `T SQLite`         | SQLite     | `~/dbplus-test-shop.sqlite`  |       |          |            |                            | File DB, no server                |

MSSQL and Oracle have writes disabled in both builds. If you have servers for them, a read-only browse and query check is enough.

---

## Step 3: Running the two apps side by side

Keep both windows open next to each other, at the **same theme and same zoom**.

| App                       | Command                                                                     |
| ------------------------- | --------------------------------------------------------------------------- |
| Old (Tauri, reference)    | `bun run "tauri dev"` (repo root)                                           |
| New (GPUI, real app)      | `cd crates/dbplus-app && cargo run --release`                               |
| New (GPUI, demo windows)  | see the commands in each session below and in `TEST_CHECKLIST.md` §0       |

Because both apps use the same data folder, a connection you create in one appears in the other after a restart. That's useful: create the Step 2 connections once, in the old app, and the new app sees them too.

It is safer **not** to have both apps write at the same time. Change things in one app, close it, then check in the other.

---

## Step 4: Test sessions (layers 2 and 3)

Work through one session at a time. Each session lists the IDs it covers, the steps, and what a pass looks like. Tick the boxes in `TEST_CHECKLIST.md` as you go.

### Session A: shell, dialogs, toasts (no database needed)

```bash
cd crates/dbplus-app
for d in alert confirm danger typed queue toast; do DEMO=$d cargo run --release --example shell_demo; done
cargo run --release --example theme_demo
```

- [ ] Each dialog opens with a backdrop fade and the card rising in.
    - Escape cancels and Enter confirms.
    - The danger dialog's button is red.
    - The typed confirm stays disabled until the exact text is typed.
- [ ] `queue`: several dialogs show one after another, never stacked.
- [ ] `toast`: the toast slides in and is gone after about 3 s. A file toast says "Click to open folder" and opens it.
- [ ] Theme demo: every theme looks like the same theme in the old app (compare 3 light and 3 dark).
- [ ] Turn on reduced motion in your OS settings and re-run one dialog. The animation is gone.

### Session B: welcome screen and connecting

```bash
DEMO=empty cargo run --release --example welcome_demo
DEMO=full  cargo run --release --example welcome_demo
```

Then use the real app (`cargo run --release`) with the Step 2 connections.

- [ ] Empty state shows the "Works with" strip. Full state shows the list, filter, row menu and header menu.
- [ ] Filter by name and by tag, then press Enter. The first match connects.
- [ ] Row menu → Edit opens the editor. Row menu → Delete asks for confirmation; try it on a test connection only.
- [ ] Export profiles writes a file with **no passwords** in it (open the file and check). Importing it back works.
- [ ] `T PG prod` asks you to type the connection name before connecting. Cancel does nothing.
- [ ] `T PG nopass` opens the credential prompt.
    - The wrong password shows an error.
    - The right password opens the workspace.
- [ ] `T Broken` shows the error banner or window with a readable message.
- [ ] Clicking Connect twice fast opens **one** workspace.
- [ ] The loader appears only if connecting takes longer than ~120 ms. The bands pulse.

### Session C: connection editor and vault

```bash
for d in new edit sqlite ssh; do DEMO=$d cargo run --release --example editor_demo; done
for d in list form; do DEMO=$d cargo run --release --example vault_demo; done
DEMO=prompt cargo run --release --example aux_demo
DEMO=error  cargo run --release --example aux_demo
```

- [ ] Every engine shows the same fields as the old app. Pasting a URL (`postgres://user:pw@host:5432/db`) fills the fields.
- [ ] Test Connection against `T PG` succeeds and against port 1 fails.
- [ ] Each of these saves and reloads the same way:
    - SSH tunnel fields;
    - TLS;
    - tags;
    - environment;
    - read-only;
    - timeouts.
- [ ] Saving twice fast creates **one** connection.
- [ ] Vault: add, edit and delete a credential, an SSH key and a TLS cert. Secrets are never shown in plain text.
- [ ] The error window stays on top of other windows. The credential prompt does not.

### Session D: browsing (real app, `T PG` and `T MySQL`)

- [ ] Navbar: every button matches the old app.
    - The DB+ menu, search, sidebar toggle, SQL, +, status, Changes, Logs, Schema and Edit pane are all there.
    - Hover and pressed states match.
- [ ] Sidebar:
    - the table list is sorted and system tables are hidden;
    - the database switcher works;
    - search and tags work;
    - drag to reorder works;
    - the open and close animation plays.
- [ ] Tabs:
    - a single click opens a preview tab and the next click replaces it;
    - editing a cell or ticking a row pins it;
    - you can close tabs and drag them to reorder;
    - reconnecting restores the tabs.
- [ ] `events` table (10 000 rows):
    - paging, the page-size menu and sort by header all work;
    - Refresh spins;
    - scrolling is smooth.
- [ ] `empty_table`: shows its column headers with no rows, and does not error.
- [ ] Grid:
    - arrow keys move between cells;
    - Shift-click selects a range;
    - copy and paste work;
    - NULL shows the same way as in the old app;
    - copying `password_hash` is masked.
- [ ] Ctrl + / Ctrl − / Ctrl 0 zoom the whole UI.

### Session E: SQL editor and results

- [ ] Ctrl+Enter runs the statement under the cursor and Shift+Ctrl+Enter runs all of them.
    - The current statement is tinted and has a gutter bar.
- [ ] Shift+Alt+F formats the SQL.
- [ ] Completion suggests tables, columns of `users`, keywords and functions, in the same order as the old app.
- [ ] `SELECT * FROM events;` shows the row-budget chip.
- [ ] `SELECT 1; SELECT 2;` gives two result sets.
- [ ] `DELETE FROM events;` asks for a typed confirmation first (risky query). Cancel it.
- [ ] A long query (`SELECT pg_sleep(10);` on Postgres) can be cancelled.
- [ ] A syntax error shows the error the same way as the old app.
- [ ] Saved queries:
    - save a new query and update it;
    - the Run button appears on hover;
    - delete works;
    - saved queries still appear after a restart.
- [ ] Find and replace, folding and the right-click menu all work.
- [ ] Known not built (skip these): ED-06, ED-08, ED-09, ED-10, ED-11, ED-14, ED-16, ED-17.

### Session F: editing workflow (`T PG` and `T MySQL`, the most important session)

- [ ] Edit a cell: the cell turns orange and the Changes button shows its count with the **rotating amber border**.
- [ ] Add a row (green) and delete a row (red).
- [ ] Changelog panel:
    - visual and SQL views;
    - per-entry undo;
    - Discard;
    - Confirm (N) applies everything and the grid refreshes;
    - Escape closes the panel.
- [ ] Insert an order with `user_id = 999`. It fails, and the error summary names the row.
- [ ] On MySQL, delete user `1` (it has orders) and confirm. The foreign-key retry dialog appears and behaves like the old app.
- [ ] Preferences: turn the change log **off**.
    - Edits now apply immediately, after the confirm.
    - Edit pane → Update writes **once**, not once per keystroke. Check the Logs tab.
- [ ] Edit pane: form and JSON modes, add and remove a row, submit. It never shows at the same time as the changelog.
- [ ] `T PG readonly`: any edit is blocked with the explanatory toast.
- [ ] With changes pending, close the window. The close confirm appears.

### Session G: schema and database management (test DBs only)

- [ ] New table designer:
    - engine types and defaults;
    - auto-increment rules;
    - a foreign key to `users`;
    - Create Table works.
- [ ] Edit schema on `products`:
    - add a column (green) and drop one (red, then Recover, then drop again);
    - Save shows `+C` / `−C` in the changelog and asks for a typed confirmation;
    - after applying, the column change is really in the database (check with `\d products` in `psql`).
- [ ] Invalid type name in the designer: an error is shown and nothing is sent.
- [ ] Duplicate `users`, first with Only Schema and then with Everything. Truncate the copy, then drop it; its tabs close.
- [ ] Database manager:
    - create, export, import, duplicate and delete (typed name) a database called `scratch`;
    - system databases are protected.
- [ ] Filter builder:
    - nested ALL/ANY groups and each operator;
    - the badge shows the active count;
    - the filter is remembered per table after a restart.
- [ ] Schema diagram:
    - cards and relationship lines;
    - pan, zoom, drag and click to focus;
    - the minimap;
    - Save Image writes a PNG to `~/Pictures/SQL-UI`.
    - Known differences: the layout algorithm, hover fades, and no processing window.

### Session H: logs, preferences and export

- [ ] Logs tab:
    - queries from earlier sessions are listed;
    - Hide Success, paging and Refresh work;
    - Clear asks first;
    - export as CSV and JSON works.
- [ ] Preferences:
    - the theme grid and the light/dark switch apply live;
    - the zoom slider, +/− and presets work;
    - the preview updates;
    - the save directory can be browsed;
    - the change-log switch asks for confirmation.
- [ ] Export a table:
    - the file lands in the chosen directory (or `~/Documents/SQL-UI`);
    - the file name has no odd characters;
    - the toast opens the folder.
- [ ] Open the exported CSV in a spreadsheet: quotes, commas and NULLs round-trip.

### Session I: visual and motion pass

Compare the two apps side by side for each item:

- [ ] At least three light and three dark themes. Look at:
    - backgrounds;
    - borders;
    - selection and focus rings;
    - scrollbars.
- [ ] Zoom at 50 %, 100 % and 200 %: nothing overlaps or gets cut off.
- [ ] Hover, pressed and focus states on buttons, tabs, sidebar items and inputs (TR-01…14).
- [ ] Animations (AN-xx):
    - dialog;
    - toast;
    - sidebar;
    - results pane;
    - changes border;
    - loader;
    - theme card hover.
- [ ] Fonts: if Inter or JetBrains Mono is not installed, text will differ. That's an open question (TOK-05).

---

## Step 5: Your real data (layer 4)

Do this only after Step 0's backup exists.

1. Start the GPUI app with `cd crates/dbplus-app && cargo run --release`.
2. Check that everything from the old app is there:
    - connections;
    - tags and their colours;
    - saved queries and functions;
    - filters;
    - preferences (theme, zoom, save directory).
3. Connect to two or three of your everyday connections **read-only in your head**: browse and run SELECTs, but do not apply changes.
4. Close it and start the old app. Check that nothing went missing or changed there either.
5. If anything is wrong, restore the backup (Step 0) and send me the details.

---

## Step 6: Other platforms (S-06)

Only Fedora Wayland has been run so far.

- **Same machine:** test an X11 session if you can.
- **Windows and macOS:** build with `cargo build --release` in `crates/dbplus-app`, then repeat Sessions B, D, F and I (quick versions). Look in particular at:
    - window controls;
    - shortcuts (Cmd instead of Ctrl on macOS);
    - the keyring prompt;
    - file dialogs.

---

## Step 7: Reporting problems

For each failure send:

```
ID:        (e.g. F / AN-11, or the checklist line)
Connection: T PG / T MySQL / demo / your real one
Steps:     1. … 2. … 3. …
Old app:   what it does
GPUI:      what it does
Screenshot: (both apps, if visual)
```

I fix only what you report and keep everything else stable until you finish.

---

## When are we ready for Phase 9?

All of these must be true:

- [ ] Step 1 gates pass on the final commit.
- [ ] Sessions A–I are ticked, or every unticked item is on an agreed "known difference / later" list.
- [ ] Step 5: your real data loads correctly in the GPUI app.
- [ ] Step 6: at least the platforms you plan to ship on have been run once.
- [ ] You've confirmed which tracker rows move to `Done`.
- [ ] The open questions are answered: font bundling, main window title, C-10 `$$` splitting, S-06, ED-06/09/10/11.

When all of this is true, Phase 9 can start. Until then, `src/` and `src-tauri/` stay untouched.
