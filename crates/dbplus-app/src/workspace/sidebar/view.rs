//! The sidebar view (port of `Sidebar.tsx` and `SidebarItems.tsx`).

use std::time::Duration;

use dbplus_core::models::{SavedQuery, Tag};
use dbplus_core::ops::sidebar::SidebarView;
use gpui_kit::component::{h_flex, tooltip::Tooltip, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::model::{self, Sections, ViewMode};
use super::tag_dialog::{TagDialog, TagDialogEvent};
use crate::dialogs::{self, DialogOptions};
use crate::menu::{action, show_context_menu, Entry, ItemSpec, MenuButton};
use crate::services::Services;
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::theme::Color;
use crate::ui::easing;
use crate::ui::hover_fade::{bg_towards, border_towards, HoverFadeExt as _};
use crate::ui::icon_names::AppIcon;
use crate::ui::{icon, r};
use crate::workspace::session::{SessionEvent, WorkspaceSession};

pub const WIDTH: f32 = 275.0;

pub enum SidebarEvent {
    TableClick(String),
    TableDoubleClick(String),
    SwitchDatabase(String),
    ManageDatabases,
    OpenQuery(SavedQuery),
    RunQuery(SavedQuery),
    DeleteQuery(i64),
    GetSchema(String),
    EditSchema(String),
    DuplicateTable(String),
    TruncateTable(String),
    DropTable(String),
    /// A forced refresh finished (stops the navbar's spinning icon).
    Refreshed,
}

impl EventEmitter<SidebarEvent> for Sidebar {}

/// What is being dragged: a table and the tag it came from.
#[derive(Clone)]
struct DragTable {
    table: String,
    from: Option<i64>,
}

struct DragGhost {
    name: String,
}

impl Render for DragGhost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        h_flex()
            .h(r(32.0))
            .w(r(220.0))
            .items_center()
            .px(r(10.0))
            .rounded(r(5.0))
            .border_1()
            .border_color(hsla(t.border_color))
            .bg(hsla(t.bg_tertiary))
            // `.sidebarDragOverlay`: `0 5px 15px rgba(0, 0, 0, 0.25)`.
            .shadow(vec![crate::ui::shadow::drop(5.0, 15.0, 0.0, 0.25)])
            .opacity(0.94)
            .text_size(r(13.76))
            .text_color(hsla(t.text_primary))
            .child(div().mr(r(8.0)).opacity(0.7).child(icon(
                AppIcon::CiViewTable,
                14.0,
                hsla(t.text_primary),
            )))
            .child(
                div()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(self.name.clone()),
            )
    }
}

pub struct Sidebar {
    session: Entity<WorkspaceSession>,
    data: SidebarView,
    queries: Vec<SavedQuery>,
    search: String,
    mode: ViewMode,
    sections: Sections,
    /// The table shown in the active tab.
    current_table: Option<String>,
    db_menu: Entity<MenuButton>,
    tag_dialog: Option<Entity<TagDialog>>,
    fetch_key: String,
    sequence: u64,
    _debounce: Option<Task<()>>,
    scroll: ScrollHandle,
}

impl Sidebar {
    pub fn new(session: Entity<WorkspaceSession>, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&session, |this, _, event: &SessionEvent, cx| {
            let SessionEvent::Changed = event;
            this.refresh(true, cx);
        })
        .detach();
        let db_menu = cx.new(|cx| {
            MenuButton::themed("db-switch", |_, _| div().into_any_element(), Vec::new(), cx)
                .hide_chevron()
        });
        let mut sidebar = Self {
            session,
            data: SidebarView {
                groups: vec![],
                untagged: vec![],
                databases: vec![],
            },
            queries: Vec::new(),
            search: String::new(),
            mode: ViewMode::AZ,
            sections: Sections::default(),
            current_table: None,
            db_menu,
            tag_dialog: None,
            fetch_key: String::new(),
            sequence: 0,
            _debounce: None,
            scroll: ScrollHandle::new(),
        };
        sidebar.refresh(false, cx);
        sidebar
    }

    pub fn data(&self) -> &SidebarView {
        &self.data
    }

    pub fn queries(&self) -> &[SavedQuery] {
        &self.queries
    }

    pub fn mode(&self) -> ViewMode {
        self.mode
    }

    pub fn set_mode(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        self.mode = mode;
        cx.notify();
    }

    pub fn set_current_table(&mut self, table: Option<String>, cx: &mut Context<Self>) {
        if self.current_table != table {
            self.current_table = table;
            cx.notify();
        }
    }

    pub fn set_search(&mut self, search: String, cx: &mut Context<Self>) {
        if self.search != search {
            self.search = search;
            self.refresh(false, cx);
            cx.notify();
        }
    }

    /// Re-reads tables, tags and saved queries after a 50 ms debounce. A newer request supersedes
    /// an older one still in flight, and identical parameters are skipped unless `force`.
    pub fn refresh(&mut self, force: bool, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        let Some(session_id) = session.session_id().map(str::to_string) else {
            self.sequence += 1;
            self.fetch_key.clear();
            self.data = SidebarView {
                groups: vec![],
                untagged: vec![],
                databases: vec![],
            };
            self._debounce = None;
            cx.notify();
            return;
        };
        let connection = session.connection().clone();
        let database = model::current_database(&connection);
        let key = format!(
            "{}-{:?}-{}-{}",
            connection.id, database, session_id, self.search
        );
        if !force && key == self.fetch_key {
            return;
        }
        let search = self.search.clone();
        self._debounce = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(50))
                .await;
            let Ok(Some(backend)) = this.update(cx, |this, cx| {
                this.fetch_key = key.clone();
                this.sequence += 1;
                Some(cx.global::<Services>().backend.clone())
            }) else {
                return;
            };
            let Ok(sequence) = this.update(cx, |this, _| this.sequence) else {
                return;
            };
            let (id, db) = (connection.id, database.clone());
            let view = backend.call({
                let (session_id, db, search) = (session_id.clone(), db.clone(), search.clone());
                move |s| async move {
                    dbplus_core::ops::sidebar::get_sidebar_view(
                        &s,
                        Some(session_id),
                        Some(id),
                        db,
                        Some(search),
                    )
                    .await
                }
            });
            let queries = backend.call(move |s| async move {
                dbplus_core::ops::saved::list_queries(&s, id, db).await
            });
            let (view, queries) = (view.await, queries.await);
            let _ = this.update(cx, |this, cx| {
                if this.sequence != sequence {
                    return;
                }
                match view {
                    Ok(view) => this.data = view,
                    Err(error) => log::error!("Failed to fetch sidebar view: {error}"),
                }
                if let Ok(queries) = queries {
                    this.queries = queries;
                }
                this.rebuild_db_menu(cx);
                cx.emit(SidebarEvent::Refreshed);
                cx.notify();
            });
        }));
    }

    fn rebuild_db_menu(&mut self, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        let current = model::current_database(self.session.read(cx).connection());
        let mut entries = vec![Entry::Section("Databases".into())];
        if self.data.databases.is_empty() {
            entries.push(Entry::Empty("No databases found".into()));
        }
        for db in &self.data.databases {
            let (target, handle) = (db.clone(), this.clone());
            entries.push(Entry::Item(
                ItemSpec::new(
                    db.clone(),
                    action(move |_, cx| {
                        let target = target.clone();
                        let _ = handle
                            .update(cx, |_, cx| cx.emit(SidebarEvent::SwitchDatabase(target)));
                    }),
                )
                .icon(AppIcon::RiDatabase2Line)
                .selected(current.as_deref() == Some(db.as_str())),
            ));
        }
        entries.push(Entry::Separator);
        entries.push(Entry::Item(
            ItemSpec::new(
                "Manage databases…",
                action(move |_, cx| {
                    let _ = this.update(cx, |_, cx| cx.emit(SidebarEvent::ManageDatabases));
                }),
            )
            .icon(AppIcon::RiSettings3Line),
        ));
        self.db_menu
            .update(cx, |menu, cx| menu.set_entries(entries, cx));
    }

    // ----- tags -----

    /// The open tag dialog; the workspace draws it as a window-level modal.
    pub fn tag_dialog(&self) -> Option<&Entity<TagDialog>> {
        self.tag_dialog.as_ref()
    }

    fn open_tag_dialog(&mut self, edit: Option<Tag>, window: &mut Window, cx: &mut Context<Self>) {
        let connection = self.session.read(cx).connection().clone();
        let dialog = cx.new(|cx| TagDialog::new(edit, connection, window, cx));
        cx.subscribe(&dialog, |this, _, event: &TagDialogEvent, cx| {
            this.tag_dialog = None;
            if let TagDialogEvent::Saved = event {
                this.refresh(true, cx);
            }
            cx.notify();
        })
        .detach();
        self.tag_dialog = Some(dialog);
        cx.notify();
    }

    fn delete_tag(&mut self, tag: Tag, window: &mut Window, cx: &mut Context<Self>) {
        let ask = dialogs::confirm(
            window,
            cx,
            DialogOptions::new(
                "Delete Tag",
                format!(
                    "Are you sure you want to delete \"{}\"? All tables in this tag will be moved to Untagged.",
                    tag.name
                ),
            )
            .confirm_label("Delete")
            .danger(),
        );
        let backend = cx.global::<Services>().backend.clone();
        cx.spawn(async move |this, cx| {
            if ask.await {
                if let Err(error) = backend
                    .call(
                        move |s| async move { dbplus_core::ops::tag::delete_tag(&s, tag.id).await },
                    )
                    .await
                {
                    log::error!("Failed to delete tag: {error}");
                }
                let _ = this.update(cx, |this, cx| this.refresh(true, cx));
            }
        })
        .detach();
    }

    /// Drop of a table on a tag group (or Untagged): optimistic update, then the backend, then a
    /// refetch either way (so a failure rolls back).
    fn drop_table(&mut self, drag: &DragTable, to: Option<i64>, cx: &mut Context<Self>) {
        if drag.from == to {
            return;
        }
        let connection = self.session.read(cx).connection().clone();
        let Some(database) = model::current_database(&connection) else {
            return;
        };
        model::move_table(&mut self.data, &drag.table, drag.from, to);
        cx.notify();
        let backend = cx.global::<Services>().backend.clone();
        let (table, from) = (drag.table.clone(), drag.from);
        let work = backend.call(move |s| async move {
            if let Some(from) = from {
                dbplus_core::ops::tag::remove_tag_from_table(
                    &s,
                    connection.id,
                    table.clone(),
                    database.clone(),
                    from,
                )
                .await?;
            }
            if let Some(to) = to {
                dbplus_core::ops::tag::assign_tag(&s, connection.id, table, database, to).await?;
            }
            Ok(())
        });
        cx.spawn(async move |this, cx| {
            if let Err(error) = work.await {
                log::error!("Error during drag operation: {error}");
            }
            let _ = this.update(cx, |this, cx| this.refresh(true, cx));
        })
        .detach();
    }

    // ----- context menus -----

    fn table_menu(&self, table: &str, cx: &mut Context<Self>) -> Vec<Entry<crate::menu::Action>> {
        let this = cx.entity().downgrade();
        let item = |label: &str, glyph: AppIcon, danger: bool, make: fn(String) -> SidebarEvent| {
            let (table, handle) = (table.to_string(), this.clone());
            let mut spec = ItemSpec::new(
                label,
                action(move |_, cx| {
                    let table = table.clone();
                    let _ = handle.update(cx, |_, cx| cx.emit(make(table)));
                }),
            )
            .icon(glyph);
            if danger {
                spec = spec.danger();
            }
            Entry::Item(spec)
        };
        vec![
            item(
                "Get schema",
                AppIcon::RiFileTextLine,
                false,
                SidebarEvent::GetSchema,
            ),
            item(
                "Edit schema",
                AppIcon::RiPencilLine,
                false,
                SidebarEvent::EditSchema,
            ),
            item(
                "Duplicate table",
                AppIcon::RiFileCopyLine,
                false,
                SidebarEvent::DuplicateTable,
            ),
            Entry::Separator,
            item(
                "Truncate table",
                AppIcon::RiAlertLine,
                true,
                SidebarEvent::TruncateTable,
            ),
            item(
                "Drop table",
                AppIcon::RiDeleteBinLine,
                true,
                SidebarEvent::DropTable,
            ),
        ]
    }

    fn tag_menu(&self, tag: &Tag, cx: &mut Context<Self>) -> Vec<Entry<crate::menu::Action>> {
        let (edit, delete) = (tag.clone(), tag.clone());
        let (a, b) = (cx.entity().downgrade(), cx.entity().downgrade());
        vec![
            Entry::Item(
                ItemSpec::new(
                    "Edit tag",
                    action(move |window, cx| {
                        let tag = edit.clone();
                        let _ =
                            a.update(cx, |this, cx| this.open_tag_dialog(Some(tag), window, cx));
                    }),
                )
                .icon(AppIcon::RiPencilLine),
            ),
            Entry::Item(
                ItemSpec::new(
                    "Delete tag",
                    action(move |window, cx| {
                        let tag = delete.clone();
                        let _ = b.update(cx, |this, cx| this.delete_tag(tag, window, cx));
                    }),
                )
                .icon(AppIcon::RiDeleteBinLine)
                .danger(),
            ),
        ]
    }

    fn query_menu(
        &self,
        query: &SavedQuery,
        cx: &mut Context<Self>,
    ) -> Vec<Entry<crate::menu::Action>> {
        let handle = cx.entity().downgrade();
        let make =
            |label: &str, glyph: AppIcon, danger: bool, make: fn(SavedQuery) -> SidebarEvent| {
                let (q, h) = (query.clone(), handle.clone());
                let mut spec = ItemSpec::new(
                    label,
                    action(move |_, cx| {
                        let q = q.clone();
                        let _ = h.update(cx, |_, cx| cx.emit(make(q)));
                    }),
                )
                .icon(glyph);
                if danger {
                    spec = spec.danger();
                }
                Entry::Item(spec)
            };
        vec![
            make(
                "Run query",
                AppIcon::RiPlayLine,
                false,
                SidebarEvent::RunQuery,
            ),
            make(
                "Open in editor",
                AppIcon::FaCode,
                false,
                SidebarEvent::OpenQuery,
            ),
            Entry::Separator,
            make("Delete query", AppIcon::RiDeleteBinLine, true, |q| {
                SidebarEvent::DeleteQuery(q.id)
            }),
        ]
    }
}

fn chip(t: &crate::theme::Tokens, text: impl Into<SharedString>, size: f32) -> Div {
    div()
        .px(r(7.0))
        .text_size(r(size))
        .font_weight(FontWeight::MEDIUM)
        .rounded_full()
        .bg(hsla(t.bg_tertiary))
        .child(text.into())
}

impl Sidebar {
    fn section_header(
        &self,
        id: &'static str,
        title: &str,
        count: usize,
        glyph: AppIcon,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let open = self.sections.is_open(id);
        h_flex()
            .id(id)
            .items_center()
            .gap(r(6.0))
            .pt(r(8.0))
            .pb(r(6.0))
            .px(r(8.0))
            .rounded(r(4.0))
            .text_size(r(11.52))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(hsla(t.text_secondary))
            .cursor_pointer()
            .hover(move |s| s.text_color(hsla(t.text_primary)))
            .child(icon(
                if open {
                    AppIcon::RiArrowDownSLine
                } else {
                    AppIcon::RiArrowRightSLine
                },
                13.0,
                hsla(t.text_secondary),
            ))
            .child(icon(glyph, 14.0, hsla(t.text_secondary)))
            .child(
                div()
                    .flex_1()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(title.to_uppercase()),
            )
            .child(chip(&t, count.to_string(), 10.88))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.sections.toggle(id);
                cx.notify();
            }))
    }

    fn table_row(
        &self,
        table: &str,
        tag: Option<&Tag>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let current = self.current_table.as_deref() == Some(table);
        let accent = hsla(t.accent_primary);
        let glyph_color = match tag {
            Some(tag) => Color::parse(&tag.color)
                .map(hsla)
                .unwrap_or(hsla(t.text_primary)),
            None if current => accent,
            None => hsla(t.text_primary),
        };
        let name = table.to_string();
        let drag = DragTable {
            table: name.clone(),
            from: tag.map(|t| t.id),
        };
        let (click_name, double_name, menu_name) = (name.clone(), name.clone(), name.clone());
        h_flex()
            .id(SharedString::from(format!(
                "table-{name}-{}",
                tag.map_or(0, |t| t.id)
            )))
            .w_full()
            .min_w_0()
            .items_center()
            .px(r(10.0))
            .py(r(5.0))
            .mb(px(1.0))
            .overflow_hidden()
            .rounded(r(5.0))
            .text_size(r(13.76))
            .text_color(hsla(t.text_primary))
            .cursor_grab()
            .when(current, |el| {
                el.bg(hsla(t.bg_tertiary))
                    .font_weight(FontWeight::MEDIUM)
                    .border_l_2()
                    .border_color(accent)
            })
            .tooltip({
                let text = name.clone();
                move |window, cx| Tooltip::new(text.clone()).build(window, cx)
            })
            .on_drag(drag, {
                let name = name.clone();
                move |_, _, _, cx| {
                    let name = name.clone();
                    cx.new(|_| DragGhost { name })
                }
            })
            .child(
                div()
                    .flex_none()
                    .mr(r(8.0))
                    .opacity(if tag.is_some() || current { 1.0 } else { 0.7 })
                    .child(icon(AppIcon::CiViewTable, 14.0, glyph_color)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(name),
            )
            .on_click(cx.listener(move |_, event: &ClickEvent, _, cx| {
                if event.click_count() >= 2 {
                    cx.emit(SidebarEvent::TableDoubleClick(double_name.clone()));
                } else {
                    cx.emit(SidebarEvent::TableClick(click_name.clone()));
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    let entries = this.table_menu(&menu_name, cx);
                    show_context_menu(window, cx, event.position, entries);
                }),
            )
            // TR-04: `.sidebarItem` background 0.05 s ease-out.
            .hover_fade(ITEM_HOVER, easing::ease_out, move |h, d| {
                bg_towards(d, hsla(t.bg_tertiary), h)
            })
    }

    fn query_row(&self, query: &SavedQuery, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let (open, run, menu) = (query.clone(), query.clone(), query.clone());
        let name = query.name.clone();
        let run_id = SharedString::from(format!("run-{}", query.id));
        let on_run = cx.listener(move |_, _: &ClickEvent, _, cx| {
            cx.stop_propagation();
            cx.emit(SidebarEvent::RunQuery(run.clone()));
        });
        h_flex()
            .id(SharedString::from(format!("query-{}", query.id)))
            .group("query")
            .w_full()
            .items_center()
            .gap(r(8.0))
            .px(r(10.0))
            .py(r(5.0))
            .mb(px(1.0))
            .rounded(r(5.0))
            .text_size(r(13.76))
            .cursor_pointer()
            .child(icon(
                AppIcon::FaCode,
                14.0,
                hsla(Color::parse("#8b5cf6").expect("colour")),
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(name),
            )
            .on_click(
                cx.listener(move |_, _, _, cx| cx.emit(SidebarEvent::OpenQuery(open.clone()))),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                    let entries = this.query_menu(&menu, cx);
                    show_context_menu(window, cx, event.position, entries);
                }),
            )
            // TR-04 for the row; the run button (`.runQueryBtn`) follows the same hover level.
            .hover_fade(ITEM_HOVER, easing::ease_out, move |h, d| {
                bg_towards(d, hsla(t.bg_tertiary), h)
            })
            .also(move |h, d| d.child(run_button(&t, run_id, h, on_run)))
    }

    fn muted_note(&self, t: &crate::theme::Tokens, text: impl Into<SharedString>) -> Div {
        div()
            .p(r(8.0))
            .text_size(r(12.8))
            .italic()
            .text_color(hsla(t.text_muted))
            .child(text.into())
    }

    fn tag_group(
        &self,
        tag: Option<&Tag>,
        tables: &[String],
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let id = tag.map_or("tag-untagged".to_string(), |t| format!("tag-{}", t.id));
        let open = self.sections.is_open(&id);
        let color = tag
            .and_then(|tag| Color::parse(&tag.color))
            .unwrap_or_else(|| Color::parse("#64748b").expect("colour"));
        let tag_id = tag.map(|t| t.id);
        let toggle_id = id.clone();
        let context_tag = tag.cloned();
        v_flex()
            .id(SharedString::from(id.clone()))
            .mb(r(8.0))
            .rounded(r(4.0))
            .border_1()
            .border_color(gpui_kit::transparent_black())
            .drag_over::<DragTable>(move |s, _, _, _| {
                s.bg(hsla(t.bg_tertiary)).border_color(hsla(t.border_color))
            })
            .on_drop(
                cx.listener(move |this, drag: &DragTable, _, cx| this.drop_table(drag, tag_id, cx)),
            )
            .child(
                h_flex()
                    .id(SharedString::from(format!("{id}-header")))
                    .items_center()
                    .px(r(8.0))
                    .py(r(6.4))
                    .text_size(r(13.6))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(hsla(t.text_primary))
                    .cursor_pointer()
                    .child(div().mr(r(8.0)).opacity(0.7).child(icon(
                        if open {
                            AppIcon::RiArrowDownSLine
                        } else {
                            AppIcon::RiArrowRightSLine
                        },
                        14.0,
                        hsla(t.text_primary),
                    )))
                    .child(
                        div()
                            .size(r(10.0))
                            .mr(r(9.6))
                            .rounded_full()
                            .bg(hsla(color)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(tag.map_or("Untagged Tables".to_string(), |t| t.name.clone())),
                    )
                    .child(
                        div()
                            .ml_auto()
                            .opacity(0.5)
                            .text_size(r(12.0))
                            .child(tables.len().to_string()),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.sections.toggle(&toggle_id);
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                            if let Some(tag) = &context_tag {
                                let entries = this.tag_menu(tag, cx);
                                show_context_menu(window, cx, event.position, entries);
                            }
                        }),
                    ),
            )
            .when(open, |el| {
                el.child(
                    v_flex()
                        .pl(r(8.0))
                        .children(
                            tables
                                .iter()
                                .map(|table| self.table_row(table, tag, cx).into_any_element()),
                        )
                        .when(tables.is_empty(), |el| {
                            el.child(self.muted_note(&t, "Empty"))
                        }),
                )
            })
    }
}

impl Render for Sidebar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let session = self.session.read(cx);
        let database = model::current_database(session.connection());
        let tables = model::all_tables(&self.data);
        let searching = !self.search.is_empty();
        let names: Vec<String> = self.queries.iter().map(|q| q.name.clone()).collect();
        let shown_queries: Vec<SavedQuery> = {
            let keep = model::filter_names(&names, &self.search);
            self.queries
                .iter()
                .filter(|q| keep.contains(&&q.name))
                .cloned()
                .collect()
        };

        let connection_box = h_flex()
            .id("db-switcher")
            .h(r(36.0))
            .mx(r(10.0))
            .mt(r(10.0))
            .mb(r(2.0))
            .px(r(10.0))
            .items_center()
            .gap(r(8.0))
            .rounded(r(6.0))
            .border_1()
            .border_color(hsla(t.border_color))
            .bg(hsla(t.bg_tertiary))
            .text_color(hsla(t.text_primary))
            .cursor_pointer()
            // TR-03: `.sidebarConnection` border colour 0.15 s.
            .hover_fade(Duration::from_millis(150), easing::ease, move |h, d| {
                border_towards(d, hsla(t.accent_primary.mix(55.0, t.border_color)), h)
            })
            .child(icon(AppIcon::RiDatabase2Line, 15.0, hsla(t.accent_primary)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .text_size(r(13.76))
                    .font_weight(FontWeight::SEMIBOLD)
                    .map(|el| match &database {
                        Some(db) => el.child(db.clone()),
                        None => el.child(
                            div()
                                .italic()
                                .opacity(0.8)
                                .font_weight(FontWeight::NORMAL)
                                .text_color(hsla(t.text_muted))
                                .child("Select Database"),
                        ),
                    }),
            )
            .child(div().opacity(0.5).child(icon(
                AppIcon::RiArrowDownSLine,
                14.0,
                hsla(t.text_primary),
            )))
            .on_mouse_down(MouseButton::Left, {
                let menu = self.db_menu.clone();
                move |_, _, cx| menu.update(cx, |m, _| m.press())
            })
            .on_click({
                let menu = self.db_menu.clone();
                move |_, window, cx| menu.update(cx, |m, cx| m.clicked(window, cx))
            });

        let toggle = |label: &'static str, mode: ViewMode, active: bool, cx: &mut Context<Self>| {
            div()
                .id(label)
                .px(r(8.0))
                .py(r(2.0))
                .rounded(r(2.0))
                .text_size(r(12.0))
                .text_color(hsla(t.text_primary))
                .cursor_pointer()
                .when(active, |el| {
                    // `.filterBtnActive`: `0 1px 2px rgba(0, 0, 0, 0.1)`.
                    el.bg(hsla(t.bg_primary))
                        .shadow(vec![crate::ui::shadow::drop(1.0, 2.0, 0.0, 0.1)])
                })
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| this.set_mode(mode, cx)))
        };
        let controls =
            h_flex()
                .p(r(16.0))
                .items_center()
                .justify_between()
                .when(!searching, |el| {
                    el.child(
                        h_flex()
                            .p(r(2.0))
                            .rounded(r(4.0))
                            .bg(hsla(t.bg_tertiary))
                            .child(toggle("A-Z", ViewMode::AZ, self.mode == ViewMode::AZ, cx))
                            .child(toggle(
                                "Tags",
                                ViewMode::Tags,
                                self.mode == ViewMode::Tags,
                                cx,
                            )),
                    )
                    .when(self.mode == ViewMode::Tags, |el| {
                        el.child(
                            div()
                                .id("new-tag")
                                .text_size(r(12.8))
                                .text_color(hsla(t.text_secondary))
                                .opacity(0.8)
                                .cursor_pointer()
                                .hover(move |s| s.opacity(1.0).text_color(hsla(t.text_primary)))
                                .child("+ New Tag")
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_tag_dialog(None, window, cx)
                                })),
                        )
                    })
                });

        let label = |text: &'static str| {
            div()
                .px(r(8.0))
                .py(r(4.0))
                .text_size(r(11.2))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(hsla(t.text_muted))
                .child(text.to_uppercase())
        };
        let list =
            if searching {
                v_flex()
                    .py(r(8.0))
                    .when(!tables.is_empty(), |el| {
                        el.child(v_flex().mb(r(8.0)).child(label("Tables")).children(
                            tables.iter().map(|table| {
                                let tag = model::tag_of(&self.data, table).cloned();
                                self.table_row(table, tag.as_ref(), cx).into_any_element()
                            }),
                        ))
                    })
                    .when(!shown_queries.is_empty(), |el| {
                        el.child(
                            v_flex().mb(r(8.0)).child(label("Queries")).children(
                                shown_queries
                                    .iter()
                                    .map(|q| self.query_row(q, cx).into_any_element()),
                            ),
                        )
                    })
                    .when(tables.is_empty() && shown_queries.is_empty(), |el| {
                        el.child(
                            div()
                                .p(r(16.0))
                                .text_center()
                                .text_size(r(13.6))
                                .text_color(hsla(t.text_muted))
                                .child(format!("No results found for \"{}\"", self.search)),
                        )
                    })
                    .into_any_element()
            } else if self.mode == ViewMode::AZ {
                v_flex()
                    .child(
                        v_flex()
                            .mb(r(3.2))
                            .child(self.section_header(
                                "az-tables",
                                "Tables",
                                tables.len(),
                                AppIcon::FaRegFolder,
                                cx,
                            ))
                            .when(self.sections.is_open("az-tables"), |el| {
                                el.child(v_flex().pl(r(6.0)).children(tables.iter().map(|table| {
                                    let tag = model::tag_of(&self.data, table).cloned();
                                    self.table_row(table, tag.as_ref(), cx).into_any_element()
                                })))
                            }),
                    )
                    .child(
                        v_flex()
                            .mb(r(3.2))
                            .child(self.section_header(
                                "az-queries",
                                "Queries",
                                self.queries.len(),
                                AppIcon::FaCode,
                                cx,
                            ))
                            .when(self.sections.is_open("az-queries"), |el| {
                                el.child(
                                    v_flex()
                                        .pl(r(6.0))
                                        .children(
                                            self.queries
                                                .iter()
                                                .map(|q| self.query_row(q, cx).into_any_element()),
                                        )
                                        .when(self.queries.is_empty(), |el| {
                                            el.child(self.muted_note(&t, "No saved queries"))
                                        }),
                                )
                            }),
                    )
                    .into_any_element()
            } else {
                let groups: Vec<(Tag, Vec<String>)> = self
                    .data
                    .groups
                    .iter()
                    .map(|g| (g.tag.clone(), g.tables.clone()))
                    .collect();
                let untagged = self.data.untagged.clone();
                v_flex()
                    .children(groups.iter().map(|(tag, tables)| {
                        self.tag_group(Some(tag), tables, cx).into_any_element()
                    }))
                    .child(self.tag_group(None, &untagged, cx))
                    .into_any_element()
            };

        v_flex()
            .id("sidebar")
            .relative()
            .w(r(WIDTH))
            .h_full()
            .flex_none()
            .overflow_hidden()
            .border_r_1()
            .border_color(hsla(t.border_color))
            .bg(hsla(t.bg_secondary))
            .text_color(hsla(t.text_primary))
            .child(
                div()
                    .relative()
                    .child(connection_box)
                    .child(self.db_menu.clone()),
            )
            .child(controls)
            .child(
                div()
                    .id("table-list")
                    .flex_1()
                    .min_h_0()
                    .px(r(8.0))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(list),
            )
            .map(|el| {
                let _ = window;
                el
            })
    }
}

/// TR-04: `.sidebarItem { transition: background-color 0.05s ease-out }`.
const ITEM_HOVER: Duration = Duration::from_millis(50);

/// `.runQueryBtn`: hidden until the row is hovered, then fades in and grows from 85% over 0.12 s;
/// `filter: brightness(1.1)` on its own hover.
fn run_button(
    t: &crate::theme::Tokens,
    id: SharedString,
    row_hover: f32,
    on_run: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    // The row fades over 50 ms; the button's own 120 ms curve is approximated from that level.
    let shown = row_hover;
    let scale = 0.85 + 0.15 * shown;
    let accent = hsla(t.accent_primary);
    div()
        .size(r(22.0))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .id(id)
                .size(r(22.0 * scale))
                .flex()
                .flex_none()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(accent)
                .opacity(shown)
                .child(icon(AppIcon::RiPlayLine, 12.0 * scale, gpui_kit::white()))
                .on_click(on_run)
                .hover_fade(Duration::ZERO, easing::ease, move |h, d| {
                    crate::ui::hover_fade::brighten_bg(d, 1.1, h)
                }),
        )
}
