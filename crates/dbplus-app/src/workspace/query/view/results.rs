//! The Results / Messages pane: result-set menus, copy and export, showing, hiding and resizing it.

use super::*;

impl QueryView {
    pub(super) fn rebuild_menus(&mut self, cx: &mut Context<Self>) {
        let handle = cx.entity().downgrade();
        for (menu, copy) in [(&self.copy_menu, true), (&self.export_menu, false)] {
            let verb = if copy { "Copy" } else { "Export" };
            let entries = [("CSV", Format::Csv), ("JSON", Format::Json)]
                .into_iter()
                .map(|(label, format)| {
                    let h = handle.clone();
                    Entry::Item(ItemSpec::new(
                        format!("{verb} as {label}"),
                        action(move |window, cx| {
                            let _ = h.update(cx, |this, cx| {
                                this.copy_or_export(copy, format, window, cx)
                            });
                        }),
                    ))
                })
                .collect();
            menu.update(cx, |m, cx| m.set_entries(entries, cx));
        }
    }

    fn copy_or_export(
        &mut self,
        copy: bool,
        format: Format,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(set) = self.current_set().cloned() else {
            return;
        };
        if copy {
            self.grid
                .update(cx, |g, cx| g.copy_all_or_checked(format, window, cx));
        } else {
            let checked = self.grid.read(cx).checked_rows();
            let indices = if checked.is_empty() {
                (0..set.rows.len()).collect()
            } else {
                checked
            };
            cx.emit(QueryViewEvent::Export(format, indices, set));
        }
    }
}

impl QueryView {
    pub fn toggle_results(&mut self, cx: &mut Context<Self>) {
        self.results_visible = !self.results_visible;
        let target = if self.results_visible { 1.0 } else { 0.0 };
        if cx.reduce_motion() {
            self.results_anim = crate::ui::transition::Transition::new(
                std::time::Duration::from_millis(200),
                crate::ui::easing::ease,
                target,
            );
        } else {
            self.results_anim
                .set_target(target, std::time::Instant::now());
        }
        cx.notify();
    }

    pub fn results_visible(&self) -> bool {
        self.results_visible
    }

    pub fn results_height(&self) -> f32 {
        self.results_height
    }

    /// The pane height drawn now, part way through the open/close transition.
    pub fn drawn_results_height(&self) -> f32 {
        let level = self.results_anim.level(std::time::Instant::now());
        COLLAPSED_HEIGHT + (self.results_height - COLLAPSED_HEIGHT) * level
    }

    pub(super) fn drag_to(&mut self, y: f32, cx: &mut Context<Self>) {
        if let Some(last) = self.resizing {
            self.results_height = (self.results_height - (y - last)).clamp(100.0, 800.0);
            self.resizing = Some(y);
            cx.notify();
        }
    }
}

impl QueryView {
    pub(super) fn results_panel(
        &mut self,
        t: &crate::theme::Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = *t;
        let accent = hsla(t.accent_primary);
        let visible = self.results_visible;
        if self.results_anim.is_animating(std::time::Instant::now()) {
            window.request_animation_frame();
        }
        let drawn_height = self.drawn_results_height();
        let output = self.output.clone();
        let sets = output.sets.clone();
        let view = self.view;
        let has_run = output.has_run();
        let selected = self.grid.read(cx).checked_rows().len();
        let current = self.current_set().cloned();

        let tab = |id: SharedString,
                   glyph: AppIcon,
                   label: String,
                   active: bool,
                   count: Option<String>,
                   dot: bool| {
            h_flex()
                .id(id)
                .flex_none()
                .items_center()
                .gap(r(6.0))
                .px(r(12.0))
                .text_size(r(12.8))
                .text_color(if active {
                    hsla(t.text_primary)
                } else {
                    hsla(t.text_secondary)
                })
                .when(active, |el| el.font_weight(FontWeight::SEMIBOLD))
                .border_b_2()
                .border_color(if active {
                    accent
                } else {
                    gpui_kit::transparent_black()
                })
                .cursor_pointer()
                .child(icon(
                    glyph,
                    14.0,
                    if active {
                        hsla(t.text_primary)
                    } else {
                        hsla(t.text_secondary)
                    },
                ))
                .child(label)
                .when_some(count, |el, c| {
                    el.child(
                        div()
                            .px(r(6.0))
                            .rounded_full()
                            .bg(hsla(t.bg_tertiary))
                            .text_size(r(10.88))
                            .text_color(hsla(t.text_secondary))
                            .child(c),
                    )
                })
                .when(dot, |el| {
                    el.child(div().size(r(7.0)).rounded_full().bg(hsla(t.error)))
                })
        };

        let mut tabs = h_flex().min_w_0().items_stretch().overflow_hidden();
        if sets.is_empty() && output.error.is_none() {
            tabs = tabs.child(tab(
                "tab-results".into(),
                AppIcon::RiTableLine,
                "Results".into(),
                view != View::Messages,
                None,
                false,
            ));
        } else {
            for (i, set) in sets.iter().enumerate() {
                let label = if sets.len() > 1 {
                    format!("Result {}", i + 1)
                } else {
                    "Results".into()
                };
                tabs = tabs.child(
                    tab(
                        SharedString::from(format!("tab-result-{i}")),
                        AppIcon::RiTableLine,
                        label,
                        view == View::Set(i),
                        Some(model::group(set.rows.len() as i64)),
                        false,
                    )
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.select_view(View::Set(i), cx)),
                    ),
                );
            }
        }
        tabs = tabs.child(
            tab(
                "tab-messages".into(),
                AppIcon::RiTerminalBoxLine,
                "Messages".into(),
                view == View::Messages,
                None,
                output.error.is_some(),
            )
            .on_click(cx.listener(|this, _, _, cx| this.select_view(View::Messages, cx))),
        );

        let meta: Option<AnyElement> = if output.loading {
            Some(
                h_flex()
                    .items_center()
                    .gap(r(6.0))
                    .child(crate::ui::spinner::spinner(
                        12.0,
                        None,
                        hsla(t.text_secondary),
                    ))
                    .child("Running…")
                    .into_any_element(),
            )
        } else if has_run {
            let mut text = String::new();
            if let Some(set) = &current {
                text.push_str(&model::plural(set.rows.len(), "row"));
                if output.duration_ms.is_some() {
                    text.push_str(" · ");
                }
            }
            if let Some(ms) = output.duration_ms {
                text.push_str(&format!("{} ms", model::group(ms as i64)));
            }
            Some(div().child(text).into_any_element())
        } else {
            None
        };

        let menu_button = |id: &'static str,
                           glyph: AppIcon,
                           label: &'static str,
                           menu: &Entity<MenuButton>,
                           disabled: bool| {
            let m = menu.clone();
            div()
                .relative()
                .child(
                    h_flex()
                        .id(id)
                        .h(r(24.0))
                        .px(r(8.0))
                        .items_center()
                        .gap(r(5.0))
                        .rounded(r(5.0))
                        .border_1()
                        .border_color(hsla(t.border_color))
                        .bg(hsla(t.bg_primary))
                        .text_size(r(12.16))
                        .text_color(hsla(t.text_primary))
                        .when(disabled, |el| el.opacity(0.5).cursor_not_allowed())
                        .when(!disabled, |el| el.cursor_pointer())
                        .child(icon(glyph, 14.0, hsla(t.text_primary)))
                        .child(label)
                        .when(selected > 0, |el| {
                            el.child(
                                div()
                                    .px(r(6.0))
                                    .rounded_full()
                                    .bg(hsla(t.bg_tertiary))
                                    .text_size(r(10.88))
                                    .text_color(hsla(t.text_secondary))
                                    .child(selected.to_string()),
                            )
                        })
                        .on_mouse_down(MouseButton::Left, {
                            let m = m.clone();
                            move |_, _, cx| {
                                if !disabled {
                                    m.update(cx, |m, _| m.press());
                                }
                            }
                        })
                        .on_click(move |_, window, cx| {
                            if !disabled {
                                m.update(cx, |m, cx| m.clicked(window, cx));
                            }
                        }),
                )
                .child(menu.clone())
        };
        let no_columns = current.as_ref().is_none_or(|s| s.columns.is_empty());

        let header = h_flex()
            .id("results-header")
            .flex_none()
            .h(r(COLLAPSED_HEIGHT))
            .pl(r(4.0))
            .pr(r(8.0))
            .gap(r(12.0))
            .items_stretch()
            .justify_between()
            .bg(hsla(t.bg_secondary))
            .when(visible, |el| {
                el.border_b_1().border_color(hsla(t.border_color))
            })
            .child(tabs)
            .child(
                h_flex()
                    .flex_none()
                    .items_center()
                    .gap(r(6.0))
                    .when_some(meta, |el, m| {
                        el.child(
                            div()
                                .mr(r(4.0))
                                .text_size(r(12.0))
                                .text_color(hsla(t.text_secondary))
                                .child(m),
                        )
                    })
                    .when(visible, |el| {
                        el.child(menu_button(
                            "copy-results",
                            AppIcon::RiFileCopyLine,
                            "Copy",
                            &self.copy_menu,
                            no_columns,
                        ))
                        .child(menu_button(
                            "export-results",
                            AppIcon::RiDownloadLine,
                            "Export",
                            &self.export_menu,
                            no_columns,
                        ))
                    })
                    .child(
                        div()
                            .id("toggle-results")
                            .size(r(26.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(r(5.0))
                            .cursor_pointer()
                            .hover(move |s| s.bg(hsla(t.bg_tertiary)))
                            .child(icon(
                                if visible {
                                    AppIcon::RiArrowDownSLine
                                } else {
                                    AppIcon::RiArrowUpSLine
                                },
                                16.0,
                                hsla(t.text_secondary),
                            ))
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_results(cx))),
                    ),
            );

        let body: AnyElement = if !visible {
            div().into_any_element()
        } else if view == View::Messages {
            let mut list = v_flex()
                .id("messages")
                .size_full()
                .px(r(14.0))
                .py(r(10.0))
                .gap(r(6.0))
                .overflow_y_scroll()
                .text_size(r(12.8));
            for message in model::messages(&output) {
                list = list.child(match message.severity {
                    Severity::Muted => div()
                        .text_color(hsla(t.text_muted))
                        .child(message.text)
                        .into_any_element(),
                    Severity::Ok => h_flex()
                        .items_start()
                        .gap(r(8.0))
                        .text_color(hsla(t.text_primary))
                        .child(icon(AppIcon::RiCheckboxCircleLine, 16.0, hsla(t.success)))
                        .child(message.text)
                        .into_any_element(),
                    Severity::Error => h_flex()
                        .items_start()
                        .gap(r(8.0))
                        .px(r(10.0))
                        .py(r(8.0))
                        .rounded(r(4.0))
                        .border_l_2()
                        .border_color(hsla(t.error))
                        .bg(hsla(t.error.with_alpha(0.08)))
                        .text_color(hsla(t.text_primary))
                        .child(icon(AppIcon::RiErrorWarningLine, 16.0, hsla(t.error)))
                        .child(div().flex_1().min_w_0().child(message.text))
                        .into_any_element(),
                });
            }
            list.into_any_element()
        } else if let Some(set) = &current {
            if set.columns.is_empty() {
                empty_state(
                    &t,
                    AppIcon::RiCheckboxCircleLine,
                    "Statement executed. It returned no rows.",
                    None,
                )
            } else {
                self.grid.clone().into_any_element()
            }
        } else if output.loading {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .child(crate::ui::spinner::spinner(
                    22.0,
                    None,
                    hsla(t.accent_primary),
                ))
                .into_any_element()
        } else {
            empty_state(
                &t,
                AppIcon::RiTableLine,
                "Run a query to see its results here.",
                Some(format!(
                    "{} {} runs the statement at the cursor",
                    KEYS.primary, KEYS.enter
                )),
            )
        };

        v_flex()
            .relative()
            .flex_none()
            .h(r(drawn_height))
            .when(visible, |el| el.min_h(r(MIN_HEIGHT)))
            .bg(hsla(t.bg_primary))
            .border_t_1()
            .border_color(hsla(t.border_color))
            .when(visible, |el| {
                el.child(
                    div()
                        .id("results-resize")
                        .absolute()
                        .top(px(-3.0))
                        .left_0()
                        .right_0()
                        .h(px(6.0))
                        .cursor(CursorStyle::ResizeUpDown)
                        .hover(move |s| s.bg(hsla(t.accent_primary.with_alpha(0.35))))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, event: &MouseDownEvent, _, _| {
                                this.resizing = Some(f32::from(event.position.y));
                            }),
                        ),
                )
            })
            .child(header)
            .child(div().flex_1().min_h_0().overflow_hidden().child(body))
    }
}

pub(super) fn empty_state(
    t: &crate::theme::Tokens,
    glyph: AppIcon,
    text: &str,
    hint: Option<String>,
) -> AnyElement {
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .gap(r(6.0))
        .text_color(hsla(t.text_secondary))
        .child(icon(glyph, 22.0, hsla(t.text_secondary)))
        .child(text.to_string())
        .when_some(hint, |el, h| {
            el.child(div().text_color(hsla(t.text_muted)).child(h))
        })
        .into_any_element()
}
