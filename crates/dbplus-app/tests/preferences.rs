//! The Preferences modal changes and persists zoom, export directory and the change-log switch.

use dbplus_app::services::Services;
use dbplus_app::startup::boot;
use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_app::workspace::preferences::{Preferences, Section};
use gpui::{AppContext as _, TestAppContext};

#[gpui::test]
async fn preferences_persist_their_settings(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let dir = std::env::temp_dir().join(format!("dbplus-prefs-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let booted = boot(&dir).expect("boot");
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(Services::new(booted));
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
        let saved = &cx.global::<Services>().prefs;
        assert!((saved.zoom - 1.25).abs() < 1e-9);
        assert_eq!(saved.default_export_path, "/tmp/exports");
        assert!(!saved.enable_change_log);
    });
    prefs.update(cx, |p, cx| p.set_zoom(9.0, cx));
    cx.update(|cx| assert!((cx.global::<Services>().prefs.zoom - 2.0).abs() < 1e-9));
    let _ = std::fs::remove_dir_all(dir);
}
