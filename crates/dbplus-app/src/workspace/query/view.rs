//! A query tab (port of `QueryView.tsx`, `QueryEditor.tsx` and `QueryResults.tsx`): toolbar, SQL
//! editor, status bar and the resizable Results / Messages pane.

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

actions!(
    query_editor,
    [
        RunStatement,
        RunAll,
        SaveQuery,
        FormatSql,
        AddNextOccurrence,
        SelectAllOccurrences,
        ToggleLineComment,
        MoveLinesUp,
        MoveLinesDown,
        CopyLinesUp,
        CopyLinesDown,
        DeleteLines,
        ShowCommandPalette,
    ]
);

const CONTEXT: &str = "QueryEditor";

/// Keybindings of the query editor: Ctrl/Cmd+Shift+Enter, Ctrl/Cmd+S and Shift+Alt+F. Ctrl/Cmd+Enter
/// arrives as the editor's own `PressEnter { secondary }` event.
pub fn bind_keys(cx: &mut App) {
    #[cfg(target_os = "macos")]
    let (run_all, save) = ("cmd-shift-enter", "cmd-s");
    #[cfg(not(target_os = "macos"))]
    let (run_all, save) = ("ctrl-shift-enter", "ctrl-s");
    cx.bind_keys([
        KeyBinding::new(run_all, RunAll, Some(CONTEXT)),
        KeyBinding::new(save, SaveQuery, Some(CONTEXT)),
        KeyBinding::new("shift-alt-f", FormatSql, Some(CONTEXT)),
    ]);
    // ED-16: Monaco's default editing keys the editor component lacks.
    #[cfg(target_os = "macos")]
    let (next, all, comment, delete) = ("cmd-d", "cmd-shift-l", "cmd-/", "cmd-shift-k");
    #[cfg(not(target_os = "macos"))]
    let (next, all, comment, delete) = ("ctrl-d", "ctrl-shift-l", "ctrl-/", "ctrl-shift-k");
    // Shift+Alt+arrows add cursors on Linux (as in Monaco there), so copying lines moves to
    // Ctrl+Shift+Alt+arrows on Linux only.
    #[cfg(target_os = "linux")]
    let (copy_up, copy_down) = ("ctrl-shift-alt-up", "ctrl-shift-alt-down");
    #[cfg(not(target_os = "linux"))]
    let (copy_up, copy_down) = ("shift-alt-up", "shift-alt-down");
    cx.bind_keys([
        KeyBinding::new(next, AddNextOccurrence, Some(CONTEXT)),
        KeyBinding::new(all, SelectAllOccurrences, Some(CONTEXT)),
        KeyBinding::new(comment, ToggleLineComment, Some(CONTEXT)),
        KeyBinding::new(delete, DeleteLines, Some(CONTEXT)),
        KeyBinding::new("f1", ShowCommandPalette, Some(CONTEXT)),
        KeyBinding::new("alt-up", MoveLinesUp, Some(CONTEXT)),
        KeyBinding::new("alt-down", MoveLinesDown, Some(CONTEXT)),
        KeyBinding::new(copy_up, CopyLinesUp, Some(CONTEXT)),
        KeyBinding::new(copy_down, CopyLinesDown, Some(CONTEXT)),
    ]);
}

/// Tints the rows of the statement Run would execute (`.db-current-statement`).
struct StatementBand {
    rows: std::rc::Rc<std::cell::RefCell<Option<std::ops::Range<usize>>>>,
}

impl LineDecorationProvider for StatementBand {
    fn line_decorations(&self, rows: std::ops::Range<usize>, cx: &App) -> Vec<LineDecoration> {
        let Some(active) = self.rows.borrow().clone() else {
            return Vec::new();
        };
        let tint = hsla(
            cx.global::<AppTheme>()
                .tokens()
                .accent_primary
                .with_alpha(0.06),
        );
        (active.start.max(rows.start)..active.end.min(rows.end))
            .map(|row| LineDecoration::new(row).with_background(tint))
            .collect()
    }
}

type Snippet = std::rc::Rc<std::cell::RefCell<Option<super::snippet::SnippetSession>>>;
type Lenses = std::rc::Rc<std::cell::RefCell<Vec<model::RunLens>>>;
type Brackets = std::rc::Rc<std::cell::RefCell<Vec<super::brackets::Bracket>>>;

/// The minimap's colours: `defineAppThemes` token colours, softened as Monaco's blocks are, and
/// `minimapSlider.background` (the scrollbar slider at half its alpha).
fn minimap_colors(t: &crate::theme::Tokens, cx: &App) -> super::minimap::Colors {
    let light = cx.global::<AppTheme>().0.mode == crate::theme::Mode::Light;
    let block = |c: Hsla| c.opacity(0.6);
    let fixed = |dark: u32, light_rgb: u32| -> Hsla {
        gpui_kit::rgb(if light { light_rgb } else { dark }).into()
    };
    super::minimap::Colors {
        background: hsla(t.bg_primary),
        keyword: block(hsla(t.accent_primary)),
        string: block(fixed(0x7fd18b, 0x16794a)),
        number: block(fixed(0xf0b86e, 0xb45309)),
        comment: block(hsla(t.text_muted)),
        punctuation: block(hsla(t.text_secondary)),
        identifier: block(hsla(t.text_primary)),
        slider: hsla(t.text_muted.with_alpha(0x30 as f32 / 255.0 * 0.5)),
        slider_hover: hsla(t.text_muted.with_alpha(0x50 as f32 / 255.0 * 0.5)),
    }
}

fn bracket_colour(depth: Option<usize>, cx: &App) -> Hsla {
    let light = cx.global::<AppTheme>().0.mode == crate::theme::Mode::Light;
    let rgb = super::brackets::colour(depth, light);
    let mut colour: Hsla = gpui_kit::rgb(rgb).into();
    if depth.is_none() {
        // `editorBracketHighlight.unexpectedBracket.foreground`: rgba(255, 18, 18, 0.8).
        colour.a = 0.8;
    }
    colour
}

/// ED-11: the active bracket-pair guide, a 1 px line in the pair's colour down the left of the
/// innermost multi-line pair around the caret. Drawn after the editor, like the Run lenses.
fn bracket_guide_layer(editor: Entity<EditorState>, brackets: Brackets) -> impl IntoElement {
    canvas(
        move |_, _, cx| {
            let state = editor.read(cx);
            let caret = state.cursor();
            let (open, close, depth) = super::brackets::enclosing_pair(&brackets.borrow(), caret)?;
            let text = state.value();
            let line_of = |offset: usize| text[..offset.min(text.len())].matches('\n').count();
            let (open_line, close_line) = (line_of(open), line_of(close));
            if open_line == close_line {
                return None;
            }
            let open_row = state.row_bounds(open_line)?;
            let close_row = state.row_bounds(close_line)?;
            // The guide stands at the opening line's indentation, never right of the closer.
            let line_start = text[..open].rfind('\n').map_or(0, |i| i + 1);
            let indent = line_start
                + text[line_start..]
                    .find(|c: char| !c.is_whitespace())
                    .unwrap_or(0);
            let x = state
                .range_to_bounds(&(indent..indent))?
                .origin
                .x
                .min(state.range_to_bounds(&(close..close))?.origin.x);
            let top = open_row.bottom();
            let bottom = close_row.origin.y;
            (bottom > top).then(|| {
                (
                    Bounds::new(point(x, top), size(px(1.0), bottom - top)),
                    bracket_colour(Some(depth), cx),
                )
            })
        },
        |_, guide, window, _| {
            if let Some((bounds, colour)) = guide {
                window.paint_quad(fill(bounds, colour));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// ED-06: one blank row above each statement's first line, where its "▶ Run" lens is painted.
struct RunLensRows {
    lenses: Lenses,
}

impl SpacerProvider for RunLensRows {
    fn spacers(&self, lines: std::ops::Range<usize>, _: &App) -> Vec<Spacer> {
        let mut rows: Vec<usize> = self
            .lenses
            .borrow()
            .iter()
            .map(|lens| lens.line)
            .filter(|line| lines.contains(line))
            .collect();
        rows.dedup();
        rows.into_iter()
            .map(|line| Spacer::above(line, 1))
            .collect()
    }
}

/// Monaco's code lens: 90% of the 13.5 px editor font, sans 600, accent; underlined on hover.
const LENS_FONT_PX: f32 = 13.5 * 0.9;
const LENS_LABEL: &str = "▶ Run";
const LENS_SEPARATOR: &str = " | ";

/// Paints the lenses into their spacer rows. It is drawn after the editor, so it reads the
/// layout of the same frame and follows scrolling without lag; clicking a lens runs its
/// statement.
fn run_lens_layer(
    editor: Entity<EditorState>,
    lenses: Lenses,
    view: WeakEntity<QueryView>,
    accent: Hsla,
    family: SharedString,
) -> impl IntoElement {
    let paint_family = family.clone();
    canvas(
        move |_, window, cx| {
            let state = editor.read(cx);
            let Some(line_height) = state.line_height() else {
                return Vec::new();
            };
            let font_size = window.rem_size() * (LENS_FONT_PX / 16.0);
            let mut placed: Vec<(Bounds<Pixels>, Hitbox, String)> = Vec::new();
            let mut line_end: Option<(usize, Pixels)> = None;
            for lens in lenses.borrow().iter() {
                let Some(row) = state.row_bounds(lens.line) else {
                    continue;
                };
                let x = match line_end {
                    // A second statement on the same line goes after ` | `.
                    Some((line, end)) if line == lens.line => end,
                    _ => match state.range_to_bounds(&(lens.offset..lens.offset)) {
                        Some(at) => at.origin.x,
                        None => continue,
                    },
                };
                let width = window
                    .text_system()
                    .shape_line(
                        LENS_LABEL.into(),
                        font_size,
                        &[lens_run(&family, accent, LENS_LABEL.len(), false)],
                        None,
                    )
                    .width;
                let bounds = Bounds::new(
                    point(x, row.origin.y - line_height),
                    size(width, line_height),
                );
                let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
                let separator = window
                    .text_system()
                    .shape_line(
                        LENS_SEPARATOR.into(),
                        font_size,
                        &[lens_run(&family, accent, LENS_SEPARATOR.len(), false)],
                        None,
                    )
                    .width;
                line_end = Some((lens.line, x + width + separator));
                placed.push((bounds, hitbox, lens.statement.clone()));
            }
            placed
        },
        move |_, placed, window, cx| {
            let family = paint_family;
            let font_size = window.rem_size() * (LENS_FONT_PX / 16.0);
            let mut previous: Option<Bounds<Pixels>> = None;
            for (bounds, hitbox, statement) in placed {
                let hovered = hitbox.is_hovered(window);
                if hovered {
                    window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
                }
                // ` | ` between two lenses on one line.
                if let Some(before) = previous.filter(|b| b.origin.y == bounds.origin.y) {
                    let separator = window.text_system().shape_line(
                        LENS_SEPARATOR.into(),
                        font_size,
                        &[lens_run(&family, accent, LENS_SEPARATOR.len(), false)],
                        None,
                    );
                    let _ = separator.paint(
                        point(before.right(), bounds.origin.y),
                        bounds.size.height,
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }
                previous = Some(bounds);
                let label = window.text_system().shape_line(
                    LENS_LABEL.into(),
                    font_size,
                    &[lens_run(&family, accent, LENS_LABEL.len(), hovered)],
                    None,
                );
                let _ = label.paint(
                    bounds.origin,
                    bounds.size.height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                );
                let view = view.clone();
                let click = hitbox.clone();
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble
                        && event.button == MouseButton::Left
                        && click.is_hovered(window)
                    {
                        cx.stop_propagation();
                        let statement = statement.clone();
                        let _ = view.update(cx, |this, cx| this.run(statement, None, window, cx));
                    }
                });
                window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, _| {
                    if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) != hovered {
                        window.refresh();
                    }
                });
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

fn lens_run(family: &SharedString, color: Hsla, len: usize, underline: bool) -> TextRun {
    TextRun {
        len,
        font: Font {
            weight: FontWeight::SEMIBOLD,
            ..font(family.clone())
        },
        color,
        background_color: None,
        underline: underline.then(|| UnderlineStyle {
            thickness: px(1.0),
            color: Some(color),
            wavy: false,
        }),
        strikethrough: None,
    }
}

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

/// Monaco accepts the selected suggestion with Tab as well as Enter; the editor widget only
/// knows Enter and would indent instead. While this editor has focus and its suggestion list is
/// open, a plain Tab is turned into the list's Enter before the indent binding sees it.
fn accept_completion_on_tab(
    editor: &Entity<EditorState>,
    view: WeakEntity<QueryView>,
    snippet: Snippet,
    cx: &mut App,
) -> Subscription {
    let editor = editor.downgrade();
    cx.intercept_keystrokes(move |event, window, cx| {
        let key = &event.keystroke;
        let Some(editor) = editor.upgrade() else {
            return;
        };
        if !editor.read(cx).focus_handle(cx).is_focused(window) {
            return;
        }
        let menu_open = editor.read(cx).completion_menu_state().open;
        // ED-08: Escape leaves the snippet; Tab / Shift+Tab move between its stops.
        if key.key == "escape" && !menu_open {
            snippet.borrow_mut().take();
            let _ = view.update(cx, |this, cx| this.mark_snippet(cx));
            return;
        }
        if key.key != "tab" {
            return;
        }
        let shift_only = key.modifiers.shift
            && !(key.modifiers.control || key.modifiers.alt || key.modifiers.platform);
        if !menu_open && snippet.borrow().is_some() && (shift_only || !key.modifiers.modified()) {
            let _ = view.update(cx, |this, cx| this.step_snippet(!shift_only, cx));
            cx.stop_propagation();
            return;
        }
        if key.modifiers.modified() || !menu_open {
            return;
        }
        let accepted = editor.update(cx, |state, cx| {
            state.route_overlay_action(
                Box::new(gpui_kit::component::input::Enter {
                    secondary: false,
                    shift: false,
                }),
                window,
                cx,
            )
        });
        if accepted {
            cx.stop_propagation();
        }
    })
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

    fn engine(&self, cx: &App) -> String {
        self.session.read(cx).connection().db_type.clone()
    }

    fn connection(&self, cx: &App) -> Connection {
        self.session.read(cx).connection().clone()
    }

    fn text_changed(&mut self, cx: &mut Context<Self>) {
        let engine = self.engine(cx);
        let text = self.text(cx);
        self.statements = model::statement_count(&text, &engine);
        *self.minimap_blocks.borrow_mut() = super::minimap::blocks(&text);
        // ED-11: parentheses coloured by depth (`bracketPairColorization`).
        let brackets = super::brackets::scan(&text, &engine);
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
        let lenses = model::run_lenses(&text, &engine);
        if *self.lenses.borrow() != lenses {
            *self.lenses.borrow_mut() = lenses;
            self.editor.update(cx, |e, cx| e.refresh_spacers(cx));
        }
        self.refresh_cursor(cx);
        cx.notify();
    }

    /// ED-14: opens the command palette over the editor (F1).
    pub fn show_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::input as ed;
        let focus = self.editor.read(cx).focus_handle(cx);
        let primary = crate::ui::keys::KEYS.chord(crate::ui::keys::KEYS.enter);
        // (label, action, label when the action has no key binding of its own)
        // Not exported by the editor component; built from their registered names.
        let named = |name: &str, cx: &App| {
            cx.build_action(name, None)
                .unwrap_or_else(|_| Box::new(gpui_kit::NoAction))
        };
        let mut entries: Vec<(&'static str, Box<dyn Action>, Option<String>)> = vec![
            ("Run Statement", Box::new(RunStatement), Some(primary)),
            ("Run All Statements", Box::new(RunAll), None),
            ("Save Query", Box::new(SaveQuery), None),
            ("Format Document", Box::new(FormatSql), None),
            ("Toggle Line Comment", Box::new(ToggleLineComment), None),
            (
                "Add Selection To Next Find Match",
                Box::new(AddNextOccurrence),
                None,
            ),
            (
                "Select All Occurrences of Find Match",
                Box::new(SelectAllOccurrences),
                None,
            ),
            ("Move Line Up", Box::new(MoveLinesUp), None),
            ("Move Line Down", Box::new(MoveLinesDown), None),
            ("Copy Line Up", Box::new(CopyLinesUp), None),
            ("Copy Line Down", Box::new(CopyLinesDown), None),
            ("Delete Line", Box::new(DeleteLines), None),
            ("Add Cursor Above", named("input::AddCursorAbove", cx), None),
            ("Add Cursor Below", named("input::AddCursorBelow", cx), None),
            ("Find", Box::new(ed::Search), None),
            ("Replace", Box::new(ed::Replace), None),
            ("Trigger Suggest", Box::new(ed::ShowCompletions), None),
            ("Select All", Box::new(ed::SelectAll), None),
            ("Undo", Box::new(ed::Undo), None),
            ("Redo", Box::new(ed::Redo), None),
        ];
        entries.retain(|(_, action, _)| !action.as_any().is::<gpui_kit::NoAction>());
        let commands = entries
            .into_iter()
            .map(|(label, action, fallback)| super::palette::Command {
                label,
                keys: window
                    .highest_precedence_binding_for_action_in(action.as_ref(), &focus)
                    .map(|b| super::palette::key_label(&b))
                    .or(fallback),
                action,
            })
            .collect();
        let palette = cx.new(|cx| super::palette::CommandPalette::new(commands, window, cx));
        let subscription = cx.subscribe_in(
            &palette,
            window,
            |this, _, event: &super::palette::PaletteEvent, window, cx| {
                this.palette = None;
                this.focus_editor(window, cx);
                if let super::palette::PaletteEvent::Run(action) = event {
                    window.dispatch_action(action.boxed_clone(), cx);
                }
                cx.notify();
            },
        );
        self.palette = Some((palette, subscription));
        cx.notify();
    }

    /// The caret layer's state (ED-17).
    pub fn caret(&self) -> std::cell::Ref<'_, super::caret::CaretState> {
        self.caret.borrow()
    }

    /// The open command palette, if any.
    pub fn command_palette(&self) -> Option<&Entity<super::palette::CommandPalette>> {
        self.palette.as_ref().map(|(p, _)| p)
    }

    /// Ctrl+D: selects the word at the caret, then adds its next occurrence.
    pub fn add_next_occurrence(&mut self, cx: &mut Context<Self>) {
        let (text, current) = {
            let state = self.editor.read(cx);
            let current: Vec<_> = state.selections().into_iter().map(|(r, _)| r).collect();
            (state.value().to_string(), current)
        };
        // Keep the order Ctrl+D added them in while the editor still has exactly those.
        let (order, words) = {
            let (order, words) = &self.occurrences;
            let mut a = order.clone();
            let mut b = current.clone();
            a.sort_by_key(|r| r.start);
            b.sort_by_key(|r| r.start);
            if a == b && !a.is_empty() {
                (order.clone(), *words)
            } else {
                (current[..1].to_vec(), false)
            }
        };
        if let Some((next, words)) = super::editing::add_next_occurrence(&text, &order, words) {
            self.apply_selections(&next, cx);
            self.occurrences = (next, words);
        }
    }

    /// Ctrl+Shift+L: selects every occurrence of the selection or of the word at the caret.
    pub fn select_all_occurrences(&mut self, cx: &mut Context<Self>) {
        let (text, active) = {
            let state = self.editor.read(cx);
            (state.value().to_string(), state.selected_range())
        };
        if let Some(all) = super::editing::all_occurrences(&text, &active) {
            self.apply_selections(&all, cx);
        }
    }

    /// Sets the selections with the newest one active (the editor scrolls to the active one).
    fn apply_selections(&mut self, ranges: &[std::ops::Range<usize>], cx: &mut Context<Self>) {
        let mut ordered: Vec<_> = ranges.iter().cloned().map(|r| (r, false)).collect();
        if let Some(newest) = ordered.pop() {
            ordered.insert(0, newest);
        }
        self.editor
            .update(cx, |e, cx| e.set_selections(ordered, cx));
    }

    /// Runs a whole-line command over the current selections as one undoable change.
    fn line_edit(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        command: impl FnOnce(&str, &[std::ops::Range<usize>]) -> Option<super::editing::Edit>,
    ) {
        let (text, selections) = {
            let state = self.editor.read(cx);
            let selections: Vec<_> = state.selections().into_iter().map(|(r, _)| r).collect();
            (state.value().to_string(), selections)
        };
        let Some(edit) = command(&text, &selections) else {
            return;
        };
        self.editor.update(cx, |e, cx| {
            e.set_selected_range(edit.range.clone(), cx);
            e.replace(edit.text.clone(), window, cx);
            e.set_selections(
                edit.selections.into_iter().map(|r| (r, false)).collect(),
                cx,
            );
        });
    }

    /// ED-08: starts a snippet's tab stops when an offered snippet was just inserted, and keeps a
    /// running one in step with the edits made in its placeholders.
    fn snippet_edits(
        &mut self,
        event: &gpui_kit::component::input::InputEditsEvent,
        cx: &mut Context<Self>,
    ) {
        let edits = event.edits();
        let running = self.snippet.borrow().is_some();
        if running {
            let mut session = self.snippet.borrow_mut();
            let alive = edits.iter().all(|(e, _)| {
                session
                    .as_mut()
                    .is_some_and(|s| s.edited(e.start_byte, e.old_end_byte, e.new_end_byte))
            });
            if !alive {
                session.take();
            }
        } else if let [(edit, after)] = edits {
            if edit.new_end_byte > after.len() || edit.start_byte > edit.new_end_byte {
                return;
            }
            let inserted = after.slice(edit.start_byte..edit.new_end_byte).to_string();
            let found = self.offered_snippets.borrow().iter().find_map(|raw| {
                let parsed = dbplus_core::features::completion::parse_snippet(raw);
                (!parsed.stops.is_empty() && parsed.text == inserted).then_some(parsed)
            });
            if let Some(parsed) = found {
                self.offered_snippets.borrow_mut().clear();
                match super::snippet::SnippetSession::start(&parsed, edit.start_byte) {
                    Ok(session) => {
                        *self.snippet.borrow_mut() = Some(session);
                        self.select_snippet_stop(cx);
                    }
                    Err(caret) => self.editor.update(cx, |e, cx| {
                        e.set_selected_range(caret..caret, cx);
                    }),
                }
            }
        }
        self.mark_snippet(cx);
    }

    /// Moves to the next (or previous) tab stop; the final stop ends the snippet.
    fn step_snippet(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(session) = self.snippet.borrow_mut().as_mut() {
            if forward {
                session.next();
            } else {
                session.prev();
            }
        }
        self.select_snippet_stop(cx);
        self.mark_snippet(cx);
    }

    fn select_snippet_stop(&mut self, cx: &mut Context<Self>) {
        let Some((ranges, finished)) = self
            .snippet
            .borrow()
            .as_ref()
            .map(|s| (s.selections().to_vec(), s.finished()))
        else {
            return;
        };
        if finished {
            self.snippet.borrow_mut().take();
        }
        self.editor.update(cx, |e, cx| {
            e.set_selections(ranges.into_iter().map(|r| (r, false)).collect(), cx);
        });
    }

    /// Placeholders still ahead get Monaco's `editor.snippetTabstopHighlightBackground` tint.
    fn mark_snippet(&mut self, cx: &mut Context<Self>) {
        let accent = cx.global::<AppTheme>().tokens().accent_primary;
        let marks = self
            .snippet
            .borrow()
            .as_ref()
            .map(|s| {
                s.pending()
                    .filter(|r| !r.is_empty())
                    .map(|r| {
                        RangeDecoration::new(r.clone())
                            .with_style(RangeDecorationStyle::Fill)
                            .with_color(hsla(accent.with_alpha(0.2)))
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.snippet_marks.set(marks, cx);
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
        let current = model::current_statement(&text, caret, range.start != range.end, &engine);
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

    /// Ctrl+Enter: the selection, or the statement at the caret.
    pub fn run_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (text, caret, range) = {
            let state = self.editor.read(cx);
            (
                state.value().to_string(),
                state.cursor(),
                state.selected_range(),
            )
        };
        let engine = self.engine(cx);
        if let Some(query) =
            model::statement_to_run(&text, caret, (range.start, range.end), &engine)
        {
            self.run(query, None, window, cx);
        }
    }

    /// Ctrl+Shift+Enter: every statement in the editor.
    pub fn run_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text(cx);
        if !text.trim().is_empty() {
            self.run(text, None, window, cx);
        }
    }

    pub fn run_relaxed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text(cx);
        if !text.trim().is_empty() {
            self.run(text, Some(RELAX_CONFIRMATION.into()), window, cx);
        }
    }

    pub fn run(
        &mut self,
        query: String,
        budget_override: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if query.trim().is_empty() || self.output.loading {
            return;
        }
        let Some(session_id) = self.session.read(cx).session_id().map(str::to_string) else {
            return;
        };
        self.output = Output {
            loading: true,
            ..Output::default()
        };
        self.sequence += 1;
        let sequence = self.sequence;
        let started = Instant::now();
        let backend = cx.global::<Services>().backend.clone();
        let first = {
            let (id, q, b) = (session_id.clone(), query.clone(), budget_override.clone());
            backend.call(move |s| async move {
                dbplus_core::ops::db_ops::execute_query(&s, id, q, b, None).await
            })
        };
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let mut result = first.await;
            if let Err(error) = &result {
                if let Some((phrase, reason)) = model::parse_safety_confirmation(error) {
                    let ask = this.update_in(cx, |_, window, cx| {
                        dialogs::typed_confirm(
                            window,
                            cx,
                            DialogOptions::new("Confirm risky query", reason)
                                .confirm_label("Run query")
                                .danger(),
                            phrase.clone(),
                        )
                    });
                    let confirmed = match ask {
                        Ok(ask) => ask.await,
                        Err(_) => return,
                    };
                    result = if confirmed {
                        let (id, q, b, p) = (
                            session_id.clone(),
                            query.clone(),
                            budget_override.clone(),
                            phrase,
                        );
                        backend
                            .call(move |s| async move {
                                dbplus_core::ops::db_ops::execute_query(&s, id, q, b, Some(p)).await
                            })
                            .await
                    } else {
                        Err(
                            "Risky query cancelled because the confirmation phrase did not match."
                                .to_string(),
                        )
                    };
                }
            }
            let duration = started.elapsed().as_millis() as u64;
            let _ = this.update(cx, |this, cx| {
                if this.sequence != sequence {
                    return;
                }
                let rows = result
                    .as_ref()
                    .ok()
                    .and_then(|sets| sets.last())
                    .map_or(0, |set| set.rows.len());
                let error = result.as_ref().err().cloned();
                this.output = match result {
                    Ok(sets) => Output {
                        loading: false,
                        sets,
                        error: None,
                        duration_ms: Some(duration),
                    },
                    Err(error) => Output {
                        loading: false,
                        sets: Vec::new(),
                        error: Some(error),
                        duration_ms: Some(duration),
                    },
                };
                this.show_run(cx);
                cx.emit(QueryViewEvent::Logged {
                    query,
                    ok: error.is_none(),
                    error,
                    rows,
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn show_run(&mut self, cx: &mut Context<Self>) {
        self.view = model::view_after_run(&self.output);
        self.load_grid(cx);
        self.rebuild_menus(cx);
    }

    fn load_grid(&mut self, cx: &mut Context<Self>) {
        let set = match self.view {
            View::Set(i) => self.output.sets.get(i).cloned(),
            View::Messages => None,
        };
        let (columns, rows) = set.map_or((Vec::new(), Vec::new()), |s| (s.columns, s.rows));
        self.grid
            .update(cx, |g, cx| g.set_data(columns, rows, &[], &[], false, cx));
    }

    pub fn select_view(&mut self, view: View, cx: &mut Context<Self>) {
        self.view = view;
        self.load_grid(cx);
        self.rebuild_menus(cx);
        cx.notify();
    }

    fn current_set(&self) -> Option<&QueryResult> {
        match self.view {
            View::Set(i) => self.output.sets.get(i),
            View::Messages => None,
        }
    }

    fn rebuild_menus(&mut self, cx: &mut Context<Self>) {
        let handle = cx.entity().downgrade();
        for (menu, copy) in [(&self.copy_menu, true), (&self.export_menu, false)] {
            let verb = if copy { "Copy" } else { "Export" };
            let entries = [("CSV", Format::Csv), ("JSON", Format::Json)]
                .into_iter()
                .map(|(label, format)| {
                    let h = handle.clone();
                    Entry::Item(ItemSpec::new(
                        format!("{verb} as {label}"),
                        action(move |window, cx| {
                            let _ = h.update(cx, |this, cx| {
                                this.copy_or_export(copy, format, window, cx)
                            });
                        }),
                    ))
                })
                .collect();
            menu.update(cx, |m, cx| m.set_entries(entries, cx));
        }
    }

    fn copy_or_export(
        &mut self,
        copy: bool,
        format: Format,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(set) = self.current_set().cloned() else {
            return;
        };
        if copy {
            self.grid
                .update(cx, |g, cx| g.copy_all_or_checked(format, window, cx));
        } else {
            let checked = self.grid.read(cx).checked_rows();
            let indices = if checked.is_empty() {
                (0..set.rows.len()).collect()
            } else {
                checked
            };
            cx.emit(QueryViewEvent::Export(format, indices, set));
        }
    }

    pub fn format_sql(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text(cx);
        if text.trim().is_empty() {
            return;
        }
        let formatted = dbplus_core::services::sql_format::format_sql(&text, 4);
        if formatted != text {
            self.set_text(formatted, window, cx);
        }
    }

    pub fn toggle_results(&mut self, cx: &mut Context<Self>) {
        self.results_visible = !self.results_visible;
        let target = if self.results_visible { 1.0 } else { 0.0 };
        if cx.reduce_motion() {
            self.results_anim = crate::ui::transition::Transition::new(
                std::time::Duration::from_millis(200),
                crate::ui::easing::ease,
                target,
            );
        } else {
            self.results_anim
                .set_target(target, std::time::Instant::now());
        }
        cx.notify();
    }

    pub fn results_visible(&self) -> bool {
        self.results_visible
    }

    pub fn results_height(&self) -> f32 {
        self.results_height
    }

    /// The pane height drawn now, part way through the open/close transition.
    pub fn drawn_results_height(&self) -> f32 {
        let level = self.results_anim.level(std::time::Instant::now());
        COLLAPSED_HEIGHT + (self.results_height - COLLAPSED_HEIGHT) * level
    }

    fn drag_to(&mut self, y: f32, cx: &mut Context<Self>) {
        if let Some(last) = self.resizing {
            self.results_height = (self.results_height - (y - last)).clamp(100.0, 800.0);
            self.resizing = Some(y);
            cx.notify();
        }
    }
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
                    .child(model::dialect_label(&connection.db_type)),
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

impl QueryView {
    fn results_panel(
        &mut self,
        t: &crate::theme::Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = *t;
        let accent = hsla(t.accent_primary);
        let visible = self.results_visible;
        if self.results_anim.is_animating(std::time::Instant::now()) {
            window.request_animation_frame();
        }
        let drawn_height = self.drawn_results_height();
        let output = self.output.clone();
        let sets = output.sets.clone();
        let view = self.view;
        let has_run = output.has_run();
        let selected = self.grid.read(cx).checked_rows().len();
        let current = self.current_set().cloned();

        let tab = |id: SharedString,
                   glyph: AppIcon,
                   label: String,
                   active: bool,
                   count: Option<String>,
                   dot: bool| {
            h_flex()
                .id(id)
                .flex_none()
                .items_center()
                .gap(r(6.0))
                .px(r(12.0))
                .text_size(r(12.8))
                .text_color(if active {
                    hsla(t.text_primary)
                } else {
                    hsla(t.text_secondary)
                })
                .when(active, |el| el.font_weight(FontWeight::SEMIBOLD))
                .border_b_2()
                .border_color(if active {
                    accent
                } else {
                    gpui_kit::transparent_black()
                })
                .cursor_pointer()
                .child(icon(
                    glyph,
                    14.0,
                    if active {
                        hsla(t.text_primary)
                    } else {
                        hsla(t.text_secondary)
                    },
                ))
                .child(label)
                .when_some(count, |el, c| {
                    el.child(
                        div()
                            .px(r(6.0))
                            .rounded_full()
                            .bg(hsla(t.bg_tertiary))
                            .text_size(r(10.88))
                            .text_color(hsla(t.text_secondary))
                            .child(c),
                    )
                })
                .when(dot, |el| {
                    el.child(div().size(r(7.0)).rounded_full().bg(hsla(t.error)))
                })
        };

        let mut tabs = h_flex().min_w_0().items_stretch().overflow_hidden();
        if sets.is_empty() && output.error.is_none() {
            tabs = tabs.child(tab(
                "tab-results".into(),
                AppIcon::RiTableLine,
                "Results".into(),
                view != View::Messages,
                None,
                false,
            ));
        } else {
            for (i, set) in sets.iter().enumerate() {
                let label = if sets.len() > 1 {
                    format!("Result {}", i + 1)
                } else {
                    "Results".into()
                };
                tabs = tabs.child(
                    tab(
                        SharedString::from(format!("tab-result-{i}")),
                        AppIcon::RiTableLine,
                        label,
                        view == View::Set(i),
                        Some(model::group(set.rows.len() as i64)),
                        false,
                    )
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.select_view(View::Set(i), cx)),
                    ),
                );
            }
        }
        tabs = tabs.child(
            tab(
                "tab-messages".into(),
                AppIcon::RiTerminalBoxLine,
                "Messages".into(),
                view == View::Messages,
                None,
                output.error.is_some(),
            )
            .on_click(cx.listener(|this, _, _, cx| this.select_view(View::Messages, cx))),
        );

        let meta: Option<AnyElement> = if output.loading {
            Some(
                h_flex()
                    .items_center()
                    .gap(r(6.0))
                    .child(crate::ui::spinner::spinner(
                        12.0,
                        None,
                        hsla(t.text_secondary),
                    ))
                    .child("Running…")
                    .into_any_element(),
            )
        } else if has_run {
            let mut text = String::new();
            if let Some(set) = &current {
                text.push_str(&model::plural(set.rows.len(), "row"));
                if output.duration_ms.is_some() {
                    text.push_str(" · ");
                }
            }
            if let Some(ms) = output.duration_ms {
                text.push_str(&format!("{} ms", model::group(ms as i64)));
            }
            Some(div().child(text).into_any_element())
        } else {
            None
        };

        let menu_button = |id: &'static str,
                           glyph: AppIcon,
                           label: &'static str,
                           menu: &Entity<MenuButton>,
                           disabled: bool| {
            let m = menu.clone();
            div()
                .relative()
                .child(
                    h_flex()
                        .id(id)
                        .h(r(24.0))
                        .px(r(8.0))
                        .items_center()
                        .gap(r(5.0))
                        .rounded(r(5.0))
                        .border_1()
                        .border_color(hsla(t.border_color))
                        .bg(hsla(t.bg_primary))
                        .text_size(r(12.16))
                        .text_color(hsla(t.text_primary))
                        .when(disabled, |el| el.opacity(0.5).cursor_not_allowed())
                        .when(!disabled, |el| el.cursor_pointer())
                        .child(icon(glyph, 14.0, hsla(t.text_primary)))
                        .child(label)
                        .when(selected > 0, |el| {
                            el.child(
                                div()
                                    .px(r(6.0))
                                    .rounded_full()
                                    .bg(hsla(t.bg_tertiary))
                                    .text_size(r(10.88))
                                    .text_color(hsla(t.text_secondary))
                                    .child(selected.to_string()),
                            )
                        })
                        .on_mouse_down(MouseButton::Left, {
                            let m = m.clone();
                            move |_, _, cx| {
                                if !disabled {
                                    m.update(cx, |m, _| m.press());
                                }
                            }
                        })
                        .on_click(move |_, window, cx| {
                            if !disabled {
                                m.update(cx, |m, cx| m.clicked(window, cx));
                            }
                        }),
                )
                .child(menu.clone())
        };
        let no_columns = current.as_ref().is_none_or(|s| s.columns.is_empty());

        let header = h_flex()
            .id("results-header")
            .flex_none()
            .h(r(COLLAPSED_HEIGHT))
            .pl(r(4.0))
            .pr(r(8.0))
            .gap(r(12.0))
            .items_stretch()
            .justify_between()
            .bg(hsla(t.bg_secondary))
            .when(visible, |el| {
                el.border_b_1().border_color(hsla(t.border_color))
            })
            .child(tabs)
            .child(
                h_flex()
                    .flex_none()
                    .items_center()
                    .gap(r(6.0))
                    .when_some(meta, |el, m| {
                        el.child(
                            div()
                                .mr(r(4.0))
                                .text_size(r(12.0))
                                .text_color(hsla(t.text_secondary))
                                .child(m),
                        )
                    })
                    .when(visible, |el| {
                        el.child(menu_button(
                            "copy-results",
                            AppIcon::RiFileCopyLine,
                            "Copy",
                            &self.copy_menu,
                            no_columns,
                        ))
                        .child(menu_button(
                            "export-results",
                            AppIcon::RiDownloadLine,
                            "Export",
                            &self.export_menu,
                            no_columns,
                        ))
                    })
                    .child(
                        div()
                            .id("toggle-results")
                            .size(r(26.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(r(5.0))
                            .cursor_pointer()
                            .hover(move |s| s.bg(hsla(t.bg_tertiary)))
                            .child(icon(
                                if visible {
                                    AppIcon::RiArrowDownSLine
                                } else {
                                    AppIcon::RiArrowUpSLine
                                },
                                16.0,
                                hsla(t.text_secondary),
                            ))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_results(cx))),
                    ),
            );

        let body: AnyElement = if !visible {
            div().into_any_element()
        } else if view == View::Messages {
            let mut list = v_flex()
                .id("messages")
                .size_full()
                .px(r(14.0))
                .py(r(10.0))
                .gap(r(6.0))
                .overflow_y_scroll()
                .text_size(r(12.8));
            for message in model::messages(&output) {
                list = list.child(match message.severity {
                    Severity::Muted => div()
                        .text_color(hsla(t.text_muted))
                        .child(message.text)
                        .into_any_element(),
                    Severity::Ok => h_flex()
                        .items_start()
                        .gap(r(8.0))
                        .text_color(hsla(t.text_primary))
                        .child(icon(AppIcon::RiCheckboxCircleLine, 16.0, hsla(t.success)))
                        .child(message.text)
                        .into_any_element(),
                    Severity::Error => h_flex()
                        .items_start()
                        .gap(r(8.0))
                        .px(r(10.0))
                        .py(r(8.0))
                        .rounded(r(4.0))
                        .border_l_2()
                        .border_color(hsla(t.error))
                        .bg(hsla(t.error.with_alpha(0.08)))
                        .text_color(hsla(t.text_primary))
                        .child(icon(AppIcon::RiErrorWarningLine, 16.0, hsla(t.error)))
                        .child(div().flex_1().min_w_0().child(message.text))
                        .into_any_element(),
                });
            }
            list.into_any_element()
        } else if let Some(set) = &current {
            if set.columns.is_empty() {
                empty_state(
                    &t,
                    AppIcon::RiCheckboxCircleLine,
                    "Statement executed. It returned no rows.",
                    None,
                )
            } else {
                self.grid.clone().into_any_element()
            }
        } else if output.loading {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(crate::ui::spinner::spinner(
                    22.0,
                    None,
                    hsla(t.accent_primary),
                ))
                .into_any_element()
        } else {
            empty_state(
                &t,
                AppIcon::RiTableLine,
                "Run a query to see its results here.",
                Some(format!(
                    "{} {} runs the statement at the cursor",
                    KEYS.primary, KEYS.enter
                )),
            )
        };

        v_flex()
            .relative()
            .flex_none()
            .h(r(drawn_height))
            .when(visible, |el| el.min_h(r(MIN_HEIGHT)))
            .bg(hsla(t.bg_primary))
            .border_t_1()
            .border_color(hsla(t.border_color))
            .when(visible, |el| {
                el.child(
                    div()
                        .id("results-resize")
                        .absolute()
                        .top(px(-3.0))
                        .left_0()
                        .right_0()
                        .h(px(6.0))
                        .cursor(CursorStyle::ResizeUpDown)
                        .hover(move |s| s.bg(hsla(t.accent_primary.with_alpha(0.35))))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, event: &MouseDownEvent, _, _| {
                                this.resizing = Some(f32::from(event.position.y));
                            }),
                        ),
                )
            })
            .child(header)
            .child(div().flex_1().min_h_0().overflow_hidden().child(body))
    }
}

fn empty_state(
    t: &crate::theme::Tokens,
    glyph: AppIcon,
    text: &str,
    hint: Option<String>,
) -> AnyElement {
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap(r(6.0))
        .text_color(hsla(t.text_secondary))
        .child(icon(glyph, 22.0, hsla(t.text_secondary)))
        .child(text.to_string())
        .when_some(hint, |el, h| {
            el.child(div().text_color(hsla(t.text_muted)).child(h))
        })
        .into_any_element()
}
