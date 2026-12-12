//! Application bootstrap: startup, globals, keymap, the first window.

use gpui_kit::component::{h_flex, v_flex, ActiveTheme as _};
use gpui_kit::*;

use crate::services::Services;
use crate::startup;
use crate::theme::gpui_theme::{self, hsla, AppTheme};
use crate::theme::resolve;
use crate::windows::WindowKind;

actions!(dbplus, [ZoomIn, ZoomOut, ZoomReset, Quit]);

const BASE_REM: f32 = 16.0;

pub fn run() {
    crate::logging::init();
    let booted = dbplus_core::paths::app_data_dir().and_then(|dir| startup::boot(&dir));

    gpui_kit::application()
        .with_assets(crate::ui::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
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
                    bind_global_keys(cx);
                    open_main_window(cx);
                }
            }
            cx.activate(true);
        });
}

fn bind_global_keys(cx: &mut App) {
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
fn change_zoom(cx: &mut App, change: impl FnOnce(&mut dbplus_core::prefs::Prefs)) {
    let zoom = {
        let services = cx.global_mut::<Services>();
        change(&mut services.prefs);
        services.save_prefs();
        services.prefs.zoom
    };
    for handle in cx.windows() {
        let _ = handle.update(cx, |_, window, _| {
            window.set_rem_size(px(BASE_REM * zoom as f32))
        });
    }
}

/// Applies the saved zoom to a window that was just opened.
pub fn apply_zoom(window: &mut Window, cx: &App) {
    let zoom = cx.global::<Services>().prefs.zoom;
    window.set_rem_size(px(BASE_REM * zoom as f32));
}

fn open_main_window(cx: &mut App) {
    let options = WindowKind::Main.options(None, cx);
    gpui_kit::open_window(options, cx, |window, cx| {
        apply_zoom(window, cx);
        cx.new(|_| MainPlaceholder)
    })
    .detach_and_log_err(cx);
}

/// Stands in for the welcome screen until Phase 3.
struct MainPlaceholder;

impl Render for MainPlaceholder {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<AppTheme>();
        let t = theme.tokens();
        v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .gap_2()
            .bg(hsla(t.bg_primary))
            .text_color(hsla(t.text_primary))
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("DB+ SQL Manager"),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(hsla(t.text_secondary))
                    .child(format!(
                        "{} · theme {}",
                        env!("CARGO_PKG_VERSION"),
                        theme.0.name
                    )),
            )
    }
}

/// Fail-closed startup: the app store could not be opened, so only this window exists.
fn open_startup_error(message: String, cx: &mut App) {
    let options = WindowKind::Error.options(None, cx);
    gpui_kit::open_window(options, cx, move |_, cx| {
        cx.new(|_| StartupError { message })
    })
    .detach_and_log_err(cx);
}

struct StartupError {
    message: String,
}

impl Render for StartupError {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        v_flex()
            .size_full()
            .p_5()
            .gap_3()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("DB+ could not start"),
            )
            .child(
                div()
                    .flex_1()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child(self.message.clone()),
            )
            .child(
                h_flex().justify_end().child(
                    gpui_kit::component::button::Button::new("quit")
                        .label("Close")
                        .on_click(|_, _, cx| cx.quit()),
                ),
            )
    }
}
