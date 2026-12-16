//! The themed select's keyboard behaviour in headless windows.

use std::cell::RefCell;
use std::rc::Rc;

use dbplus_app::select::{SelectOption, ThemedSelect};
use dbplus_app::theme::{gpui_theme, resolve};
use gpui::{
    div, AppContext as _, Context, Entity, IntoElement, ParentElement, Render, Styled as _,
    TestAppContext, VisualTestContext, Window,
};

struct Root {
    select: Entity<ThemedSelect>,
}

impl Render for Root {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.select.clone())
    }
}

type Changes = Rc<RefCell<Vec<String>>>;

fn open<'a>(
    cx: &'a mut TestAppContext,
    changes: &Changes,
) -> (Entity<ThemedSelect>, &'a mut VisualTestContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        dbplus_app::app::bind_global_keys(cx);
        gpui_theme::apply(resolve("midnight-blue"), cx);
    });
    let changes = changes.clone();
    let (root, cx) = cx.add_window_view(move |_, cx| Root {
        select: cx.new(|cx| {
            ThemedSelect::new(
                "s",
                vec![
                    SelectOption::new("100", "100 rows"),
                    SelectOption::new("500", "500 rows"),
                    SelectOption::new("skip", "Unavailable").disabled(),
                    SelectOption::new("1000", "1000 rows"),
                ],
                "500",
                move |value, _, _| changes.borrow_mut().push(value.to_string()),
                cx,
            )
        }),
    });
    let select = root.read_with(cx, |r, _| r.select.clone());
    // Focus the trigger as a click would.
    cx.update(|window, cx| {
        select.update(cx, |s, cx| {
            s.focus(window, cx);
            s.open(cx);
        });
    });
    (select, cx)
}

#[gpui::test]
async fn it_opens_on_the_selected_option_and_enter_chooses_it(cx: &mut TestAppContext) {
    let changes: Changes = Default::default();
    let (select, cx) = open(cx, &changes);
    assert!(select.read_with(cx, |s, _| s.is_open()));
    cx.run_until_parked();
    cx.simulate_keystrokes("down enter");
    // From "500" the next enabled option is "1000" (the disabled one is skipped).
    assert_eq!(*changes.borrow(), ["1000"]);
    assert!(!select.read_with(cx, |s, _| s.is_open()));
}

#[gpui::test]
async fn escape_closes_without_changing_the_value(cx: &mut TestAppContext) {
    let changes: Changes = Default::default();
    let (select, cx) = open(cx, &changes);
    cx.run_until_parked();
    cx.simulate_keystrokes("escape");
    assert!(!select.read_with(cx, |s, _| s.is_open()));
    assert!(changes.borrow().is_empty());
    assert_eq!(select.read_with(cx, |s, _| s.value().to_string()), "500");
}

#[gpui::test]
async fn a_disabled_select_never_opens(cx: &mut TestAppContext) {
    let changes: Changes = Default::default();
    let (select, cx) = open(cx, &changes);
    select.update(cx, |s, cx| s.set_disabled(true, cx));
    assert!(!select.read_with(cx, |s, _| s.is_open()));
    select.update(cx, |s, cx| s.open(cx));
    assert!(!select.read_with(cx, |s, _| s.is_open()));
}

#[gpui::test]
async fn clicking_the_trigger_again_closes_the_list_instead_of_reopening_it(
    cx: &mut TestAppContext,
) {
    let changes: Changes = Default::default();
    let (select, cx) = open(cx, &changes);
    cx.update(|_, cx| select.update(cx, |s, cx| s.close_for_test(cx)));
    cx.run_until_parked();
    let at = gpui::point(gpui::px(20.0), gpui::px(10.0));
    cx.simulate_click(at, gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(
        select.read_with(cx, |s, _| s.is_open()),
        "first click opens"
    );
    cx.simulate_click(at, gpui::Modifiers::none());
    cx.run_until_parked();
    assert!(
        !select.read_with(cx, |s, _| s.is_open()),
        "second click closes"
    );
}

/// The connection editor's callbacks write the chosen value back into the same select (and reset
/// its options); that must not re-enter the select while it is still handling the choice.
#[gpui::test]
async fn a_change_handler_can_update_its_own_select(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        dbplus_app::app::bind_global_keys(cx);
        gpui_theme::apply(resolve("midnight-blue"), cx);
    });
    let (root, cx) = cx.add_window_view(|_, cx| {
        let this = cx.entity().downgrade();
        Root {
            select: cx.new(|cx| {
                ThemedSelect::new(
                    "s",
                    vec![SelectOption::new("a", "A"), SelectOption::new("b", "B")],
                    "a",
                    move |value, _, cx| {
                        let value = value.to_string();
                        let _ = this.update(cx, |root: &mut Root, cx| {
                            root.select.update(cx, |s, cx| {
                                s.set_options(
                                    vec![SelectOption::new("a", "A"), SelectOption::new("b", "B")],
                                    cx,
                                );
                                s.set_value(value, cx);
                            });
                        });
                    },
                    cx,
                )
            }),
        }
    });
    let select = root.read_with(cx, |r, _| r.select.clone());
    cx.update(|window, cx| {
        select.update(cx, |s, cx| {
            s.focus(window, cx);
            s.open(cx);
        });
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert_eq!(select.read_with(cx, |s, _| s.value().to_string()), "b");
    assert!(!select.read_with(cx, |s, _| s.is_open()));
}
