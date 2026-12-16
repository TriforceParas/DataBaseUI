//! The toolbar's menus (page size, auto refresh, export) and their trigger buttons.

use super::*;

impl TableView {
    pub(super) fn rebuild_menus(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let row_limit = self.session.read(cx).connection().query_row_limit.max(1) as i64;
        let all_size = row_limit;
        let handle = cx.entity().downgrade();
        let mut entries = Vec::new();
        for size in PAGE_SIZES.into_iter().map(Some).chain([None]) {
            let value = size.unwrap_or(all_size);
            let unavailable = size.is_some() && value > row_limit;
            let label = match size {
                Some(s) => group(s),
                None => format!("All (max {})", group(all_size)),
            };
            let h = handle.clone();
            let mut spec = ItemSpec::new(
                label,
                action(move |_, cx| {
                    let _ = h.update(cx, |this, cx| this.set_page_size(value, cx));
                }),
            )
            .selected(self.page_size == value)
            .disabled(unavailable);
            if unavailable {
                spec = spec.title("Exceeds this connection’s row budget");
            }
            entries.push(Entry::Item(spec));
        }
        self.page_menu
            .update(cx, |m, cx| m.set_entries(entries, cx));
        let entries = [("As CSV", Format::Csv), ("As JSON", Format::Json)]
            .into_iter()
            .map(|(label, format)| {
                let h = handle.clone();
                Entry::Item(ItemSpec::new(
                    label,
                    action(move |window, cx| {
                        let _ = h.update(cx, |this, cx| {
                            this.grid
                                .update(cx, |g, cx| g.copy_rows(format, window, cx));
                        });
                    }),
                ))
            })
            .collect();
        self.copy_menu
            .update(cx, |m, cx| m.set_entries(entries, cx));
        self.rebuild_poll_menu(cx);
        self.rebuild_export_menu(cx);
    }

    pub(super) fn rebuild_poll_menu(&mut self, cx: &mut Context<Self>) {
        let handle = cx.entity().downgrade();
        let mut entries = vec![Entry::Section("Auto refresh".into())];
        for choice in std::iter::once(None).chain(POLL_CHOICES.into_iter().map(Some)) {
            let h = handle.clone();
            let label = match choice {
                None => "Off".to_string(),
                Some(seconds) => format!("Every {}", table_settings::poll_label(seconds)),
            };
            entries.push(Entry::Item(
                ItemSpec::new(
                    label,
                    action(move |_, cx| {
                        let _ = h.update(cx, |this, cx| this.set_poll(choice, cx));
                    }),
                )
                .selected(self.poll == choice),
            ));
        }
        self.poll_menu
            .update(cx, |m, cx| m.set_entries(entries, cx));
    }

    /// Whole-table formats, plus the checked rows when there are any.
    pub(super) fn rebuild_export_menu(&mut self, cx: &mut Context<Self>) {
        let handle = cx.entity().downgrade();
        let checked = self.grid.read(cx).checked_rows().len();
        let formats = [
            ("CSV", ExportFormat::Csv),
            ("JSON", ExportFormat::Json),
            ("SQL (INSERT statements)", ExportFormat::Sql),
        ];
        let mut entries = vec![Entry::Section("Whole table".into())];
        for (label, format) in formats {
            let h = handle.clone();
            entries.push(Entry::Item(
                ItemSpec::new(
                    label,
                    action(move |_, cx| {
                        let _ = h.update(cx, |this, cx| this.export_table(format, cx));
                    }),
                )
                .icon(format.icon()),
            ));
        }
        if checked > 0 {
            entries.push(Entry::Separator);
            entries.push(Entry::Section(format!("Selected rows ({checked})")));
            for (label, format) in formats {
                let h = handle.clone();
                entries.push(Entry::Item(
                    ItemSpec::new(
                        label,
                        action(move |_, cx| {
                            let _ = h.update(cx, |this, cx| this.export_selected(format, cx));
                        }),
                    )
                    .icon(format.icon()),
                ));
            }
        }
        self.export_menu
            .update(cx, |m, cx| m.set_entries(entries, cx));
    }
}

/// "5s", "1m": the interval on the Refresh chevron.
pub(super) fn short_poll_label(seconds: u64) -> String {
    if seconds >= 60 && seconds.is_multiple_of(60) {
        format!("{}m", seconds / 60)
    } else {
        format!("{seconds}s")
    }
}

impl TableView {
    /// A toolbar button that opens `menu` below it.
    pub(super) fn menu_button(
        &self,
        id: &'static str,
        glyph: AppIcon,
        label: &'static str,
        menu: &Entity<MenuButton>,
        t: &crate::theme::Tokens,
    ) -> impl IntoElement {
        let m = menu.clone();
        div()
            .relative()
            .child(
                text_button(t, id)
                    .child(icon(glyph, 14.0, hsla(t.text_primary)))
                    .child(label)
                    .child(icon(AppIcon::RiArrowDownSLine, 12.0, hsla(t.text_primary)))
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
    }

    /// Refresh, joined to a chevron that opens the auto-refresh menu. While auto refresh is on
    /// the chevron shows the interval in the accent colour.
    pub(super) fn refresh_split_button(
        &self,
        angle: f32,
        t: &crate::theme::Tokens,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = *t;
        let accent = hsla(t.accent_primary);
        let m = self.poll_menu.clone();
        let polling = self.poll;
        div()
            .relative()
            .child(
                h_flex()
                    .child(
                        text_button(&t, "reload")
                            .rounded_r(px(0.0))
                            .child(
                                svg()
                                    .path(AppIcon::LuRefreshCcw.path())
                                    .size(r(14.0))
                                    .flex_none()
                                    .text_color(hsla(t.text_primary))
                                    .with_transformation(Transformation::rotate(radians(angle))),
                            )
                            .child("Refresh")
                            .on_click(cx.listener(|this, _, _, cx| this.reload(cx))),
                    )
                    .child(
                        text_button(&t, "poll")
                            .ml(px(-1.0))
                            .px(r(6.0))
                            .gap(r(4.0))
                            .rounded_l(px(0.0))
                            .tooltip(crate::ui::buttons::tip("Auto refresh"))
                            .when_some(polling, |el, seconds| {
                                el.text_color(accent)
                                    .border_color(accent)
                                    .bg(hsla(t.accent_primary.mix(8.0, t.bg_primary)))
                                    .child(short_poll_label(seconds))
                            })
                            .child(icon(
                                AppIcon::RiArrowDownSLine,
                                12.0,
                                if polling.is_some() {
                                    accent
                                } else {
                                    hsla(t.text_primary)
                                },
                            ))
                            .on_mouse_down(MouseButton::Left, {
                                let m = m.clone();
                                move |_, _, cx| m.update(cx, |m, _| m.press())
                            })
                            .on_click({
                                let m = m.clone();
                                move |_, window, cx| m.update(cx, |m, cx| m.clicked(window, cx))
                            }),
                    ),
            )
            .child(m)
    }

    pub(super) fn menu_button_text(
        &self,
        id: &'static str,
        label: String,
        menu: &Entity<MenuButton>,
        t: &crate::theme::Tokens,
    ) -> impl IntoElement {
        let m = menu.clone();
        div()
            .relative()
            .child(
                text_button(t, id)
                    .child(label)
                    .child(icon(AppIcon::RiArrowDownSLine, 12.0, hsla(t.text_primary)))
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
    }
}
