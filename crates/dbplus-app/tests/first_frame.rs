//! Views that size themselves from a measurement taken while painting must render again on
//! their own once it is known, not wait for an unrelated update.

use dbplus_app::services::Services;
use dbplus_app::startup::boot_in;
use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_app::workspace::preferences::{Preferences, Section};
use dbplus_app::workspace::schema_diagram::SchemaDiagram;
use dbplus_core::models::ColumnSchema;
use gpui::TestAppContext;
use std::collections::HashMap;

fn init(cx: &mut TestAppContext, tag: &str) -> std::path::PathBuf {
    cx.executor().allow_parking();
    let dir = std::env::temp_dir().join(format!("dbplus-first-frame-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let booted = boot_in(&dir, None).expect("boot");
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(Services::new(booted));
        gpui_theme::apply(resolve("midnight-blue"), cx);
    });
    dir
}

fn column(name: &str) -> ColumnSchema {
    ColumnSchema {
        name: name.into(),
        type_name: "INTEGER".into(),
        is_nullable: false,
        is_primary_key: true,
        is_auto_increment: false,
        is_unique: false,
        default_value: None,
        foreign_key: None,
    }
}

#[gpui::test]
async fn the_display_preview_is_drawn_at_the_measured_width_without_another_update(
    cx: &mut TestAppContext,
) {
    let dir = init(cx, "prefs");
    let (prefs, vcx) = cx.add_window_view(|_, cx| {
        let mut p = Preferences::new(cx);
        p.select(Section::Display, cx);
        p
    });
    for _ in 0..5 {
        vcx.run_until_parked();
    }
    let width = prefs.read_with(vcx, |p, _| p.preview_width());
    assert!(
        width > 1.0 && (width - 480.0).abs() > 0.5,
        "preview still at the fallback width: {width}"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[gpui::test]
async fn the_schema_diagram_centres_itself_without_another_update(cx: &mut TestAppContext) {
    let dir = init(cx, "diagram");
    // Data arrives before the first frame, as when the Schema tab opens on loaded schemas, so
    // nothing but the measurement itself can trigger the fitting render.
    let (diagram, vcx) = cx.add_window_view(|_, cx| {
        let mut d = SchemaDiagram::new();
        let schemas = HashMap::from([("users".to_string(), vec![column("id")])]);
        d.set_data(vec!["users".into()], schemas, cx);
        d
    });
    let before = dbplus_app::workspace::schema_diagram::Viewport {
        x: 0.0,
        y: 0.0,
        zoom: 0.8,
    };
    for _ in 0..5 {
        vcx.run_until_parked();
    }
    let after = diagram.read_with(vcx, |d, _| d.viewport());
    assert_ne!(before, after, "the diagram was never fitted to the canvas");
    assert!(after.x > 0.0 && after.y > 0.0, "{after:?}");
    let _ = std::fs::remove_dir_all(dir);
}
