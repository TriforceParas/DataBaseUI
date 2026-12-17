//! Layers drawn over the editor: the current-statement band, bracket colours and guides, and the
//! inline Run lenses.

use super::*;

/// Tints the rows of the statement Run would execute (`.db-current-statement`).
pub(super) struct StatementBand {
    pub(super) rows: std::rc::Rc<std::cell::RefCell<Option<std::ops::Range<usize>>>>,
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

/// The minimap's colours: `defineAppThemes` token colours, softened as Monaco's blocks are, and
/// `minimapSlider.background` (the scrollbar slider at half its alpha).
pub(super) fn minimap_colors(
    t: &crate::theme::Tokens,
    cx: &App,
) -> crate::workspace::query::minimap::Colors {
    let light = cx.global::<AppTheme>().0.mode == crate::theme::Mode::Light;
    let block = |c: Hsla| c.opacity(0.6);
    let fixed = |dark: u32, light_rgb: u32| -> Hsla {
        gpui_kit::rgb(if light { light_rgb } else { dark }).into()
    };
    crate::workspace::query::minimap::Colors {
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

pub(super) fn bracket_colour(depth: Option<usize>, cx: &App) -> Hsla {
    let light = cx.global::<AppTheme>().0.mode == crate::theme::Mode::Light;
    let rgb = crate::workspace::query::brackets::colour(depth, light);
    let mut colour: Hsla = gpui_kit::rgb(rgb).into();
    if depth.is_none() {
        // `editorBracketHighlight.unexpectedBracket.foreground`: rgba(255, 18, 18, 0.8).
        colour.a = 0.8;
    }
    colour
}

/// ED-11: the active bracket-pair guide, a 1 px line in the pair's colour down the left of the
/// innermost multi-line pair around the caret. Drawn after the editor, like the Run lenses.
pub(super) fn bracket_guide_layer(
    editor: Entity<EditorState>,
    brackets: Brackets,
) -> impl IntoElement {
    canvas(
        move |_, _, cx| {
            let state = editor.read(cx);
            let caret = state.cursor();
            let (open, close, depth) =
                crate::workspace::query::brackets::enclosing_pair(&brackets.borrow(), caret)?;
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
pub(super) struct RunLensRows {
    pub(super) lenses: Lenses,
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
pub(super) const LENS_FONT_PX: f32 = 13.5 * 0.9;
pub(super) const LENS_LABEL: &str = "▶ Run";
pub(super) const LENS_SEPARATOR: &str = " | ";

/// Paints the lenses into their spacer rows. It is drawn after the editor, so it reads the
/// layout of the same frame and follows scrolling without lag; clicking a lens runs its
/// statement.
pub(super) fn run_lens_layer(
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

pub(super) fn lens_run(family: &SharedString, color: Hsla, len: usize, underline: bool) -> TextRun {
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
