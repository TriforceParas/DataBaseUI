//! The database manager modal: create, import and export schemas, duplicate and delete databases,
//! with an operation log.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::select::{SelectOption, ThemedSelect};
use crate::services::Services;
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::ui::icon_names::AppIcon;
use crate::ui::spinner::spinner;
use crate::ui::{icon, r};
use dbplus_core::models::Connection;

pub const SYSTEM_DATABASES: [&str; 4] =
    ["sys", "information_schema", "mysql", "performance_schema"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Create,
    Import,
    Export,
    Duplicate,
    Delete,
}

impl Tab {
    pub const ALL: [(Tab, &'static str, AppIcon); 5] = [
        (Tab::Create, "Create", AppIcon::RiAddLine),
        (Tab::Import, "Import", AppIcon::RiUploadLine),
        (Tab::Export, "Export", AppIcon::RiDownloadLine),
        (Tab::Duplicate, "Duplicate", AppIcon::RiFileCopyLine),
        (Tab::Delete, "Delete", AppIcon::RiDeleteBinLine),
    ];
}

pub fn is_system(name: &str) -> bool {
    SYSTEM_DATABASES.contains(&name.to_lowercase().as_str())
}

pub fn user_databases(all: Vec<String>) -> Vec<String> {
    all.into_iter().filter(|d| !is_system(d)).collect()
}

/// The check both Create and Duplicate make on the new name.
pub fn name_error(name: &str) -> Option<&'static str> {
    is_system(name).then_some("Cannot create a database with a system database name")
}

/// Whether the typed name unlocks the Delete button.
pub fn can_delete(selected: &str, typed: &str) -> bool {
    !selected.is_empty() && typed == selected
}

/// A log line is coloured by its wording.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LogTone {
    Error,
    Success,
    Plain,
}

pub fn log_tone(line: &str) -> LogTone {
    if line.contains("Error") {
        LogTone::Error
    } else if line.contains("successfully") {
        LogTone::Success
    } else {
        LogTone::Plain
    }
}

pub enum ManagerEvent {
    Close,
    /// Something changed on the server: refresh the sidebar.
    Changed,
}

impl EventEmitter<ManagerEvent> for DatabaseManager {}

pub struct DatabaseManager {
    connection: Connection,
    tab: Tab,
    databases: Vec<String>,
    error: Option<String>,
    logs: Vec<String>,
    busy: bool,
    create_name: Entity<InputState>,
    duplicate_name: Entity<InputState>,
    confirm_name: Entity<InputState>,
    duplicate_source: Entity<ThemedSelect>,
    delete_target: Entity<ThemedSelect>,
    directory: String,
    clear_confirm: bool,
    clear_create: bool,
    clear_duplicate: bool,
    /// The database list being loaded; closing the manager cancels it.
    fetch_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl DatabaseManager {
    pub fn new(connection: Connection, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = |cx: &mut Context<Self>, window: &mut Window, placeholder: &'static str| {
            cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
        };
        let create_name = input(cx, window, "Enter database name...");
        let duplicate_name = input(cx, window, "New database name...");
        let confirm_name = input(cx, window, "Type database name to confirm...");
        let this = cx.weak_entity();
        let select = |cx: &mut Context<Self>, id: &'static str, delete: bool| {
            let this = this.clone();
            cx.new(|cx| {
                ThemedSelect::new(
                    id,
                    Vec::new(),
                    "",
                    move |_, _, cx| {
                        let _ = this.update(cx, |m, cx| {
                            if delete {
                                m.clear_confirm = true;
                            }
                            cx.notify();
                        });
                    },
                    cx,
                )
                // SQLite databases are file paths: keep the file name in view.
                .truncate_start()
            })
        };
        let duplicate_source = select(cx, "dbm-source", false);
        let delete_target = select(cx, "dbm-delete", true);
        let mut subscriptions = Vec::new();
        subscriptions.push(
            cx.subscribe(&create_name, |this, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.create(cx);
                }
            }),
        );
        for state in [&duplicate_name, &confirm_name] {
            subscriptions.push(cx.subscribe(state, |_, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }));
        }
        let mut manager = Self {
            connection,
            tab: Tab::Create,
            databases: Vec::new(),
            error: None,
            logs: Vec::new(),
            busy: false,
            create_name,
            duplicate_name,
            confirm_name,
            duplicate_source,
            delete_target,
            directory: String::new(),
            clear_confirm: false,
            clear_create: false,
            clear_duplicate: false,
            fetch_task: None,
            _subscriptions: subscriptions,
        };
        manager.fetch(cx);
        manager
    }

    pub fn tab(&self) -> Tab {
        self.tab
    }

    pub fn databases(&self) -> &[String] {
        &self.databases
    }

    pub fn logs(&self) -> &[String] {
        &self.logs
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn is_busy(&self) -> bool {
        self.busy
    }

    pub fn set_tab(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        self.error = None;
        cx.notify();
    }

    pub fn set_create_name(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let text = text.to_string();
        self.create_name
            .update(cx, |s, cx| s.set_value(text, window, cx));
    }

    /// Duplicate tab: the source database and the new name, as picked and typed.
    pub fn set_duplicate(
        &mut self,
        source: &str,
        name: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (source, name) = (source.to_string(), name.to_string());
        self.duplicate_source
            .update(cx, |s, cx| s.set_value(source, cx));
        self.duplicate_name
            .update(cx, |s, cx| s.set_value(name, window, cx));
    }

    /// Delete tab: the database picked and the name typed to confirm.
    pub fn set_delete(
        &mut self,
        target: &str,
        typed: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (target, typed) = (target.to_string(), typed.to_string());
        self.delete_target
            .update(cx, |s, cx| s.set_value(target, cx));
        self.confirm_name
            .update(cx, |s, cx| s.set_value(typed, window, cx));
    }

    pub fn set_directory(&mut self, path: String, cx: &mut Context<Self>) {
        self.directory = path;
        cx.notify();
    }

    fn log(&mut self, message: impl Into<String>) {
        let now = chrono::Local::now().format("%H:%M:%S");
        self.logs.push(format!("[{now}] {}", message.into()));
    }

    fn fetch(&mut self, cx: &mut Context<Self>) {
        let id = self.connection.id;
        let backend = cx.global::<Services>().backend.clone();
        let task = backend.call(move |s| async move {
            let connection = dbplus_core::ops::connection::open_session(&s, id, None).await?;
            dbplus_core::ops::db_ops::get_databases(&s, connection).await
        });
        self.fetch_task = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(all) => {
                        let list = user_databases(all);
                        let options: Vec<SelectOption> = list
                            .iter()
                            .map(|d| SelectOption::new(d.clone(), d.clone()))
                            .collect();
                        this.duplicate_source
                            .update(cx, |s, cx| s.set_options(options.clone(), cx));
                        this.delete_target
                            .update(cx, |s, cx| s.set_options(options, cx));
                        this.databases = list;
                    }
                    Err(e) => this.error = Some(format!("Failed to fetch databases: {e}")),
                }
                cx.notify();
            });
        }));
    }

    /// Runs one server operation: logs the start, then success or the error, and refreshes.
    fn run<F, Fut>(
        &mut self,
        start: String,
        success: String,
        failure: &'static str,
        work: F,
        cx: &mut Context<Self>,
    ) where
        F: FnOnce(std::sync::Arc<dbplus_core::db::AppState>, dbplus_core::db::SessionId) -> Fut
            + Send
            + 'static,
        Fut: std::future::Future<Output = dbplus_core::CoreResult<String>> + Send + 'static,
    {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        self.log(start);
        let id = self.connection.id;
        let backend = cx.global::<Services>().backend.clone();
        let task = backend.call(move |s| async move {
            let connection = dbplus_core::ops::connection::open_session(&s, id, None).await?;
            work(s, connection).await
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(message) => {
                        this.log(if message.is_empty() { success } else { message });
                        cx.emit(ManagerEvent::Changed);
                        this.fetch(cx);
                    }
                    Err(e) => {
                        this.error = Some(format!("{failure}: {e}"));
                        this.log(format!("Error: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn create(&mut self, cx: &mut Context<Self>) {
        let name = self.create_name.read(cx).value().trim().to_string();
        if name.is_empty() {
            return;
        }
        if let Some(message) = name_error(&name) {
            self.error = Some(message.into());
            cx.notify();
            return;
        }
        let target = name.clone();
        self.run(
            format!("Creating database \"{name}\"..."),
            format!("Database \"{name}\" created successfully!"),
            "Failed to create database",
            move |s, c| async move {
                dbplus_core::ops::db_ops::create_database(&s, c, target)
                    .await
                    .map(|_| String::new())
            },
            cx,
        );
        self.clear_create = true;
    }

    pub fn duplicate(&mut self, cx: &mut Context<Self>) {
        let source = self.duplicate_source.read(cx).value().to_string();
        let name = self.duplicate_name.read(cx).value().trim().to_string();
        if source.is_empty() || name.is_empty() {
            return;
        }
        if let Some(message) = name_error(&name) {
            self.error = Some(message.into());
            cx.notify();
            return;
        }
        let (a, b) = (source.clone(), name.clone());
        self.run(
            format!("Duplicating database \"{source}\" to \"{name}\"..."),
            "Database duplicated successfully!".into(),
            "Failed to duplicate database",
            move |s, c| async move {
                dbplus_core::ops::db_ops::duplicate_database(&s, c, a, b)
                    .await
                    .map(|_| String::new())
            },
            cx,
        );
        self.clear_duplicate = true;
    }

    pub fn delete(&mut self, cx: &mut Context<Self>) {
        let target = self.delete_target.read(cx).value().to_string();
        let typed = self.confirm_name.read(cx).value().to_string();
        if !can_delete(&target, &typed) {
            return;
        }
        let name = target.clone();
        self.run(
            format!("Deleting database \"{target}\"..."),
            format!("Database \"{target}\" deleted successfully!"),
            "Failed to delete database",
            move |s, c| async move {
                dbplus_core::ops::db_ops::delete_database(&s, c, name)
                    .await
                    .map(|_| String::new())
            },
            cx,
        );
        self.clear_confirm = true;
        self.delete_target.update(cx, |s, cx| s.set_value("", cx));
    }

    /// Import or export of the chosen directory; only files under it are touched.
    pub fn transfer(&mut self, cx: &mut Context<Self>) {
        let dir = self.directory.trim().to_string();
        if dir.is_empty() {
            return;
        }
        let export = self.tab == Tab::Export;
        let root = std::path::PathBuf::from(&dir);
        let start = if export {
            format!("Exporting schemas to \"{dir}\"...")
        } else {
            format!("Importing schemas from \"{dir}\"...")
        };
        self.run(
            start,
            String::new(),
            "Operation failed",
            move |s, c| async move {
                let allowed = move |p: &std::path::Path| p.starts_with(&root);
                if export {
                    dbplus_core::ops::db_ops::export_schema(&s, &allowed, c, dir).await
                } else {
                    dbplus_core::ops::db_ops::import_schema(&s, &allowed, c, dir).await
                }
            },
            cx,
        );
    }

    pub fn browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            if let Some(path) = paths.into_iter().next() {
                let _ = this.update(cx, |this, cx| {
                    this.set_directory(path.to_string_lossy().into_owned(), cx)
                });
            }
        })
        .detach();
    }
}

type Tokens = crate::theme::Tokens;

fn danger() -> Hsla {
    gpui_kit::rgb(0xdc2626).into()
}

fn section(t: &Tokens, title: &'static str, glyph: AppIcon, hint: &'static str, red: bool) -> Div {
    let tone = if red { danger() } else { hsla(t.text_primary) };
    v_flex()
        .p(r(16.0))
        .rounded(r(8.0))
        .border_1()
        .border_color(if red {
            danger().opacity(0.3)
        } else {
            hsla(t.border_color)
        })
        .bg(hsla(t.bg_secondary))
        .child(
            h_flex()
                .mb(r(12.0))
                .gap(r(8.0))
                .items_center()
                .text_size(r(14.4))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tone)
                .child(icon(glyph, 16.0, tone))
                .child(title),
        )
        .child(
            div()
                .mb(r(16.0))
                .text_size(r(13.6))
                .text_color(hsla(t.text_secondary))
                .child(hint),
        )
}

fn field(t: &Tokens, input: &Entity<InputState>, red: bool) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .px(r(12.0))
        .py(r(9.6))
        .rounded(r(6.0))
        .border_1()
        .border_color(if red {
            danger().opacity(0.3)
        } else {
            hsla(t.border_color)
        })
        .bg(hsla(t.bg_tertiary))
        .text_size(r(14.4))
        .child(Input::new(input).appearance(false).bordered(false))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Primary,
    Danger,
    Secondary,
}

fn button(
    t: &Tokens,
    busy: bool,
    id: &'static str,
    label: &'static str,
    glyph: AppIcon,
    kind: Kind,
    enabled: bool,
) -> Stateful<Div> {
    let (bg, fg) = match kind {
        Kind::Primary => (hsla(t.accent_primary), gpui_kit::white()),
        Kind::Danger => (danger(), gpui_kit::white()),
        Kind::Secondary => (hsla(t.bg_tertiary), hsla(t.text_primary)),
    };
    h_flex()
        .id(id)
        .gap(r(8.0))
        .items_center()
        .px(r(16.0))
        .py(r(9.6))
        .rounded(r(6.0))
        .when(kind == Kind::Secondary, |el| {
            el.border_1().border_color(hsla(t.border_color))
        })
        .bg(bg)
        .text_color(fg)
        .text_size(r(13.6))
        .font_weight(FontWeight::MEDIUM)
        .when(!enabled, |el| el.opacity(0.5))
        .when(enabled, |el| el.cursor_pointer())
        .child(if busy && kind != Kind::Secondary {
            spinner(14.0, None, fg).into_any_element()
        } else {
            icon(glyph, 14.0, fg).into_any_element()
        })
        .child(label)
}

impl DatabaseManager {
    fn directory_row(&self, t: &Tokens, label: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let shown = if self.directory.is_empty() {
            label.to_string()
        } else {
            self.directory.clone()
        };
        h_flex()
            .gap(r(8.0))
            .items_center()
            .child(
                div()
                    .id("dbm-dir")
                    .flex_1()
                    .min_w_0()
                    .px(r(12.0))
                    .py(r(9.6))
                    .rounded(r(6.0))
                    .border_1()
                    .border_color(hsla(t.border_color))
                    .bg(hsla(t.bg_tertiary))
                    .text_size(r(14.4))
                    .text_color(if self.directory.is_empty() {
                        hsla(t.text_muted)
                    } else {
                        hsla(t.text_primary)
                    })
                    .cursor_pointer()
                    .child(shown)
                    .on_click(cx.listener(|this, _, window, cx| this.browse(window, cx))),
            )
            .child(
                button(
                    t,
                    false,
                    "dbm-browse",
                    "Browse",
                    AppIcon::RiFolderOpenLine,
                    Kind::Secondary,
                    true,
                )
                .on_click(cx.listener(|this, _, window, cx| this.browse(window, cx))),
            )
            .into_any_element()
    }

    fn create_body(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let ready = !self.create_name.read(cx).value().trim().is_empty() && !self.busy;
        let go = button(
            t,
            self.busy,
            "dbm-create",
            "Create",
            AppIcon::RiAddLine,
            Kind::Primary,
            ready,
        )
        .on_click(cx.listener(|this, _, _, cx| this.create(cx)));
        section(
            t,
            "Create New Database",
            AppIcon::RiAddLine,
            "Create a new empty database on the connected server.",
            false,
        )
        .child(
            h_flex()
                .gap(r(8.0))
                .items_center()
                .child(field(t, &self.create_name, false))
                .child(go),
        )
        .into_any_element()
    }

    fn transfer_body(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let export = self.tab == Tab::Export;
        let ready = !self.directory.trim().is_empty() && !self.busy;
        let glyph = if export {
            AppIcon::RiDownloadLine
        } else {
            AppIcon::RiUploadLine
        };
        let go = button(
            t,
            self.busy,
            "dbm-transfer",
            if export { "Export" } else { "Import" },
            glyph,
            Kind::Primary,
            ready,
        )
        .on_click(cx.listener(|this, _, _, cx| this.transfer(cx)));
        let picker = self.directory_row(
            t,
            if export {
                "Select export directory..."
            } else {
                "Select import directory..."
            },
            cx,
        );
        section(
            t,
            if export { "Export Schemas" } else { "Import Schemas" },
            glyph,
            if export {
                "Export all table schemas from the current database to SQL files."
            } else {
                "Select a directory containing SQL schema files to import into the current database."
            },
            false,
        )
        .child(
            v_flex()
                .gap(r(12.0))
                .child(picker)
                .child(div().flex().justify_end().child(go)),
        )
        .into_any_element()
    }

    fn duplicate_body(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let ready = !self.duplicate_source.read(cx).value().is_empty()
            && !self.duplicate_name.read(cx).value().trim().is_empty()
            && !self.busy;
        let go = button(
            t,
            self.busy,
            "dbm-duplicate",
            "Duplicate",
            AppIcon::RiFileCopyLine,
            Kind::Primary,
            ready,
        )
        .on_click(cx.listener(|this, _, _, cx| this.duplicate(cx)));
        let pair = h_flex()
            .gap(r(8.0))
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(self.duplicate_source.clone()),
            )
            .child(div().flex_none().child(icon(
                AppIcon::RiArrowRightSLine,
                16.0,
                hsla(t.text_muted),
            )))
            .child(field(t, &self.duplicate_name, false));
        section(
            t,
            "Duplicate Database",
            AppIcon::RiFileCopyLine,
            "Create a copy of an existing database with a new name.",
            false,
        )
        .child(
            v_flex()
                .gap(r(12.0))
                .child(pair)
                .child(div().flex().justify_end().child(go)),
        )
        .into_any_element()
    }

    fn delete_body(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let target = self.delete_target.read(cx).value().to_string();
        let ready = can_delete(&target, &self.confirm_name.read(cx).value()) && !self.busy;
        let mut column = v_flex().gap(r(12.0)).child(self.delete_target.clone());
        if !target.is_empty() {
            let prompt = h_flex()
                .flex_wrap()
                .gap(r(4.0))
                .text_size(r(13.6))
                .text_color(hsla(t.text_secondary))
                .child("Type")
                .child(
                    // Shown whole (it is what has to be typed); a long path wraps.
                    div()
                        .min_w_0()
                        .max_w_full()
                        .font_weight(FontWeight::BOLD)
                        .text_color(danger())
                        .child(target.clone()),
                )
                .child("to confirm deletion:");
            let go = button(
                t,
                self.busy,
                "dbm-delete-go",
                "Delete",
                AppIcon::RiDeleteBinLine,
                Kind::Danger,
                ready,
            )
            .on_click(cx.listener(|this, _, _, cx| this.delete(cx)));
            column = column.child(prompt).child(
                h_flex()
                    .gap(r(8.0))
                    .items_center()
                    .child(field(t, &self.confirm_name, true))
                    .child(go),
            );
        }
        section(
            t,
            "Delete Database",
            AppIcon::RiDeleteBinLine,
            "Permanently delete a database. This action cannot be undone.",
            true,
        )
        .child(column)
        .into_any_element()
    }

    fn tab_bar(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let accent = hsla(t.accent_primary);
        let tabs: Vec<AnyElement> = Tab::ALL
            .iter()
            .map(|(tab, label, glyph)| {
                let on = *tab == self.tab;
                let tab = *tab;
                let fg = if on {
                    gpui_kit::white()
                } else {
                    hsla(t.text_secondary)
                };
                h_flex()
                    .id(SharedString::from(format!("dbm-tab-{label}")))
                    .gap(r(6.4))
                    .items_center()
                    .px(r(12.0))
                    .py(r(8.0))
                    .rounded(r(6.0))
                    .text_size(r(12.8))
                    .font_weight(FontWeight::MEDIUM)
                    .cursor_pointer()
                    .text_color(fg)
                    .when(on, |el| el.bg(accent))
                    .child(icon(*glyph, 14.0, fg))
                    .child(*label)
                    .on_click(cx.listener(move |this, _, _, cx| this.set_tab(tab, cx)))
                    .into_any_element()
            })
            .collect();
        h_flex()
            .gap(r(4.0))
            .px(r(16.0))
            .py(r(12.0))
            .border_b_1()
            .border_color(hsla(t.border_color))
            .bg(hsla(t.bg_secondary))
            .children(tabs)
            .into_any_element()
    }

    fn header(&self, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        h_flex()
            .px(r(20.0))
            .py(r(16.0))
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(hsla(t.border_color))
            .bg(hsla(t.bg_secondary))
            // The panel clips square, so the header rounds its own top corners (inside the 1 px
            // border of the 12 px panel).
            .rounded_t(r(11.0))
            .child(
                h_flex()
                    .gap(r(12.0))
                    .items_center()
                    .child(icon(AppIcon::RiDatabase2Line, 20.0, hsla(t.accent_primary)))
                    .child(
                        div()
                            .text_size(r(17.6))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Database Manager"),
                    ),
            )
            .child(
                div()
                    .id("dbm-close")
                    .p(r(4.0))
                    .cursor_pointer()
                    .child(icon(AppIcon::RiCloseLine, 20.0, hsla(t.text_secondary)))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(ManagerEvent::Close))),
            )
            .into_any_element()
    }

    fn log_view(&self, t: &Tokens, code: SharedString) -> AnyElement {
        let lines: Vec<AnyElement> = self
            .logs
            .iter()
            .map(|line| {
                let color: Hsla = match log_tone(line) {
                    LogTone::Error => danger(),
                    LogTone::Success => gpui_kit::rgb(0x16a34a).into(),
                    LogTone::Plain => hsla(t.text_secondary),
                };
                div()
                    .mb(r(4.0))
                    .text_color(color)
                    .child(line.clone())
                    .into_any_element()
            })
            .collect();
        v_flex()
            .id("dbm-log")
            .mt(r(16.0))
            .p(r(12.0))
            .max_h(r(150.0))
            .overflow_y_scroll()
            .rounded(r(6.0))
            .bg(hsla(t.bg_tertiary))
            .font_family(code)
            .text_size(r(12.8))
            .children(lines)
            .into_any_element()
    }

    fn error_banner(&self, e: String) -> AnyElement {
        h_flex()
            .mb(r(16.0))
            .p(r(12.0))
            .gap(r(8.0))
            .items_center()
            .rounded(r(6.0))
            .border_1()
            .border_color(danger().opacity(0.3))
            .bg(danger().opacity(0.1))
            .text_color(danger())
            .text_size(r(13.6))
            .child(icon(AppIcon::RiErrorWarningLine, 16.0, danger()))
            .child(e)
            .into_any_element()
    }
}

impl Render for DatabaseManager {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for (flag, input) in [
            (&mut self.clear_create, self.create_name.clone()),
            (&mut self.clear_duplicate, self.duplicate_name.clone()),
            (&mut self.clear_confirm, self.confirm_name.clone()),
        ] {
            if std::mem::take(flag) {
                input.update(cx, |s, cx| s.set_value(String::new(), window, cx));
            }
        }
        let t = *cx.global::<AppTheme>().tokens();
        let border = hsla(t.border_color);
        let body = match self.tab {
            Tab::Create => self.create_body(&t, cx),
            Tab::Import | Tab::Export => self.transfer_body(&t, cx),
            Tab::Duplicate => self.duplicate_body(&t, cx),
            Tab::Delete => self.delete_body(&t, cx),
        };
        let mut content = v_flex()
            .id("dbm-body")
            .p(r(20.0))
            .max_h(r(520.0))
            .overflow_y_scroll();
        if let Some(e) = self.error.clone() {
            content = content.child(self.error_banner(e));
        }
        content = content.child(body);
        if !self.logs.is_empty() {
            content = content.child(self.log_view(&t, crate::ui::fonts::code(cx)));
        }
        v_flex()
            .id("database-manager")
            .w(r(650.0))
            .min_h(r(320.0))
            .overflow_hidden()
            .rounded(r(12.0))
            .border_1()
            .border_color(border)
            .bg(hsla(t.bg_primary))
            .text_color(hsla(t.text_primary))
            .key_context(crate::keymap::context::MODAL)
            .on_action(cx.listener(|_, _: &crate::actions::popup::Cancel, _, cx| {
                cx.emit(ManagerEvent::Close)
            }))
            .child(self.header(&t, cx))
            .child(self.tab_bar(&t, cx))
            .child(content)
    }
}

#[cfg(test)]
mod tests {
    use super::{can_delete, log_tone, name_error, user_databases, LogTone};

    #[test]
    fn system_databases_are_hidden_and_protected() {
        let all = vec![
            "app".to_string(),
            "MySQL".into(),
            "sys".into(),
            "shop".into(),
        ];
        assert_eq!(user_databases(all), vec!["app", "shop"]);
        assert!(name_error("Information_Schema").is_some());
        assert!(name_error("shop").is_none());
    }

    #[test]
    fn deleting_needs_the_exact_name() {
        assert!(!can_delete("", ""));
        assert!(!can_delete("shop", "Shop"));
        assert!(can_delete("shop", "shop"));
    }

    #[test]
    fn log_lines_are_coloured_by_wording() {
        assert_eq!(log_tone("[10:00:00] Error: nope"), LogTone::Error);
        assert_eq!(log_tone("created successfully!"), LogTone::Success);
        assert_eq!(log_tone("Creating database"), LogTone::Plain);
    }
}
