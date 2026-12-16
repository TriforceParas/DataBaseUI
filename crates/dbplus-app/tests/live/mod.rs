//! Shared harness for the opt-in live-server suites (`live_mysql.rs`, `live_postgres.rs`).
//!
//! Each test works in its own `dbplus_test_*` database, created and dropped by the test, and
//! checks results with the server's command-line client, independently of the app. The app store
//! lives in a temporary folder and the login is handed over in memory, so neither the real app
//! data nor the OS keyring is touched.
#![allow(dead_code)]

use std::cell::RefCell;
use std::rc::Rc;

use dbplus_app::dialogs::DialogHost;
use dbplus_app::services::Services;
use dbplus_app::shell::WindowRoot;
use dbplus_app::startup::boot_in;
use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_app::workspace::{WorkspaceSession, WorkspaceWindow};
use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Engine {
    Mysql,
    Postgres,
}

impl Engine {
    fn env(self) -> &'static str {
        match self {
            Engine::Mysql => "DBPLUS_TEST_MYSQL",
            Engine::Postgres => "DBPLUS_TEST_POSTGRES",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Engine::Mysql => "mysql",
            Engine::Postgres => "postgres",
        }
    }
}

// ----- server access -----

pub struct Target {
    pub engine: Engine,
    pub user: String,
    pub password: String,
    pub host: String,
    pub port: u16,
}

/// The server named by the engine's variable (`user:password@host:port`), if it is set.
pub fn target(engine: Engine) -> Option<Target> {
    let raw = std::env::var(engine.env()).ok()?;
    let (auth, addr) = raw.rsplit_once('@')?;
    let (user, password) = auth.split_once(':')?;
    let (host, port) = addr.rsplit_once(':')?;
    Some(Target {
        engine,
        user: user.into(),
        password: password.into(),
        host: host.into(),
        port: port.parse().ok()?,
    })
}

/// The server for this suite, or returns from the test (skipped) when its variable is unset.
#[macro_export]
macro_rules! require_server {
    ($engine:expr) => {
        match live::target($engine) {
            Some(t) => t,
            None => {
                eprintln!("skipped: set the server variable (user:password@host:port) to run");
                return;
            }
        }
    };
}

fn mysql_client() -> &'static str {
    if std::process::Command::new("mariadb")
        .arg("--version")
        .output()
        .is_ok()
    {
        "mariadb"
    } else {
        "mysql"
    }
}

/// `psql` and its connection flags. `DBPLUS_TEST_PSQL` replaces the whole prefix, for example
/// `podman exec -i my-pg psql -U postgres -h 127.0.0.1` when psql is only in the container.
fn psql(t: &Target) -> std::process::Command {
    match std::env::var("DBPLUS_TEST_PSQL") {
        Ok(prefix) => {
            let mut parts = prefix.split_whitespace();
            let mut cmd = std::process::Command::new(parts.next().expect("a command"));
            cmd.args(parts);
            cmd
        }
        Err(_) => {
            let mut cmd = std::process::Command::new("psql");
            cmd.env("PGPASSWORD", &t.password).args([
                "-h",
                &t.host,
                "-p",
                &t.port.to_string(),
                "-U",
                &t.user,
            ]);
            cmd
        }
    }
}

/// Runs SQL with the command-line client and returns the tab-separated rows.
pub fn sql(t: &Target, db: Option<&str>, statements: &str) -> String {
    try_sql(t, db, statements).unwrap_or_else(|e| panic!("SQL failed: {statements}\n{e}"))
}

pub fn try_sql(t: &Target, db: Option<&str>, statements: &str) -> Result<String, String> {
    use std::io::Write as _;
    let mut cmd = match t.engine {
        Engine::Mysql => {
            let mut cmd = std::process::Command::new(mysql_client());
            cmd.env("MYSQL_PWD", &t.password)
                .args(["-h", &t.host, "-P", &t.port.to_string(), "-u", &t.user])
                .args(["-N", "-B"]);
            if let Some(db) = db {
                cmd.arg(db);
            }
            cmd
        }
        Engine::Postgres => {
            let mut cmd = psql(t);
            cmd.args(["-X", "-q", "-A", "-t", "-F", "\t", "-v", "ON_ERROR_STOP=1"])
                .args(["-d", db.unwrap_or("postgres"), "-f", "-"]);
            cmd
        }
    };
    let mut child = cmd
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("run the SQL client");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(statements.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim_end().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).to_string())
    }
}

/// A scratch database with `users` (5 rows), `orders` (3 rows, FK to users) and `empty_table`,
/// dropped (with any `<name>_*` siblings the test made) when it goes away.
pub struct TestDb<'a> {
    pub t: &'a Target,
    pub name: String,
}

impl<'a> TestDb<'a> {
    pub fn new(t: &'a Target, tag: &str) -> Self {
        let name = format!("dbplus_test_{tag}_{}", std::process::id());
        let db = Self { t, name };
        db.drop_all();
        match t.engine {
            Engine::Mysql => {
                sql(t, None, &format!("CREATE DATABASE `{}`", db.name));
                db.q("CREATE TABLE users (id INT AUTO_INCREMENT PRIMARY KEY, name VARCHAR(100) NOT NULL,
                       email VARCHAR(200) NULL, password_hash VARCHAR(100) NULL);
                     CREATE TABLE orders (id INT AUTO_INCREMENT PRIMARY KEY, user_id INT NOT NULL,
                       total DECIMAL(10,2), FOREIGN KEY (user_id) REFERENCES users(id));
                     CREATE TABLE empty_table (id INT, label TEXT);");
            }
            Engine::Postgres => {
                sql(t, None, &format!("CREATE DATABASE \"{}\"", db.name));
                db.q(
                    "CREATE TABLE users (id SERIAL PRIMARY KEY, name VARCHAR(100) NOT NULL,
                       email VARCHAR(200) NULL, password_hash VARCHAR(100) NULL);
                     CREATE TABLE orders (id SERIAL PRIMARY KEY, user_id INT NOT NULL
                       REFERENCES users(id), total NUMERIC(10,2));
                     CREATE TABLE empty_table (id INT, label TEXT);",
                );
            }
        }
        db.q("INSERT INTO users (name, email, password_hash) VALUES
               ('user001','u1@x.test','h1'),('user002','u2@x.test','h2'),('user003',NULL,NULL),
               ('user004','u4@x.test','h4'),('user005','u5@x.test','h5');
             INSERT INTO orders (user_id, total) VALUES (1, 19.99), (1, 5.50), (2, 120.00);");
        db
    }

    pub fn q(&self, statements: &str) -> String {
        sql(self.t, Some(&self.name), statements)
    }

    /// The test database and every `<name>_*` database made from it.
    fn drop_all(&self) {
        let like = format!("{}%", self.name.replace('_', "\\_"));
        let (list, drop): (String, fn(&str) -> String) = match self.t.engine {
            Engine::Mysql => (
                format!("SELECT schema_name FROM information_schema.schemata WHERE schema_name LIKE '{like}'"),
                |db| format!("DROP DATABASE IF EXISTS `{db}`"),
            ),
            Engine::Postgres => (
                format!("SELECT datname FROM pg_database WHERE datname LIKE '{like}'"),
                |db| format!("DROP DATABASE IF EXISTS \"{db}\" WITH (FORCE)"),
            ),
        };
        let Ok(found) = try_sql(self.t, None, &list) else {
            return;
        };
        for db in found.lines().filter(|l| !l.is_empty()) {
            let _ = try_sql(self.t, None, &drop(db));
        }
    }
}

impl Drop for TestDb<'_> {
    fn drop(&mut self) {
        self.drop_all();
    }
}

// ----- app setup -----

/// The test's app store and export folder, removed even when the test fails.
pub struct Scratch(std::path::PathBuf);

impl std::ops::Deref for Scratch {
    type Target = std::path::Path;
    fn deref(&self) -> &std::path::Path {
        &self.0
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub struct Options {
    pub read_only: bool,
    pub port: Option<u16>,
    pub password: Option<&'static str>,
    pub row_limit: i32,
    pub query_timeout: i32,
    pub change_log: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            read_only: false,
            port: None,
            password: None,
            row_limit: 1000,
            query_timeout: 30,
            change_log: true,
        }
    }
}

/// A throw-away app store with one connection to `db`; the login is handed to the session
/// the way the credential prompt does, so the OS keyring is never touched.
pub fn setup(
    cx: &mut TestAppContext,
    t: &Target,
    db: &str,
    tag: &str,
    o: Options,
) -> (Entity<WorkspaceSession>, Scratch) {
    sqlx::any::install_default_drivers();
    cx.executor().allow_parking();
    let dir = std::env::temp_dir().join(format!(
        "dbplus-live-{}-{}-{tag}",
        t.engine.id(),
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // Removes the folder even if the rest of the setup panics.
    let scratch = Scratch(dir.clone());
    let booted = boot_in(&dir.join("store"), None).expect("boot");
    let state = booted.backend.state().clone();
    let (host, port, database, read_only) = (
        t.host.clone(),
        o.port.unwrap_or(t.port) as i32,
        db.to_string(),
        o.read_only,
    );
    let (row_limit, timeout) = (o.row_limit, o.query_timeout);
    let id = booted.backend.block_on(async move {
        dbplus_core::ops::connection::save_connection(
            &state,
            format!("Live {database}"),
            t.engine.id().into(),
            host,
            port,
            Some(database),
            None,
            Some(
                match t.engine {
                    Engine::Mysql => "disabled",
                    Engine::Postgres => "disable",
                }
                .into(),
            ),
            None,
            false,
            None,
            None,
            None,
            None,
            None,
            "key".into(),
            "development".into(),
            read_only,
            5,
            timeout,
            row_limit,
            10_485_760,
            300,
            10,
            None,
        )
        .await
        .expect("save connection")
    });
    let connection = booted
        .backend
        .block_on({
            let state = booted.backend.state().clone();
            async move { dbplus_core::ops::connection::connection_by_id(&state, id).await }
        })
        .expect("load");
    booted.backend.state().store_manual_credentials(
        "k".into(),
        t.user.clone(),
        o.password.unwrap_or(&t.password).to_string(),
    );
    let exports = dir.join("exports");
    cx.update(|cx| {
        gpui_kit::init(cx);
        let mut services = Services::new(booted);
        services.prefs.enable_change_log = o.change_log;
        services.prefs.default_export_path = exports.to_string_lossy().to_string();
        cx.set_global(services);
        gpui_theme::apply(resolve("midnight-blue"), cx);
    });
    let session = cx.new(|_| WorkspaceSession::new(connection, "k".into()));
    (session, scratch)
}

pub async fn wait_until(
    cx: &mut TestAppContext,
    line: u32,
    mut done: impl FnMut(&mut TestAppContext) -> bool,
) {
    let started = std::time::Instant::now();
    while started.elapsed() < std::time::Duration::from_secs(30) {
        // GPUI timers (debounces, the health check) run on the test's simulated clock.
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(10));
        cx.run_until_parked();
        if done(cx) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("timed out waiting at line {line}");
}

pub async fn connect(cx: &mut TestAppContext, session: &Entity<WorkspaceSession>) {
    session.update(cx, |s, cx| s.start(None, cx));
    let s = session.clone();
    wait_until(cx, line!(), move |cx| {
        s.read_with(cx, |s, _| s.session_id().is_some() || s.error().is_some())
    })
    .await;
    if let Some(error) = session.read_with(cx, |s, _| s.error().map(str::to_string)) {
        panic!("could not connect: {error}");
    }
}

/// A workspace window with the real dialog / toast hosts on top, as the app opens it.
pub fn workspace_window<'a>(
    cx: &'a mut TestAppContext,
    session: &Entity<WorkspaceSession>,
) -> (Entity<WorkspaceWindow>, &'a mut VisualTestContext) {
    let slot: Rc<RefCell<Option<Entity<WorkspaceWindow>>>> = Rc::default();
    let s = slot.clone();
    let session = session.clone();
    let (_root, vcx) = cx.add_window_view(move |window, cx| {
        let ws = cx.new(|cx| WorkspaceWindow::new(session, window, cx));
        s.replace(Some(ws.clone()));
        WindowRoot::new(ws, window, cx)
    });
    let ws = slot.borrow().clone().unwrap();
    (ws, vcx)
}

pub async fn open_table(
    cx: &mut VisualTestContext,
    ws: &Entity<WorkspaceWindow>,
    table: &str,
) -> (String, Entity<dbplus_app::workspace::TableView>) {
    ws.update(cx, |w, cx| w.open_table(table, cx));
    cx.run_until_parked();
    let tab = ws.read_with(cx, |w, _| w.tabs().active_id().unwrap().to_string());
    let (w, t) = (ws.clone(), tab.clone());
    wait_until(cx, line!(), move |cx| {
        w.read_with(cx, |w, cx| {
            w.table_view(&t)
                .is_some_and(|v| !v.read(cx).is_loading() && v.read(cx).error().is_none())
        })
    })
    .await;
    let view = ws.read_with(cx, |w, _| w.table_view(&tab).unwrap().clone());
    (tab, view)
}

pub fn dialogs(cx: &mut VisualTestContext) -> Entity<DialogHost> {
    cx.update(|window, cx| dbplus_app::ui::per_window::lookup::<DialogHost>(window, cx))
        .expect("the window has a dialog host")
}

/// Waits for a dialog and answers it (typing the phrase a typed confirmation asks for).
/// Returns its title.
pub async fn answer(cx: &mut VisualTestContext, confirm: bool) -> String {
    let host = dialogs(cx);
    let h = host.clone();
    wait_until(cx, line!(), move |cx| {
        h.read_with(cx, |h, _| h.showing().is_some())
    })
    .await;
    let (title, expected) = host.read_with(cx, |h, _| h.showing().unwrap());
    let typed = expected.unwrap_or_default();
    let settled =
        cx.update(|window, cx| host.update(cx, |h, cx| h.answer(confirm, &typed, window, cx)));
    assert!(settled, "dialog \"{title}\" was not settled");
    cx.run_until_parked();
    title
}

pub async fn manager_idle(
    cx: &mut VisualTestContext,
    manager: &Entity<dbplus_app::workspace::database_manager::DatabaseManager>,
) {
    let m = manager.clone();
    wait_until(cx, line!(), move |cx| m.read_with(cx, |m, _| !m.is_busy())).await;
}

pub async fn query_idle(
    cx: &mut VisualTestContext,
    view: &Entity<dbplus_app::workspace::query::QueryView>,
) {
    let v = view.clone();
    wait_until(cx, line!(), move |cx| {
        v.read_with(cx, |v, _| !v.output().loading)
    })
    .await;
}

pub fn no_dialog(cx: &mut VisualTestContext) -> bool {
    let host = dialogs(cx);
    host.read_with(cx, |h, _| h.showing().is_none())
}
