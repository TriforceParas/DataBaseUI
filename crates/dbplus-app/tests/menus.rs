//! Dropdown and context menus driven through GPUI's headless windows.

use std::cell::RefCell;
use std::rc::Rc;

use dbplus_app::menu::{action, show_context_menu, ContextMenuHost, Entry, ItemSpec, MenuButton};
use dbplus_app::theme::{gpui_theme, resolve};
use gpui::{
    div, point, px, AppContext as _, Context, Entity, IntoElement, ParentElement, Render,
    Styled as _, TestAppContext, VisualTestContext, Window,
};

struct Root {
    button: Entity<MenuButton>,
    context: Entity<ContextMenuHost>,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .child(self.button.clone())
            .child(self.context.clone())
    }
}

type Log = Rc<RefCell<Vec<&'static str>>>;

fn entries(log: &Log) -> Vec<Entry<dbplus_app::menu::Action>> {
    let push = |name: &'static str| {
        let log = log.clone();
        action(move |_, _| log.borrow_mut().push(name))
    };
    vec![
        Entry::Item(ItemSpec::new("Open", push("open"))),
        Entry::Item(ItemSpec::new("Rename", push("rename")).disabled(true)),
        Entry::Separator,
        Entry::Item(ItemSpec::new("Delete", push("delete")).danger()),
    ]
}

fn open<'a>(cx: &'a mut TestAppContext, log: &Log) -> (Entity<Root>, &'a mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        dbplus_app::app::bind_global_keys(cx);
        gpui_theme::apply(resolve("midnight-blue"), cx);
    });
    let log = log.clone();
    cx.add_window_view(move |window, cx| Root {
        button: cx.new(|cx| {
            MenuButton::new(
                "m",
                |_| div().child("Actions").into_any_element(),
                entries(&log),
                cx,
            )
        }),
        context: cx.new(|cx| ContextMenuHost::new(window, cx)),
    })
}

#[gpui::test]
async fn arrows_enter_and_the_skipping_of_disabled_items(cx: &mut TestAppContext) {
    let log: Log = Default::default();
    let (root, cx) = open(cx, &log);
    let button = root.read_with(cx, |r, _| r.button.clone());
    cx.update(|window, cx| button.update(cx, |b, cx| b.open(window, cx)));
    assert!(button.read_with(cx, |b, _| b.is_open()));

    // Opens on "Open"; Down skips the disabled "Rename" and the separator, landing on "Delete".
    cx.simulate_keystrokes("down enter");
    assert_eq!(*log.borrow(), ["delete"]);
    assert!(
        !button.read_with(cx, |b, _| b.is_open()),
        "choosing closes the menu"
    );
}

#[gpui::test]
async fn enter_chooses_the_first_item_when_opened(cx: &mut TestAppContext) {
    let log: Log = Default::default();
    let (root, cx) = open(cx, &log);
    let button = root.read_with(cx, |r, _| r.button.clone());
    cx.update(|window, cx| button.update(cx, |b, cx| b.open(window, cx)));
    cx.simulate_keystrokes("enter");
    assert_eq!(*log.borrow(), ["open"]);
}

#[gpui::test]
async fn escape_closes_without_choosing(cx: &mut TestAppContext) {
    let log: Log = Default::default();
    let (root, cx) = open(cx, &log);
    let button = root.read_with(cx, |r, _| r.button.clone());
    cx.update(|window, cx| button.update(cx, |b, cx| b.open(window, cx)));
    cx.simulate_keystrokes("escape");
    assert!(!button.read_with(cx, |b, _| b.is_open()));
    assert!(log.borrow().is_empty());
}

#[gpui::test]
async fn a_context_menu_opens_at_a_point_and_escape_closes_it(cx: &mut TestAppContext) {
    let log: Log = Default::default();
    let (root, cx) = open(cx, &log);
    let host = root.read_with(cx, |r, _| r.context.clone());
    cx.update(|window, cx| show_context_menu(window, cx, point(px(40.), px(60.)), entries(&log)));
    assert!(host.read_with(cx, |h, _| h.is_open()));
    cx.simulate_keystrokes("escape");
    assert!(!host.read_with(cx, |h, _| h.is_open()));
    assert!(log.borrow().is_empty());
}

#[gpui::test]
async fn a_context_menu_runs_the_chosen_action_then_closes(cx: &mut TestAppContext) {
    let log: Log = Default::default();
    let (root, cx) = open(cx, &log);
    let host = root.read_with(cx, |r, _| r.context.clone());
    cx.update(|window, cx| show_context_menu(window, cx, point(px(10.), px(10.)), entries(&log)));
    cx.simulate_keystrokes("up enter");
    assert_eq!(
        *log.borrow(),
        ["delete"],
        "Up from the first wraps to the last enabled item"
    );
    assert!(!host.read_with(cx, |h, _| h.is_open()));
}

/// The title bar's connection switcher: a press on the trigger opens the menu and does not reach
/// the title bar behind it (which would start a window drag or maximise on a double-click).
#[gpui::test]
async fn a_click_on_the_trigger_opens_the_menu_and_stays_out_of_the_title_bar(
    cx: &mut TestAppContext,
) {
    struct TitleBar {
        button: Entity<MenuButton>,
        presses: Rc<RefCell<usize>>,
    }
    impl Render for TitleBar {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            use gpui::InteractiveElement as _;
            let presses = self.presses.clone();
            div()
                .size_full()
                .on_mouse_down(gpui::MouseButton::Left, move |_, _, _| {
                    *presses.borrow_mut() += 1
                })
                .child(self.button.clone())
        }
    }
    cx.update(|cx| {
        gpui_kit::init(cx);
        dbplus_app::app::bind_global_keys(cx);
        gpui_theme::apply(resolve("midnight-blue"), cx);
    });
    let presses: Rc<RefCell<usize>> = Default::default();
    let log: Log = Default::default();
    let (root, cx) = cx.add_window_view({
        let presses = presses.clone();
        move |_, cx| TitleBar {
            button: cx.new(|cx| {
                MenuButton::new(
                    "switcher",
                    |_| div().w(px(60.0)).h(px(30.0)).into_any_element(),
                    entries(&log),
                    cx,
                )
            }),
            presses,
        }
    });
    let button = root.read_with(cx, |r, _| r.button.clone());
    cx.run_until_parked();
    cx.simulate_click(point(px(10.0), px(10.0)), gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(button.read_with(cx, |b, _| b.is_open()), "the menu opens");
    assert_eq!(*presses.borrow(), 0, "the title bar never saw the press");
}

/// Closing a menu folds it up: it is closed at once (and ignores clicks), still drawn while the
/// animation plays, and gone once it has finished.
#[gpui::test]
async fn a_closed_menu_folds_up_before_it_disappears(cx: &mut TestAppContext) {
    let log: Log = Default::default();
    let (root, cx) = open(cx, &log);
    let button = root.read_with(cx, |r, _| r.button.clone());
    cx.update(|window, cx| button.update(cx, |b, cx| b.open(window, cx)));
    cx.run_until_parked();
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    assert!(button.read_with(cx, |b, cx| b.is_open() && b.is_panel_drawn(cx)));

    cx.simulate_keystrokes("escape");
    assert!(!button.read_with(cx, |b, _| b.is_open()), "closed at once");
    assert!(
        button.read_with(cx, |b, cx| b.is_panel_drawn(cx)),
        "still folding up"
    );
    cx.simulate_keystrokes("enter");
    assert!(log.borrow().is_empty(), "a folding menu picks nothing");

    cx.executor()
        .advance_clock(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    assert!(!button.read_with(cx, |b, cx| b.is_panel_drawn(cx)), "gone");
}
