//! Shows the app-shell pieces for a side-by-side check against the React build.
//! `DEMO=alert|confirm|danger|typed|queue|toast cargo run --release --example shell_demo`

use std::time::Duration;

use dbplus_app::chrome::{title_bar, CloseConfirm, WindowControls};
use dbplus_app::dialogs::{self, DialogHost, DialogOptions};
use dbplus_app::menu::{action, show_context_menu, ContextMenuHost, Entry, ItemSpec, MenuButton};
use dbplus_app::theme::{gpui_theme, resolve};
use dbplus_app::toasts::{self, ToastHost, ToastSpec};
use dbplus_app::ui::icon_names::AppIcon;
use dbplus_app::ui::loader::{self, LoaderHost, LoaderSpec};
use gpui_kit::*;

struct Root {
    dialogs: Entity<DialogHost>,
    toasts: Entity<ToastHost>,
    close_confirm: Entity<CloseConfirm>,
    controls: Entity<WindowControls>,
    chrome: bool,
    loader: Entity<LoaderHost>,
    menu: Entity<MenuButton>,
    context: Entity<ContextMenuHost>,
}

impl Root {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let toasts = cx.new(|cx| ToastHost::new(window, cx));
        let dialogs = cx.new(|cx| DialogHost::new(window, cx));
        let close_confirm = cx.new(|cx| CloseConfirm::new(window, cx));
        let loader = cx.new(|cx| LoaderHost::new(window, cx));
        let sample = || -> Vec<Entry<dbplus_app::menu::Action>> {
            vec![
                Entry::Item(
                    ItemSpec::new("Open table", action(|_, _| {}))
                        .icon(AppIcon::RiFileTextLine)
                        .hint("Enter"),
                ),
                Entry::Item(ItemSpec::new("Rows per page: 500", action(|_, _| {})).selected(true)),
                Entry::Item(
                    ItemSpec::new("Rename", action(|_, _| {}))
                        .icon(AppIcon::RiEdit2Line)
                        .disabled(true),
                ),
                Entry::Separator,
                Entry::Item(
                    ItemSpec::new("Delete", action(|_, _| {}))
                        .icon(AppIcon::RiDeleteBinLine)
                        .danger(),
                ),
            ]
        };
        let menu = cx.new(|cx| {
            MenuButton::new(
                "demo-menu",
                |_| {
                    div()
                        .px_3()
                        .py_1()
                        .border_1()
                        .rounded_md()
                        .child("Actions")
                        .into_any_element()
                },
                sample(),
                cx,
            )
        });
        let context = cx.new(|cx| ContextMenuHost::new(window, cx));
        let controls = cx.new(|_| WindowControls::new());
        let chrome = std::env::var("DEMO").is_ok_and(|d| d.starts_with("titlebar"));
        let menu_for_demo = menu.clone();
        cx.spawn_in(window, async move |_, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(600))
                .await;
            let which = std::env::var("DEMO").unwrap_or_else(|_| "confirm".into());
            let _ = cx.update(|window, cx| match which.as_str() {
                "toast" => {
                    toasts::show(
                        window,
                        cx,
                        ToastSpec::new("Export finished", "Saved 3 files to Downloads."),
                    );
                    toasts::show(
                        window,
                        cx,
                        ToastSpec::error(
                            "Connection failed",
                            "Could not reach db.example.com:5432",
                        ),
                    );
                    toasts::show(
                        window,
                        cx,
                        ToastSpec::info("Diagram saved", "Click to show the file")
                            .file("/tmp/diagram.png"),
                    );
                }
                "titlebar-close" => {
                    dbplus_app::chrome::request_close(window, cx);
                }
                "loader" => {
                    loader::set(
                        window,
                        cx,
                        Some(
                            LoaderSpec::new("Exporting schema...")
                                .detail("Large databases can take a minute."),
                        ),
                    );
                }
                "menu" => {
                    menu_for_demo.update(cx, |m, cx| m.open(window, cx));
                    show_context_menu(window, cx, point(px(700.), px(300.)), sample_entries());
                }
                "alert" => {
                    let f = dialogs::alert(
                        window,
                        cx,
                        DialogOptions::new("Export finished", "Saved 3 files to Downloads."),
                    );
                    cx.spawn(async move |_| f.await).detach();
                }
                "danger" => {
                    let f = dialogs::confirm(
                        window,
                        cx,
                        DialogOptions::new(
                            "Delete key?",
                            "This removes the key from your vault.\nThis cannot be undone.",
                        )
                        .confirm_label("Delete")
                        .danger(),
                    );
                    cx.spawn(async move |_| eprintln!("danger -> {}", f.await))
                        .detach();
                }
                "typed" => {
                    let f = dialogs::typed_confirm(
                        window,
                        cx,
                        DialogOptions::new(
                            "Production connection",
                            "You are about to change live data.",
                        )
                        .danger(),
                        "prod-db",
                    );
                    cx.spawn(async move |_| eprintln!("typed -> {}", f.await))
                        .detach();
                }
                "queue" => {
                    let a =
                        dialogs::alert(window, cx, DialogOptions::new("First", "One at a time."));
                    let b = dialogs::alert(window, cx, DialogOptions::new("Second", ""));
                    cx.spawn(async move |_| {
                        a.await;
                        b.await;
                    })
                    .detach();
                }
                _ => {
                    let f = dialogs::confirm(
                        window,
                        cx,
                        DialogOptions::new("Close Window?", "Unsaved changes will be lost."),
                    );
                    cx.spawn(async move |_| eprintln!("confirm -> {}", f.await))
                        .detach();
                }
            });
        })
        .detach();
        Self {
            dialogs,
            toasts,
            close_confirm,
            controls,
            chrome,
            loader,
            menu: menu.clone(),
            context: context.clone(),
        }
    }
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = *cx.global::<gpui_theme::AppTheme>().tokens();
        let bar = self.chrome.then(|| {
            title_bar(
                div()
                    .text_size(px(14.4))
                    .child("Workspace title bar (drag me, double-click to maximize)"),
                self.controls.clone(),
                window,
                cx,
            )
        });
        let frame = div()
            .size_full()
            .flex()
            .flex_col()
            .children(bar)
            .child(
                div()
                    .flex_1()
                    .p_4()
                    .flex()
                    .items_start()
                    .gap_4()
                    .child("Page underneath the dialog")
                    .children(
                        dbplus_core::features::engines::Engine::ALL
                            .iter()
                            .map(|e| dbplus_app::ui::db_icon::db_icon(*e, 24.0, None)),
                    )
                    .child(dbplus_app::ui::spinner::spinner(
                        32.0,
                        None,
                        gpui_theme::hsla(tokens.accent_primary),
                    )),
            )
            .child(self.close_confirm.clone());
        let body = div()
            .size_full()
            .relative()
            .bg(gpui_theme::hsla(tokens.bg_primary))
            .text_color(gpui_theme::hsla(tokens.text_primary))
            .child(frame)
            .child(self.menu.clone())
            .child(self.context.clone())
            .child(self.loader.clone())
            .child(self.toasts.clone())
            .child(self.dialogs.clone());
        if self.chrome {
            gpui_kit::component::window_border()
                .child(body)
                .into_any_element()
        } else {
            body.into_any_element()
        }
    }
}

fn sample_entries() -> Vec<Entry<dbplus_app::menu::Action>> {
    vec![
        Entry::Item(
            ItemSpec::new("Copy value", action(|_, _| {}))
                .icon(AppIcon::RiFileCopyLine)
                .hint("Ctrl+C"),
        ),
        Entry::Item(ItemSpec::new("Set NULL", action(|_, _| {})).icon(AppIcon::RiCloseLine)),
        Entry::Separator,
        Entry::Item(
            ItemSpec::new("Delete row", action(|_, _| {}))
                .icon(AppIcon::RiDeleteBinLine)
                .danger(),
        ),
    ]
}

fn main() {
    dbplus_app::logging::init();
    let theme = std::env::var("THEME").unwrap_or_else(|_| "midnight-blue".into());
    gpui_kit::application()
        .with_assets(dbplus_app::ui::assets::Assets)
        .run(move |cx| {
            gpui_kit::init(cx);
            gpui_theme::apply(resolve(&theme), cx);
            dbplus_app::app::bind_global_keys(cx);
            let kind = if std::env::var("DEMO").is_ok_and(|d| d.starts_with("titlebar")) {
                dbplus_app::windows::WindowKind::Workspace
            } else {
                dbplus_app::windows::WindowKind::Main
            };
            let options = kind.options(Some("Shell demo"), cx);
            gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| Root::new(window, cx)))
                .detach_and_log_err(cx);
            cx.activate(true);
        });
}
