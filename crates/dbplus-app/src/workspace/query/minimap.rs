//! ED-09: the editor minimap, as Monaco draws it with `minimap: { renderCharacters: false,
//! maxColumn: 80, showSlider: 'mouseover' }`: each line a row of blocks (1 px per column, 3 px per
//! line, 2 px tall) in its tokens' colours, 80 columns wide, to the right of the text. It scrolls
//! proportionally with the editor; hovering shows the slider over the visible part; a click
//! centres the clicked line, dragging the slider scrolls, the wheel scrolls the editor.

use std::cell::RefCell;
use std::rc::Rc;

use dbplus_core::features::completion_data::SQL_KEYWORDS;
use gpui_kit::component::input::EditorState;
use gpui_kit::*;

/// Monaco at scale 1: 1 px per column, 3 px per line (`baseCharHeight` for blocks), blocks 2 px.
pub const COLUMN: f32 = 1.0;
pub const LINE: f32 = 3.0;
pub const BLOCK: f32 = 2.0;
pub const MAX_COLUMN: usize = 80;
pub const WIDTH: f32 = MAX_COLUMN as f32 * COLUMN;
const TAB: usize = 4;

/// Token kinds, coloured as `defineAppThemes` colours them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Keyword,
    String,
    Number,
    Comment,
    Punctuation,
    Identifier,
}

/// A run of non-blank characters of one kind: columns `start..end` (tabs expanded).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    pub start: usize,
    pub end: usize,
    pub kind: Kind,
}

fn is_keyword(word: &str) -> bool {
    SQL_KEYWORDS
        .iter()
        .any(|k| !k.contains(' ') && k.eq_ignore_ascii_case(word))
}

/// The blocks of every line of `text`, clipped to [`MAX_COLUMN`]. Block comments carry across
/// lines; strings and quoted identifiers end at the line end, as the minimap only needs colour.
pub fn blocks(text: &str) -> Vec<Vec<Block>> {
    let mut in_comment = false;
    text.split('\n')
        .map(|line| {
            let mut out: Vec<Block> = Vec::new();
            let chars: Vec<char> = line.chars().collect();
            let mut col = 0;
            let mut i = 0;
            let push = |out: &mut Vec<Block>, start: usize, end: usize, kind: Kind| {
                let end = end.min(MAX_COLUMN);
                if start >= end {
                    return;
                }
                match out.last_mut() {
                    Some(last) if last.kind == kind && last.end == start => last.end = end,
                    _ => out.push(Block { start, end, kind }),
                }
            };
            // Columns of `chars[from..to]`, pushing non-blank runs as `kind`.
            let run = |out: &mut Vec<Block>, col: &mut usize, from: usize, to: usize, kind| {
                for c in &chars[from..to] {
                    let width = if *c == '\t' { TAB - *col % TAB } else { 1 };
                    if !c.is_whitespace() {
                        push(out, *col, *col + width, kind);
                    }
                    *col += width;
                }
            };
            while i < chars.len() {
                let c = chars[i];
                let rest = |n: usize| chars.get(i + n).copied();
                let (end, kind) = if in_comment {
                    let mut j = i;
                    while j < chars.len() && !(chars[j] == '*' && chars.get(j + 1) == Some(&'/')) {
                        j += 1;
                    }
                    if j < chars.len() {
                        in_comment = false;
                        j += 2;
                    }
                    (j, Kind::Comment)
                } else if c == '-' && rest(1) == Some('-') || c == '#' {
                    (chars.len(), Kind::Comment)
                } else if c == '/' && rest(1) == Some('*') {
                    in_comment = true;
                    continue_comment(&chars, i + 2, &mut in_comment)
                } else if matches!(c, '\'' | '"' | '`') {
                    let mut j = i + 1;
                    while j < chars.len() && chars[j] != c {
                        j += 1;
                    }
                    let kind = if c == '\'' {
                        Kind::String
                    } else {
                        Kind::Identifier
                    };
                    ((j + 1).min(chars.len()), kind)
                } else if c.is_ascii_digit() {
                    let mut j = i;
                    while j < chars.len() && (chars[j].is_ascii_alphanumeric() || chars[j] == '.') {
                        j += 1;
                    }
                    (j, Kind::Number)
                } else if c.is_alphanumeric() || c == '_' {
                    let mut j = i;
                    while j < chars.len() && (chars[j].is_alphanumeric() || chars[j] == '_') {
                        j += 1;
                    }
                    let word: String = chars[i..j].iter().collect();
                    let kind = if is_keyword(&word) {
                        Kind::Keyword
                    } else {
                        Kind::Identifier
                    };
                    (j, kind)
                } else {
                    (i + 1, Kind::Punctuation)
                };
                run(&mut out, &mut col, i, end, kind);
                i = end;
                if col >= MAX_COLUMN {
                    break;
                }
            }
            out
        })
        .collect()
}

/// The end of a block comment opened before `from` on this line (`in_comment` stays set when
/// it runs past the line).
fn continue_comment(chars: &[char], from: usize, in_comment: &mut bool) -> (usize, Kind) {
    let mut j = from;
    while j < chars.len() {
        if chars[j] == '*' && chars.get(j + 1) == Some(&'/') {
            *in_comment = false;
            return (j + 2, Kind::Comment);
        }
        j += 1;
    }
    (chars.len(), Kind::Comment)
}

/// Where things sit in a minimap `height` tall over an editor showing `viewport` of `content`
/// pixels scrolled `scroll` down (all positive), with `line_height` per editor line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geometry {
    /// How far the minimap's own content is scrolled.
    pub offset: f32,
    pub slider_top: f32,
    pub slider_height: f32,
    /// Pixels of minimap per pixel of editor content.
    pub ratio: f32,
    /// How far the slider moves per pixel of editor scroll.
    pub slider_speed: f32,
}

pub fn geometry(
    lines: usize,
    line_height: f32,
    viewport: f32,
    content: f32,
    scroll: f32,
    height: f32,
) -> Geometry {
    let ratio = LINE / line_height.max(1.0);
    let minimap_content = lines as f32 * LINE;
    let max_scroll = (content - viewport).max(0.0);
    let fraction = if max_scroll > 0.0 {
        scroll / max_scroll
    } else {
        0.0
    };
    // Monaco's `proportional` size: the minimap scrolls only when its lines overflow it.
    let overflow = (minimap_content - height).max(0.0);
    let offset = overflow * fraction;
    Geometry {
        offset,
        slider_top: scroll * ratio - offset,
        slider_height: (viewport * ratio).min(height),
        ratio,
        slider_speed: if max_scroll > 0.0 {
            ratio - overflow / max_scroll
        } else {
            ratio
        },
    }
}

/// The editor scroll that puts minimap `y` (from the minimap's top) at the centre of the view.
pub fn scroll_for(g: &Geometry, y: f32, viewport: f32, content: f32) -> f32 {
    let editor_y = (y + g.offset) / g.ratio;
    (editor_y - viewport / 2.0).clamp(0.0, (content - viewport).max(0.0))
}

#[derive(Default)]
pub struct MinimapState {
    /// Dragging the slider: the pointer's distance from the slider top.
    drag: Option<f32>,
}

pub type SharedBlocks = Rc<RefCell<Vec<Vec<Block>>>>;

pub struct Colors {
    pub background: Hsla,
    pub keyword: Hsla,
    pub string: Hsla,
    pub number: Hsla,
    pub comment: Hsla,
    pub punctuation: Hsla,
    pub identifier: Hsla,
    pub slider: Hsla,
    pub slider_hover: Hsla,
}

/// The minimap, a fixed-width column beside the editor.
pub fn minimap(
    editor: Entity<EditorState>,
    blocks: SharedBlocks,
    colors: Colors,
) -> impl IntoElement {
    let state: Rc<RefCell<MinimapState>> = Rc::new(RefCell::new(MinimapState::default()));
    let measure = editor.clone();
    let count = blocks.clone();
    canvas(
        move |bounds, window, cx| {
            let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);
            let e = measure.read(cx);
            let line_height = f32::from(e.line_height().unwrap_or(px(21.0)));
            let viewport = f32::from(e.input_bounds().size.height);
            let content = e.content_height_f64() as f32;
            let scroll = -e.scroll_y_f64() as f32;
            let lines = count.borrow().len();
            let g = geometry(
                lines,
                line_height,
                viewport,
                content,
                scroll,
                f32::from(bounds.size.height),
            );
            (hitbox, g, viewport, content)
        },
        move |bounds, (hitbox, g, viewport, content), window, _| {
            window.paint_quad(fill(bounds, colors.background));
            let colour = |kind| match kind {
                Kind::Keyword => colors.keyword,
                Kind::String => colors.string,
                Kind::Number => colors.number,
                Kind::Comment => colors.comment,
                Kind::Punctuation => colors.punctuation,
                Kind::Identifier => colors.identifier,
            };
            let first = (g.offset / LINE) as usize;
            let visible = (f32::from(bounds.size.height) / LINE) as usize + 2;
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                for (i, line) in blocks.borrow().iter().enumerate().skip(first).take(visible) {
                    let y = bounds.origin.y + px(i as f32 * LINE - g.offset);
                    for b in line {
                        let x = bounds.origin.x + px(b.start as f32 * COLUMN);
                        let w = px((b.end - b.start) as f32 * COLUMN);
                        window.paint_quad(fill(
                            Bounds::new(point(x, y), size(w, px(BLOCK))),
                            colour(b.kind),
                        ));
                    }
                }
                let dragging = state.borrow().drag.is_some();
                if hitbox.is_hovered(window) || dragging {
                    let slider = Bounds::new(
                        point(bounds.origin.x, bounds.origin.y + px(g.slider_top)),
                        size(bounds.size.width, px(g.slider_height)),
                    );
                    let hover = dragging || slider.contains(&window.mouse_position());
                    window.paint_quad(fill(
                        slider,
                        if hover {
                            colors.slider_hover
                        } else {
                            colors.slider
                        },
                    ));
                }
            });
            window.set_cursor_style(CursorStyle::Arrow, &hitbox);

            let top = bounds.origin.y;
            let scroll_to = {
                let editor = editor.clone();
                move |y: f32, cx: &mut App| {
                    editor.update(cx, |e, cx| e.set_scroll_y_f64(-f64::from(y), cx));
                }
            };
            {
                let (state, hitbox, scroll_to) = (state.clone(), hitbox.clone(), scroll_to.clone());
                window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble
                        || event.button != MouseButton::Left
                        || !hitbox.is_hovered(window)
                    {
                        return;
                    }
                    let y = f32::from(event.position.y - top);
                    let on_slider = y >= g.slider_top && y <= g.slider_top + g.slider_height;
                    if on_slider {
                        state.borrow_mut().drag = Some(y - g.slider_top);
                    } else {
                        // A click centres the clicked line, then the slider can be dragged.
                        scroll_to(scroll_for(&g, y, viewport, content), cx);
                        state.borrow_mut().drag = Some(g.slider_height / 2.0);
                    }
                    cx.stop_propagation();
                    window.refresh();
                });
            }
            {
                let (state, scroll_to) = (state.clone(), scroll_to.clone());
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    let Some(grab) = state.borrow().drag else {
                        return;
                    };
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    if !event.dragging() {
                        state.borrow_mut().drag = None;
                        return;
                    }
                    // The slider follows the pointer.
                    let y = f32::from(event.position.y - top) - grab;
                    let span = (content - viewport).max(0.0);
                    let target = (y / g.slider_speed.max(f32::EPSILON)).clamp(0.0, span);
                    scroll_to(target, cx);
                    window.refresh();
                });
            }
            {
                let state = state.clone();
                window.on_mouse_event(move |_: &MouseUpEvent, _, window, _| {
                    if state.borrow_mut().drag.take().is_some() {
                        window.refresh();
                    }
                });
            }
            {
                let editor = editor.clone();
                let hitbox = hitbox.clone();
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble || !hitbox.is_hovered(window) {
                        return;
                    }
                    editor.update(cx, |e, cx| {
                        let lh = e.line_height().unwrap_or(px(21.0));
                        let dy = f64::from(f32::from(event.delta.pixel_delta(lh).y));
                        e.scroll_by_y_f64(dy, cx);
                    });
                    cx.stop_propagation();
                });
            }
        },
    )
    .flex_none()
    .w(px(WIDTH))
    .h_full()
}

#[cfg(test)]
mod tests {
    use super::{blocks, geometry, scroll_for, Block, Kind};

    fn kinds(line: &[Block]) -> Vec<(usize, usize, Kind)> {
        line.iter().map(|b| (b.start, b.end, b.kind)).collect()
    }

    #[test]
    fn lines_become_coloured_blocks() {
        let b = blocks("SELECT a, 'x y' -- c\n\tfrom t where n = 12");
        assert_eq!(
            kinds(&b[0]),
            vec![
                (0, 6, Kind::Keyword),
                (7, 8, Kind::Identifier),
                (8, 9, Kind::Punctuation),
                (10, 12, Kind::String),
                (13, 15, Kind::String),
                (16, 18, Kind::Comment),
                (19, 20, Kind::Comment),
            ]
        );
        // A tab is four columns; blanks leave gaps.
        assert_eq!(
            b[1][0],
            Block {
                start: 4,
                end: 8,
                kind: Kind::Keyword
            }
        );
        assert_eq!(b[1].last().unwrap().kind, Kind::Number);
    }

    #[test]
    fn block_comments_run_across_lines() {
        let b = blocks("select /* one\ntwo */ x");
        assert_eq!(b[0].last().unwrap().kind, Kind::Comment);
        assert_eq!(
            kinds(&b[1]),
            vec![
                (0, 3, Kind::Comment),
                (4, 6, Kind::Comment),
                (7, 8, Kind::Identifier)
            ]
        );
    }

    #[test]
    fn long_lines_stop_at_80_columns() {
        let b = blocks(&"x".repeat(200));
        assert_eq!(kinds(&b[0]), vec![(0, 80, Kind::Identifier)]);
    }

    #[test]
    fn the_minimap_scrolls_only_when_its_lines_overflow() {
        // 100 lines of 21 px in a 420 px view: the minimap (300 px of lines) fits in 500 px.
        let g = geometry(100, 21.0, 420.0, 2100.0, 0.0, 500.0);
        assert_eq!((g.offset, g.slider_top), (0.0, 0.0));
        assert!((g.slider_height - 60.0).abs() < 0.01, "20 lines of 3 px");
        let g = geometry(100, 21.0, 420.0, 2100.0, 1680.0, 500.0);
        assert!((g.slider_top - 240.0).abs() < 0.01, "scrolled to the end");
        // 1000 lines (3000 px) in 500 px: at the end the minimap is scrolled 2500 px.
        let g = geometry(1000, 21.0, 420.0, 21000.0, 20580.0, 500.0);
        assert!((g.offset - 2500.0).abs() < 0.01);
        assert!((g.slider_top + g.slider_height - 500.0).abs() < 0.01);
        // Dragging inverts the slider's movement: its top at y means scroll y / speed.
        assert!((g.slider_top / g.slider_speed - 20580.0).abs() < 1.0);
    }

    #[test]
    fn a_click_centres_the_clicked_line() {
        let g = geometry(100, 21.0, 420.0, 2100.0, 0.0, 500.0);
        // Minimap y 150 is line 50 (editor y 1050): centred, the view starts at 840.
        assert!((scroll_for(&g, 150.0, 420.0, 2100.0) - 840.0).abs() < 0.01);
        assert!((scroll_for(&g, 0.0, 420.0, 2100.0) - 0.0).abs() < 0.01);
        assert!((scroll_for(&g, 299.0, 420.0, 2100.0) - 1680.0).abs() < 0.01);
    }
}
