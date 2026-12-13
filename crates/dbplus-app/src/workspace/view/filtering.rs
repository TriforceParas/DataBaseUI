//! The table filter: opening the builder, applying it, and persisting it per table.

use super::*;
use crate::workspace::filter_modal::{FilterModal, FilterModalEvent};

impl WorkspaceWindow {
    /// The (connection id, database) a table's filters are stored under.
    fn filter_key(&self, cx: &App) -> (i64, String) {
        let c = self.session.read(cx).connection();
        (
            c.id,
            c.database_name
                .clone()
                .filter(|d| !d.is_empty())
                .unwrap_or_else(|| c.name.clone()),
        )
    }

    pub(super) fn open_filter(
        &mut self,
        tab_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.filter_modal.is_some() {
            self.filter_modal = None;
            cx.notify();
            return;
        }
        let Some(view) = self.table_views.get(tab_id).cloned() else {
            return;
        };
        let (saved, columns) = {
            let v = view.read(cx);
            (v.filters().clone(), v.loaded_columns().to_vec())
        };
        let db_type = self.session.read(cx).connection().db_type.clone();
        let modal = cx.new(|_| FilterModal::new(&saved, columns, db_type));
        let tab = tab_id.to_string();
        cx.subscribe_in(
            &modal,
            window,
            move |this, _, event: &FilterModalEvent, _, cx| {
                this.filter_modal = None;
                if let FilterModalEvent::Apply(group) = event {
                    this.apply_filter(&tab, group.clone(), cx);
                }
                cx.notify();
            },
        )
        .detach();
        self.filter_modal = Some((tab_id.to_string(), modal));
        cx.notify();
    }

    fn apply_filter(
        &mut self,
        tab_id: &str,
        group: dbplus_core::ops::filter::FilterGroup,
        cx: &mut Context<Self>,
    ) {
        let Some(view) = self.table_views.get(tab_id).cloned() else {
            return;
        };
        let table = view.read(cx).table().to_string();
        let empty = group.children.is_empty();
        view.update(cx, |v, cx| v.set_filters(group.clone(), cx));
        let (id, database) = self.filter_key(cx);
        let backend = cx.global::<crate::services::Services>().backend.clone();
        backend.spawn_detached({
            let backend = backend.clone();
            async move {
                let _ = backend
                    .call(move |s| async move {
                        if empty {
                            dbplus_core::ops::filter::delete_table_filters(&s, id, database, table)
                                .await
                        } else {
                            dbplus_core::ops::filter::save_table_filters(
                                &s, id, database, table, group,
                            )
                            .await
                        }
                    })
                    .await;
            }
        });
    }

    /// Restores the filter saved for this table when its tab opens.
    pub(super) fn load_saved_filters(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        let Some(view) = self.table_views.get(tab_id).cloned() else {
            return;
        };
        let table = view.read(cx).table().to_string();
        let (id, database) = self.filter_key(cx);
        let backend = cx.global::<crate::services::Services>().backend.clone();
        let task = backend.call(move |s| async move {
            dbplus_core::ops::filter::get_table_filters(&s, id, database, table).await
        });
        cx.spawn(async move |_, cx| {
            if let Ok(group) = task.await {
                if !group.children.is_empty() {
                    view.update(cx, |v, cx| v.set_filters(group, cx));
                }
            }
        })
        .detach();
    }
}
