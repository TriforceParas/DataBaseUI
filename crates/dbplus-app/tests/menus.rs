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
