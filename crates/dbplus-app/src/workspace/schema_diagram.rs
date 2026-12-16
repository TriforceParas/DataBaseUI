//! The schema diagram (port of `editors/SchemaVisualizer.tsx` + `SchemaDiagramView.tsx`): table
//! cards on a pannable, zoomable canvas joined by colour-coded relationship lines, with a
//! minimap and zoom controls. Every size is multiplied by the zoom, because GPUI has no scale
//! transform.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use dbplus_core::models::ColumnSchema;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::diagram_export::{SnapshotCard, SnapshotLine, SnapshotRow};
use super::diagram_model::{self as model, Relationship, HEADER_HEIGHT, NODE_WIDTH, ROW_HEIGHT};
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::ui::icon_names::AppIcon;
use crate::ui::{icon, r};

pub const MIN_ZOOM: f32 = 0.1;
pub const MAX_ZOOM: f32 = 2.0;
const FIT_PADDING: f32 = 0.18;
const MINIMAP: (f32, f32) = (200.0, 150.0);

pub enum DiagramEvent {
    OpenTable(String),
    SaveImage,
}

impl EventEmitter<DiagramEvent> for SchemaDiagram {}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Viewport {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

enum Drag {
    Pan {
        start: Point<Pixels>,
        origin: (f32, f32),
        moved: bool,
    },
    Node {
        id: String,
        start: Point<Pixels>,
        origin: (f32, f32),
        moved: bool,
    },
    Minimap,
}

pub struct SchemaDiagram {
    tables: Vec<String>,
    schemas: HashMap<String, Vec<ColumnSchema>>,
    relationships: Vec<Relationship>,
    connected: HashMap<String, Vec<String>>,
    colors: HashMap<String, HashMap<String, String>>,
    positions: HashMap<String, (f32, f32)>,
    expanded: HashSet<String>,
    focused: Option<String>,
    view: Viewport,
    drag: Option<Drag>,
    bounds: Rc<Cell<Bounds<Pixels>>>,
    fitted: bool,
}

/// Pure viewport maths, kept out of the view so it can be tested.
/// The diagram-space rectangle `(x0, y0, x1, y1)` shown in a canvas of `size` (CSS px), grown by
/// `margin` screen px so cards and lines start drawing just before they scroll in (DG-11).
pub fn visible_rect(view: Viewport, size: (f32, f32), margin: f32) -> (f32, f32, f32, f32) {
    let z = view.zoom.max(f32::EPSILON);
    (
        (-margin - view.x) / z,
        (-margin - view.y) / z,
        (size.0 + margin - view.x) / z,
        (size.1 + margin - view.y) / z,
    )
}

/// Whether the box `(x, y, w, h)` touches `rect` (from [`visible_rect`]).
pub fn overlaps(rect: (f32, f32, f32, f32), (x, y, w, h): (f32, f32, f32, f32)) -> bool {
    x <= rect.2 && x + w >= rect.0 && y <= rect.3 && y + h >= rect.1
}

/// Screen px drawn beyond the edges, so fast pans do not show cards popping in.
const CULL_MARGIN: f32 = 200.0;

pub fn zoom_at(view: Viewport, anchor: (f32, f32), factor: f32) -> Viewport {
    let zoom = (view.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
    let ratio = zoom / view.zoom;
    Viewport {
        x: anchor.0 - (anchor.0 - view.x) * ratio,
        y: anchor.1 - (anchor.1 - view.y) * ratio,
        zoom,
    }
}

/// The viewport that shows `content` (x, y, w, h) centred in `size` with the React padding.
pub fn fit(content: (f32, f32, f32, f32), size: (f32, f32)) -> Viewport {
    let (cx, cy, cw, ch) = content;
    if cw <= 0.0 || ch <= 0.0 || size.0 <= 0.0 || size.1 <= 0.0 {
        return Viewport {
            x: 0.0,
            y: 0.0,
            zoom: 0.8,
        };
    }
    let zoom = (size.0 / (cw * (1.0 + 2.0 * FIT_PADDING)))
        .min(size.1 / (ch * (1.0 + 2.0 * FIT_PADDING)))
        .clamp(0.12, 1.0);
    Viewport {
        x: size.0 / 2.0 - (cx + cw / 2.0) * zoom,
        y: size.1 / 2.0 - (cy + ch / 2.0) * zoom,
        zoom,
    }
}

impl SchemaDiagram {
    pub fn new() -> Self {
        Self {
            tables: Vec::new(),
            schemas: HashMap::new(),
            relationships: Vec::new(),
            connected: HashMap::new(),
            colors: HashMap::new(),
            positions: HashMap::new(),
            expanded: HashSet::new(),
            focused: None,
            view: Viewport {
                x: 0.0,
                y: 0.0,
                zoom: 0.8,
            },
            drag: None,
            bounds: Rc::new(Cell::new(Bounds::default())),
            fitted: false,
        }
    }

    pub fn set_data(
        &mut self,
        tables: Vec<String>,
        schemas: HashMap<String, Vec<ColumnSchema>>,
        cx: &mut Context<Self>,
    ) {
        self.relationships = model::relationships(&tables, &schemas);
        self.connected = model::connected_columns(&self.relationships);
        self.colors = model::referenced_colors(&self.relationships);
        let nodes: Vec<(String, f32)> = tables
            .iter()
            .map(|t| {
                let columns = schemas.get(t).map(Vec::as_slice).unwrap_or(&[]);
                let connected = self.connected.get(t).map(Vec::as_slice).unwrap_or(&[]);
                (t.clone(), model::layout_height(columns, connected))
            })
            .collect();
        let edges: Vec<(String, String)> = self
            .relationships
            .iter()
            .map(|r| (r.source_table.clone(), r.target_table.clone()))
            .collect();
        self.positions = model::layout(&nodes, &edges);
        self.tables = tables;
        self.schemas = schemas;
        self.focused = None;
        self.expanded.clear();
        self.fitted = false;
        cx.notify();
    }

    pub fn viewport(&self) -> Viewport {
        self.view
    }

    pub fn focused(&self) -> Option<&str> {
        self.focused.as_deref()
    }

    pub fn relationship_count(&self) -> usize {
        self.relationships.len()
    }

    pub fn position(&self, table: &str) -> Option<(f32, f32)> {
        self.positions.get(table).copied()
    }

    /// Click on a card: focus its relationships, or clear the focus when it already has it.
    pub fn toggle_focus(&mut self, table: &str, cx: &mut Context<Self>) {
        self.focused = if self.focused.as_deref() == Some(table) {
            None
        } else {
            Some(table.to_string())
        };
        cx.notify();
    }

    pub fn clear_focus(&mut self, cx: &mut Context<Self>) {
        self.focused = None;
        cx.notify();
    }

    pub fn toggle_expanded(&mut self, table: &str, cx: &mut Context<Self>) {
        if !self.expanded.remove(table) {
            self.expanded.insert(table.to_string());
        }
        cx.notify();
    }

    fn canvas_size(&self) -> (f32, f32) {
        let b = self.bounds.get();
        (f32::from(b.size.width), f32::from(b.size.height))
    }

    /// Pixels per CSS px (the window zoom), to turn canvas pixels into diagram units.
    fn unit(&self, window: &Window) -> f32 {
        f32::from(window.rem_size()) / 16.0
    }

    fn node_height(&self, table: &str) -> f32 {
        let columns = self.schemas.get(table).map(Vec::as_slice).unwrap_or(&[]);
        let connected = self.connected.get(table).map(Vec::as_slice).unwrap_or(&[]);
        let expanded = self.expanded.contains(table);
        let (rows, hidden) = model::visible_columns(columns, expanded, connected);
        model::card_height(rows.len(), hidden > 0 || expanded).max(72.0)
    }

    /// The visible diagram area, or `None` (draw everything) before the canvas has a size.
    fn visible_area(&self, window: &Window) -> Option<(f32, f32, f32, f32)> {
        let (w, h) = self.canvas_size();
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let unit = self.unit(window);
        Some(visible_rect(self.view, (w / unit, h / unit), CULL_MARGIN))
    }

    fn table_visible(&self, table: &str, visible: Option<(f32, f32, f32, f32)>) -> bool {
        let (Some(rect), Some((x, y))) = (visible, self.position(table)) else {
            return true;
        };
        overlaps(rect, (x, y, NODE_WIDTH, self.node_height(table)))
    }

    fn content_bounds(&self) -> Option<(f32, f32, f32, f32)> {
        let mut it = self
            .positions
            .iter()
            .map(|(t, (x, y))| (*x, *y, NODE_WIDTH, self.node_height(t)));
        let first = it.next()?;
        let (mut x0, mut y0, mut x1, mut y1) =
            (first.0, first.1, first.0 + first.2, first.1 + first.3);
        for (x, y, w, h) in it {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x + w);
            y1 = y1.max(y + h);
        }
        Some((x0, y0, x1 - x0, y1 - y0))
    }

    pub fn fit_view(&mut self, cx: &mut Context<Self>) {
        let size = self.canvas_size();
        if let Some(content) = self.content_bounds() {
            self.view = fit(content, size);
        }
        cx.notify();
    }

    pub fn zoom_by(&mut self, factor: f32, cx: &mut Context<Self>) {
        let (w, h) = self.canvas_size();
        self.view = zoom_at(self.view, (w / 2.0, h / 2.0), factor);
        cx.notify();
    }

    fn local(&self, p: Point<Pixels>) -> (f32, f32) {
        let b = self.bounds.get();
        (f32::from(p.x - b.origin.x), f32::from(p.y - b.origin.y))
    }

    fn on_wheel(&mut self, event: &ScrollEvent, window: &Window, cx: &mut Context<Self>) {
        let delta = event.delta.pixel_delta(window.line_height());
        let dy = f32::from(delta.y);
        if dy == 0.0 {
            return;
        }
        let factor = (1.0 + dy / 400.0).clamp(0.5, 2.0);
        let anchor = self.local(event.position);
        self.view = zoom_at(self.view, anchor, factor);
        cx.notify();
    }

    fn start_drag(&mut self, drag: Drag, cx: &mut Context<Self>) {
        self.drag = Some(drag);
        cx.notify();
    }

    fn on_move(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        let unit = self.unit(window);
        let zoom = self.view.zoom;
        match &mut self.drag {
            Some(Drag::Pan {
                start,
                origin,
                moved,
            }) => {
                let dx = f32::from(event.position.x - start.x);
                let dy = f32::from(event.position.y - start.y);
                *moved |= dx.abs() + dy.abs() > 3.0;
                self.view.x = origin.0 + dx / unit;
                self.view.y = origin.1 + dy / unit;
            }
            Some(Drag::Node {
                id,
                start,
                origin,
                moved,
            }) => {
                let dx = f32::from(event.position.x - start.x) / unit;
                let dy = f32::from(event.position.y - start.y) / unit;
                *moved |= dx.abs() + dy.abs() > 3.0;
                if *moved {
                    let id = id.clone();
                    let target = (origin.0 + dx / zoom, origin.1 + dy / zoom);
                    self.positions.insert(id, target);
                }
            }
            Some(Drag::Minimap) => self.minimap_to(self.local(event.position), unit),
            None => return,
        }
        cx.notify();
    }

    fn on_up(&mut self, cx: &mut Context<Self>) {
        match self.drag.take() {
            Some(Drag::Pan { moved: false, .. }) => self.focused = None,
            Some(Drag::Node {
                id, moved: false, ..
            }) => {
                self.toggle_focus(&id, cx);
                cx.emit(DiagramEvent::OpenTable(id));
            }
            _ => {}
        }
        cx.notify();
    }

    /// Centres the viewport on the minimap point under the cursor.
    fn minimap_to(&mut self, local: (f32, f32), unit: f32) {
        let (w, h) = self.canvas_size();
        let Some(map) = self.minimap_transform((w / unit, h / unit)) else {
            return;
        };
        let (mx, my) = (
            local.0 / unit - (w / unit - MINIMAP.0 - 15.0),
            local.1 / unit - (h / unit - MINIMAP.1 - 15.0),
        );
        let (dx, dy) = ((mx - map.2) / map.0, (my - map.3) / map.0);
        self.view.x = (w / unit) / 2.0 - dx * self.view.zoom;
        self.view.y = (h / unit) / 2.0 - dy * self.view.zoom;
    }

    /// (scale, _, offset x, offset y) mapping diagram units to minimap units.
    fn minimap_transform(&self, canvas: (f32, f32)) -> Option<(f32, f32, f32, f32)> {
        let (cx, cy, cw, ch) = self.content_bounds()?;
        let z = self.view.zoom;
        let (vx, vy, vw, vh) = (
            -self.view.x / z,
            -self.view.y / z,
            canvas.0 / z,
            canvas.1 / z,
        );
        let (x0, y0) = (cx.min(vx), cy.min(vy));
        let (x1, y1) = ((cx + cw).max(vx + vw), (cy + ch).max(vy + vh));
        let scale = (MINIMAP.0 / (x1 - x0)).min(MINIMAP.1 / (y1 - y0));
        let (ox, oy) = (
            (MINIMAP.0 - (x1 - x0) * scale) / 2.0 - x0 * scale,
            (MINIMAP.1 - (y1 - y0) * scale) / 2.0 - y0 * scale,
        );
        Some((scale, 0.0, ox, oy))
    }

    /// The (x, y) of a relationship end: the card edge at the row of its column.
    /// The diagram as it is now (positions, expanded cards, lines) for the PNG export.
    pub fn snapshot(&self) -> (Vec<SnapshotCard>, Vec<SnapshotLine>) {
        let cards = self
            .tables
            .iter()
            .filter_map(|table| {
                let (x, y) = *self.positions.get(table)?;
                let columns = self.schemas.get(table).map(Vec::as_slice).unwrap_or(&[]);
                let connected = self.connected.get(table).map(Vec::as_slice).unwrap_or(&[]);
                let expanded = self.expanded.contains(table);
                let (rows, hidden) = model::visible_columns(columns, expanded, connected);
                let colors = self.colors.get(table);
                let rows = rows
                    .iter()
                    .map(|&i| {
                        let c = &columns[i];
                        let referenced = colors.and_then(|m| m.get(&c.name.to_lowercase()));
                        let tint = if let Some(color) = referenced {
                            Some((color.clone(), 0.15))
                        } else if c.is_primary_key {
                            Some(("#eab308".to_string(), 0.15))
                        } else if c.foreign_key.is_some() {
                            Some(("#3b82f6".to_string(), 0.15))
                        } else {
                            None
                        };
                        SnapshotRow {
                            name: c.name.clone(),
                            type_name: c.type_name.clone(),
                            primary: c.is_primary_key,
                            foreign: c.foreign_key.is_some(),
                            tint,
                        }
                    })
                    .collect();
                let more = if hidden > 0 {
                    Some(format!("{hidden} More Columns"))
                } else if expanded {
                    Some("Show Less".to_string())
                } else {
                    None
                };
                Some(SnapshotCard {
                    x,
                    y,
                    title: table.clone(),
                    rows,
                    more,
                })
            })
            .collect();
        let lines = self
            .relationships
            .iter()
            .filter_map(|rel| {
                Some(SnapshotLine {
                    points: self.line(rel)?,
                    color: rel.color.clone(),
                })
            })
            .collect();
        (cards, lines)
    }

    fn endpoint(&self, table: &str, column: &str, right: bool) -> Option<(f32, f32)> {
        let (x, y) = *self.positions.get(table)?;
        let columns = self.schemas.get(table)?;
        let connected = self.connected.get(table).map(Vec::as_slice).unwrap_or(&[]);
        let (rows, _) = model::visible_columns(columns, self.expanded.contains(table), connected);
        let row = rows
            .iter()
            .position(|&i| columns[i].name.eq_ignore_ascii_case(column))?;
        Some((
            if right { x + NODE_WIDTH } else { x },
            y + HEADER_HEIGHT + row as f32 * ROW_HEIGHT + ROW_HEIGHT / 2.0,
        ))
    }

    /// The polyline of a relationship in diagram units, plus the arrow direction at its end.
    pub fn line(&self, rel: &Relationship) -> Option<Vec<(f32, f32)>> {
        let source_pos = self.positions.get(&rel.source_table)?;
        let target_pos = self.positions.get(&rel.target_table)?;
        let backwards = target_pos.0 < source_pos.0;
        let (sx, sy) = self.endpoint(&rel.source_table, &rel.source_column, !backwards)?;
        let (tx, ty) = self.endpoint(&rel.target_table, &rel.target_column, backwards)?;
        Some(model::route(sx, sy, tx, ty, model::lane(&rel.key)))
    }
}

impl Default for SchemaDiagram {
    fn default() -> Self {
        Self::new()
    }
}

fn parse_color(css: &str) -> Hsla {
    let hex = css.trim_start_matches('#');
    if hex.len() == 6 {
        if let Ok(v) = u32::from_str_radix(hex, 16) {
            return gpui_kit::rgb(v).into();
        }
    }
    gpui_kit::rgb(0x64748b).into()
}

type Tokens = crate::theme::Tokens;

pub(crate) fn tint(rgb: u32, alpha: f32) -> Hsla {
    Hsla::from(gpui_kit::rgb(rgb)).opacity(alpha)
}

impl SchemaDiagram {
    fn card(&self, table: &str, t: &Tokens, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (x, y) = *self.positions.get(table)?;
        let z = self.view.zoom;
        let columns = self.schemas.get(table).map(Vec::as_slice).unwrap_or(&[]);
        let connected = self.connected.get(table).map(Vec::as_slice).unwrap_or(&[]);
        let expanded = self.expanded.contains(table);
        let (rows, hidden) = model::visible_columns(columns, expanded, connected);
        let colors = self.colors.get(table);
        let related = self.focused.as_ref().is_none_or(|f| {
            f == table
                || self.relationships.iter().any(|r| {
                    (r.source_table == *f && r.target_table == table)
                        || (r.target_table == *f && r.source_table == table)
                })
        });
        let name = table.to_string();
        let drag_name = table.to_string();
        let toggle_name = table.to_string();
        let header = h_flex()
            .id(SharedString::from(format!("head-{table}")))
            .h(r(HEADER_HEIGHT * z))
            .px(r(12.0 * z))
            .gap(r(8.0 * z))
            .items_center()
            .rounded_t(r(8.0 * z))
            .bg(hsla(t.accent_primary))
            .text_color(hsla(t.bg_primary))
            .text_size(r(13.6 * z))
            .font_weight(FontWeight::SEMIBOLD)
            .cursor_pointer()
            .child(icon(
                AppIcon::RiTableLine,
                14.0 * z,
                hsla(t.bg_primary).opacity(0.8),
            ))
            .child(name.clone())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    let origin = this
                        .positions
                        .get(&drag_name)
                        .copied()
                        .unwrap_or((0.0, 0.0));
                    this.start_drag(
                        Drag::Node {
                            id: drag_name.clone(),
                            start: event.position,
                            origin,
                            moved: false,
                        },
                        cx,
                    );
                }),
            );
        let count = rows.len();
        let body: Vec<AnyElement> = rows
            .iter()
            .enumerate()
            .map(|(i, &ci)| {
                let c = &columns[ci];
                let reference = colors
                    .and_then(|m| m.get(&c.name.to_lowercase()))
                    .map(|s| parse_color(s));
                let fill = if let Some(color) = reference {
                    Some(color.opacity(0.15))
                } else if c.is_primary_key {
                    Some(tint(0xeab308, 0.15))
                } else if c.foreign_key.is_some() {
                    Some(tint(0x3b82f6, 0.15))
                } else {
                    None
                };
                h_flex()
                    .h(r(ROW_HEIGHT * z))
                    .px(r(12.0 * z))
                    .gap(r(8.0 * z))
                    .items_center()
                    .justify_between()
                    .when(i + 1 < count || hidden > 0 || expanded, |el| {
                        el.border_b_1().border_color(hsla(t.border_color))
                    })
                    .when_some(fill, |el, f| el.bg(f))
                    .child(
                        h_flex()
                            .gap(r(6.4 * z))
                            .items_center()
                            .when(c.is_primary_key, |el| {
                                el.child(icon(
                                    AppIcon::RiKey2Line,
                                    11.0 * z,
                                    reference.unwrap_or_else(|| gpui_kit::rgb(0xeab308).into()),
                                ))
                            })
                            .when(c.foreign_key.is_some(), |el| {
                                el.child(icon(
                                    AppIcon::RiLink,
                                    11.0 * z,
                                    gpui_kit::rgb(0x3b82f6).into(),
                                ))
                            })
                            .child(
                                div()
                                    .text_size(r(12.0 * z))
                                    .text_color(hsla(t.text_primary))
                                    .font_weight(if c.is_primary_key {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .child(c.name.clone()),
                            ),
                    )
                    .child(
                        div()
                            .text_size(r(10.4 * z))
                            .font_family(crate::ui::fonts::code(cx))
                            .text_color(hsla(t.text_secondary))
                            .child(c.type_name.clone()),
                    )
                    .into_any_element()
            })
            .collect();
        let toggle = (hidden > 0 || expanded).then(|| {
            h_flex()
                .id(SharedString::from(format!("more-{table}")))
                .justify_center()
                .items_center()
                .p(r(4.8 * z))
                .gap(r(4.0 * z))
                .border_t_1()
                .border_color(hsla(t.border_color))
                .bg(hsla(t.bg_tertiary))
                .text_size(r(11.2 * z))
                .text_color(hsla(t.text_secondary))
                .cursor_pointer()
                .child(icon(
                    if expanded {
                        AppIcon::RiArrowUpSLine
                    } else {
                        AppIcon::RiArrowDownSLine
                    },
                    12.0 * z,
                    hsla(t.text_secondary),
                ))
                .child(if expanded {
                    "Show Less".to_string()
                } else {
                    format!("{hidden} More Columns")
                })
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.toggle_expanded(&toggle_name, cx)
                }))
        });
        Some(
            v_flex()
                .absolute()
                .left(r(self.view.x + x * z))
                .top(r(self.view.y + y * z))
                .w(r(NODE_WIDTH * z))
                .rounded(r(8.0 * z))
                .border_1()
                .border_color(hsla(t.border_color))
                .bg(hsla(t.bg_secondary))
                .opacity(if related { 1.0 } else { 0.28 })
                .shadow(vec![BoxShadow {
                    color: gpui_kit::black().opacity(0.3),
                    offset: point(px(0.0), px(4.0)),
                    blur_radius: px(12.0),
                    spread_radius: px(0.0),
                    inset: false,
                }])
                .child(header)
                .children(body)
                .children(toggle)
                .into_any_element(),
        )
    }
}

fn control(t: &Tokens, id: &'static str, glyph: AppIcon) -> Stateful<Div> {
    let hover = hsla(t.bg_tertiary);
    div()
        .id(id)
        .size(r(32.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded(r(4.0))
        .cursor_pointer()
        .hover(move |s| s.bg(hover))
        .child(icon(glyph, 14.0, hsla(t.text_primary)))
}

impl SchemaDiagram {
    /// One paint pass for dots, relationship lines and arrowheads.
    fn lines_canvas(
        &self,
        t: &Tokens,
        me: EntityId,
        visible: Option<(f32, f32, f32, f32)>,
    ) -> impl IntoElement {
        struct Line {
            points: Vec<(f32, f32)>,
            color: Hsla,
            width: f32,
        }
        let focus = self.focused.clone();
        let lines: Vec<Line> = self
            .relationships
            .iter()
            .filter_map(|rel| {
                let points = self.line(rel)?;
                if let Some(rect) = visible {
                    let (x0, x1) = points
                        .iter()
                        .fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.0), b.max(p.0)));
                    let (y0, y1) = points
                        .iter()
                        .fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
                    if !overlaps(rect, (x0, y0, x1 - x0, y1 - y0)) {
                        return None;
                    }
                }
                let connected = focus
                    .as_ref()
                    .is_none_or(|f| rel.source_table == *f || rel.target_table == *f);
                let base = parse_color(&rel.color);
                let color = if focus.is_some() {
                    base.opacity(if connected { 1.0 } else { 0.045 })
                } else {
                    base.opacity(0.62)
                };
                Some(Line {
                    points,
                    color,
                    width: if focus.is_some() && connected {
                        2.35
                    } else {
                        1.6
                    },
                })
            })
            .collect();
        let view = self.view;
        let dot = hsla(t.border_color);
        let casing = hsla(t.bg_primary);
        let rect = self.bounds.clone();
        let fitted = self.fitted;
        canvas(
            move |bounds, _, cx| {
                // The first fit needs the canvas size, which is only known here; render again
                // now instead of waiting for an unrelated update to pick it up.
                let before = rect.get().size;
                rect.set(bounds);
                if before != bounds.size {
                    // A notify while the frame is being drawn is dropped; send it once the frame is done.
                    cx.defer(move |cx| cx.notify(me));
                }
            },
            move |bounds, _, window, _| {
                if !fitted {
                    return;
                }
                let unit = f32::from(window.rem_size()) / 16.0;
                let to_px = |x: f32, y: f32| {
                    point(
                        bounds.origin.x + px((view.x + x * view.zoom) * unit),
                        bounds.origin.y + px((view.y + y * view.zoom) * unit),
                    )
                };
                // Background dots every 20 diagram units.
                let gap = 20.0 * view.zoom * unit;
                if gap >= 6.0 {
                    let size = (1.0 * view.zoom.max(0.5) * unit).max(1.0);
                    let (ox, oy) = (
                        (view.x * unit).rem_euclid(gap),
                        (view.y * unit).rem_euclid(gap),
                    );
                    let mut y = oy;
                    while y < f32::from(bounds.size.height) {
                        let mut x = ox;
                        while x < f32::from(bounds.size.width) {
                            window.paint_quad(fill(
                                Bounds::new(
                                    point(bounds.origin.x + px(x), bounds.origin.y + px(y)),
                                    size_px(size),
                                ),
                                dot,
                            ));
                            x += gap;
                        }
                        y += gap;
                    }
                }
                for line in &lines {
                    let width = line.width * view.zoom * unit;
                    let mut stroke = |extra: f32, color: Hsla| {
                        let mut b = PathBuilder::stroke(px(width + extra)).with_style(
                            PathStyle::Stroke(StrokeOptions {
                                line_width: width + extra,
                                line_cap: LineCap::Round,
                                line_join: LineJoin::Round,
                                ..Default::default()
                            }),
                        );
                        let (x, y) = line.points[0];
                        b.move_to(to_px(x, y));
                        for &(x, y) in &line.points[1..] {
                            b.line_to(to_px(x, y));
                        }
                        if let Ok(path) = b.build() {
                            window.paint_path(path, color);
                        }
                    };
                    stroke(3.0 * view.zoom * unit, casing.opacity(0.82));
                    stroke(0.0, line.color);
                    // Arrowhead at the end, along the last segment.
                    let n = line.points.len();
                    let (tx, ty) = line.points[n - 1];
                    let (fx, _) = line.points[n - 2];
                    let dir = if tx >= fx { 1.0 } else { -1.0 };
                    let (len, half) = (7.0, 4.5);
                    let mut head = PathBuilder::fill();
                    head.move_to(to_px(tx, ty));
                    head.line_to(to_px(tx - dir * len, ty - half));
                    head.line_to(to_px(tx - dir * len, ty + half));
                    head.close();
                    if let Ok(path) = head.build() {
                        window.paint_path(path, line.color.opacity(1.0));
                    }
                }
            },
        )
        .absolute()
        .size_full()
    }

    fn minimap(&self, t: &Tokens) -> AnyElement {
        let (w, h) = self.canvas_size();
        let Some(map) = self.minimap_transform((w, h)) else {
            return div().into_any_element();
        };
        let boxes: Vec<(f32, f32, f32, f32)> = self
            .positions
            .iter()
            .map(|(table, (x, y))| (*x, *y, NODE_WIDTH, self.node_height(table)))
            .collect();
        let view = self.view;
        let accent = hsla(t.accent_primary);
        let mask = gpui_kit::black().opacity(0.42);
        canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                let unit = f32::from(window.rem_size()) / 16.0;
                let at = |x: f32, y: f32| {
                    point(
                        bounds.origin.x + px((map.2 + x * map.0) * unit),
                        bounds.origin.y + px((map.3 + y * map.0) * unit),
                    )
                };
                for (x, y, bw, bh) in &boxes {
                    let a = at(*x, *y);
                    window.paint_quad(fill(
                        Bounds::new(a, size_px(bw * map.0 * unit).tuple_h(bh * map.0 * unit)),
                        accent,
                    ));
                }
                // Dim everything outside the visible window.
                let z = view.zoom;
                let (vx, vy) = (-view.x / z, -view.y / z);
                let (vw, vh) = (w / unit / z, h / unit / z);
                let top_left = at(vx, vy);
                let bottom_right = at(vx + vw, vy + vh);
                let full = bounds;
                let (l, tp) = (top_left.x.max(full.origin.x), top_left.y.max(full.origin.y));
                let (rt, bt) = (
                    bottom_right.x.min(full.origin.x + full.size.width),
                    bottom_right.y.min(full.origin.y + full.size.height),
                );
                let quad = |b: Bounds<Pixels>, window: &mut Window| {
                    if b.size.width > px(0.0) && b.size.height > px(0.0) {
                        window.paint_quad(fill(b, mask));
                    }
                };
                quad(
                    Bounds::from_corners(full.origin, point(full.origin.x + full.size.width, tp)),
                    window,
                );
                quad(
                    Bounds::from_corners(
                        point(full.origin.x, bt),
                        point(
                            full.origin.x + full.size.width,
                            full.origin.y + full.size.height,
                        ),
                    ),
                    window,
                );
                quad(
                    Bounds::from_corners(point(full.origin.x, tp), point(l, bt)),
                    window,
                );
                quad(
                    Bounds::from_corners(point(rt, tp), point(full.origin.x + full.size.width, bt)),
                    window,
                );
            },
        )
        .size_full()
        .into_any_element()
    }
}

trait SizeExt {
    fn tuple_h(self, h: f32) -> Size<Pixels>;
}

impl SizeExt for Size<Pixels> {
    fn tuple_h(self, h: f32) -> Size<Pixels> {
        Size {
            width: self.width,
            height: px(h),
        }
    }
}

fn size_px(v: f32) -> Size<Pixels> {
    Size {
        width: px(v),
        height: px(v),
    }
}

impl Render for SchemaDiagram {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        if !self.fitted && self.canvas_size().0 > 0.0 {
            self.fitted = true;
            let unit = self.unit(window);
            let (w, h) = self.canvas_size();
            if let Some(content) = self.content_bounds() {
                self.view = fit(content, (w / unit, h / unit));
            }
        }
        // DG-11: only what is on screen (React Flow's onlyRenderVisibleElements).
        let visible = self.visible_area(window);
        let cards: Vec<AnyElement> = self
            .tables
            .clone()
            .iter()
            .filter(|table| self.table_visible(table, visible))
            .filter_map(|table| self.card(table, &t, cx))
            .collect();
        let labels: Vec<AnyElement> = match &self.focused {
            Some(f) => self
                .relationships
                .iter()
                .filter(|rel| rel.source_table == *f || rel.target_table == *f)
                .filter_map(|rel| {
                    let points = self.line(rel)?;
                    let (sx, sy) = points[0];
                    let (tx, _) = points[points.len() - 1];
                    let dir = if tx >= sx { 1.0 } else { -1.0 };
                    let trunk = (points[3].0 - sx).abs();
                    let distance = (trunk * 0.34).clamp(52.0, 92.0);
                    let z = self.view.zoom;
                    Some(
                        div()
                            .absolute()
                            .left(r(self.view.x + (sx + dir * distance) * z))
                            .top(r(self.view.y + (sy - 10.0) * z))
                            .px(r(5.0 * z))
                            .py(r(2.0 * z))
                            .rounded(r(4.0 * z))
                            .border_1()
                            .border_color(hsla(t.border_color).opacity(0.7))
                            .bg(hsla(t.bg_secondary).opacity(0.88))
                            .text_size(r(9.0 * z))
                            .font_family(crate::ui::fonts::code(cx))
                            .text_color(hsla(t.text_secondary))
                            .child(format!("→ {}.{}", rel.target_table, rel.target_column))
                            .into_any_element(),
                    )
                })
                .collect(),
            None => Vec::new(),
        };
        let controls = v_flex()
            .absolute()
            .left(r(15.0))
            .bottom(r(15.0))
            .p(r(2.0))
            .rounded(r(8.0))
            .border_1()
            .border_color(hsla(t.border_color))
            .bg(hsla(t.bg_secondary))
            .child(
                control(&t, "zoom-in", AppIcon::RiZoomInLine)
                    .on_click(cx.listener(|this, _, _, cx| this.zoom_by(1.2, cx))),
            )
            .child(
                control(&t, "zoom-out", AppIcon::RiZoomOutLine)
                    .on_click(cx.listener(|this, _, _, cx| this.zoom_by(1.0 / 1.2, cx))),
            )
            .child(
                control(&t, "fit-view", AppIcon::RiFullscreenLine).on_click(cx.listener(
                    |this, _, window, cx| {
                        let unit = this.unit(window);
                        let (w, h) = this.canvas_size();
                        if let Some(content) = this.content_bounds() {
                            this.view = fit(content, (w / unit, h / unit));
                        }
                        cx.notify();
                    },
                )),
            )
            .child(
                control(&t, "save-image", AppIcon::RiDownloadLine)
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(DiagramEvent::SaveImage))),
            );
        let minimap = div()
            .id("minimap")
            .absolute()
            .right(r(15.0))
            .bottom(r(15.0))
            .w(r(MINIMAP.0))
            .h(r(MINIMAP.1))
            .rounded(r(8.0))
            .border_1()
            .border_color(hsla(t.border_color))
            .bg(hsla(t.bg_secondary))
            .overflow_hidden()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    let unit = this.unit(window);
                    let local = this.local(event.position);
                    this.start_drag(Drag::Minimap, cx);
                    this.minimap_to(local, unit);
                }),
            )
            .child(self.minimap(&t));
        div()
            .id("schema-diagram")
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(hsla(t.bg_primary))
            .on_scroll(
                cx.listener(|this, event: &ScrollEvent, window, cx| {
                    this.on_wheel(event, window, cx)
                }),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    let origin = (this.view.x, this.view.y);
                    this.start_drag(
                        Drag::Pan {
                            start: event.position,
                            origin,
                            moved: false,
                        },
                        cx,
                    );
                }),
            )
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                this.on_move(event, window, cx)
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.on_up(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.on_up(cx)),
            )
            .child(self.lines_canvas(&t, cx.entity_id(), visible))
            // Until the first fit the viewport is unplaced; showing the cards would draw them in
            // the top-left corner for a frame.
            .when(self.fitted, |el| el.children(cards).children(labels))
            .child(minimap)
            .child(controls)
    }
}

#[cfg(test)]
mod tests {
    use super::{fit, overlaps, visible_rect, zoom_at, Viewport, MAX_ZOOM, MIN_ZOOM};

    #[test]
    fn zooming_keeps_the_point_under_the_cursor() {
        let v = Viewport {
            x: 10.0,
            y: 20.0,
            zoom: 1.0,
        };
        let z = zoom_at(v, (200.0, 100.0), 2.0);
        assert_eq!(z.zoom, 2.0);
        // The diagram point under the cursor is unchanged.
        let before = ((200.0 - v.x) / v.zoom, (100.0 - v.y) / v.zoom);
        let after = ((200.0 - z.x) / z.zoom, (100.0 - z.y) / z.zoom);
        assert!((before.0 - after.0).abs() < 1e-4 && (before.1 - after.1).abs() < 1e-4);
    }

    #[test]
    fn zoom_stays_within_the_react_limits() {
        let v = Viewport {
            x: 0.0,
            y: 0.0,
            zoom: 1.0,
        };
        assert_eq!(zoom_at(v, (0.0, 0.0), 100.0).zoom, MAX_ZOOM);
        assert_eq!(zoom_at(v, (0.0, 0.0), 0.0001).zoom, MIN_ZOOM);
    }

    #[test]
    fn fit_centres_the_content_and_never_zooms_in_past_one() {
        let v = fit((0.0, 0.0, 100.0, 100.0), (1000.0, 800.0));
        assert_eq!(v.zoom, 1.0);
        assert_eq!((v.x, v.y), (450.0, 350.0));
        let big = fit((0.0, 0.0, 4000.0, 1000.0), (1000.0, 800.0));
        assert!(big.zoom < 0.2 && big.zoom >= 0.12);
        assert_eq!(fit((0.0, 0.0, 0.0, 0.0), (10.0, 10.0)).zoom, 0.8);
    }

    #[test]
    fn only_boxes_near_the_viewport_are_visible() {
        // Panned 100 px right and 50 px down at zoom 2: screen (0, 0) is diagram (-50, -25).
        let view = Viewport {
            x: 100.0,
            y: 50.0,
            zoom: 2.0,
        };
        let rect = visible_rect(view, (800.0, 600.0), 0.0);
        assert_eq!(rect, (-50.0, -25.0, 350.0, 275.0));
        assert!(overlaps(rect, (0.0, 0.0, 240.0, 100.0)));
        assert!(
            overlaps(rect, (-200.0, 0.0, 160.0, 50.0)),
            "touching the left edge"
        );
        assert!(
            !overlaps(rect, (400.0, 0.0, 240.0, 100.0)),
            "right of the screen"
        );
        assert!(
            !overlaps(rect, (0.0, 300.0, 240.0, 100.0)),
            "below the screen"
        );
        // The margin (screen px) brings near neighbours in.
        let wide = visible_rect(view, (800.0, 600.0), 200.0);
        assert!(overlaps(wide, (400.0, 0.0, 240.0, 100.0)));
    }
}
