//! Phase 0 spike: can GPUI + gpui-component carry DB+ at 1:1 parity?
//!
//! Tabs: (1) 200k x 20 data grid with pending-change tints, (2) SQL editor,
//! (3) widgets + tokio bridge. A live FPS readout sits in the header.

mod completion;
mod completion_data;
mod visuals;

use std::collections::HashSet;
use std::time::{Duration, Instant};

use gpui_kit::component::{
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Editor, EditorState},
    notification::Notification,
    input::{Input, InputEvent, InputState},
    menu::PopupMenu,
    select::{Select, SelectState},
    table::{Column, DataTable, TableDelegate, TableEvent, TableState},
    v_flex, ActiveTheme as _, IndexPath, WindowExt as _,
};
use gpui_kit::*;

actions!(spike, [RunStatement, CopyCell, EditCell, RestoreRow]);

// ---------------------------------------------------------------- data grid

const ROWS: usize = 200_000;
const COLS: usize = 20;

struct Grid {
    /// Real cell data held in memory (None is SQL NULL), as the DB+ result set is.
    data: Vec<Vec<Option<String>>>,
    /// (row, col) cells shown with the "pending update" tint, as DB+ does.
    pending: HashSet<(usize, usize)>,
    /// Rows tinted as a whole (pending delete / inserted rows in DB+).
    tinted_rows: HashSet<usize>,
    /// The cell currently being edited inline.
    editing: Option<(usize, usize, Entity<InputState>)>,
}

impl Grid {
    fn text(row: usize, col: usize) -> Option<String> {
        // Every 7th cell in column 3 is NULL so we can test the italic-muted style.
        if col == 3 && row % 7 == 0 {
            return None;
        }
        Some(match col {
            0 => row.to_string(),
            1 => format!("customer_{:06}", row % 9_973),
            _ => format!("r{row}c{col} lorem ipsum dolor"),
        })
    }
}

impl TableDelegate for Grid {
    fn columns_count(&self, _: &App) -> usize {
        COLS
    }
    fn rows_count(&self, _: &App) -> usize {
        ROWS
    }
    fn column(&self, col: usize, _: &App) -> Column {
        Column::new(format!("c{col}"), format!("column_{col}")).width(px(if col == 0 { 90. } else { 170. }))
    }
    /// Right-click menu, as in `datagrid/ContextMenu.tsx`: Copy, Edit cell, Restore row.
    fn context_menu(
        &mut self,
        _row: usize,
        menu: PopupMenu,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> PopupMenu {
        menu.menu("Copy", Box::new(CopyCell))
            .menu("Edit cell", Box::new(EditCell))
            .separator()
            .menu("Restore row", Box::new(RestoreRow))
    }

    fn render_td(
        &mut self,
        row: usize,
        col: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        if let Some((er, ec, input)) = &self.editing {
            if *er == row && *ec == col {
                return div().size_full().child(Input::new(input)).into_any_element();
            }
        }
        let tint = self.pending.contains(&(row, col));
        let cell = div().size_full().px_3().py_1().text_sm().overflow_hidden().whitespace_nowrap();
        let cell = if tint {
            // rgba(255, 230, 0, 0.2): the React grid's pending-update colour.
            cell.bg(rgba(0xffe60033))
        } else if self.tinted_rows.contains(&row) {
            // rgba(239, 68, 68, 0.12): whole-row tint, as for rows pending deletion.
            cell.bg(rgba(0xef44441f))
        } else {
            cell
        };
        match &self.data[row][col] {
            Some(text) => cell.child(text.clone()).into_any_element(),
            None => cell.italic().text_color(cx.theme().muted_foreground).child("NULL").into_any_element(),
        }
    }
}

// ------------------------------------------------------------------- editor

const SQL_SAMPLE: &str = "-- DB+ editor spike\nSELECT id, name, email\nFROM users\nWHERE created_at > '2026-01-01'\nORDER BY id DESC\nLIMIT 100;\n\nUPDATE orders SET status = 'shipped' WHERE id = 42;\n\nSELECT COUNT(*) FROM orders;\n";

fn big_sql(lines: usize) -> String {
    let mut s = String::with_capacity(lines * 48);
    for i in 0..lines {
        s.push_str(&format!("SELECT {i}, 'row {i}' AS label FROM t{} WHERE x = {i};\n", i % 50));
    }
    s
}

// ------------------------------------------------------------------ the app

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Grid,
    Editor,
    Widgets,
    Visuals,
}

struct Spike {
    tab: Tab,
    table: Entity<TableState<Grid>>,
    editor: Entity<EditorState>,
    engine: Entity<SelectState<Vec<String>>>,
    bridge_autorun_done: bool,
    edit_autorun_done: bool,
    focus: FocusHandle,
    // FPS bookkeeping
    frames: u32,
    window_start: Instant,
    fps: f32,
    bridge_result: SharedString,
    scroll_row: usize,
    runtime: std::sync::Arc<tokio::runtime::Runtime>,
}

impl Spike {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut pending = HashSet::new();
        for r in (0..ROWS).step_by(997) {
            pending.insert((r, 2));
        }
        let data: Vec<Vec<Option<String>>> =
            (0..ROWS).map(|r| (0..COLS).map(|c| Grid::text(r, c)).collect()).collect();
        let tinted_rows: HashSet<usize> = (0..ROWS).step_by(1009).collect();
        let table = cx.new(|cx| {
            TableState::new(Grid { data, pending, tinted_rows, editing: None }, window, cx)
                .cell_selectable(true)
                .col_resizable(true)
                .sortable(true)
        });
        cx.subscribe_in(&table, window, |this: &mut Spike, _, event: &TableEvent, window, cx| {
            if let TableEvent::DoubleClickedCell(row, col) = event {
                this.begin_edit(*row, *col, window, cx);
            }
        })
        .detach();
        let editor = cx.new(|cx| {
            let mut state = EditorState::new(window, cx).language("sql").default_value(SQL_SAMPLE);
            let schema: std::collections::HashMap<&str, Vec<String>> = [
                ("users", vec!["id", "name", "email", "created_at"]),
                ("orders", vec!["id", "user_id", "status", "total"]),
            ]
            .into_iter()
            .map(|(t, c)| (t, c.into_iter().map(String::from).collect()))
            .collect();
            state.lsp_mut().completion_provider = Some(std::rc::Rc::new(completion::SqlProvider {
                dialect: completion::Dialect::Postgres,
                tables: vec!["users".into(), "orders".into()],
                columns: std::rc::Rc::new(move |t: &str| schema.get(t).cloned().unwrap_or_default()),
            }));
            state
        });
        let engine = cx.new(|cx| {
            SelectState::new(
                vec!["MySQL".to_string(), "PostgreSQL".into(), "SQLite".into(), "SQL Server".into(), "Oracle".into()],
                Some(IndexPath::default()),
                window,
                cx,
            )
        });
        let runtime = std::sync::Arc::new(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("tokio runtime"),
        );
        Self {
            tab: match std::env::var("SPIKE_TAB").as_deref() { Ok("visuals") => Tab::Visuals, Ok("editor") => Tab::Editor, Ok("widgets") => Tab::Widgets, _ => Tab::Grid },
            table,
            editor,
            engine,
            bridge_autorun_done: false,
            edit_autorun_done: false,
            focus: cx.focus_handle(),
            frames: 0,
            window_start: Instant::now(),
            fps: 0.0,
            bridge_result: "not run yet".into(),
            scroll_row: 0,
            runtime,
        }
    }

    /// Seconds since the Visuals tab was opened, for the delayed-rise demo (loops every 2 s).
    fn visuals_t(&self) -> f32 {
        visuals::elapsed() % 2.0
    }

    fn tick_fps(&mut self) {
        self.frames += 1;
        let elapsed = self.window_start.elapsed();
        if elapsed >= Duration::from_secs(1) {
            self.fps = self.frames as f32 / elapsed.as_secs_f32();
            eprintln!("[spike] tab={} fps={:.1}", match self.tab { Tab::Grid => "grid", Tab::Editor => "editor", Tab::Widgets => "widgets", Tab::Visuals => "visuals" }, self.fps);
            self.frames = 0;
            self.window_start = Instant::now();
        }
    }

    fn tab_button(&self, id: &'static str, label: &'static str, tab: Tab, cx: &mut Context<Self>) -> Button {
        let b = Button::new(id).label(label).on_click(cx.listener(move |this, _, _, cx| {
            this.tab = tab;
            cx.notify();
        }));
        if self.tab == tab { b.primary() } else { b }
    }

    /// S-02: inline cell editor. Double-click opens an input in the cell; Enter commits and marks
    /// the cell as a pending update, Escape-less blur also commits (as the React editor does).
    fn begin_edit(&mut self, row: usize, col: usize, window: &mut Window, cx: &mut Context<Self>) {
        let current = self.table.read(cx).delegate().data[row][col].clone().unwrap_or_default();
        let input = cx.new(|cx| InputState::new(window, cx).default_value(current));
        cx.subscribe_in(&input, window, move |this: &mut Spike, input, event: &InputEvent, _window, cx| {
            if matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                let text = input.read(cx).value().to_string();
                this.commit_edit(row, col, text, cx);
            }
        })
        .detach();
        input.update(cx, |state, cx| state.focus(window, cx));
        self.table.update(cx, |table, cx| {
            table.delegate_mut().editing = Some((row, col, input));
            cx.notify();
        });
        eprintln!("[spike] editing started at ({row}, {col})");
    }

    fn commit_edit(&mut self, row: usize, col: usize, text: String, cx: &mut Context<Self>) {
        self.table.update(cx, |table, cx| {
            let grid = table.delegate_mut();
            if grid.editing.take().is_none() {
                return; // Enter then Blur both fire; the second is a no-op.
            }
            grid.data[row][col] = Some(text.clone());
            grid.pending.insert((row, col));
            eprintln!("[spike] edit committed at ({row}, {col}): {text:?}");
            cx.notify();
        });
    }

    /// S-04: run a real sqlx query on the tokio runtime and show the result in the UI.
    fn run_bridge(&mut self, cx: &mut Context<Self>) {
        self.bridge_result = "running…".into();
        cx.notify();
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.runtime.spawn(async move {
            let started = Instant::now();
            let result = async {
                use sqlx::Connection;
                let mut conn = sqlx::SqliteConnection::connect("sqlite::memory:").await?;
                let n: i64 = sqlx::query_scalar(
                    "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c WHERE x < 1000000) SELECT count(*) FROM c",
                )
                .fetch_one(&mut conn)
                .await?;
                Ok::<_, sqlx::Error>(n)
            }
            .await;
            let _ = tx.send(match result {
                Ok(n) => format!("sqlx on tokio: counted {n} rows in {:?}", started.elapsed()),
                Err(e) => format!("error: {e}"),
            });
        });
        cx.spawn(async move |this, cx| {
            let text = rx.await.unwrap_or_else(|_| "bridge dropped".into());
            eprintln!("[spike] bridge result received on UI thread: {text}");
            this.update(cx, |this, cx| {
                this.bridge_result = text.into();
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}

impl Render for Spike {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.tick_fps();
        if !self.edit_autorun_done && std::env::var_os("SPIKE_EDIT").is_some() {
            self.edit_autorun_done = true;
            self.begin_edit(3, 4, window, cx);
            let input = self.table.read(cx).delegate().editing.as_ref().map(|e| e.2.clone());
            if let Some(input) = input {
                input.update(cx, |state, cx| state.set_value("edited in place", window, cx));
                self.commit_edit(3, 4, "edited in place".into(), cx);
            }
        }
        if !self.bridge_autorun_done && std::env::var_os("SPIKE_BRIDGE").is_some() {
            self.bridge_autorun_done = true;
            self.run_bridge(cx);
        }
        // Keep frames coming so the FPS number reflects sustained rendering, not idle.
        window.request_animation_frame();
        if self.tab == Tab::Grid && std::env::var_os("SPIKE_AUTOSCROLL").is_some() {
            self.scroll_row = (self.scroll_row + 37) % ROWS;
            let row = self.scroll_row;
            self.table.update(cx, |t, cx| t.scroll_to_row(row, cx));
        }

        let body: AnyElement = match self.tab {
            Tab::Grid => div()
                .size_full()
                .child(DataTable::new(&self.table).stripe(false))
                .into_any_element(),
            Tab::Editor => v_flex()
                .size_full()
                .child(div().flex_1().min_h_0().child(Editor::new(&self.editor).h_full()))
                .child(
                    h_flex().gap_2().p_2().child(
                        Button::new("big").label("Load 50,000 lines").on_click(cx.listener(
                            |this, _, window, cx| {
                                let started = Instant::now();
                                let text = big_sql(50_000);
                                this.editor.update(cx, |e, cx| e.set_value(text, window, cx));
                                window.push_notification(
                                    Notification::info(format!("set_value took {:?}", started.elapsed())),
                                    cx,
                                );
                            },
                        )),
                    ),
                )
                .into_any_element(),
            Tab::Visuals => visuals::gallery(cx, self.visuals_t()).into_any_element(),
            Tab::Widgets => v_flex()
                .p_4()
                .gap_3()
                .child(
                    h_flex()
                        .gap_2()
                        .child(Button::new("dlg").label("Dialog").on_click(cx.listener(|_, _, window, cx| {
                            window.open_dialog(cx, |dialog, _, _| {
                                dialog.title("Delete connection?").child("“Production” will be removed from DB+.")
                            });
                        })))
                        .child(Button::new("note").label("Notification").on_click(cx.listener(|_, _, window, cx| {
                            window.push_notification(Notification::success("Export saved"), cx);
                        })))
                        .child(Button::new("pick").label("File picker").on_click(cx.listener(|_, _, window, cx| {
                            let paths = cx.prompt_for_paths(PathPromptOptions {
                                files: true,
                                directories: true,
                                multiple: false,
                                prompt: None,
                            });
                            let _ = window;
                            cx.spawn(async move |this, cx| {
                                let picked = paths.await;
                                this.update(cx, |this, cx| {
                                    this.bridge_result = format!("picked: {picked:?}").into();
                                    cx.notify();
                                })
                                .ok();
                            })
                            .detach();
                        })))
                        .child(Button::new("copy").label("Copy to clipboard").on_click(cx.listener(|_, _, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string("a\tb\nc\td".to_string()));
                        })))
                        .child(Button::new("bridge").primary().label("Run sqlx via tokio").on_click(
                            cx.listener(|this, _, _, cx| this.run_bridge(cx)),
                        )),
                )
                .child(div().w(px(220.)).child(Select::new(&self.engine).placeholder("Engine")))
                .child(div().text_sm().child(self.bridge_result.clone()))
                .into_any_element(),
        };

        v_flex()
            .id("spike-root")
            .key_context("SpikeRoot")
            .track_focus(&self.focus)
            .on_action(cx.listener(|_, _: &RunStatement, window, cx| {
                window.push_notification(Notification::info("Ctrl+Enter: run statement"), cx);
            }))
            .size_full()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                h_flex()
                    .gap_2()
                    .p_2()
                    .items_center()
                    .child(self.tab_button("t1", "Grid 200k×20", Tab::Grid, cx))
                    .child(self.tab_button("t2", "Editor", Tab::Editor, cx))
                    .child(self.tab_button("t3", "Widgets", Tab::Widgets, cx))
                    .child(self.tab_button("t4", "Visuals", Tab::Visuals, cx))
                    .child(Button::new("proc").label("Processing window").on_click(cx.listener(|_, _, _, cx| visuals::open_processing_window(cx))))
                    .child(div().flex_1())
                    .child(div().text_sm().child(format!("{:.0} fps", self.fps))),
            )
            .child(div().flex_1().min_h_0().child(body))
    }
}

fn main() {
    gpui_kit::application().run(|cx| {
        gpui_kit::init(cx);
        cx.bind_keys([KeyBinding::new("ctrl-enter", RunStatement, Some("SpikeRoot"))]);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1200.), px(800.)), cx))),
            ..Default::default()
        };
        if std::env::var_os("SPIKE_PROCESSING").is_some() {
            visuals::open_processing_window(cx);
        } else {
            gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| Spike::new(window, cx)))
                .detach_and_log_err(cx);
        }
        cx.activate(true);
    });
}

#[cfg(test)]
mod highlight_tests {
    use gpui_kit::component::highlighter::{HighlightTheme, SyntaxHighlighter};
    use gpui_kit::component::input::Rope;

    /// ED-01: the bundled tree-sitter SQL grammar parses real SQL and colours it.
    #[test]
    fn sql_is_parsed_and_coloured() {
        let text = "SELECT id, name FROM users WHERE id = 1; -- note\n";
        let mut highlighter = SyntaxHighlighter::new("sql");
        highlighter.update(None, &Rope::from(text), None);
        assert!(highlighter.tree().is_some(), "SQL grammar must produce a syntax tree");
        let theme = HighlightTheme::default_dark();
        let styles = highlighter.styles(&(0..text.len()), &*theme);
        let coloured = styles.iter().filter(|(_, s)| s.color.is_some()).count();
        assert!(coloured >= 3, "expected keyword/number/comment colours, got {coloured} of {}", styles.len());
    }
}
