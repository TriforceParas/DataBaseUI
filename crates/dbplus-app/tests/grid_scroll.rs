//! Scrolling a grid that is larger than its window in both directions.

use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_app::workspace::grid::view::DataGrid;
use gpui::{point, px, Modifiers, ScrollDelta, ScrollEvent, TestAppContext, TouchPhase};

#[gpui::test]
async fn the_wheel_scrolls_rows_and_shift_wheel_scrolls_columns(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        dbplus_app::app::bind_global_keys(cx);
        gpui_theme::apply(resolve("midnight-blue"), cx);
    });
    let (grid, cx) = cx.add_window_view(|_, cx| {
        let mut grid = DataGrid::new(cx);
        let columns: Vec<String> = (0..40).map(|c| format!("column_{c}")).collect();
        let rows: Vec<Vec<String>> = (0..500)
            .map(|r| (0..40).map(|c| format!("{r}-{c}")).collect())
            .collect();
        grid.set_data(columns, rows, &[], &[], false, cx);
        grid
    });
    cx.run_until_parked();
    let wheel = |delta: gpui::Point<f32>| ScrollEvent {
        position: point(px(200.0), px(200.0)),
        delta: ScrollDelta::Lines(delta),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
        source: Default::default(),
    };

    // A plain wheel turn down: the rows move, the columns stay.
    cx.simulate_event(wheel(point(0.0, -3.0)));
    cx.run_until_parked();
    let (x, y) = grid.read_with(cx, |g, _| g.scroll_offsets());
    assert!(y < 0.0, "rows scrolled (y = {y})");
    assert_eq!(x, 0.0, "columns did not move");

    // A sideways gesture (what Shift+wheel sends): the columns move, the rows stay.
    cx.simulate_event(wheel(point(-3.0, 0.0)));
    cx.run_until_parked();
    let (x2, y2) = grid.read_with(cx, |g, _| g.scroll_offsets());
    assert!(x2 < 0.0, "columns scrolled (x = {x2})");
    assert_eq!(y2, y, "rows did not move");
}
