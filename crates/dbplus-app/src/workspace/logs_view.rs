//! The Logs tab: the retained application events in a grid with refresh, hide-success, clear, copy
//! / export and paging.

use dbplus_core::ops::logging::AppEvent;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::grid::data_text::Format;
use super::grid::view::DataGrid;
use super::logs_model::{self as model, LogRow};
use super::table_view::text_button;
use crate::dialogs::{self, DialogOptions};
use crate::menu::{action, Align, Entry, ItemSpec, MenuButton};
use crate::services::Services;
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::ui::buttons::{icon_button, icon_button_with};
use crate::ui::icon_names::AppIcon;
use crate::ui::refresh_spin::RefreshSpin;
use crate::ui::{icon, r};

pub enum LogsEvent {
    /// Write `text` to the default export directory.
    Export(Format, String),
}

impl EventEmitter<LogsEvent> for LogsView {}

pub struct LogsView {
    logs: Vec<LogRow>,
    hide_success: bool,
    page: usize,
    page_size: usize,
    grid: Entity<DataGrid>,
    spin: RefreshSpin,
    page_menu: Entity<MenuButton>,
    copy_menu: Entity<MenuButton>,
    export_menu: Entity<MenuButton>,
    sequence: u64,
    /// The reload in flight; a new reload or closing the tab cancels it.
    refresh_task: Option<Task<()>>,
}

impl LogsView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let _ = window;
        let menu = |id: &'static str, cx: &mut Context<Self>| {
            cx.new(|cx| {
                MenuButton::new(id, |_| div().into_any_element(), vec![], cx).hide_chevron()
            })
        };
        let page_menu = cx.new(|cx| {
            MenuButton::new("log-page-size", |_| div().into_any_element(), vec![], cx)
                .align(Align::Right)
                .hide_chevron()
        });
        let mut view = Self {
            logs: Vec::new(),
            hide_success: false,
            page: 1,
            page_size: model::DEFAULT_PAGE_SIZE,
            grid: cx.new(DataGrid::new),
            spin: RefreshSpin::default(),
            page_menu,
            copy_menu: menu("log-copy", cx),
            export_menu: menu("log-export", cx),
            sequence: 0,
            refresh_task: None,
        };
        view.sync(cx);
        view.refresh(cx);
        view
    }

    pub fn len(&self) -> usize {
        self.logs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.logs.is_empty()
    }

    pub fn page(&self) -> usize {
        self.page
    }

    pub fn hide_success(&self) -> bool {
        self.hide_success
    }

    /// Entries after the "Hide Success" filter.
    pub fn shown(&self) -> usize {
        model::visible(&self.logs, self.hide_success).len()
    }

    pub fn rows(&self, cx: &App) -> Vec<Vec<String>> {
        self.grid.read(cx).rows().to_vec()
    }

    /// Reloads the retained events (the toolbar's refresh button; also after each run).
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.sequence += 1;
        let sequence = self.sequence;
        self.spin.set_spinning(true, std::time::Instant::now());
        let backend = cx.global::<Services>().backend.clone();
        let task = backend.call(move |s| async move {
            dbplus_core::ops::logging::list_app_events(&s, None).await
        });
        cx.notify();
        self.refresh_task = Some(cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                if this.sequence != sequence {
                    return;
                }
                this.spin.set_spinning(false, std::time::Instant::now());
                // Logging must never disrupt anything: a failed read keeps what is shown.
                if let Ok(events) = result {
                    this.set_events(&events, cx);
                }
                cx.notify();
            });
        }));
    }

    pub fn set_events(&mut self, events: &[AppEvent], cx: &mut Context<Self>) {
        self.logs = events.iter().map(model::row).collect();
        self.sync(cx);
    }

    pub fn set_hide_success(&mut self, hide: bool, cx: &mut Context<Self>) {
        self.hide_success = hide;
        self.page = 1;
        self.sync(cx);
    }

    pub fn go_to_page(&mut self, page: usize, cx: &mut Context<Self>) {
        let pages = model::total_pages(self.shown(), self.page_size);
        self.page = page.clamp(1, pages);
        self.sync(cx);
    }

    pub fn set_page_size(&mut self, size: usize, cx: &mut Context<Self>) {
        self.page_size = size;
        self.page = 1;
        self.sync(cx);
    }

    /// Deletes every retained event (after the confirmation).
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        let backend = cx.global::<Services>().backend.clone();
        let task = backend
            .call(move |s| async move { dbplus_core::ops::logging::clear_app_events(&s).await });
        cx.spawn(async move |this, cx| {
            if task.await.is_ok() {
                let _ = this.update(cx, |this, cx| {
                    this.logs.clear();
                    this.page = 1;
                    this.sync(cx);
                });
            }
        })
        .detach();
    }

    /// Pushes the current page to the grid and rebuilds the menus.
    fn sync(&mut self, cx: &mut Context<Self>) {
        let shown = model::visible(&self.logs, self.hide_success);
        let pages = model::total_pages(shown.len(), self.page_size);
        self.page = self.page.clamp(1, pages);
        let range = model::page_range(shown.len(), self.page, self.page_size);
        let rows: Vec<Vec<String>> = shown[range].iter().map(|r| model::cells(r, "-")).collect();
        let columns = model::COLUMNS.iter().map(|c| c.to_string()).collect();
        self.grid
            .update(cx, |g, cx| g.set_data(columns, rows, &[], &[], false, cx));
        let handle = cx.entity().downgrade();
        let sizes = model::PAGE_SIZES
            .iter()
            .map(|&size| {
                let h = handle.clone();
                Entry::Item(
                    ItemSpec::new(
                        group(size),
                        action(move |_, cx| {
                            let _ = h.update(cx, |this, cx| this.set_page_size(size, cx));
                        }),
                    )
                    .selected(self.page_size == size),
                )
            })
            .collect();
        self.page_menu.update(cx, |m, cx| m.set_entries(sizes, cx));
        for (menu, copy) in [(&self.copy_menu, true), (&self.export_menu, false)] {
            let entries = [("As CSV", Format::Csv), ("As JSON", Format::Json)]
                .into_iter()
                .map(|(label, format)| {
                    let h = handle.clone();
                    Entry::Item(ItemSpec::new(
                        label,
                        action(move |window, cx| {
                            let _ = h.update(cx, |this, cx| {
                                this.copy_or_export(format, copy, window, cx)
                            });
                        }),
                    ))
                })
                .collect();
            menu.update(cx, |m, cx| m.set_entries(entries, cx));
        }
        cx.notify();
    }

    /// The checked rows of the page, or every row of it when none are checked.
    fn copy_or_export(
        &mut self,
        format: Format,
        copy: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if copy {
            self.grid
                .update(cx, |g, cx| g.copy_all_or_checked(format, window, cx));
            return;
        }
        let (columns, rows, mut indices) = {
            let g = self.grid.read(cx);
            (g.columns().to_vec(), g.rows().to_vec(), g.checked_rows())
        };
        if indices.is_empty() {
            indices = (0..rows.len()).collect();
        }
        if indices.is_empty() {
            return;
        }
        let text = super::grid::data_text::generate(format, &columns, &rows, &indices);
        cx.emit(LogsEvent::Export(format, text));
    }
}

fn group(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

impl Render for LogsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let angle = self.spin.angle(std::time::Instant::now());
        if self.spin.is_animating() {
            window.request_animation_frame();
        }
        let hide = self.hide_success;
        let total = self.shown();
        let pages = model::total_pages(total, self.page_size);
        let page = self.page;
        let danger = hsla(crate::theme::palette::DANGER);
        let menu_button =
            |id: &'static str, glyph: AppIcon, label: &'static str, menu: &Entity<MenuButton>| {
                let m = menu.clone();
                div()
                    .relative()
                    .child(
                        text_button(&t, id)
                            .child(icon(glyph, 14.0, hsla(t.text_primary)))
                            .child(label)
                            .on_mouse_down(MouseButton::Left, {
                                let m = m.clone();
                                move |_, _, cx| m.update(cx, |m, _| m.press())
                            })
                            .on_click({
                                let m = m.clone();
                                move |_, window, cx| m.update(cx, |m, cx| m.clicked(window, cx))
                            }),
                    )
                    .child(menu.clone())
            };
        let toolbar = h_flex()
            .min_h(r(42.0))
            .flex_none()
            .items_center()
            .px(r(12.0))
            .gap(r(8.0))
            .border_b_1()
            .border_color(hsla(t.border_color))
            .bg(hsla(t.bg_tertiary))
            .child(
                h_flex()
                    .items_center()
                    .gap(r(8.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(icon(AppIcon::PiPulse, 16.0, hsla(t.text_primary)))
                    .child(
                        icon_button_with(
                            &t,
                            "refresh-logs",
                            svg()
                                .path(AppIcon::LuRefreshCcw.path())
                                .size(r(14.0))
                                .text_color(hsla(t.text_primary))
                                .with_transformation(Transformation::rotate(radians(angle))),
                            "Refresh logs",
                        )
                            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                    ),
            )
            .child(
                text_button(&t, "hide-success")
                    .when(hide, |el| {
                        el.bg(danger.opacity(0.1)).border_color(danger)
                    })
                    .child(icon(
                        if hide { AppIcon::RiEyeLine } else { AppIcon::RiEyeOffLine },
                        14.0,
                        hsla(t.text_primary),
                    ))
                    .child(if hide { "Show All" } else { "Hide Success" })
                    .on_click(cx.listener(|this, _, _, cx| {
                        let hide = !this.hide_success;
                        this.set_hide_success(hide, cx);
                    })),
            )
            .child(
                text_button(&t, "clear-logs")
                    .child(icon(AppIcon::RiDeleteBinLine, 14.0, hsla(t.text_primary)))
                    .child("Clear logs")
                    .on_click(cx.listener(|_, _, window, cx| {
                        let ask = dialogs::confirm(
                            window,
                            cx,
                            DialogOptions::new(
                                "Clear application logs?",
                                "All retained local application events will be deleted. This cannot be undone.",
                            )
                            .confirm_label("Clear logs")
                            .danger(),
                        );
                        cx.spawn(async move |this, cx| {
                            if ask.await {
                                let _ = this.update(cx, |this: &mut Self, cx| this.clear(cx));
                            }
                        })
                        .detach();
                    })),
            )
            .child(menu_button("copy-logs", AppIcon::RiFileCopyLine, "Copy", &self.copy_menu))
            .child(menu_button("export-logs", AppIcon::RiDownloadLine, "Export", &self.export_menu))
            .child(
                h_flex()
                    .ml_auto()
                    .items_center()
                    .gap(r(8.0))
                    .text_size(r(13.6))
                    .text_color(hsla(t.text_secondary))
                    .child(
                        icon_button(&t, "prev-log-page", AppIcon::RiArrowLeftSLine, 16.0, "Previous page")
                            .opacity(if page <= 1 { 0.3 } else { 1.0 })
                            .on_click(cx.listener(|this, _, _, cx| {
                                let p = this.page.saturating_sub(1);
                                this.go_to_page(p, cx);
                            })),
                    )
                    .child(format!("Page {page} of {pages}"))
                    .child(
                        icon_button(&t, "next-log-page", AppIcon::RiArrowRightSLine, 16.0, "Next page")
                            .opacity(if page >= pages { 0.3 } else { 1.0 })
                            .on_click(cx.listener(|this, _, _, cx| {
                                let p = this.page + 1;
                                this.go_to_page(p, cx);
                            })),
                    )
                    .child(
                        div()
                            .relative()
                            .child({
                                let m = self.page_menu.clone();
                                text_button(&t, "log-page-size-btn")
                                    .child(format!("{} / page", self.page_size))
                                    .child(icon(AppIcon::RiArrowDownSLine, 12.0, hsla(t.text_primary)))
                                    .on_mouse_down(MouseButton::Left, { let m = m.clone(); move |_, _, cx| m.update(cx, |m, _| m.press()) }).on_click({ let m = m.clone(); move |_, window, cx| m.update(cx, |m, cx| m.clicked(window, cx)) })
                            })
                            .child(self.page_menu.clone()),
                    )
                    .child(div().min_w(r(80.0)).text_right().child(format!("{total} entries"))),
            );
        v_flex().size_full().child(toolbar).child(
            div()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .child(self.grid.clone()),
        )
    }
}
