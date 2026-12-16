//! The table designer tab: columns with their constraints, foreign keys, and the Create Table
//! action.

use dbplus_core::features::engines::Engine;
use std::collections::HashMap;

use dbplus_core::features::defaults::{default_value_options, CUSTOM_DEFAULT_VALUE};
use dbplus_core::features::table_creator::{
    blank_column, column_from_schema, column_types, edit_column, foreign_key_inputs, initial_state,
    schema_changes, schema_columns, takes_length, ColumnDef, ColumnEdit, CreatorState,
    ForeignKeyDef, SchemaChange,
};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::select::{SelectOption, ThemedSelect};
use crate::services::Services;
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::ui::easing;
use crate::ui::hover_fade::{fade_in, lerp, Fade, HoverFadeExt as _};
use crate::ui::icon_names::AppIcon;
use crate::ui::{icon, r};
use crate::workspace::schema_diagram::tint;

pub enum CreatorEvent {
    /// The table was created.
    Created(String),
    /// Edit mode: the pending `ALTER TABLE`s changed (the changelog should be shown).
    SchemaChanged,
}

impl EventEmitter<CreatorEvent> for TableCreator {}

const ACTIONS: [(&str, &str); 4] = [
    ("NO ACTION", "No Action"),
    ("CASCADE", "Cascade"),
    ("SET NULL", "Set Null"),
    ("RESTRICT", "Restrict"),
];

struct ColumnWidgets {
    name: Entity<InputState>,
    length: Entity<InputState>,
    custom: Entity<InputState>,
    type_select: Entity<ThemedSelect>,
    default_select: Entity<ThemedSelect>,
    _subscriptions: Vec<Subscription>,
}

struct ForeignKeyWidgets {
    column: Entity<ThemedSelect>,
    table: Entity<ThemedSelect>,
    ref_column: Entity<ThemedSelect>,
    on_delete: Entity<ThemedSelect>,
    on_update: Entity<ThemedSelect>,
}

pub struct TableCreator {
    engine: Engine,
    connection_id: i64,
    database: Option<String>,
    state: CreatorState,
    name: Entity<InputState>,
    error: Option<String>,
    busy: bool,
    tables: Vec<String>,
    ref_columns: HashMap<String, Vec<String>>,
    columns: Vec<ColumnWidgets>,
    keys: Vec<ForeignKeyWidgets>,
    /// Edit mode: the columns as loaded, the ones marked for dropping, and the pending ALTERs.
    original: Option<Vec<ColumnDef>>,
    deleted: std::collections::HashSet<String>,
    pending: Vec<SchemaChange>,
    /// Lookups for the foreign-key pickers; closing the designer cancels them.
    tables_task: Option<Task<()>>,
    column_tasks: HashMap<String, Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl TableCreator {
    pub fn new(
        engine: Engine,
        connection_id: i64,
        database: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("Enter table name..."));
        let subscription = cx.subscribe(&name, |this, state, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.state.table_name = state.read(cx).value().to_string();
                this.error = None;
                cx.notify();
            }
        });
        let mut creator = Self {
            engine,
            connection_id,
            database,
            state: initial_state(engine),
            name,
            error: None,
            busy: false,
            tables: Vec::new(),
            ref_columns: HashMap::new(),
            columns: Vec::new(),
            keys: Vec::new(),
            original: None,
            deleted: Default::default(),
            pending: Vec::new(),
            tables_task: None,
            column_tasks: HashMap::new(),
            _subscriptions: vec![subscription],
        };
        creator.fetch_tables(cx);
        creator
    }

    /// The designer for an existing table ("Edit: name"), prefilled from its schema.
    pub fn new_edit(
        engine: Engine,
        connection_id: i64,
        database: Option<String>,
        table: &str,
        schema: &[dbplus_core::models::ColumnSchema],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut creator = Self::new(engine, connection_id, database, window, cx);
        let columns: Vec<ColumnDef> = schema.iter().map(column_from_schema).collect();
        creator.state.table_name = table.to_string();
        creator.state.columns = columns.clone();
        creator.original = Some(columns);
        let name = table.to_string();
        creator
            .name
            .update(cx, |s, cx| s.set_value(name, window, cx));
        creator
    }

    pub fn is_edit(&self) -> bool {
        self.original.is_some()
    }

    pub fn table(&self) -> &str {
        &self.state.table_name
    }

    pub fn pending(&self) -> &[SchemaChange] {
        &self.pending
    }

    pub fn is_deleted(&self, name: &str) -> bool {
        self.deleted.contains(name)
    }

    /// Edit mode: turns the edits into pending `ALTER TABLE`s (shown in the changelog).
    pub fn save_changes(&mut self, cx: &mut Context<Self>) {
        let Some(original) = &self.original else {
            return;
        };
        let changes = match schema_changes(
            self.engine,
            &self.state.table_name,
            original,
            &self.state.columns,
            &self.deleted,
        ) {
            Ok(changes) => changes,
            Err(error) => {
                self.error = Some(error.into_message());
                cx.notify();
                return;
            }
        };
        self.error = changes
            .is_empty()
            .then(|| "No changes detected".to_string());
        self.pending = changes;
        cx.emit(CreatorEvent::SchemaChanged);
        cx.notify();
    }

    pub fn discard_pending(&mut self, cx: &mut Context<Self>) {
        self.pending.clear();
        cx.emit(CreatorEvent::SchemaChanged);
        cx.notify();
    }

    pub fn revert_pending(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.pending.len() {
            self.pending.remove(index);
            cx.emit(CreatorEvent::SchemaChanged);
            cx.notify();
        }
    }

    /// After the changelog ran some of the ALTERs: forget them and reload the table's columns so
    /// the designer shows the new baseline.
    pub fn schema_applied(&mut self, indices: &[usize], cx: &mut Context<Self>) {
        let mut sorted = indices.to_vec();
        sorted.sort_unstable_by(|a, b| b.cmp(a));
        for i in sorted {
            if i < self.pending.len() {
                self.pending.remove(i);
            }
        }
        cx.emit(CreatorEvent::SchemaChanged);
        let (id, database, table) = (
            self.connection_id,
            self.database.clone(),
            self.state.table_name.clone(),
        );
        let backend = cx.global::<Services>().backend.clone();
        let task = backend.call(move |s| async move {
            let c = dbplus_core::ops::connection::open_session(&s, id, database).await?;
            dbplus_core::ops::db_ops::get_table_schema(&s, c, table).await
        });
        cx.spawn(async move |this, cx| {
            if let Ok(schema) = task.await {
                let _ = this.update(cx, |this, cx| {
                    let columns: Vec<ColumnDef> = schema.iter().map(column_from_schema).collect();
                    this.state.columns = columns.clone();
                    this.original = Some(columns);
                    this.deleted.clear();
                    cx.notify();
                });
            }
        })
        .detach();
        cx.notify();
    }

    pub fn recover_column(&mut self, name: &str, cx: &mut Context<Self>) {
        self.deleted.remove(name);
        cx.notify();
    }

    pub fn state(&self) -> &CreatorState {
        &self.state
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn set_table_name(&mut self, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        let name = name.to_string();
        self.state.table_name = name.clone();
        self.name.update(cx, |s, cx| s.set_value(name, window, cx));
        cx.notify();
    }

    pub fn edit(&mut self, index: usize, edit: ColumnEdit, cx: &mut Context<Self>) {
        if let Some(column) = self.state.columns.get(index) {
            self.state.columns[index] = edit_column(self.engine, column, edit);
            self.error = None;
            cx.notify();
        }
    }

    pub fn add_column(&mut self, cx: &mut Context<Self>) {
        self.state.columns.push(blank_column(self.engine));
        cx.notify();
    }

    pub fn remove_column(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(column) = self.state.columns.get(index) else {
            return;
        };
        // An existing column is only marked for dropping; a new one is just removed.
        if self
            .original
            .as_ref()
            .is_some_and(|o| o.iter().any(|c| c.name == column.name))
        {
            self.deleted.insert(column.name.clone());
        } else {
            self.state.columns.remove(index);
        }
        cx.notify();
    }

    pub fn add_foreign_key(&mut self, cx: &mut Context<Self>) {
        self.state.foreign_keys.push(ForeignKeyDef::default());
        cx.notify();
    }

    pub fn remove_foreign_key(&mut self, index: usize, cx: &mut Context<Self>) {
        if index < self.state.foreign_keys.len() {
            self.state.foreign_keys.remove(index);
            cx.notify();
        }
    }

    fn edit_key(&mut self, index: usize, field: &'static str, value: &str, cx: &mut Context<Self>) {
        let Some(key) = self.state.foreign_keys.get_mut(index) else {
            return;
        };
        let value = value.to_string();
        match field {
            "column" => key.column = value,
            "table" => {
                key.ref_table = value.clone();
                key.ref_column.clear();
                self.fetch_columns(&value, cx);
            }
            "ref" => key.ref_column = value,
            "delete" => key.on_delete = value,
            _ => key.on_update = value,
        }
        cx.notify();
    }

    fn fetch_tables(&mut self, cx: &mut Context<Self>) {
        let (id, database) = (self.connection_id, self.database.clone());
        let backend = cx.global::<Services>().backend.clone();
        let task = backend.call(move |s| async move {
            let c = dbplus_core::ops::connection::open_session(&s, id, database).await?;
            dbplus_core::ops::db_ops::get_tables(&s, c).await
        });
        self.tables_task = Some(cx.spawn(async move |this, cx| {
            if let Ok(tables) = task.await {
                let _ = this.update(cx, |this, cx| {
                    this.tables = tables;
                    cx.notify();
                });
            }
        }));
    }

    fn fetch_columns(&mut self, table: &str, cx: &mut Context<Self>) {
        if table.is_empty() || self.ref_columns.contains_key(table) {
            return;
        }
        let (id, database, table) = (self.connection_id, self.database.clone(), table.to_string());
        let backend = cx.global::<Services>().backend.clone();
        let name = table.clone();
        let task = backend.call(move |s| async move {
            let c = dbplus_core::ops::connection::open_session(&s, id, database).await?;
            dbplus_core::ops::db_ops::get_columns(&s, c, name).await
        });
        let key = table.clone();
        let load = cx.spawn(async move |this, cx| {
            if let Ok(columns) = task.await {
                let _ = this.update(cx, |this, cx| {
                    this.ref_columns.insert(table, columns);
                    cx.notify();
                });
            }
        });
        self.column_tasks.insert(key, load);
    }

    /// Creates the table from the designer (`handleCreate`, create mode).
    pub fn create(&mut self, cx: &mut Context<Self>) {
        if self.is_edit() {
            self.save_changes(cx);
            return;
        }
        if self.busy {
            return;
        }
        self.error = None;
        let table = self.state.table_name.clone();
        let columns = schema_columns(self.engine, &self.state.columns);
        let keys = foreign_key_inputs(&self.state.foreign_keys);
        let (id, database) = (self.connection_id, self.database.clone());
        let backend = cx.global::<Services>().backend.clone();
        self.busy = true;
        let name = table.clone();
        let task = backend.call(move |s| async move {
            let c = dbplus_core::ops::connection::open_session(&s, id, database).await?;
            dbplus_core::ops::db_ops::create_table(&s, c, name, columns, keys).await
        });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(()) => cx.emit(CreatorEvent::Created(table)),
                    Err(e) => this.error = Some(e.into_message()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Brings the inputs and selects in line with the state (counts and values).
    fn sync(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let engine = self.engine;
        while self.columns.len() < self.state.columns.len() {
            let index = self.columns.len();
            let widgets = self.new_column_widgets(index, window, cx);
            self.columns.push(widgets);
        }
        self.columns.truncate(self.state.columns.len());
        for (widgets, column) in self.columns.iter().zip(&self.state.columns) {
            for (input, text) in [
                (&widgets.name, column.name.clone()),
                (&widgets.length, column.length.clone()),
                (
                    &widgets.custom,
                    if column.default_value == " " {
                        String::new()
                    } else {
                        column.default_value.clone()
                    },
                ),
            ] {
                if input.read(cx).value().as_ref() != text {
                    input.update(cx, |s, cx| s.set_value(text, window, cx));
                }
            }
            widgets
                .type_select
                .update(cx, |s, cx| s.set_value(column.type_name.clone(), cx));
            let options = default_value_options(
                engine,
                &column.type_name,
                column.is_nullable,
                column.is_primary_key,
            );
            let select: Vec<SelectOption> = options
                .iter()
                .map(|o| SelectOption::new(o.value, o.label))
                .collect();
            let value = column.default_value.clone();
            widgets.default_select.update(cx, |s, cx| {
                s.set_options(select, cx);
                s.set_value(value, cx);
            });
        }
        while self.keys.len() < self.state.foreign_keys.len() {
            let index = self.keys.len();
            let widgets = self.new_key_widgets(index, cx);
            self.keys.push(widgets);
        }
        self.keys.truncate(self.state.foreign_keys.len());
        let column_options: Vec<SelectOption> =
            std::iter::once(SelectOption::new("", "Select Col..."))
                .chain(
                    self.state
                        .columns
                        .iter()
                        .filter(|c| !c.name.is_empty())
                        .map(|c| SelectOption::new(c.name.clone(), c.name.clone())),
                )
                .collect();
        let table_options: Vec<SelectOption> =
            std::iter::once(SelectOption::new("", "Select Table..."))
                .chain(
                    self.tables
                        .iter()
                        .map(|t| SelectOption::new(t.clone(), t.clone())),
                )
                .collect();
        for (widgets, key) in self.keys.iter().zip(&self.state.foreign_keys) {
            let refs: Vec<SelectOption> = std::iter::once(SelectOption::new("", "Ref Col..."))
                .chain(
                    self.ref_columns
                        .get(&key.ref_table)
                        .into_iter()
                        .flatten()
                        .map(|c| SelectOption::new(c.clone(), c.clone())),
                )
                .collect();
            let (opts, tbl) = (column_options.clone(), table_options.clone());
            widgets.column.update(cx, |s, cx| {
                s.set_options(opts, cx);
                s.set_value(key.column.clone(), cx);
            });
            widgets.table.update(cx, |s, cx| {
                s.set_options(tbl, cx);
                s.set_value(key.ref_table.clone(), cx);
            });
            widgets.ref_column.update(cx, |s, cx| {
                s.set_options(refs, cx);
                s.set_value(key.ref_column.clone(), cx);
            });
            widgets
                .on_delete
                .update(cx, |s, cx| s.set_value(key.on_delete.clone(), cx));
            widgets
                .on_update
                .update(cx, |s, cx| s.set_value(key.on_update.clone(), cx));
        }
    }

    fn new_column_widgets(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> ColumnWidgets {
        let this = cx.weak_entity();
        let input = |cx: &mut Context<Self>,
                     window: &mut Window,
                     placeholder: &'static str,
                     make: fn(String) -> ColumnEdit,
                     subs: &mut Vec<Subscription>| {
            let state = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
            subs.push(cx.subscribe(&state, move |this, state, event: &InputEvent, cx| {
                match event {
                    InputEvent::Change => {
                        let value = state.read(cx).value().to_string();
                        // Typing in the custom box never empties it to "None" until it blurs.
                        let current = this.state.columns.get(index).cloned();
                        if let Some(c) = current {
                            let edit = make(value);
                            let same = matches!(&edit, ColumnEdit::Name(v) if *v == c.name)
                                || matches!(&edit, ColumnEdit::Length(v) if *v == c.length)
                                || matches!(&edit, ColumnEdit::Default(v) if *v == c.default_value);
                            if !same {
                                this.edit(index, edit, cx);
                            }
                        }
                    }
                    InputEvent::Blur if state.read(cx).value().is_empty() => {
                        let custom_blank = this
                            .state
                            .columns
                            .get(index)
                            .is_some_and(|c| c.default_value == " ");
                        if custom_blank {
                            this.edit(index, ColumnEdit::Default(String::new()), cx);
                        }
                    }
                    _ => {}
                }
            }));
            state
        };
        let mut subs = Vec::new();
        let name = input(cx, window, "column_name", ColumnEdit::Name, &mut subs);
        let length = input(cx, window, "precision", ColumnEdit::Length, &mut subs);
        let custom = input(
            cx,
            window,
            "Enter default...",
            ColumnEdit::Default,
            &mut subs,
        );
        let select = |cx: &mut Context<Self>,
                      tag: &'static str,
                      options: Vec<SelectOption>,
                      is_type: bool| {
            let this = this.clone();
            cx.new(|cx| {
                ThemedSelect::new(
                    SharedString::from(format!("{tag}-{index}")),
                    options,
                    "",
                    move |value, _, cx| {
                        let value = value.to_string();
                        let _ = this.update(cx, |t, cx| {
                            let edit = if is_type {
                                ColumnEdit::Type(value)
                            } else if value == CUSTOM_DEFAULT_VALUE {
                                ColumnEdit::Default(" ".into())
                            } else {
                                ColumnEdit::Default(value)
                            };
                            t.edit(index, edit, cx);
                        });
                    },
                    cx,
                )
                .compact()
            })
        };
        let types = column_types(self.engine)
            .iter()
            .map(|t| SelectOption::new(*t, *t))
            .collect();
        ColumnWidgets {
            name,
            length,
            custom,
            type_select: select(cx, "type", types, true),
            default_select: select(cx, "default", Vec::new(), false),
            _subscriptions: subs,
        }
    }

    fn new_key_widgets(&mut self, index: usize, cx: &mut Context<Self>) -> ForeignKeyWidgets {
        let this = cx.weak_entity();
        let select = |cx: &mut Context<Self>, field: &'static str, options: Vec<SelectOption>| {
            let this = this.clone();
            cx.new(|cx| {
                ThemedSelect::new(
                    SharedString::from(format!("fk-{field}-{index}")),
                    options,
                    "",
                    move |value, _, cx| {
                        let value = value.to_string();
                        let _ = this.update(cx, |t, cx| t.edit_key(index, field, &value, cx));
                    },
                    cx,
                )
                .compact()
            })
        };
        let actions: Vec<SelectOption> = ACTIONS
            .iter()
            .map(|(v, l)| SelectOption::new(*v, *l))
            .collect();
        ForeignKeyWidgets {
            column: select(cx, "column", Vec::new()),
            table: select(cx, "table", Vec::new()),
            ref_column: select(cx, "ref", Vec::new()),
            on_delete: select(cx, "delete", actions.clone()),
            on_update: select(cx, "update", actions),
        }
    }
}

type Tokens = crate::theme::Tokens;

/// `.rowInput` / `.mainInput`: the border turns `#3b82f6` while focused, over 0.08 s ease-out
/// (TR-11).
fn input_box(t: &Tokens, input: &Entity<InputState>) -> Fade {
    let (border, focus) = (
        hsla(t.border_color),
        hsla(crate::theme::palette::INPUT_FOCUS),
    );
    let state = input.clone();
    div()
        .id(SharedString::from(format!("input-{}", input.entity_id())))
        .flex_1()
        .min_w_0()
        .h(r(34.2))
        .flex()
        .items_center()
        .px(r(12.8))
        .rounded(r(6.0))
        .border_1()
        .bg(hsla(t.input_bg))
        .text_size(r(14.4))
        .child(Input::new(input).appearance(false).bordered(false))
        .focus_fade(
            move |window, cx| state.read(cx).focus_handle(cx).is_focused(window),
            std::time::Duration::from_millis(80),
            easing::ease_out,
            move |h, d| d.border_color(lerp(border, focus, h)),
        )
}

fn check(t: &Tokens, on: bool) -> Div {
    crate::ui::form::native_checkbox(t, crate::ui::form::Check::from(on), 14.0)
}

fn heading(t: &Tokens, text: &'static str) -> Div {
    div()
        .mb(r(8.0))
        .text_size(r(14.4))
        .font_weight(FontWeight::MEDIUM)
        .text_color(hsla(t.text_secondary))
        .child(text)
}

fn header_cell(t: &Tokens, text: &'static str) -> Div {
    div()
        .text_size(r(12.8))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(hsla(t.text_secondary))
        .child(text.to_uppercase())
}

fn add_button(t: &Tokens, id: &'static str, label: &'static str) -> Stateful<Div> {
    h_flex()
        .id(id)
        .mt(r(12.0))
        .gap(r(8.0))
        .px(r(16.0))
        .py(r(10.0))
        .items_center()
        .justify_center()
        .rounded(r(8.0))
        .border_1()
        .border_color(hsla(t.border_color))
        .text_size(r(14.4))
        .text_color(hsla(t.text_secondary))
        .cursor_pointer()
        .child(icon(AppIcon::RiAddLine, 16.0, hsla(t.text_secondary)))
        .child(label)
}

impl TableCreator {
    fn column_row(&self, index: usize, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let (Some(column), Some(w)) = (self.state.columns.get(index), self.columns.get(index))
        else {
            return div().into_any_element();
        };
        let sized = takes_length(&column.type_name);
        let preset = default_value_options(
            self.engine,
            &column.type_name,
            column.is_nullable,
            column.is_primary_key,
        )
        .iter()
        .any(|o| o.value == column.default_value);
        let default_cell: AnyElement = if preset {
            div()
                .flex_1()
                .min_w_0()
                .child(w.default_select.clone())
                .into_any_element()
        } else {
            h_flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .child(input_box(t, &w.custom))
                .child(
                    div()
                        .id(SharedString::from(format!("clear-default-{index}")))
                        .ml(r(-18.0))
                        .mr(r(4.0))
                        .opacity(0.5)
                        .cursor_pointer()
                        .child(icon(AppIcon::RiCloseLine, 12.0, hsla(t.text_primary)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.edit(index, ColumnEdit::Default(String::new()), cx)
                        })),
                )
                .into_any_element()
        };
        let length_cell: AnyElement = if sized {
            input_box(t, &w.length).into_any_element()
        } else {
            div()
                .flex_1()
                .min_w_0()
                .px(r(12.8))
                .py(r(6.4))
                .rounded(r(6.0))
                .border_1()
                .border_color(hsla(t.border_color))
                .bg(hsla(t.bg_tertiary))
                .opacity(0.5)
                .text_size(r(14.4))
                .text_color(hsla(t.text_muted))
                .child("N/A")
                .into_any_element()
        };
        let toggle = |id: &'static str,
                      label: &'static str,
                      glyph: Option<AppIcon>,
                      on: bool,
                      make: fn(bool) -> ColumnEdit,
                      cx: &mut Context<Self>| {
            h_flex()
                .id(SharedString::from(format!("{id}-{index}")))
                .gap(r(4.8))
                .items_center()
                .text_size(r(12.8))
                .text_color(hsla(t.text_secondary))
                .cursor_pointer()
                .child(check(t, on))
                .children(glyph.map(|g| icon(g, 12.0, hsla(t.text_secondary).opacity(0.6))))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| this.edit(index, make(!on), cx)))
        };
        let is_new = self
            .original
            .as_ref()
            .is_some_and(|o| !o.iter().any(|c| c.name == column.name));
        let is_deleted = self.is_edit() && self.deleted.contains(&column.name);
        let strip = if is_deleted {
            Some(gpui_kit::rgb(0xef4444))
        } else if is_new {
            Some(gpui_kit::rgb(0x22c55e))
        } else {
            None
        };
        h_flex()
            .id(SharedString::from(format!("column-row-{index}")))
            .gap(r(12.0))
            .pr(r(16.0))
            .pl(r(13.0))
            .py(r(8.0))
            .items_center()
            .border_b_1()
            .border_color(hsla(t.border_color))
            .when(is_deleted, |el| el.bg(tint(0xef4444, 0.15)).opacity(0.7))
            .when(is_new, |el| el.bg(tint(0x22c55e, 0.15)))
            .child(
                div()
                    .w(r(3.0))
                    .h(r(24.0))
                    .bg(strip.map_or(gpui_kit::transparent_black(), Hsla::from)),
            )
            .child(
                div()
                    .w(r(40.0))
                    .flex()
                    .justify_center()
                    .opacity(0.5)
                    .child((index + 1).to_string()),
            )
            .child(input_box(t, &w.name))
            .child(div().flex_1().min_w_0().child(w.type_select.clone()))
            .child(length_cell)
            .child(default_cell)
            .child(
                h_flex()
                    .w(r(260.0))
                    .gap(r(12.8))
                    .items_center()
                    .child(toggle(
                        "pk",
                        "PK",
                        Some(AppIcon::RiKey2Line),
                        column.is_primary_key,
                        ColumnEdit::PrimaryKey,
                        cx,
                    ))
                    .child(toggle(
                        "uq",
                        "Unique",
                        Some(AppIcon::RiFingerprintLine),
                        column.is_unique,
                        ColumnEdit::Unique,
                        cx,
                    ))
                    .child(toggle(
                        "nl",
                        "Nullable",
                        None,
                        column.is_nullable,
                        ColumnEdit::Nullable,
                        cx,
                    )),
            )
            .child(if is_deleted {
                let name = column.name.clone();
                div()
                    .id(SharedString::from(format!("recover-col-{index}")))
                    .w(r(50.0))
                    .flex()
                    .justify_center()
                    .cursor_pointer()
                    .child(icon(
                        AppIcon::RiRefreshLine,
                        16.0,
                        Hsla::from(gpui_kit::rgb(0x22c55e)),
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| this.recover_column(&name, cx)))
            } else {
                div()
                    .id(SharedString::from(format!("rm-col-{index}")))
                    .w(r(50.0))
                    .flex()
                    .justify_center()
                    .cursor_pointer()
                    .child(icon(AppIcon::RiDeleteBinLine, 16.0, hsla(t.text_secondary)))
                    .on_click(cx.listener(move |this, _, _, cx| this.remove_column(index, cx)))
            })
            // TR-11: `.columnRow:hover` tints the row over 0.05 s ease-out (an inline
            // deleted/new tint wins over it, as in CSS).
            .hover_fade(
                std::time::Duration::from_millis(50),
                easing::ease_out,
                move |h, d| {
                    if is_deleted || is_new {
                        d
                    } else {
                        d.bg(fade_in(gpui_kit::white().opacity(0.02), h))
                    }
                },
            )
            .into_any_element()
    }

    fn key_row(&self, index: usize, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Some(w) = self.keys.get(index) else {
            return div().into_any_element();
        };
        let cell = |s: &Entity<ThemedSelect>| div().flex_1().min_w_0().child(s.clone());
        h_flex()
            .gap(r(12.0))
            .px(r(16.0))
            .py(r(8.0))
            .items_center()
            .border_b_1()
            .border_color(hsla(t.border_color))
            .child(cell(&w.column))
            .child(cell(&w.table))
            .child(cell(&w.ref_column))
            .child(cell(&w.on_delete))
            .child(cell(&w.on_update))
            .child(
                div()
                    .id(SharedString::from(format!("rm-fk-{index}")))
                    .w(r(50.0))
                    .flex()
                    .justify_center()
                    .cursor_pointer()
                    .child(icon(AppIcon::RiDeleteBinLine, 16.0, hsla(t.text_secondary)))
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.remove_foreign_key(index, cx)),
                    ),
            )
            .into_any_element()
    }
}

impl Render for TableCreator {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.sync(window, cx);
        let t = *cx.global::<AppTheme>().tokens();
        let accent = hsla(t.accent_primary);
        let accent_hover = hsla(t.accent_primary.mix(
            88.0,
            crate::theme::Color {
                r: 0,
                g: 0,
                b: 0,
                a: 255,
            },
        ));
        let rows: Vec<AnyElement> = (0..self.state.columns.len())
            .map(|i| self.column_row(i, &t, cx))
            .collect();
        let keys: Vec<AnyElement> = (0..self.state.foreign_keys.len())
            .map(|i| self.key_row(i, &t, cx))
            .collect();
        let create = h_flex()
            .id("create-table")
            .gap(r(8.0))
            .px(r(20.0))
            .py(r(9.6))
            .items_center()
            .rounded(r(8.0))
            .bg(accent)
            .hover(move |s| s.bg(accent_hover))
            .text_color(gpui_kit::white())
            .text_size(r(14.4))
            .font_weight(FontWeight::MEDIUM)
            .when(self.busy, |el| el.opacity(0.6))
            .cursor_pointer()
            .child(icon(
                if self.is_edit() {
                    AppIcon::RiSaveLine
                } else {
                    AppIcon::RiAddLine
                },
                14.0,
                gpui_kit::white(),
            ))
            .child(if self.is_edit() {
                "Save Changes"
            } else {
                "Create Table"
            })
            .on_click(cx.listener(|this, _, _, cx| this.create(cx)));
        let mut name_block = v_flex().mb(r(32.0)).child(heading(&t, "Table Name")).child(
            h_flex()
                .gap(r(12.0))
                .items_center()
                .child(
                    input_box(&t, &self.name)
                        .h(r(41.0))
                        .rounded(r(8.0))
                        .text_size(r(15.2)),
                )
                .child(create),
        );
        if let Some(e) = self.error.clone() {
            name_block = name_block.child(
                div()
                    .mt(r(8.0))
                    .text_size(r(13.6))
                    .text_color(gpui_kit::rgb(0xef4444))
                    .child(e),
            );
        }
        let columns_header = h_flex()
            .gap(r(12.0))
            .px(r(16.0))
            .py(r(8.0))
            .items_center()
            .child(div().w(r(3.0)))
            .child(header_cell(&t, "#").w(r(40.0)))
            .child(header_cell(&t, "Name").flex_1())
            .child(header_cell(&t, "Type").flex_1())
            .child(header_cell(&t, "Length/Size").flex_1())
            .child(header_cell(&t, "Default Value").flex_1())
            .child(header_cell(&t, "Constraints").w(r(260.0)))
            .child(div().w(r(50.0)));
        let keys_header = h_flex()
            .gap(r(12.0))
            .px(r(16.0))
            .py(r(8.0))
            .items_center()
            .child(header_cell(&t, "Column").flex_1())
            .child(header_cell(&t, "Ref Table").flex_1())
            .child(header_cell(&t, "Ref Column").flex_1())
            .child(header_cell(&t, "On Delete").flex_1())
            .child(header_cell(&t, "On Update").flex_1())
            .child(div().w(r(50.0)));
        div()
            .id("table-creator")
            .size_full()
            .overflow_y_scroll()
            .bg(hsla(t.bg_primary))
            .text_color(hsla(t.text_primary))
            .child(
                v_flex()
                    .max_w(r(1600.0))
                    .mx_auto()
                    .px(r(12.0))
                    .py(r(24.0))
                    .child(name_block)
                    .child(
                        v_flex()
                            .mb(r(32.0))
                            .child(heading(&t, "Columns"))
                            .child(columns_header)
                            .children(rows)
                            .child(
                                add_button(&t, "add-column", "Add Column")
                                    .on_click(cx.listener(|this, _, _, cx| this.add_column(cx))),
                            ),
                    )
                    .child(
                        v_flex()
                            .child(heading(&t, "Foreign Keys"))
                            .child(keys_header)
                            .children(keys)
                            .child(
                                add_button(&t, "add-fk", "Add Foreign Key").on_click(
                                    cx.listener(|this, _, _, cx| this.add_foreign_key(cx)),
                                ),
                            ),
                    ),
            )
    }
}
