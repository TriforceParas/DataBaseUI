//! Embedded assets: the app's own icons first, then GPUI Kit's built-in catalog.

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString};

#[derive(rust_embed::RustEmbed)]
#[folder = "assets"]
#[include = "app-icons/**/*.svg"]
#[include = "app-art/**/*.svg"]
struct AppAssets;

/// The asset source for every window.
pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if let Some(file) = AppAssets::get(path) {
            return Ok(Some(file.data));
        }
        gpui_kit::assets::Assets.load(path)
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths: Vec<SharedString> = AppAssets::iter()
            .filter(|name| name.starts_with(path))
            .map(|name| SharedString::from(name.to_string()))
            .collect();
        paths.extend(gpui_kit::assets::Assets.list(path)?);
        Ok(paths)
    }
}

#[cfg(test)]
mod tests {
    use super::Assets;
    use crate::ui::icon_names::AppIcon;
    use gpui_kit::AssetSource;

    #[test]
    fn every_icon_in_the_enum_is_embedded_and_is_an_svg() {
        for icon in AppIcon::ALL {
            let data = Assets
                .load(icon.path())
                .unwrap_or_else(|e| panic!("{icon:?}: {e}"))
                .unwrap_or_else(|| panic!("{icon:?} is missing"));
            let text = std::str::from_utf8(&data).expect("utf-8 svg");
            assert!(
                text.starts_with("<svg") && text.contains("<path"),
                "{icon:?} is not a path svg"
            );
        }
    }

    #[test]
    fn the_loader_art_is_embedded() {
        for name in ["base", "band-1", "band-2", "band-3"] {
            let path = format!("app-art/loader-db-{name}.svg");
            assert!(Assets.load(&path).unwrap().is_some(), "{path}");
        }
    }

    #[test]
    fn the_kits_own_icons_still_resolve() {
        assert!(Assets.load("icons/check.svg").unwrap().is_some());
    }
}
