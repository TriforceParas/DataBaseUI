//! The Preferences modal: Theme, Display (interface scale), Fonts (GPUI-only, G-07), Directories
//! (default save location) and Settings (change log).

use dbplus_core::prefs::{clamp_zoom, ZOOM_MAX, ZOOM_MIN, ZOOM_STEP};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::dialogs::{self, DialogOptions};
use crate::settings::{update_settings, Settings};
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::theme_picker::ThemePicker;
use crate::ui::easing;
use crate::ui::hover_fade::{border_towards, lerp, HoverFadeExt as _};
use crate::ui::icon_names::AppIcon;
use crate::ui::keys::KEYS;
use crate::ui::{icon, r};
use crate::workspace::font_picker::{FontKind, FontPicker};

const PRESETS: [f64; 6] = [0.8, 0.9, 1.0, 1.1, 1.25, 1.5];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Theme,
    Display,
    Fonts,
    Directories,
    Settings,
}

pub enum PreferencesEvent {
    Closed,
}

impl EventEmitter<PreferencesEvent> for Preferences {}

pub struct Preferences {
    section: Section,
    picker: Entity<ThemePicker>,
    /// Measured boxes of the slider track and the preview, updated while painting.
    track: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    preview_box: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    /// Width (CSS px) the display preview was last drawn at.
    preview_drawn: std::rc::Rc<std::cell::Cell<f32>>,
    dragging: bool,
    /// Interface and code font pickers, made the first time the Fonts section is shown (listing
    /// the installed fonts takes a moment).
    fonts: Option<(Entity<FontPicker>, Entity<FontPicker>)>,
    /// Change-log switch position, 0 off .. 1 on, sliding over 0.4 s (AN-21).
    switch: crate::ui::transition::Transition,
    /// Open/close animation level, 0..1, set by the workspace that shows this modal.
    presence: f32,
}

/// "100%" style label of a zoom factor.
pub fn percent(zoom: f64) -> String {
    format!("{}%", (zoom * 100.0).round() as i64)
}

impl Preferences {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            section: Section::Theme,
            picker: cx.new(|cx| ThemePicker::new(cx)),
            track: Default::default(),
            preview_box: Default::default(),
            preview_drawn: Default::default(),
            dragging: false,
            presence: 1.0,
            fonts: None,
            switch: crate::ui::transition::Transition::new(
                std::time::Duration::from_millis(400),
                crate::ui::easing::ease,
                if Settings::get(cx).enable_change_log {
                    1.0
                } else {
                    0.0
                },
            ),
        }
    }

    /// Width (CSS px) the display preview was last drawn at; 480 until the pane is measured.
    pub fn preview_width(&self) -> f32 {
        self.preview_drawn.get()
    }

    /// The open/close animation level (0 gone .. 1 shown) the workspace draws this modal at.
    pub fn set_presence(&mut self, level: f32, cx: &mut Context<Self>) {
        if (level - self.presence).abs() > f32::EPSILON {
            self.presence = level;
            cx.notify();
        }
    }

    pub fn section(&self) -> Section {
        self.section
    }

    /// The interface and code font pickers, once the Fonts section has been shown.
    pub fn font_pickers(&self) -> Option<(Entity<FontPicker>, Entity<FontPicker>)> {
        self.fonts.clone()
    }

    fn make_font_pickers(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (Entity<FontPicker>, Entity<FontPicker>) {
        let all = std::rc::Rc::new(crate::ui::fonts::available(cx));
        let ui = cx.new(|cx| FontPicker::new(FontKind::Interface, all.clone(), window, cx));
        let code = cx.new(|cx| FontPicker::new(FontKind::Code, all, window, cx));
        (ui, code)
    }

    /// Where the change-log switch knob is drawn now, 0 off .. 1 on.
    pub fn switch_level(&self) -> f32 {
        self.switch.level(std::time::Instant::now())
    }

    pub fn select(&mut self, section: Section, cx: &mut Context<Self>) {
        self.section = section;
        cx.notify();
    }

    pub fn set_zoom(&mut self, zoom: f64, cx: &mut Context<Self>) {
        let zoom = (clamp_zoom(zoom) * 100.0).round() / 100.0;
        crate::app::change_zoom(cx, |prefs| prefs.zoom = zoom);
        cx.notify();
    }

    /// Sets the zoom from a pointer position over the slider track.
    fn slide(&mut self, x: Pixels, cx: &mut Context<Self>) {
        let bounds = self.track.get();
        let width = f32::from(bounds.size.width);
        if width <= 0.0 {
            return;
        }
        let fraction = f32::from(x - bounds.origin.x) / width;
        self.set_zoom(
            crate::workspace::display_preview::slider_value(fraction, ZOOM_MIN, ZOOM_MAX),
            cx,
        );
    }

    pub fn set_export_path(&mut self, path: String, cx: &mut Context<Self>) {
        update_settings(cx, |prefs| prefs.default_export_path = path);
        cx.notify();
    }

    pub fn set_change_log(&mut self, enabled: bool, cx: &mut Context<Self>) {
        update_settings(cx, |prefs| prefs.enable_change_log = enabled);
        let target = if enabled { 1.0 } else { 0.0 };
        if cx.reduce_motion() {
            self.switch = crate::ui::transition::Transition::new(
                std::time::Duration::from_millis(400),
                crate::ui::easing::ease,
                target,
            );
        } else {
            self.switch.set_target(target, std::time::Instant::now());
        }
        cx.refresh_windows();
        cx.notify();
    }

    fn toggle_change_log(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !Settings::get(cx).enable_change_log {
            self.set_change_log(true, cx);
            return;
        }
        let ask = dialogs::confirm(
            window,
            cx,
            DialogOptions::new(
                "Turn off change review?",
                "Without the change log, grid edits and deletes are applied to the database immediately, with no chance to review them first.",
            )
            .confirm_label("Turn off review")
            .danger(),
        );
        cx.spawn(async move |this, cx| {
            if ask.await {
                let _ = this.update(cx, |this, cx| this.set_change_log(false, cx));
            }
        })
        .detach();
    }

    fn browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else {
                return;
            };
            if let Some(path) = paths.into_iter().next() {
                let _ = this.update(cx, |this, cx| {
                    this.set_export_path(path.to_string_lossy().to_string(), cx)
                });
            }
        })
        .detach();
    }
}

impl Render for Preferences {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.section == Section::Fonts && self.fonts.is_none() {
            self.fonts = Some(self.make_font_pickers(window, cx));
        }
        let t = *cx.global::<AppTheme>().tokens();
        let accent = hsla(t.accent_primary);
        let prefs = Settings::get(cx).clone();
        let zoom = prefs.zoom;
        let section = self.section;

        let nav = |id: &'static str, label: &'static str, glyph: AppIcon, value: Section| {
            let active = section == value;
            h_flex()
                .id(id)
                .w_full()
                .items_center()
                .gap(r(10.0))
                .px(r(16.0))
                .py(r(12.0))
                .mb(r(4.0))
                .rounded(r(6.0))
                .text_size(r(15.2))
                .font_weight(if active {
                    FontWeight::MEDIUM
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if active {
                    hsla(t.text_primary)
                } else {
                    hsla(t.text_secondary)
                })
                .when(active, |el| el.bg(hsla(t.bg_tertiary)))
                .cursor_pointer()
                .child(icon(
                    glyph,
                    18.0,
                    if active {
                        hsla(t.text_primary)
                    } else {
                        hsla(t.text_secondary)
                    },
                ))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| this.select(value, cx)))
        };

        let heading =
            |title: &'static str, subtitle: &'static str| section_header(&t, title, subtitle);

        let content: AnyElement = match section {
            Section::Theme => self.picker.clone().into_any_element(),
            Section::Display => {
                // `.iconButton`: 30 px, border colour → accent over 0.15 s (TR-10); disabled 0.45.
                let step_button = |id: &'static str, glyph: AppIcon, enabled: bool, delta: f64| {
                    div()
                        .id(id)
                        .size(r(30.0))
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .rounded(r(6.0))
                        .border_1()
                        .border_color(hsla(t.border_color))
                        .bg(hsla(t.bg_tertiary))
                        .opacity(if enabled { 1.0 } else { 0.45 })
                        .cursor(if enabled {
                            CursorStyle::PointingHand
                        } else {
                            CursorStyle::OperationNotAllowed
                        })
                        .child(icon(glyph, 16.0, hsla(t.text_primary)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if enabled {
                                let z = Settings::get(cx).zoom;
                                this.set_zoom(z + delta, cx);
                            }
                        }))
                        .hover_fade(DISPLAY_HOVER, easing::ease, move |h, d| {
                            if enabled {
                                border_towards(d, accent, h)
                            } else {
                                d
                            }
                        })
                };
                let kbd = |label: &'static str| {
                    div()
                        .px(r(5.0))
                        .rounded(r(4.0))
                        .border_1()
                        .border_color(hsla(t.border_color))
                        .bg(hsla(t.bg_tertiary))
                        .text_size(r(11.52))
                        .text_color(hsla(t.text_secondary))
                        .child(label)
                };
                v_flex()
                    .gap(r(22.0))
                    .child(heading("Interface scale", SCALE_SUBTITLE))
                    .child(
                        v_flex()
                            .gap(r(12.0))
                            .child(
                                h_flex()
                                    .max_w(r(460.0))
                                    .items_center()
                                    .gap(r(12.0))
                                    .child(step_button(
                                        "zoom-out",
                                        AppIcon::RiZoomOutLine,
                                        zoom > ZOOM_MIN + 1e-9,
                                        -ZOOM_STEP,
                                    ))
                                    .child({
                                        let (track, rect) =
                                            (self.track.clone(), self.track.clone());
                                        let fraction =
                                            ((zoom - ZOOM_MIN) / (ZOOM_MAX - ZOOM_MIN)) as f32;
                                        div()
                                            .id("zoom-slider")
                                            .relative()
                                            .flex_1()
                                            .min_w_0()
                                            .h(r(20.0))
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .child(
                                                canvas(
                                                    move |bounds, _, _| track.set(bounds),
                                                    |_, _, _, _| {},
                                                )
                                                .absolute()
                                                .top_0()
                                                .left_0()
                                                .size_full(),
                                            )
                                            .child(
                                                div()
                                                    .w_full()
                                                    .h(r(6.0))
                                                    .rounded_full()
                                                    .bg(hsla(t.bg_tertiary))
                                                    .child(
                                                        div()
                                                            .h_full()
                                                            .rounded_full()
                                                            .bg(accent)
                                                            .w(relative(fraction)),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .absolute()
                                                    .top(r(2.0))
                                                    .left(relative(fraction))
                                                    .ml(r(-8.0))
                                                    .size(r(16.0))
                                                    .rounded_full()
                                                    .bg(accent)
                                                    .border_2()
                                                    .border_color(hsla(t.bg_primary)),
                                            )
                                            .on_mouse_down(
                                                MouseButton::Left,
                                                cx.listener(
                                                    move |this, event: &MouseDownEvent, _, cx| {
                                                        let _ = &rect;
                                                        this.dragging = true;
                                                        this.slide(event.position.x, cx);
                                                    },
                                                ),
                                            )
                                            .on_mouse_move(cx.listener(
                                                |this, event: &MouseMoveEvent, _, cx| {
                                                    if this.dragging && event.dragging() {
                                                        this.slide(event.position.x, cx);
                                                    }
                                                },
                                            ))
                                            .on_mouse_up(
                                                MouseButton::Left,
                                                cx.listener(|this, _, _, _| this.dragging = false),
                                            )
                                            .on_mouse_up_out(
                                                MouseButton::Left,
                                                cx.listener(|this, _, _, _| this.dragging = false),
                                            )
                                    })
                                    .child(step_button(
                                        "zoom-in",
                                        AppIcon::RiZoomInLine,
                                        zoom < ZOOM_MAX - 1e-9,
                                        ZOOM_STEP,
                                    ))
                                    .child(
                                        div()
                                            .min_w(r(51.2))
                                            .text_right()
                                            .text_size(r(15.2))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(hsla(t.text_primary))
                                            .child(percent(zoom)),
                                    ),
                            )
                            .child(h_flex().flex_wrap().gap(r(6.0)).children(
                                PRESETS.into_iter().map(|preset| {
                                    let active = (zoom - preset).abs() < 0.001;
                                    // Preset buttons fade colour, border and background
                                    // over 0.15 s.
                                    div()
                                        .id(SharedString::from(format!("preset-{preset}")))
                                        .px(r(11.0))
                                        .py(r(4.0))
                                        .rounded_full()
                                        .border_1()
                                        .text_size(r(12.8))
                                        .cursor_pointer()
                                        .when(active, |el| el.font_weight(FontWeight::SEMIBOLD))
                                        .child(if preset == 1.0 {
                                            "100% · Default".to_string()
                                        } else {
                                            percent(preset)
                                        })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.set_zoom(preset, cx)
                                        }))
                                        .hover_fade(DISPLAY_HOVER, easing::ease, move |h, d| {
                                            if active {
                                                d.text_color(accent)
                                                    .border_color(accent)
                                                    .bg(accent.opacity(0.1))
                                            } else {
                                                d.text_color(lerp(
                                                    hsla(t.text_secondary),
                                                    hsla(t.text_primary),
                                                    h,
                                                ))
                                                .border_color(lerp(
                                                    hsla(t.border_color),
                                                    hsla(
                                                        t.accent_primary.mix(50.0, t.border_color),
                                                    ),
                                                    h,
                                                ))
                                            }
                                        })
                                }),
                            ))
                            .child(
                                h_flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap(r(4.0))
                                    .text_size(r(12.48))
                                    .text_color(hsla(t.text_muted))
                                    .child("Shortcuts:")
                                    .child(kbd(KEYS.primary))
                                    .child(kbd("+"))
                                    .child("/")
                                    .child(kbd(KEYS.primary))
                                    .child(kbd("−"))
                                    .child("to adjust,")
                                    .child(kbd(KEYS.primary))
                                    .child(kbd("0"))
                                    .child("to reset."),
                            ),
                    )
                    .child({
                        let measure = self.preview_box.clone();
                        let me = cx.entity_id();
                        let width = f32::from(self.preview_box.get().size.width)
                            / (f32::from(window.rem_size()) / 16.0);
                        let width = if width > 1.0 { width } else { 480.0 };
                        self.preview_drawn.set(width);
                        div()
                            .relative()
                            .w_full()
                            .child(
                                canvas(
                                    move |bounds, _, cx| {
                                        // The preview is drawn from this width, so a first or
                                        // changed measurement must render this view again. A
                                        // plain window refresh reuses the cached view and keeps
                                        // the fallback width until something else notifies.
                                        let before = measure.get().size.width;
                                        measure.set(bounds);
                                        if (f32::from(before) - f32::from(bounds.size.width)).abs()
                                            > 0.5
                                        {
                                            // A notify while the frame is being drawn is dropped;
                                            // send it once the frame is done.
                                            cx.defer(move |cx| cx.notify(me));
                                        }
                                    },
                                    |_, _, _, _| {},
                                )
                                .absolute()
                                .top_0()
                                .left_0()
                                .size_full(),
                            )
                            .child(crate::workspace::display_preview::preview(&t, zoom, width))
                    })
                    .into_any_element()
            }
            Section::Fonts => {
                let (ui, code) = self.fonts.clone().expect("made above");
                v_flex()
                    .gap(r(28.0))
                    .child(heading(
                        "Fonts",
                        "Choose any font installed on this computer. Changes apply to every window right away.",
                    ))
                    .child(ui)
                    .child(code)
                    .into_any_element()
            }
            Section::Directories => v_flex()
                .child(div().mb(r(22.0)).child(heading(
                    "Default save locations",
                    "Where query exports are saved, and where the profile export and import dialogs open.",
                )))
                .child(
                    div()
                        .mb(r(8.0))
                        .font_weight(FontWeight::MEDIUM)
                        .child("Root Directory"),
                )
                .child(
                    h_flex()
                        .gap(r(10.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .p(r(10.0))
                                .rounded(r(6.0))
                                .border_1()
                                .border_color(hsla(t.border_color))
                                .bg(hsla(t.bg_tertiary))
                                .text_color(hsla(t.text_primary))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(if prefs.default_export_path.is_empty() {
                                    "Not set".to_string()
                                } else {
                                    prefs.default_export_path.clone()
                                }),
                        )
                        .child(
                            h_flex()
                                .id("browse")
                                .flex_none()
                                .items_center()
                                .gap(r(6.0))
                                .px(r(14.0))
                                .rounded(r(6.0))
                                .border_1()
                                .border_color(hsla(t.border_color))
                                .bg(hsla(t.bg_tertiary))
                                .cursor_pointer()
                                // TR-12: `.browseBtn` (`transition: all 0.2s`).
                                .hover_fade(
                                    crate::ui::hover_fade::TR_200,
                                    easing::ease,
                                    move |h, d| {
                                        let d = crate::ui::hover_fade::bg_towards(
                                            d,
                                            hsla(t.bg_secondary),
                                            h,
                                        );
                                        border_towards(d, hsla(t.text_secondary), h)
                                    },
                                )
                                .child(icon(AppIcon::RiFolderOpenLine, 16.0, hsla(t.text_primary)))
                                .child("Browse")
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.browse(window, cx)),
                                ),
                        ),
                )
                .child(
                    div()
                        .mt(r(8.0))
                        .text_size(r(13.6))
                        .text_color(hsla(t.text_secondary))
                        .child("Files will be saved in the following structure:"),
                )
                .child(
                    div()
                        .mt(r(4.0))
                        .px(r(4.0))
                        .rounded(r(4.0))
                        .bg(hsla(t.bg_tertiary))
                        .text_size(r(13.6))
                        .child("SQL-UI-APP > [Connection Name] > [Database Name] > [Type]"),
                )
                .into_any_element(),
            Section::Settings => {
                let now = std::time::Instant::now();
                let level = self.switch.level(now);
                if self.switch.is_animating(now) {
                    window.request_animation_frame();
                }
                let track = hsla(t.accent_primary.mix(
                    level * 100.0,
                    crate::theme::Color::parse("#cccccc").expect("colour"),
                ));
                v_flex()
                    .child(div().mb(r(22.0)).child(heading(
                        "Application settings",
                        "How DB+ behaves in every connection window.",
                    )))
                    .child(
                        h_flex()
                            .w_full()
                            .p(r(20.0))
                            .gap(r(24.0))
                            .items_center()
                            .justify_between()
                            .rounded(r(8.0))
                            .border_1()
                            .border_color(hsla(t.border_color))
                            .bg(hsla(t.bg_tertiary))
                            .child(
                                v_flex()
                                    .flex_1()
                                    .min_w_0()
                                    .gap(r(5.0))
                                    .child(div().font_weight(FontWeight::SEMIBOLD).child("Enable Change Log"))
                                    .child(
                                        div()
                                            .text_size(r(14.4))
                                            .text_color(hsla(t.text_secondary))
                                            .child("When enabled, data modifications (UPDATE/DELETE) are queued for review. When disabled, changes are applied immediately."),
                                    ),
                            )
                            .child(
                                div()
                                    .id("changelog-toggle")
                                    .flex_none()
                                    .w(r(50.0))
                                    .h(r(26.0))
                                    .rounded(r(26.0))
                                    .relative()
                                    .cursor_pointer()
                                    .bg(track)
                                    .child(
                                        div()
                                            .absolute()
                                            .bottom(r(4.0))
                                            .left(r(4.0 + 22.0 * level))
                                            .size(r(18.0))
                                            .rounded_full()
                                            .bg(gpui_kit::white()),
                                    )
                                    .on_click(cx.listener(|this, _, window, cx| this.toggle_change_log(window, cx))),
                            ),
                    )
                    .into_any_element()
            }
        };
        let _ = window;

        div()
            .id("prefs-backdrop")
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui_kit::black().opacity(0.6 * self.presence))
            .occlude()
            .on_click(cx.listener(|_, _, _, cx| cx.emit(PreferencesEvent::Closed)))
            .child(
                crate::ui::presence::modal_style(v_flex(), self.presence)
                    .id("prefs-panel")
                    .w(relative(0.75))
                    .h(relative(0.75))
                    .max_w(r(1900.0))
                    .max_h(r(800.0))
                    .overflow_hidden()
                    .rounded(r(12.0))
                    .border_1()
                    .border_color(hsla(t.border_color))
                    .bg(hsla(t.bg_secondary))
                    // `boxShadow: var(--shadow-xl)`.
                    .shadow(crate::ui::shadow::xl())
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .child(
                        h_flex()
                            .flex_none()
                            .items_center()
                            .justify_between()
                            .px(r(30.0))
                            .py(r(20.0))
                            .border_b_1()
                            .border_color(hsla(t.border_color))
                            .child(
                                div()
                                    .text_size(r(19.2))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child("Preferences"),
                            )
                            .child(
                                div()
                                    .id("prefs-close")
                                    .p(r(4.0))
                                    .cursor_pointer()
                                    .child(icon(AppIcon::RiCloseLine, 24.0, hsla(t.text_secondary)))
                                    .on_click(
                                        cx.listener(|_, _, _, cx| {
                                            cx.emit(PreferencesEvent::Closed)
                                        }),
                                    ),
                            ),
                    )
                    .child(
                        h_flex()
                            .flex_1()
                            .min_h_0()
                            .child(
                                v_flex()
                                    .w(r(220.0))
                                    .h_full()
                                    .flex_none()
                                    .p(r(16.0))
                                    .border_r_1()
                                    .border_color(hsla(t.border_color))
                                    .child(nav(
                                        "nav-theme",
                                        "Theme",
                                        AppIcon::RiPaletteLine,
                                        Section::Theme,
                                    ))
                                    .child(nav(
                                        "nav-display",
                                        "Display",
                                        AppIcon::RiComputerLine,
                                        Section::Display,
                                    ))
                                    .child(nav(
                                        "nav-fonts",
                                        "Fonts",
                                        AppIcon::RiFontSize,
                                        Section::Fonts,
                                    ))
                                    .child(nav(
                                        "nav-dirs",
                                        "Directories",
                                        AppIcon::RiFolderLine,
                                        Section::Directories,
                                    ))
                                    .child(nav(
                                        "nav-settings",
                                        "Settings",
                                        AppIcon::RiSettings3Line,
                                        Section::Settings,
                                    )),
                            )
                            .child(
                                div()
                                    .id("prefs-content")
                                    .flex_1()
                                    .h_full()
                                    .min_w_0()
                                    .p(r(30.0))
                                    .overflow_y_scroll()
                                    .child(
                                        div().w_full().max_w(r(CONTENT_MAX_WIDTH)).child(content),
                                    ),
                            ),
                    ),
            )
    }
}

/// Widest the section content grows on large windows (CSS px), so lines stay readable.
const CONTENT_MAX_WIDTH: f32 = 920.0;

/// The title and one-line description every section starts with (Theme draws its own, in the
/// same style, next to the Light/Dark switch).
pub(crate) fn section_header(
    t: &crate::theme::Tokens,
    title: &'static str,
    subtitle: &'static str,
) -> impl IntoElement {
    v_flex()
        .min_w_0()
        .child(
            div()
                .text_size(r(16.8))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(hsla(t.text_primary))
                .child(title),
        )
        .child(
            div()
                .mt(r(4.0))
                .text_size(r(14.08))
                .text_color(hsla(t.text_secondary))
                .child(subtitle),
        )
}

/// TR-10: display settings buttons and presets fade over 0.15 s.
const DISPLAY_HOVER: std::time::Duration = std::time::Duration::from_millis(150);

const SCALE_SUBTITLE: &str =
    "Make text and controls larger or smaller. The preview shows how much of the workspace fits at each size.";

#[cfg(test)]
mod tests {
    use super::percent;

    #[test]
    fn zoom_is_shown_as_a_whole_percent() {
        assert_eq!(percent(1.0), "100%");
        assert_eq!(percent(1.25), "125%");
        assert_eq!(percent(0.8), "80%");
    }
}
