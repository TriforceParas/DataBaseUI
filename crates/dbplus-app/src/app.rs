//! Application bootstrap: startup, globals, keymap, the first window.

use gpui_kit::*;

use crate::services::Services;
use crate::startup;
use crate::theme::gpui_theme::{self};
use crate::theme::resolve;

actions!(dbplus, [ZoomIn, ZoomOut, ZoomReset, Quit]);

const BASE_REM: f32 = 16.0;

pub fn run() {
    crate::logging::init();
    let booted = dbplus_core::paths::app_data_dir()
        .map_err(String::from)
        .and_then(|dir| startup::boot(&dir));

    gpui_kit::application()
        .with_assets(crate::ui::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            crate::ui::fonts::register_bundled(cx);
            crate::ui::motion::follow_system(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            match booted {
                Err(message) => {
                    log::error!("Startup failed: {message}");
                    open_startup_error(message, cx);
                }
                Ok(booted) => {
                    let theme = resolve(&booted.prefs.theme);
                    crate::error_report::install_panic_hook(booted.backend.clone());
                    cx.set_global(Services::new(booted));
                    gpui_theme::apply(theme, cx);
                    crate::ui::fonts::apply(cx);
                    bind_global_keys(cx);
                    crate::shell::open_main_window(cx);
                    // D-05: like the Tauri app, check once at launch from the main window, but only
                    // for an installed copy (a build run from its target directory has nothing to
                    // replace and would prompt on every start).
                    if crate::updater::installer().is_some() {
                        crate::shell::check_for_updates(false, cx);
                    }
                }
            }
            cx.activate(true);
        });
}

pub fn bind_global_keys(cx: &mut App) {
    // Ctrl on Windows/Linux, Cmd on macOS.
    #[cfg(target_os = "macos")]
    let keys = ["cmd-=", "cmd-+", "cmd--", "cmd-0"];
    #[cfg(not(target_os = "macos"))]
    let keys = ["ctrl-=", "ctrl-+", "ctrl--", "ctrl-0"];
    cx.bind_keys([
        KeyBinding::new(keys[0], ZoomIn, None),
        KeyBinding::new(keys[1], ZoomIn, None),
        KeyBinding::new(keys[2], ZoomOut, None),
        KeyBinding::new(keys[3], ZoomReset, None),
    ]);
    crate::workspace::query::bind_keys(cx);
    cx.on_action(|_: &ZoomIn, cx| {
        change_zoom(cx, |prefs| prefs.zoom_by(dbplus_core::prefs::ZOOM_STEP))
    });
    cx.on_action(|_: &ZoomOut, cx| {
        change_zoom(cx, |prefs| prefs.zoom_by(-dbplus_core::prefs::ZOOM_STEP))
    });
    cx.on_action(|_: &ZoomReset, cx| change_zoom(cx, |prefs| prefs.reset_zoom()));
}

/// Interface zoom (Ctrl +/-/0). Every custom view sizes itself in rems, so scaling the window's
/// rem size scales the interface; the value persists in preferences.
pub fn change_zoom(cx: &mut App, change: impl FnOnce(&mut dbplus_core::prefs::Prefs)) {
    let zoom = {
        let services = cx.global_mut::<Services>();
        change(&mut services.prefs);
        services.save_prefs();
        services.prefs.zoom
    };
    // The window's root sets its rem size from the theme's font size on every frame, so the zoom
    // has to live there or it is overwritten straight away.
    sync_theme_font_size(cx);
    // The action usually fires while its window is mid-update, so apply after it finishes.
    cx.defer(move |cx| {
        for handle in cx.windows() {
            let _ = handle.update(cx, |_, window, _| {
                window.set_rem_size(px(BASE_REM * zoom as f32));
                // Without this the window keeps showing the old size until something else repaints.
                window.refresh();
            });
        }
    });
}

/// Makes the theme's base font size `16 * zoom`; the component root turns it into the rem size.
pub fn sync_theme_font_size(cx: &mut App) {
    let zoom = cx
        .try_global::<Services>()
        .map_or(1.0, |services| services.prefs.zoom);
    gpui_kit::component::Theme::global_mut(cx).font_size = px(BASE_REM * zoom as f32);
}

/// Applies the saved zoom to a window that was just opened.
pub fn apply_zoom(window: &mut Window, cx: &App) {
    let zoom = cx.global::<Services>().prefs.zoom;
    window.set_rem_size(px(BASE_REM * zoom as f32));
}

/// Fail-closed startup: the app store could not be opened, so only this window exists.
fn open_startup_error(message: String, cx: &mut App) {
    crate::aux_windows::open_error_window(cx, "DB+ could not start", message);
}
