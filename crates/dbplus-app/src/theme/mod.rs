//! Themes (port of `utils/themeUtils.ts` and the pairing rules in `ThemePicker.tsx`).
//!
//! Every theme is a JSON file of 13 colour tokens (the CSS variables of the React app). This
//! module is GPUI-free so parsing and pairing are covered by plain tests; `gpui_theme` turns a
//! theme into what the widgets need.

pub mod gpui_theme;
pub mod palette;

use std::sync::OnceLock;

use dbplus_core::features::relationship_colors::locale_compare;
use regex::Regex;
use serde::Deserialize;

mod sources {
    include!(concat!(env!("OUT_DIR"), "/themes.rs"));
}

pub const DEFAULT_THEME_ID: &str = "midnight-blue";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    /// `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa` (CSS hex, alpha last).
    pub fn parse(text: &str) -> Option<Color> {
        let hex = text.trim().strip_prefix('#')?;
        if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let pair = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        let nibble = |i: usize| u8::from_str_radix(&hex[i..i + 1], 16).ok().map(|n| n * 17);
        match hex.len() {
            3 => Some(Color {
                r: nibble(0)?,
                g: nibble(1)?,
                b: nibble(2)?,
                a: 255,
            }),
            4 => Some(Color {
                r: nibble(0)?,
                g: nibble(1)?,
                b: nibble(2)?,
                a: nibble(3)?,
            }),
            6 => Some(Color {
                r: pair(0)?,
                g: pair(2)?,
                b: pair(4)?,
                a: 255,
            }),
            8 => Some(Color {
                r: pair(0)?,
                g: pair(2)?,
                b: pair(4)?,
                a: pair(6)?,
            }),
            _ => None,
        }
    }

    pub fn hex(self) -> String {
        if self.a == 255 {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
        }
    }

    pub fn with_alpha(self, alpha: f32) -> Color {
        Color {
            a: (alpha.clamp(0.0, 1.0) * 255.0).round() as u8,
            ..self
        }
    }

    /// `color-mix(in srgb, self <percent>%, other)`: `percent` of `self`, the rest of `other`.
    pub fn mix(self, percent: f32, other: Color) -> Color {
        let t = (percent / 100.0).clamp(0.0, 1.0);
        let lerp = |a: u8, b: u8| (f32::from(a) * t + f32::from(b) * (1.0 - t)).round() as u8;
        Color {
            r: lerp(self.r, other.r),
            g: lerp(self.g, other.g),
            b: lerp(self.b, other.b),
            a: lerp(self.a, other.a),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Light,
    Dark,
}

/// The 13 tokens, named as the CSS variables (`--bg-primary` is `bg_primary`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tokens {
    pub bg_primary: Color,
    pub bg_secondary: Color,
    pub bg_tertiary: Color,
    pub accent_primary: Color,
    pub accent_secondary: Color,
    pub accent_hover: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub text_muted: Color,
    pub border_color: Color,
    pub input_bg: Color,
    pub success: Color,
    pub error: Color,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeDef {
    pub id: String,
    pub name: String,
    pub mode: Mode,
    pub tokens: Tokens,
}

#[derive(Deserialize)]
struct RawTheme {
    id: String,
    name: String,
    #[serde(rename = "type")]
    kind: String,
    colors: std::collections::HashMap<String, String>,
}

pub fn parse_theme(json: &str) -> Result<ThemeDef, String> {
    let raw: RawTheme = serde_json::from_str(json).map_err(|e| e.to_string())?;
    let color = |key: &str| -> Result<Color, String> {
        let value = raw
            .colors
            .get(key)
            .ok_or_else(|| format!("{}: missing colour {key}", raw.id))?;
        Color::parse(value).ok_or_else(|| format!("{}: bad colour {key} = {value}", raw.id))
    };
    Ok(ThemeDef {
        mode: if raw.kind == "light" {
            Mode::Light
        } else {
            Mode::Dark
        },
        tokens: Tokens {
            bg_primary: color("bg-primary")?,
            bg_secondary: color("bg-secondary")?,
            bg_tertiary: color("bg-tertiary")?,
            accent_primary: color("accent-primary")?,
            accent_secondary: color("accent-secondary")?,
            accent_hover: color("accent-hover")?,
            text_primary: color("text-primary")?,
            text_secondary: color("text-secondary")?,
            text_muted: color("text-muted")?,
            border_color: color("border-color")?,
            input_bg: color("input-bg")?,
            success: color("success")?,
            error: color("error")?,
        },
        id: raw.id,
        name: raw.name,
    })
}

/// Every bundled theme, in file-name order. A file that fails to parse is skipped and logged.
pub fn all() -> &'static [ThemeDef] {
    static THEMES: OnceLock<Vec<ThemeDef>> = OnceLock::new();
    THEMES.get_or_init(|| {
        sources::THEME_SOURCES
            .iter()
            .filter_map(|(file, json)| match parse_theme(json) {
                Ok(theme) => Some(theme),
                Err(error) => {
                    log::error!("Skipping theme file {file}: {error}");
                    None
                }
            })
            .collect()
    })
}

pub fn get(id: &str) -> Option<&'static ThemeDef> {
    all().iter().find(|theme| theme.id == id)
}

/// The saved id when it still exists, otherwise the default (`getSavedTheme`).
pub fn resolve(saved: &str) -> &'static ThemeDef {
    get(saved)
        .or_else(|| get(DEFAULT_THEME_ID))
        .expect("the default theme is bundled")
}

/// A theme family: the light and dark variants share a base name (`Copper Glow`, `Copper Glow (Light)`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Family {
    pub name: String,
    pub light: Option<String>,
    pub dark: Option<String>,
}

pub fn base_name(name: &str) -> String {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r" \((Light|Dark)\)").expect("valid regex"))
        .replace(name, "")
        .into_owned()
}

/// Families sorted by name, as the picker lists them.
pub fn families() -> Vec<Family> {
    let mut families: Vec<Family> = Vec::new();
    for theme in all() {
        let name = base_name(&theme.name);
        let index = match families.iter().position(|f| f.name == name) {
            Some(index) => index,
            None => {
                families.push(Family {
                    name,
                    light: None,
                    dark: None,
                });
                families.len() - 1
            }
        };
        match theme.mode {
            Mode::Light => families[index].light = Some(theme.id.clone()),
            Mode::Dark => families[index].dark = Some(theme.id.clone()),
        }
    }
    families.sort_by(|a, b| locale_compare(&a.name, &b.name));
    families
}

/// Families that have a variant in `mode` (the grid under the Light/Dark switch).
pub fn families_in(mode: Mode) -> Vec<Family> {
    families()
        .into_iter()
        .filter(|f| match mode {
            Mode::Light => f.light.is_some(),
            Mode::Dark => f.dark.is_some(),
        })
        .collect()
}

/// The theme to select when the user flips the Light/Dark switch: the same family's other variant,
/// or `None` when the family has none (the picker then only changes the visible list).
pub fn switch_mode(current_id: &str, next: Mode) -> Option<String> {
    let current = get(current_id)?;
    let base = base_name(&current.name);
    let family = families().into_iter().find(|f| f.name == base)?;
    match next {
        Mode::Light => family.light,
        Mode::Dark => family.dark,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colour_parsing_covers_every_css_hex_form() {
        assert_eq!(
            Color::parse("#fff"),
            Some(Color {
                r: 255,
                g: 255,
                b: 255,
                a: 255
            })
        );
        assert_eq!(
            Color::parse("#f008"),
            Some(Color {
                r: 255,
                g: 0,
                b: 0,
                a: 136
            })
        );
        assert_eq!(
            Color::parse("#3b82f6"),
            Some(Color {
                r: 0x3b,
                g: 0x82,
                b: 0xf6,
                a: 255
            })
        );
        assert_eq!(
            Color::parse("#d9770680"),
            Some(Color {
                r: 0xd9,
                g: 0x77,
                b: 0x06,
                a: 0x80
            })
        );
        for bad in ["", "3b82f6", "#12", "#12345", "#gggggg", "red"] {
            assert_eq!(Color::parse(bad), None, "{bad}");
        }
        assert_eq!(Color::parse("#3b82f6").unwrap().hex(), "#3b82f6");
        assert_eq!(Color::parse("#d9770680").unwrap().hex(), "#d9770680");
    }

    #[test]
    fn mixing_matches_css_color_mix() {
        let accent = Color::parse("#3b82f6").unwrap();
        let bg = Color::parse("#0f172a").unwrap();
        // color-mix(in srgb, accent 12%, bg) -> 12% accent + 88% bg
        let mixed = accent.mix(12.0, bg);
        assert_eq!((mixed.r, mixed.g, mixed.b), (20, 36, 66));
        assert_eq!(accent.mix(100.0, bg), accent);
        assert_eq!(accent.mix(0.0, bg), bg);
    }

    #[test]
    fn every_bundled_theme_parses() {
        assert_eq!(
            all().len(),
            sources::THEME_SOURCES.len(),
            "a theme file failed to parse"
        );
        assert_eq!(all().len(), 35);
    }

    #[test]
    fn ids_are_unique_and_only_one_file_name_differs() {
        let mut seen = std::collections::HashSet::new();
        let mut renamed = Vec::new();
        for ((file, _), theme) in sources::THEME_SOURCES.iter().zip(all()) {
            assert!(seen.insert(&theme.id), "duplicate id {}", theme.id);
            if *file != theme.id {
                renamed.push((*file, theme.id.as_str()));
            }
        }
        // `dark.json` carries the id `gray`; saved preferences store ids, so it must not change.
        assert_eq!(renamed, [("dark", "gray")]);
    }

    #[test]
    fn the_default_theme_exists_and_unknown_ids_fall_back() {
        assert_eq!(resolve("midnight-blue").id, "midnight-blue");
        assert_eq!(resolve("no-such-theme").id, DEFAULT_THEME_ID);
        assert_eq!(resolve("").mode, Mode::Dark);
    }

    #[test]
    fn base_names_drop_the_variant_suffix() {
        assert_eq!(base_name("Copper Glow (Light)"), "Copper Glow");
        assert_eq!(base_name("Copper Glow"), "Copper Glow");
        assert_eq!(base_name("Soft Contrast (Dark)"), "Soft Contrast");
    }

    #[test]
    fn families_pair_variants_and_are_sorted() {
        let families = families();
        let names: Vec<_> = families.iter().map(|f| f.name.as_str()).collect();
        let mut sorted = names.clone();
        sorted.sort_by(|a, b| locale_compare(a, b));
        assert_eq!(names, sorted);
        let copper = families
            .iter()
            .find(|f| f.name == "Copper Glow")
            .expect("Copper Glow family");
        assert_eq!(copper.dark.as_deref(), Some("copper-glow"));
        assert_eq!(copper.light.as_deref(), Some("copper-glow-light"));
        // every theme belongs to exactly one family slot
        let slots: usize = families
            .iter()
            .map(|f| usize::from(f.light.is_some()) + usize::from(f.dark.is_some()))
            .sum();
        assert_eq!(slots, all().len());
    }

    #[test]
    fn mode_switch_keeps_the_family_when_it_has_the_other_variant() {
        assert_eq!(
            switch_mode("copper-glow", Mode::Light).as_deref(),
            Some("copper-glow-light")
        );
        assert_eq!(
            switch_mode("copper-glow-light", Mode::Dark).as_deref(),
            Some("copper-glow")
        );
        assert_eq!(
            switch_mode("copper-glow", Mode::Dark).as_deref(),
            Some("copper-glow")
        );
        assert_eq!(switch_mode("nonexistent", Mode::Dark), None);
    }

    #[test]
    fn mode_lists_only_include_families_with_that_variant() {
        for mode in [Mode::Light, Mode::Dark] {
            for family in families_in(mode) {
                let id = if mode == Mode::Light {
                    family.light
                } else {
                    family.dark
                }
                .unwrap();
                assert_eq!(get(&id).unwrap().mode, mode);
            }
        }
        assert!(families_in(Mode::Dark).len() >= 15);
    }
}
