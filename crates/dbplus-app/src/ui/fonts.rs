//! Fonts: the bundled defaults (Inter for the interface, JetBrains Mono for code) and the user's
//! choice from Preferences > Fonts, which may be any font installed on the computer.
//!
//! The chosen families live on the widget theme (`font_family` / `mono_font_family`), so every
//! window and widget picks them up; code text in our own views asks [`code`].

use std::borrow::Cow;

use gpui_kit::component::Theme;
use gpui_kit::{App, SharedString};

use crate::services::Services;

pub const DEFAULT_UI_FONT: &str = "Inter";
pub const DEFAULT_CODE_FONT: &str = "JetBrains Mono";

const BUNDLED: [&[u8]; 8] = [
    include_bytes!("../../assets/fonts/Inter-Regular.ttf"),
    include_bytes!("../../assets/fonts/Inter-Medium.ttf"),
    include_bytes!("../../assets/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../../assets/fonts/Inter-Bold.ttf"),
    include_bytes!("../../assets/fonts/JetBrainsMono-Regular.ttf"),
    include_bytes!("../../assets/fonts/JetBrainsMono-Medium.ttf"),
    include_bytes!("../../assets/fonts/JetBrainsMono-Bold.ttf"),
    include_bytes!("../../assets/fonts/JetBrainsMono-Italic.ttf"),
];

/// Makes the bundled fonts available, so the defaults look the same on every computer.
pub fn register_bundled(cx: &App) {
    let fonts = BUNDLED.iter().map(|bytes| Cow::Borrowed(*bytes)).collect();
    if let Err(error) = cx.text_system().add_fonts(fonts) {
        log::warn!("Could not load the bundled fonts: {error}");
    }
}

/// Font families that can be chosen: everything installed plus the bundled fonts, sorted, without
/// hidden platform aliases such as `.SystemUIFont`.
pub fn available(cx: &App) -> Vec<SharedString> {
    cx.text_system()
        .all_font_names()
        .into_iter()
        .filter(|name| !name.is_empty() && !name.starts_with('.'))
        .map(SharedString::from)
        .collect()
}

/// The family to use for a stored choice: the default when nothing is chosen or the chosen font
/// is no longer installed. When the platform lists no fonts at all, the choice is trusted.
pub fn effective(choice: &str, default: &'static str, installed: &[SharedString]) -> SharedString {
    let known = installed.is_empty() || installed.iter().any(|name| name.as_ref() == choice);
    if !choice.is_empty() && known {
        SharedString::from(choice.to_string())
    } else {
        SharedString::from(default)
    }
}

/// Puts the saved font choices on the widget theme and redraws every window.
pub fn apply(cx: &mut App) {
    let Some(prefs) = cx.try_global::<Services>().map(|s| s.prefs.clone()) else {
        return;
    };
    let installed = available(cx);
    let ui = effective(&prefs.ui_font, DEFAULT_UI_FONT, &installed);
    let code = effective(&prefs.code_font, DEFAULT_CODE_FONT, &installed);
    let theme = Theme::global_mut(cx);
    if theme.font_family != ui || theme.mono_font_family != code {
        theme.font_family = ui;
        theme.mono_font_family = code;
        cx.refresh_windows();
    }
}

/// The family for code text (SQL, values in dialogs, paths) in our own views.
pub fn code(cx: &App) -> SharedString {
    Theme::global(cx).mono_font_family.clone()
}

#[cfg(test)]
mod tests {
    use super::{effective, BUNDLED, DEFAULT_CODE_FONT, DEFAULT_UI_FONT};
    use gpui_kit::SharedString;

    #[test]
    fn a_missing_or_empty_choice_falls_back_to_the_default() {
        let installed: Vec<SharedString> = vec!["Inter".into(), "Noto Sans".into()];
        assert_eq!(
            effective("Noto Sans", DEFAULT_UI_FONT, &installed),
            "Noto Sans"
        );
        assert_eq!(effective("", DEFAULT_UI_FONT, &installed), "Inter");
        assert_eq!(
            effective("Uninstalled Font", DEFAULT_CODE_FONT, &installed),
            "JetBrains Mono"
        );
        assert_eq!(effective("Noto Sans", DEFAULT_UI_FONT, &[]), "Noto Sans");
    }

    #[test]
    fn bundled_fonts_are_truetype_files() {
        for bytes in BUNDLED {
            assert_eq!(&bytes[..4], &[0, 1, 0, 0], "TrueType header");
        }
    }
}
