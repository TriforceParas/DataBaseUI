//! The Preferences modal changes and persists zoom, export directory and the change-log switch.

use dbplus_app::startup::boot_in;
use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_app::workspace::preferences::{Preferences, Section};
use gpui::{AppContext as _, TestAppContext};

#[gpui::test]
async fn preferences_persist_their_settings(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = std::env::temp_dir().join(format!("dbplus-prefs-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let booted = boot_in(&dir, None).expect("boot");
    cx.update(|cx| {
        gpui_kit::init(cx);
        dbplus_app::app::install_globals(booted, cx);
        gpui_theme::apply(resolve("midnight-blue"), cx);
    });
    let prefs = cx.new(Preferences::new);
    prefs.read_with(cx, |p, _| assert_eq!(p.section(), Section::Theme));
    prefs.update(cx, |p, cx| {
        p.select(Section::Display, cx);
        p.set_zoom(1.25, cx);
        p.set_export_path("/tmp/exports".into(), cx);
        p.set_change_log(false, cx);
    });
    cx.run_until_parked();
    cx.update(|cx| {
        let saved = dbplus_app::settings::Settings::get(cx);
        assert!((saved.zoom - 1.25).abs() < 1e-9);
        assert_eq!(saved.default_export_path, "/tmp/exports");
        assert!(!saved.enable_change_log);
    });
    // The switch knob slides over 0.4 s instead of jumping.
    std::thread::sleep(std::time::Duration::from_millis(150));
    let mid = prefs.read_with(cx, |p, _| p.switch_level());
    assert!(mid > 0.0 && mid < 1.0, "part way: {mid}");
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(prefs.read_with(cx, |p, _| p.switch_level()), 0.0);
    prefs.update(cx, |p, cx| p.set_zoom(9.0, cx));
    cx.update(|cx| assert!((dbplus_app::settings::Settings::get(cx).zoom - 2.0).abs() < 1e-9));
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn the_font_pickers_search_save_and_apply_the_choice(cx: &mut TestAppContext) {
    use dbplus_app::ui::fonts;
    use dbplus_app::workspace::font_picker::{FontKind, FontPicker};
    use gpui_kit::component::Theme;
    use gpui_kit::SharedString;

    cx.executor().allow_parking();
    let dir = std::env::temp_dir().join(format!("dbplus-fonts-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let booted = boot_in(&dir, None).expect("boot");
    cx.update(|cx| {
        gpui_kit::init(cx);
        fonts::register_bundled(cx);
        dbplus_app::app::install_globals(booted, cx);
        gpui_theme::apply(resolve("midnight-blue"), cx);
        fonts::apply(cx);
        assert_eq!(Theme::global(cx).font_family, fonts::DEFAULT_UI_FONT);
        assert_eq!(Theme::global(cx).mono_font_family, fonts::DEFAULT_CODE_FONT);
    });

    // The Fonts section makes both pickers the first time it is shown.
    let (prefs, vcx) = cx.add_window_view(|_, cx| {
        let mut p = Preferences::new(cx);
        p.select(Section::Fonts, cx);
        p
    });
    vcx.run_until_parked();
    assert!(prefs.read_with(vcx, |p, _| p.font_pickers().is_some()));

    // The test platform lists no fonts, so the pickers below get a fixed list.
    let all: std::rc::Rc<Vec<SharedString>> = std::rc::Rc::new(vec![
        "DejaVu Sans".into(),
        "Fira Code".into(),
        "Inter".into(),
        "JetBrains Mono".into(),
    ]);
    let (ui, vcx) = cx.add_window_view({
        let all = all.clone();
        move |window, cx| FontPicker::new(FontKind::Interface, all, window, cx)
    });
    ui.update_in(vcx, |picker, window, cx| {
        picker.set_search("  SANS", window, cx)
    });
    ui.read_with(vcx, |picker, _| assert_eq!(picker.shown(), &all[..1]));
    vcx.run_until_parked();

    // Picking a font saves it and puts it on the theme; a theme change keeps it.
    ui.update(vcx, |picker, cx| picker.choose("DejaVu Sans", cx));
    vcx.update(|_, cx| {
        assert_eq!(
            dbplus_app::settings::Settings::get(cx).ui_font,
            "DejaVu Sans"
        );
        assert_eq!(Theme::global(cx).font_family, "DejaVu Sans");
        gpui_theme::apply(resolve("light"), cx);
        assert_eq!(Theme::global(cx).font_family, "DejaVu Sans");
        assert_eq!(Theme::global(cx).mono_font_family, fonts::DEFAULT_CODE_FONT);
    });
    let saved = dbplus_core::prefs::Prefs::load(&dir.join(dbplus_core::prefs::SETTINGS_FILE));
    assert_eq!(saved.ui_font, "DejaVu Sans");

    // Choosing the default stores nothing, so a later change of default applies.
    ui.update(vcx, |picker, cx| picker.choose("", cx));
    vcx.update(|_, cx| {
        assert_eq!(dbplus_app::settings::Settings::get(cx).ui_font, "");
        assert_eq!(Theme::global(cx).font_family, fonts::DEFAULT_UI_FONT);
    });
    let _ = std::fs::remove_dir_all(dir);
}
