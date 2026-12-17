//! A query tab: toolbar, SQL editor, status bar and the resizable Results / Messages pane.

use dbplus_core::features::engines::Engine;
use std::time::Instant;

use dbplus_core::models::{Connection, QueryResult};
use gpui_kit::component::input::{
    Editor, EditorState, GutterDecoration, GutterDecorationCollection, InputEvent, LineDecoration,
    LineDecorationProvider, RangeDecoration, RangeDecorationCollection, RangeDecorationStyle,
    Spacer, SpacerProvider, TextDecoration, TextDecorationCollection,
};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::model::{self, Cursor, Output, Severity, View};
use crate::dialogs::{self, DialogOptions};
use crate::menu::{action, Align, Entry, ItemSpec, MenuButton};
use crate::services::Services;
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::ui::icon_names::AppIcon;
use crate::ui::keys::KEYS;
use crate::ui::{icon, r};
use crate::workspace::grid::data_text::Format;
use crate::workspace::grid::view::DataGrid;
use crate::workspace::session::WorkspaceSession;

const COLLAPSED_HEIGHT: f32 = 34.0;
const MIN_HEIGHT: f32 = 120.0;
const RELAX_CONFIRMATION: &str = "RUN WITH RELAXED LIMITS";

use crate::actions::query_editor::*;
use crate::keymap::context::QUERY_EDITOR as CONTEXT;

mod commands;
mod layers;
mod results;
mod run;

use commands::*;
use layers::*;

type Snippet = std::rc::Rc<std::cell::RefCell<Option<super::snippet::SnippetSession>>>;
type Lenses = std::rc::Rc<std::cell::RefCell<Vec<model::RunLens>>>;
type Brackets = std::rc::Rc<std::cell::RefCell<Vec<super::brackets::Bracket>>>;

pub enum QueryViewEvent {
    /// Save as a new saved query (or update when `saved_query_id` is set); owner shows the modal.
    Save {
        text: String,
    },
    ExportSql {
        text: String,
    },
    Export(Format, Vec<usize>, QueryResult),
    RelaxLimits,
    Logged {
        query: String,
        ok: bool,
        error: Option<String>,
        rows: usize,
    },
}

impl EventEmitter<QueryViewEvent> for QueryView {}

pub struct QueryView {
    session: Entity<WorkspaceSession>,
    editor: Entity<EditorState>,
    grid: Entity<DataGrid>,
    output: Output,
    view: View,
    cursor: Cursor,
    statements: usize,
    results_visible: bool,
    /// 0 collapsed .. 1 open; the pane height eases between them over 0.2 s (AN-17).
    results_anim: crate::ui::transition::Transition,
    results_height: f32,
    resizing: Option<f32>,
    saved_query_id: Option<i64>,
    sequence: u64,
    copy_menu: Entity<MenuButton>,
    export_menu: Entity<MenuButton>,
    schema: super::completion::SharedSchema,
    band: std::rc::Rc<std::cell::RefCell<Option<std::ops::Range<usize>>>>,
    gutter: GutterDecorationCollection,
    lenses: Lenses,
    brackets: Brackets,
    bracket_colours: TextDecorationCollection,
    bracket_match: RangeDecorationCollection,
    offered_snippets: std::rc::Rc<std::cell::RefCell<Vec<String>>>,
    /// Ctrl+D's selections in the order they were added, and whether it matches whole words.
    occurrences: (Vec<std::ops::Range<usize>>, bool),
    snippet: Snippet,
    palette: Option<(Entity<super::palette::CommandPalette>, Subscription)>,
    caret: super::caret::SharedCaret,
    minimap_blocks: super::minimap::SharedBlocks,
    snippet_marks: RangeDecorationCollection,
    _tab_accepts: Subscription,
}

fn toolbar_button(t: &crate::theme::Tokens, id: &'static str) -> crate::ui::hover_fade::Fade {
    use crate::ui::hover_fade::HoverFadeExt as _;
    let hover = hsla(t.accent_primary.mix(55.0, t.border_color));
    div()
        .id(id)
        .h(r(28.0))
        .px(r(10.0))
        .flex()
        .flex_none()
        .items_center()
        .gap(r(6.0))
        .rounded(r(6.0))
        .border_1()
        .border_color(hsla(t.border_color))
        .bg(hsla(t.bg_primary))
        .text_color(hsla(t.text_primary))
        .text_size(r(12.8))
        .font_weight(FontWeight::MEDIUM)
        .whitespace_nowrap()
        .cursor_pointer()
        // TR-03 / TR-05: border colour 0.15 s.
        .hover_fade(
            std::time::Duration::from_millis(150),
            crate::ui::easing::ease,
            move |h, d| crate::ui::hover_fade::border_towards(d, hover, h),
        )
}

impl QueryView {
    pub fn new(
        session: Entity<WorkspaceSession>,
        text: String,
        saved_query_id: Option<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("sql")
                .searchable(true)
                .folding(true)
                .indent_guides(true)
                .tab_size(gpui_kit::component::input::TabSize {
                    tab_size: 4,
                    hard_tabs: false,
                })
                .default_value(text)
        });
        cx.subscribe_in(
            &editor,
            window,
            |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => this.text_changed(cx),
                InputEvent::PressEnter {
                    secondary: true,
                    shift,
                } => {
                    if *shift {
                        this.run_all(window, cx);
                    } else {
                        this.run_current(window, cx);
                    }
                }
                _ => {}
            },
        )
        .detach();
        cx.subscribe(
            &editor,
            |this, _, event: &gpui_kit::component::input::InputEditsEvent, cx| {
                this.snippet_edits(event, cx)
            },
        )
        .detach();
        let offered_snippets: std::rc::Rc<std::cell::RefCell<Vec<String>>> = Default::default();
        let schema = super::completion::SharedSchema::default();
        let engine =
            dbplus_core::features::engines::Engine::from_id(&session.read(cx).connection().db_type)
                .unwrap_or(dbplus_core::features::engines::Engine::Postgres);
        editor.update(cx, |e, _| {
            e.lsp_mut().completion_provider =
                Some(std::rc::Rc::new(super::completion::SqlProvider {
                    engine,
                    session: session.clone(),
                    schema: schema.clone(),
                    offered_snippets: offered_snippets.clone(),
                }));
        });
        let band = std::rc::Rc::new(std::cell::RefCell::new(None));
        let gutter = editor.update(cx, |e, cx| {
            e.create_line_decorations_collection(
                std::rc::Rc::new(StatementBand { rows: band.clone() }),
                cx,
            );
            e.create_gutter_decorations_collection(Vec::new(), cx)
        });
        let lenses: Lenses = Default::default();
        let (bracket_colours, bracket_match, snippet_marks) = editor.update(cx, |e, cx| {
            (
                e.create_decorations_collection(Vec::new(), cx),
                e.create_range_decorations_collection(Vec::new(), cx),
                e.create_range_decorations_collection(Vec::new(), cx),
            )
        });
        let snippet: Snippet = Default::default();
        editor.update(cx, |e, cx| {
            e.set_spacer_provider(
                Some(std::rc::Rc::new(RunLensRows {
                    lenses: lenses.clone(),
                })),
                cx,
            )
        });
        let tab_accepts = accept_completion_on_tab(&editor, cx.weak_entity(), snippet.clone(), cx);
        let grid = cx.new(DataGrid::new);
        let copy_menu = cx.new(|cx| {
            MenuButton::new("results-copy", |_| div().into_any_element(), vec![], cx)
                .align(Align::Right)
                .hide_chevron()
        });
        let export_menu = cx.new(|cx| {
            MenuButton::new("results-export", |_| div().into_any_element(), vec![], cx)
                .align(Align::Right)
                .hide_chevron()
        });
        let mut view = Self {
            session,
            editor,
            grid,
            output: Output::default(),
            view: View::Set(0),
            cursor: Cursor {
                line: 1,
                column: 1,
                selected: 0,
            },
            statements: 0,
            results_visible: true,
            results_anim: crate::ui::transition::Transition::new(
                std::time::Duration::from_millis(200),
                crate::ui::easing::ease,
                1.0,
            ),
            results_height: 300.0,
            resizing: None,
            saved_query_id,
            sequence: 0,
            copy_menu,
            export_menu,
            schema,
            band,
            gutter,
            lenses,
            brackets: Default::default(),
            bracket_colours,
            bracket_match,
            offered_snippets,
            occurrences: (Vec::new(), false),
            snippet,
            palette: None,
            caret: Default::default(),
            minimap_blocks: Default::default(),
            snippet_marks,
            _tab_accepts: tab_accepts,
        };
        view.text_changed(cx);
        view.rebuild_menus(cx);
        // Bracket colours and the match tint come from the theme.
        cx.observe_global::<AppTheme>(|this, cx| this.text_changed(cx))
            .detach();
        view
    }

    fn request_save(&mut self, cx: &mut Context<Self>) {
        let text = self.text(cx);
        cx.emit(QueryViewEvent::Save { text });
    }

    pub fn editor(&self) -> &Entity<EditorState> {
        &self.editor
    }

    /// Whether the editor's suggestion list is showing.
    pub fn completion_open(&self, cx: &App) -> bool {
        self.editor.read(cx).completion_menu_state().open
    }

    pub fn text(&self, cx: &App) -> String {
        self.editor.read(cx).value().to_string()
    }

    pub fn set_text(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.editor
            .update(cx, |e, cx| e.set_value(text, window, cx));
    }

    /// Selects the byte range `range` (a caret when empty).
    pub fn set_selection(&mut self, range: std::ops::Range<usize>, cx: &mut Context<Self>) {
        self.editor
            .update(cx, |e, cx| e.set_selected_range(range, cx));
        self.refresh_cursor(cx);
        cx.notify();
    }

    /// Rows tinted as the statement Run would execute, if any.
    pub fn current_statement_rows(&self) -> Option<std::ops::Range<usize>> {
        self.band.borrow().clone()
    }

    pub fn cursor(&self) -> Cursor {
        self.cursor
    }

    /// The tables completion offers (the current database's table list).
    pub fn set_tables(&mut self, tables: Vec<String>) {
        let mut schema = self.schema.borrow_mut();
        if schema.tables != tables {
            // A changed table list (refresh, database switch) invalidates loaded columns.
            schema.columns.clear();
            schema.tables = tables;
        }
    }

    pub fn saved_query_id(&self) -> Option<i64> {
        self.saved_query_id
    }

    pub fn set_saved_query_id(&mut self, id: Option<i64>, cx: &mut Context<Self>) {
        self.saved_query_id = id;
        cx.notify();
    }

    pub fn output(&self) -> &Output {
        &self.output
    }

    pub fn current_view(&self) -> View {
        self.view
    }

    pub fn focus_editor(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.update(cx, |e, cx| e.focus(window, cx));
    }

    fn engine(&self, cx: &App) -> Engine {
        self.session.read(cx).connection().engine()
    }

    fn connection(&self, cx: &App) -> Connection {
        self.session.read(cx).connection().clone()
    }

    fn text_changed(&mut self, cx: &mut Context<Self>) {
        let engine = self.engine(cx);
        let text = self.text(cx);
        self.statements = model::statement_count(&text, engine);
        *self.minimap_blocks.borrow_mut() = super::minimap::blocks(&text);
        // ED-11: parentheses coloured by depth (`bracketPairColorization`).
        let brackets = super::brackets::scan(&text, engine);
        self.bracket_colours.set(
            brackets
                .iter()
                .map(|b| {
                    TextDecoration::new(
                        b.offset..b.offset + 1,
                        HighlightStyle {
                            color: Some(bracket_colour(b.depth, cx)),
                            ..Default::default()
                        },
                    )
                })
                .collect(),
            cx,
        );
        *self.brackets.borrow_mut() = brackets;
        let lenses = model::run_lenses(&text, engine);
        if *self.lenses.borrow() != lenses {
            *self.lenses.borrow_mut() = lenses;
            self.editor.update(cx, |e, cx| e.refresh_spacers(cx));
        }
        self.refresh_cursor(cx);
        cx.notify();
    }

    fn refresh_cursor(&mut self, cx: &mut Context<Self>) {
        let (text, caret, range) = {
            let state = self.editor.read(cx);
            (
                state.value().to_string(),
                state.cursor(),
                state.selected_range(),
            )
        };
        let anchor = if caret == range.start {
            range.end
        } else {
            range.start
        };
        self.cursor = model::cursor_info(&text, caret, anchor);
        // Moving the caret out of a snippet ends it.
        let left = self
            .snippet
            .borrow()
            .as_ref()
            .is_some_and(|s| !s.contains(caret));
        if left {
            self.snippet.borrow_mut().take();
            self.mark_snippet(cx);
        }
        let engine = self.engine(cx);
        let current = model::current_statement(&text, caret, range.start != range.end, engine);
        let accent = hsla(cx.global::<AppTheme>().tokens().accent_primary);
        *self.band.borrow_mut() = current.as_ref().map(|(_, rows)| rows.clone());
        // ED-02 bracket match: `editorBracketMatch.background` accent 25 hex, border 80 hex.
        let matched = super::brackets::matching_pair(&self.brackets.borrow(), caret);
        let theme_accent = cx.global::<AppTheme>().tokens().accent_primary;
        self.bracket_match.set(
            matched
                .into_iter()
                .flat_map(|(a, b)| [a, b])
                .flat_map(|at| {
                    [
                        RangeDecoration::new(at..at + 1)
                            .with_style(RangeDecorationStyle::Fill)
                            .with_color(hsla(theme_accent.with_alpha(0x25 as f32 / 255.0))),
                        RangeDecoration::new(at..at + 1)
                            .with_style(RangeDecorationStyle::Frame)
                            .with_color(hsla(theme_accent.with_alpha(0x80 as f32 / 255.0))),
                    ]
                })
                .collect(),
            cx,
        );
        self.gutter.set(
            current
                .into_iter()
                .map(|(bytes, _)| GutterDecoration::new(bytes).with_color(accent))
                .collect(),
            cx,
        );
    }

    // ----- running -----
}

impl Render for QueryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let connection = self.connection(cx);
        let accent = hsla(t.accent_primary);
        let running = self.output.loading;
        let mod_key = KEYS.primary;
        let saved = self.saved_query_id.is_some();

        let toolbar = h_flex()
            .flex_none()
            .min_h(r(42.0))
            .px(r(10.0))
            .gap(r(12.0))
            .items_center()
            .justify_between()
            .overflow_hidden()
            .bg(hsla(t.bg_tertiary))
            .border_b_1()
            .border_color(hsla(t.border_color))
            .child(
                h_flex()
                    .flex_none()
                    .items_center()
                    .gap(r(6.0))
                    .child(
                        toolbar_button(&t, "run")
                            // `.runButton:hover:not(:disabled) { filter: brightness(1.08) }`
                            .restyle(move |h, d| {
                                if running {
                                    d
                                } else {
                                    crate::ui::hover_fade::brighten_bg(d, 1.08, h)
                                }
                            })
                            .pr(r(8.0))
                            .bg(accent)
                            .border_color(accent)
                            .text_color(gpui_kit::white())
                            .font_weight(FontWeight::SEMIBOLD)
                            .when(running, |el| el.opacity(0.6).cursor_not_allowed())
                            .child(if running {
                                crate::ui::spinner::spinner(13.0, None, gpui_kit::white())
                                    .into_any_element()
                            } else {
                                icon(AppIcon::RiPlayFill, 15.0, gpui_kit::white())
                                    .into_any_element()
                            })
                            .child(if running { "Running…" } else { "Run" })
                            .child(
                                div()
                                    .px(r(5.0))
                                    .py(px(1.0))
                                    .rounded(r(4.0))
                                    .bg(gpui_kit::white().opacity(0.18))
                                    .text_size(r(10.9))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(format!("{mod_key}↵")),
                            )
                            .on_click(
                                cx.listener(|this, _, window, cx| this.run_current(window, cx)),
                            ),
                    )
                    .child(
                        toolbar_button(&t, "run-all")
                            .when(running, |el| el.opacity(0.6).cursor_not_allowed())
                            .child(icon(AppIcon::RiPlayListLine, 15.0, hsla(t.text_primary)))
                            .child("Run all")
                            .on_click(cx.listener(|this, _, window, cx| this.run_all(window, cx))),
                    )
                    .child(
                        div()
                            .w(px(1.0))
                            .h(r(18.0))
                            .mx(r(4.0))
                            .bg(hsla(t.border_color)),
                    )
                    .child(
                        toolbar_button(&t, "format")
                            .child(icon(AppIcon::RiAlignLeft, 15.0, hsla(t.text_primary)))
                            .child("Format")
                            .on_click(
                                cx.listener(|this, _, window, cx| this.format_sql(window, cx)),
                            ),
                    )
                    .child(
                        div()
                            .w(px(1.0))
                            .h(r(18.0))
                            .mx(r(4.0))
                            .bg(hsla(t.border_color)),
                    )
                    .child(
                        toolbar_button(&t, "save")
                            .child(icon(AppIcon::RiSaveLine, 15.0, hsla(t.text_primary)))
                            .child(if saved { "Save" } else { "Save query" })
                            .on_click(cx.listener(|this, _, _, cx| {
                                let text = this.text(cx);
                                cx.emit(QueryViewEvent::Save { text });
                            })),
                    )
                    .child(
                        div()
                            .id("export-sql")
                            .size(r(28.0))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .rounded(r(6.0))
                            .border_1()
                            .border_color(hsla(t.border_color))
                            .bg(hsla(t.bg_primary))
                            .cursor_pointer()
                            .child(icon(AppIcon::RiDownloadLine, 15.0, hsla(t.text_primary)))
                            .on_click(cx.listener(|this, _, _, cx| {
                                let text = this.text(cx);
                                cx.emit(QueryViewEvent::ExportSql { text });
                            })),
                    ),
            )
            .child(
                h_flex()
                    .flex_none()
                    .items_center()
                    .gap(r(6.0))
                    .child(
                        h_flex()
                            .id("budget")
                            .h(r(26.0))
                            .px(r(9.0))
                            .items_center()
                            .gap(r(6.0))
                            .rounded_full()
                            .border_1()
                            .border_dashed()
                            .border_color(hsla(t.border_color))
                            .text_size(r(11.84))
                            .text_color(hsla(t.text_secondary))
                            .whitespace_nowrap()
                            .when(running, |el| el.cursor_not_allowed())
                            .when(!running, |el| el.cursor_pointer())
                            .child(icon(
                                AppIcon::RiShieldFlashLine,
                                14.0,
                                hsla(t.text_secondary),
                            ))
                            .child(model::budget_label(&connection))
                            .on_click(
                                cx.listener(|_, _, _, cx| cx.emit(QueryViewEvent::RelaxLimits)),
                            ),
                    )
                    .child(
                        h_flex()
                            .h(r(26.0))
                            .px(r(10.0))
                            .items_center()
                            .gap(r(6.0))
                            .rounded_full()
                            .bg(hsla(t.bg_tertiary))
                            .text_size(r(12.16))
                            .text_color(hsla(t.text_secondary))
                            .whitespace_nowrap()
                            .child(icon(AppIcon::RiDatabase2Line, 14.0, accent))
                            .child(connection.name.clone())
                            .when_some(
                                connection.database_name.clone().filter(|d| !d.is_empty()),
                                |el, db| {
                                    el.child(div().opacity(0.5).child("/")).child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(hsla(t.text_primary))
                                            .child(db),
                                    )
                                },
                            ),
                    ),
            );

        let status = h_flex()
            .flex_none()
            .h(r(24.0))
            .px(r(10.0))
            .gap(r(14.0))
            .items_center()
            .overflow_hidden()
            .bg(hsla(t.bg_secondary))
            .border_t_1()
            .border_color(hsla(t.border_color))
            .text_size(r(11.52))
            .text_color(hsla(t.text_secondary))
            .whitespace_nowrap()
            .child(format!(
                "Ln {}, Col {}",
                self.cursor.line, self.cursor.column
            ))
            .when(self.cursor.selected > 0, |el| {
                el.child(format!(
                    "{} selected",
                    model::group(self.cursor.selected as i64)
                ))
            })
            .child(model::statements_label(self.statements))
            .child(div().flex_1())
            .child(
                h_flex()
                    .items_center()
                    .gap(r(6.0))
                    .text_color(hsla(t.text_muted))
                    .children(
                        [
                            (format!("{mod_key}↵"), "run"),
                            (format!("{mod_key}⇧↵"), "run all"),
                            (format!("⇧{} F", KEYS.alt), "format"),
                        ]
                        .into_iter()
                        .map(|(keys, label)| {
                            h_flex()
                                .items_center()
                                .gap(r(4.0))
                                .child(
                                    div()
                                        .px(r(4.0))
                                        .rounded(r(3.0))
                                        .border_1()
                                        .border_color(hsla(t.border_color))
                                        .bg(hsla(t.bg_tertiary))
                                        .text_size(r(10.56))
                                        .text_color(hsla(t.text_secondary))
                                        .child(keys),
                                )
                                .child(label)
                        }),
                    ),
            )
            .child(
                div()
                    .px(r(8.0))
                    .border_l_1()
                    .border_color(hsla(t.border_color))
                    .text_color(accent)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(model::dialect_label(connection.engine())),
            );

        let panel = self.results_panel(&t, window, cx);

        v_flex()
            .id("query-view")
            .key_context(CONTEXT)
            .on_action(
                cx.listener(|this, _: &RunStatement, window, cx| this.run_current(window, cx)),
            )
            .on_action(cx.listener(|this, _: &RunAll, window, cx| this.run_all(window, cx)))
            .on_action(cx.listener(|this, _: &SaveQuery, _, cx| this.request_save(cx)))
            .on_action(cx.listener(|this, _: &FormatSql, window, cx| this.format_sql(window, cx)))
            .on_action(cx.listener(|this, _: &ShowCommandPalette, window, cx| {
                this.show_command_palette(window, cx)
            }))
            .on_action(
                cx.listener(|this, _: &AddNextOccurrence, _, cx| this.add_next_occurrence(cx)),
            )
            .on_action(
                cx.listener(|this, _: &SelectAllOccurrences, _, cx| {
                    this.select_all_occurrences(cx)
                }),
            )
            .on_action(cx.listener(|this, _: &ToggleLineComment, window, cx| {
                this.line_edit(window, cx, |t, s| {
                    Some(super::editing::toggle_comment(t, s))
                })
            }))
            .on_action(cx.listener(|this, _: &MoveLinesUp, window, cx| {
                this.line_edit(window, cx, |t, s| super::editing::move_lines(t, s, false))
            }))
            .on_action(cx.listener(|this, _: &MoveLinesDown, window, cx| {
                this.line_edit(window, cx, |t, s| super::editing::move_lines(t, s, true))
            }))
            .on_action(cx.listener(|this, _: &CopyLinesUp, window, cx| {
                this.line_edit(window, cx, |t, s| {
                    Some(super::editing::copy_lines(t, s, false))
                })
            }))
            .on_action(cx.listener(|this, _: &CopyLinesDown, window, cx| {
                this.line_edit(window, cx, |t, s| {
                    Some(super::editing::copy_lines(t, s, true))
                })
            }))
            .on_action(cx.listener(|this, _: &DeleteLines, window, cx| {
                this.line_edit(window, cx, |t, s| Some(super::editing::delete_lines(t, s)))
            }))
            .size_full()
            .bg(hsla(t.bg_primary))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                this.drag_to(f32::from(event.position.y), cx)
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.resizing = None),
            )
            .child(toolbar)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_hidden()
                            .child(
                                Editor::new(&self.editor)
                                    .appearance(false)
                                    .bordered(false)
                                    .h(relative(1.0)),
                            )
                            .child(bracket_guide_layer(
                                self.editor.clone(),
                                self.brackets.clone(),
                            ))
                            // `editorCursor.foreground` is the accent.
                            .child(super::caret::caret_layer(
                                self.editor.clone(),
                                self.caret.clone(),
                                hsla(t.accent_primary),
                            ))
                            .child(run_lens_layer(
                                self.editor.clone(),
                                self.lenses.clone(),
                                cx.entity().downgrade(),
                                hsla(t.accent_primary),
                                cx.global::<gpui_kit::component::Theme>()
                                    .font_family
                                    .clone(),
                            ))
                            .when_some(self.command_palette().cloned(), |el, palette| {
                                el.child(
                                    div()
                                        .absolute()
                                        .top_0()
                                        .left_0()
                                        .right_0()
                                        .flex()
                                        .justify_center()
                                        .child(palette),
                                )
                            }),
                    )
                    // ED-09, on the right as in Monaco.
                    .child(super::minimap::minimap(
                        self.editor.clone(),
                        self.minimap_blocks.clone(),
                        minimap_colors(&t, cx),
                    )),
            )
            .child(status)
            .child(panel)
    }
}
