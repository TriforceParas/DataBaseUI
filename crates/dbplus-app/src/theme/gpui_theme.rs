//! Feeds the current theme to GPUI: our own tokens for custom views, and a derived
//! gpui-component theme so the bundled widgets (select, dialog, table, input) match.

use std::rc::Rc;

use gpui_kit::component::{Theme, ThemeConfig, ThemeMode};
use gpui_kit::{App, Global, Hsla, Rgba};
use serde_json::{json, Value};

use super::{Color, Mode, ThemeDef, Tokens};

/// The active theme, available to every view as `cx.global::<AppTheme>()`.
pub struct AppTheme(pub &'static ThemeDef);

impl Global for AppTheme {}

impl AppTheme {
    pub fn tokens(&self) -> &Tokens {
        &self.0.tokens
    }
}

pub fn hsla(color: Color) -> Hsla {
    Hsla::from(Rgba {
        r: f32::from(color.r) / 255.0,
        g: f32::from(color.g) / 255.0,
        b: f32::from(color.b) / 255.0,
        a: f32::from(color.a) / 255.0,
    })
}

/// A gpui-component theme derived from the 13 tokens. The React CSS reads the tokens directly,
/// so this mapping only has to make the *bundled widgets* look right; custom views use
/// [`AppTheme`].
pub fn component_theme_json(theme: &ThemeDef) -> Value {
    let t = &theme.tokens;
    let hex = |c: Color| c.hex();
    let on_accent = "#ffffff".to_string();
    let colors: Vec<(&str, String)> = vec![
        ("background", hex(t.bg_primary)),
        ("foreground", hex(t.text_primary)),
        ("border", hex(t.border_color)),
        ("input.border", hex(t.border_color)),
        ("caret", hex(t.text_primary)),
        ("ring", hex(t.accent_primary)),
        (
            "selection.background",
            hex(t.accent_primary.with_alpha(0.3)),
        ),
        ("link", hex(t.accent_secondary)),
        ("link.hover", hex(t.accent_primary)),
        ("link.active", hex(t.accent_hover)),
        ("primary.background", hex(t.accent_primary)),
        ("primary.hover.background", hex(t.accent_hover)),
        ("primary.active.background", hex(t.accent_hover)),
        ("primary.foreground", on_accent.clone()),
        ("secondary.background", hex(t.bg_tertiary)),
        ("secondary.hover.background", hex(t.border_color)),
        ("secondary.active.background", hex(t.border_color)),
        ("secondary.foreground", hex(t.text_primary)),
        ("muted.background", hex(t.bg_tertiary)),
        ("muted.foreground", hex(t.text_secondary)),
        ("accent.background", hex(t.bg_tertiary)),
        ("accent.foreground", hex(t.text_primary)),
        ("popover.background", hex(t.bg_secondary)),
        ("popover.foreground", hex(t.text_primary)),
        ("danger.background", hex(t.error)),
        ("danger.foreground", on_accent.clone()),
        ("success.background", hex(t.success)),
        ("success.foreground", on_accent),
        ("list.background", hex(t.bg_secondary)),
        ("list.hover.background", hex(t.bg_tertiary)),
        (
            "list.active.background",
            hex(t.accent_primary.with_alpha(0.18)),
        ),
        ("list.active.border", hex(t.accent_primary)),
        ("list.head.background", hex(t.bg_secondary)),
        ("table.background", hex(t.bg_primary)),
        ("table.head.background", hex(t.bg_secondary)),
        ("table.head.foreground", hex(t.text_secondary)),
        ("table.hover.background", hex(t.bg_tertiary)),
        (
            "table.active.background",
            hex(t.accent_primary.with_alpha(0.18)),
        ),
        ("table.active.border", hex(t.accent_primary)),
        ("table.row.border", hex(t.border_color)),
        ("sidebar.background", hex(t.bg_secondary)),
        ("sidebar.foreground", hex(t.text_primary)),
        ("sidebar.border", hex(t.border_color)),
        ("title_bar.background", hex(t.bg_secondary)),
        ("title_bar.border", hex(t.border_color)),
        ("tab.background", hex(t.bg_secondary)),
        ("tab.active.background", hex(t.bg_primary)),
        ("tab.foreground", hex(t.text_secondary)),
        ("tab.active.foreground", hex(t.text_primary)),
        ("tab_bar.background", hex(t.bg_secondary)),
        ("scrollbar.background", hex(t.bg_primary)),
        ("scrollbar.thumb.background", hex(t.border_color)),
        ("scrollbar.thumb.hover.background", hex(t.text_muted)),
        (
            "overlay",
            hex(Color {
                r: 0,
                g: 0,
                b: 0,
                a: 140,
            }),
        ),
    ];
    let colors: serde_json::Map<String, Value> = colors
        .into_iter()
        .map(|(k, v)| (k.to_string(), Value::String(v)))
        .collect();
    let light = theme.mode == Mode::Light;
    let style = |color: String, extra: Value| {
        let mut v = json!({ "color": color });
        if let (Some(map), Some(more)) = (v.as_object_mut(), extra.as_object()) {
            map.extend(more.clone());
        }
        v
    };
    // The editor's palette (`defineAppThemes` in `sqlLanguage.ts`).
    let highlight = json!({
        "editor.background": hex(t.bg_primary),
        "editor.foreground": hex(t.text_primary),
        "editor.active_line.background": hex(t.bg_tertiary.with_alpha(0.4)),
        "editor.line_number": hex(t.text_muted.with_alpha(0.67)),
        "editor.active_line_number": hex(t.text_primary),
        "editor.gutter.background": hex(t.bg_primary),
        "syntax": {
            "keyword": style(hex(t.accent_primary), json!({ "font_weight": 700 })),
            "operator": style(hex(t.text_secondary), json!({})),
            "function": style(hex(t.accent_hover), json!({})),
            "string": style(if light { "#16794a" } else { "#7fd18b" }.into(), json!({})),
            "number": style(if light { "#b45309" } else { "#f0b86e" }.into(), json!({})),
            "boolean": style(if light { "#b45309" } else { "#f0b86e" }.into(), json!({})),
            "comment": style(hex(t.text_muted), json!({ "font_style": "italic" })),
            "punctuation": style(hex(t.text_secondary), json!({})),
            "punctuation.delimiter": style(hex(t.text_secondary), json!({})),
            "variable": style(hex(t.text_primary), json!({})),
            "property": style(hex(t.text_primary), json!({})),
            "type": style(hex(t.accent_hover), json!({})),
        }
    });
    json!({
        "name": theme.name,
        "themes": [{
            "name": theme.name,
            "mode": if theme.mode == Mode::Light { "light" } else { "dark" },
            "radius": 6,
            "radius.lg": 10,
            "shadow": false,
            "colors": colors,
            "highlight": highlight,
        }]
    })
}

/// Makes `theme` the active theme everywhere: our global plus the widget theme.
pub fn apply(theme: &'static ThemeDef, cx: &mut App) {
    let set: gpui_kit::component::ThemeSet = serde_json::from_value(component_theme_json(theme))
        .expect("the derived theme matches gpui-component's schema");
    let config: Rc<ThemeConfig> = Rc::new(set.themes.into_iter().next().expect("one theme"));
    let mode = if theme.mode == Mode::Light {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    };
    Theme::global_mut(cx).apply_config(&config);
    Theme::change(mode, None, cx);
    // Changing the theme resets the base font size, which carries the interface zoom.
    crate::app::sync_theme_font_size(cx);
    cx.set_global(AppTheme(theme));
}

#[cfg(test)]
mod tests {
    use super::component_theme_json;
    use crate::theme::all;
    use gpui_kit::component::ThemeSet;

    #[test]
    fn every_theme_converts_to_a_valid_widget_theme() {
        for theme in all() {
            let value = component_theme_json(theme);
            let set: ThemeSet = serde_json::from_value(value)
                .unwrap_or_else(|e| panic!("{} does not match the schema: {e}", theme.id));
            assert_eq!(set.themes.len(), 1);
            assert_eq!(
                set.themes[0].mode.is_dark(),
                theme.mode == crate::theme::Mode::Dark
            );
        }
    }

    #[test]
    fn the_editor_palette_follows_the_theme() {
        let theme = crate::theme::resolve("midnight-blue");
        let value = component_theme_json(theme);
        let syntax = &value["themes"][0]["highlight"]["syntax"];
        assert_eq!(
            syntax["keyword"]["color"],
            theme.tokens.accent_primary.hex()
        );
        assert_eq!(syntax["comment"]["color"], theme.tokens.text_muted.hex());
        assert_eq!(syntax["keyword"]["font_weight"], 700);
    }

    #[test]
    fn widget_colours_come_from_the_tokens() {
        let theme = crate::theme::resolve("midnight-blue");
        let value = component_theme_json(theme);
        let colors = &value["themes"][0]["colors"];
        assert_eq!(colors["background"], theme.tokens.bg_primary.hex());
        assert_eq!(
            colors["primary.background"],
            theme.tokens.accent_primary.hex()
        );
        assert_eq!(colors["border"], theme.tokens.border_color.hex());
    }
}
