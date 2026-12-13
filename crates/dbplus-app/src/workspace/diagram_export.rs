//! Saving the schema diagram as a PNG (port of `captureSchemaScreenshot`): the diagram is drawn
//! as an SVG from its model and rasterised at 2x on the theme's background.

use std::path::{Path, PathBuf};

use crate::theme::Tokens;

pub struct SnapshotRow {
    pub name: String,
    pub type_name: String,
    pub primary: bool,
    pub foreign: bool,
    /// Row tint as `#rrggbb`, with its opacity.
    pub tint: Option<(String, f32)>,
}

pub struct SnapshotCard {
    pub x: f32,
    pub y: f32,
    pub title: String,
    pub rows: Vec<SnapshotRow>,
    pub more: Option<String>,
}

pub struct SnapshotLine {
    pub points: Vec<(f32, f32)>,
    pub color: String,
}

fn esc(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The diagram as an SVG document with `padding` around the content.
pub fn svg(
    cards: &[SnapshotCard],
    lines: &[SnapshotLine],
    t: &Tokens,
    padding: f32,
) -> (String, f32, f32) {
    use super::diagram_model::{HEADER_HEIGHT, NODE_WIDTH, ROW_HEIGHT, TOGGLE_HEIGHT};
    let height_of = |c: &SnapshotCard| {
        HEADER_HEIGHT
            + c.rows.len() as f32 * ROW_HEIGHT
            + if c.more.is_some() { TOGGLE_HEIGHT } else { 0.0 }
    };
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for c in cards {
        x0 = x0.min(c.x);
        y0 = y0.min(c.y);
        x1 = x1.max(c.x + NODE_WIDTH);
        y1 = y1.max(c.y + height_of(c));
    }
    if cards.is_empty() {
        (x0, y0, x1, y1) = (0.0, 0.0, 1.0, 1.0);
    }
    let (w, h) = (x1 - x0 + padding * 2.0, y1 - y0 + padding * 2.0);
    let (ox, oy) = (padding - x0, padding - y0);
    let (bg, card_bg, border, accent, text, muted, tertiary) = (
        t.bg_primary.hex(),
        t.bg_secondary.hex(),
        t.border_color.hex(),
        t.accent_primary.hex(),
        t.text_primary.hex(),
        t.text_secondary.hex(),
        t.bg_tertiary.hex(),
    );
    let mut out = format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {w} {h}\"><rect width=\"{w}\" height=\"{h}\" fill=\"{bg}\"/>"
    );
    for line in lines {
        let path: String = line
            .points
            .iter()
            .enumerate()
            .map(|(i, (x, y))| format!("{}{} {} ", if i == 0 { "M" } else { "L" }, x + ox, y + oy))
            .collect();
        out.push_str(&format!(
            "<path d=\"{path}\" fill=\"none\" stroke=\"{bg}\" stroke-width=\"4.6\" stroke-opacity=\".82\" stroke-linejoin=\"round\" stroke-linecap=\"round\"/><path d=\"{path}\" fill=\"none\" stroke=\"{}\" stroke-width=\"1.6\" stroke-opacity=\".62\" stroke-linejoin=\"round\" stroke-linecap=\"round\"/>",
            line.color
        ));
        let n = line.points.len();
        if n >= 2 {
            let (tx, ty) = line.points[n - 1];
            let dir = if tx >= line.points[n - 2].0 {
                1.0
            } else {
                -1.0
            };
            let (tx, ty) = (tx + ox, ty + oy);
            out.push_str(&format!(
                "<path d=\"M {tx} {ty} L {} {} L {} {} Z\" fill=\"{}\"/>",
                tx - dir * 7.0,
                ty - 4.5,
                tx - dir * 7.0,
                ty + 4.5,
                line.color
            ));
        }
    }
    for c in cards {
        let (x, y, ch) = (c.x + ox, c.y + oy, height_of(c));
        out.push_str(&format!(
            "<rect x=\"{x}\" y=\"{y}\" width=\"{NODE_WIDTH}\" height=\"{ch}\" rx=\"8\" fill=\"{card_bg}\" stroke=\"{border}\"/>\
             <path d=\"M {x} {} V {} Q {x} {y} {} {y} H {} Q {} {y} {} {} V {} Z\" fill=\"{accent}\"/>\
             <text x=\"{}\" y=\"{}\" font-family=\"sans-serif\" font-size=\"13.6\" font-weight=\"600\" fill=\"{bg}\">{}</text>",
            y + HEADER_HEIGHT,
            y + 8.0,
            x + 8.0,
            x + NODE_WIDTH - 8.0,
            x + NODE_WIDTH,
            x + NODE_WIDTH,
            y + 8.0,
            y + HEADER_HEIGHT,
            x + 12.0,
            y + HEADER_HEIGHT / 2.0 + 5.0,
            esc(&c.title)
        ));
        for (i, row) in c.rows.iter().enumerate() {
            let ry = y + HEADER_HEIGHT + i as f32 * ROW_HEIGHT;
            if let Some((color, opacity)) = &row.tint {
                out.push_str(&format!(
                    "<rect x=\"{x}\" y=\"{ry}\" width=\"{NODE_WIDTH}\" height=\"{ROW_HEIGHT}\" fill=\"{color}\" fill-opacity=\"{opacity}\"/>"
                ));
            }
            out.push_str(&format!(
                "<line x1=\"{x}\" x2=\"{}\" y1=\"{}\" y2=\"{}\" stroke=\"{border}\"/>",
                x + NODE_WIDTH,
                ry + ROW_HEIGHT,
                ry + ROW_HEIGHT
            ));
            let marker = if row.primary {
                "🔑 "
            } else if row.foreign {
                "↗ "
            } else {
                ""
            };
            let weight = if row.primary { 600 } else { 400 };
            out.push_str(&format!(
                "<text x=\"{}\" y=\"{}\" font-family=\"sans-serif\" font-size=\"12\" font-weight=\"{weight}\" fill=\"{text}\">{}{}</text>\
                 <text x=\"{}\" y=\"{}\" text-anchor=\"end\" font-family=\"monospace\" font-size=\"10.4\" fill=\"{muted}\">{}</text>",
                x + 12.0,
                ry + 18.0,
                marker,
                esc(&row.name),
                x + NODE_WIDTH - 12.0,
                ry + 18.0,
                esc(&row.type_name)
            ));
        }
        if let Some(label) = &c.more {
            let ty = y + HEADER_HEIGHT + c.rows.len() as f32 * ROW_HEIGHT;
            out.push_str(&format!(
                "<rect x=\"{x}\" y=\"{ty}\" width=\"{NODE_WIDTH}\" height=\"{TOGGLE_HEIGHT}\" fill=\"{tertiary}\"/><text x=\"{}\" y=\"{}\" text-anchor=\"middle\" font-family=\"sans-serif\" font-size=\"11.2\" fill=\"{muted}\">{}</text>",
                x + NODE_WIDTH / 2.0,
                ty + 17.0,
                esc(label)
            ));
        }
    }
    out.push_str("</svg>");
    (out, w, h)
}

/// Rasterises `svg` at `scale`x with the system fonts.
pub fn png(svg: &str, scale: f32) -> Result<Vec<u8>, String> {
    let mut options = resvg::usvg::Options::default();
    options.fontdb_mut().load_system_fonts();
    let tree = resvg::usvg::Tree::from_str(svg, &options).map_err(|e| e.to_string())?;
    let size = tree.size();
    let (w, h) = (
        (size.width() * scale).ceil() as u32,
        (size.height() * scale).ceil() as u32,
    );
    let mut pixmap = resvg::tiny_skia::Pixmap::new(w.max(1), h.max(1)).ok_or("Image too large")?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    pixmap.encode_png().map_err(|e| e.to_string())
}

/// `Pictures/SQL-UI`, as React saves screenshots.
pub fn pictures_directory() -> Result<PathBuf, String> {
    dirs::picture_dir()
        .map(|d| d.join("SQL-UI"))
        .ok_or_else(|| "Could not find the Pictures folder".to_string())
}

pub fn write(directory: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    std::fs::create_dir_all(directory)
        .map_err(|e| format!("Could not create {}: {e}", directory.display()))?;
    let path = directory.join(name);
    std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::{png, svg, SnapshotCard, SnapshotLine, SnapshotRow};
    use crate::theme::resolve;

    #[test]
    fn a_diagram_becomes_a_png() {
        let t = resolve("midnight-blue").tokens;
        let card = |x: f32, name: &str| SnapshotCard {
            x,
            y: 0.0,
            title: name.into(),
            rows: vec![SnapshotRow {
                name: "id".into(),
                type_name: "INT".into(),
                primary: true,
                foreign: false,
                tint: Some(("#eab308".into(), 0.15)),
            }],
            more: Some("2 More Columns".into()),
        };
        let lines = vec![SnapshotLine {
            points: vec![(240.0, 58.0), (300.0, 58.0), (400.0, 58.0)],
            color: "#2563eb".into(),
        }];
        let (doc, w, h) = svg(&[card(0.0, "a & b"), card(400.0, "c")], &lines, &t, 40.0);
        assert!(doc.contains("a &amp; b"));
        assert_eq!((w, h), (640.0 + 80.0, 99.0 + 80.0));
        let bytes = png(&doc, 2.0).expect("renders");
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        assert!(png("<svg", 1.0).is_err());
    }
}
