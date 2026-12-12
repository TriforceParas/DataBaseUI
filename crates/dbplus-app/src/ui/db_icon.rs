//! Engine logos in their brand colours (port of `DatabaseIcon.tsx`).

use dbplus_core::features::engines::Engine;
use gpui_kit::{Hsla, IntoElement};

use super::icon;
use super::icon_names::AppIcon;
use crate::theme::gpui_theme::hsla;
use crate::theme::Color;

pub fn glyph(engine: Engine) -> AppIcon {
    match engine {
        Engine::Postgres => AppIcon::BiLogoPostgresql,
        Engine::Sqlite => AppIcon::SiSqlite,
        Engine::Mssql => AppIcon::DiMsqlServer,
        Engine::Oracle => AppIcon::SiOracle,
        Engine::Mysql => AppIcon::DiMysql,
    }
}

pub fn brand_color(engine: Engine) -> Color {
    let (r, g, b) = match engine {
        Engine::Postgres => (0x33, 0x67, 0x91),
        Engine::Sqlite => (0x00, 0x3b, 0x57),
        Engine::Mssql => (0xcc, 0x29, 0x27),
        Engine::Oracle => (0xc7, 0x46, 0x34),
        Engine::Mysql => (0x00, 0x75, 0x8f),
    };
    Color { r, g, b, a: 255 }
}

pub fn label(engine: Engine) -> &'static str {
    match engine {
        Engine::Postgres => "PostgreSQL",
        Engine::Sqlite => "SQLite",
        Engine::Mssql => "Microsoft SQL Server",
        Engine::Oracle => "Oracle Database",
        Engine::Mysql => "MySQL",
    }
}

/// Rendered size: SQLite's logo is drawn at 88% so it matches the others optically.
pub fn rendered_size(engine: Engine, size: f32) -> f32 {
    if engine == Engine::Sqlite {
        (size * 0.88).round()
    } else {
        size
    }
}

/// The engine logo at `size` CSS px; `color` overrides the brand colour.
pub fn db_icon(engine: Engine, size: f32, color: Option<Hsla>) -> impl IntoElement {
    icon(
        glyph(engine),
        rendered_size(engine, size),
        color.unwrap_or_else(|| hsla(brand_color(engine))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_engine_has_a_distinct_glyph_colour_and_label() {
        let glyphs: std::collections::HashSet<_> = Engine::ALL.iter().map(|e| glyph(*e)).collect();
        let colors: std::collections::HashSet<_> =
            Engine::ALL.iter().map(|e| brand_color(*e).hex()).collect();
        let labels: std::collections::HashSet<_> = Engine::ALL.iter().map(|e| label(*e)).collect();
        assert_eq!((glyphs.len(), colors.len(), labels.len()), (5, 5, 5));
    }

    #[test]
    fn brand_colours_match_the_react_icons() {
        assert_eq!(brand_color(Engine::Postgres).hex(), "#336791");
        assert_eq!(brand_color(Engine::Mysql).hex(), "#00758f");
        assert_eq!(brand_color(Engine::Oracle).hex(), "#c74634");
    }

    #[test]
    fn only_sqlite_is_drawn_smaller() {
        assert_eq!(rendered_size(Engine::Sqlite, 24.0), 21.0);
        assert_eq!(rendered_size(Engine::Sqlite, 16.0), 14.0);
        assert_eq!(rendered_size(Engine::Postgres, 24.0), 24.0);
    }
}
