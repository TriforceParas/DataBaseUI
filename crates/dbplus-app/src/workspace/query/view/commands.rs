//! Editor commands: the F1 palette, multi-cursor occurrences, line edits, snippets, formatting,
//! and Tab accepting a completion.

use super::*;

/// Monaco accepts the selected suggestion with Tab as well as Enter; the editor widget only
/// knows Enter and would indent instead. While this editor has focus and its suggestion list is
/// open, a plain Tab is turned into the list's Enter before the indent binding sees it.
pub(super) fn accept_completion_on_tab(
    editor: &Entity<EditorState>,
    view: WeakEntity<QueryView>,
    snippet: Snippet,
    cx: &mut App,
) -> Subscription {
    let editor = editor.downgrade();
    cx.intercept_keystrokes(move |event, window, cx| {
        let key = &event.keystroke;
        let Some(editor) = editor.upgrade() else {
            return;
        };
        if !editor.read(cx).focus_handle(cx).is_focused(window) {
            return;
        }
        let menu_open = editor.read(cx).completion_menu_state().open;
        // ED-08: Escape leaves the snippet; Tab / Shift+Tab move between its stops.
        if key.key == "escape" && !menu_open {
            snippet.borrow_mut().take();
            let _ = view.update(cx, |this, cx| this.mark_snippet(cx));
            return;
        }
        if key.key != "tab" {
            return;
        }
        let shift_only = key.modifiers.shift
            && !(key.modifiers.control || key.modifiers.alt || key.modifiers.platform);
        if !menu_open && snippet.borrow().is_some() && (shift_only || !key.modifiers.modified()) {
            let _ = view.update(cx, |this, cx| this.step_snippet(!shift_only, cx));
            cx.stop_propagation();
            return;
        }
        if key.modifiers.modified() || !menu_open {
            return;
        }
        let accepted = editor.update(cx, |state, cx| {
            state.route_overlay_action(
                Box::new(gpui_kit::component::input::Enter {
                    secondary: false,
                    shift: false,
                }),
                window,
                cx,
            )
        });
        if accepted {
            cx.stop_propagation();
        }
    })
}

impl QueryView {
    /// ED-14: opens the command palette over the editor (F1).
    pub fn show_command_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use gpui_kit::component::input as ed;
        let focus = self.editor.read(cx).focus_handle(cx);
        let primary = crate::ui::keys::KEYS.chord(crate::ui::keys::KEYS.enter);
        // (label, action, label when the action has no key binding of its own)
        // Not exported by the editor component; built from their registered names.
        let named = |name: &str, cx: &App| {
            cx.build_action(name, None)
                .unwrap_or_else(|_| Box::new(gpui_kit::NoAction))
        };
        let mut entries: Vec<(&'static str, Box<dyn Action>, Option<String>)> = vec![
            ("Run Statement", Box::new(RunStatement), Some(primary)),
            ("Run All Statements", Box::new(RunAll), None),
            ("Save Query", Box::new(SaveQuery), None),
            ("Format Document", Box::new(FormatSql), None),
            ("Toggle Line Comment", Box::new(ToggleLineComment), None),
            (
                "Add Selection To Next Find Match",
                Box::new(AddNextOccurrence),
                None,
            ),
            (
                "Select All Occurrences of Find Match",
                Box::new(SelectAllOccurrences),
                None,
            ),
            ("Move Line Up", Box::new(MoveLinesUp), None),
            ("Move Line Down", Box::new(MoveLinesDown), None),
            ("Copy Line Up", Box::new(CopyLinesUp), None),
            ("Copy Line Down", Box::new(CopyLinesDown), None),
            ("Delete Line", Box::new(DeleteLines), None),
            ("Add Cursor Above", named("input::AddCursorAbove", cx), None),
            ("Add Cursor Below", named("input::AddCursorBelow", cx), None),
            ("Find", Box::new(ed::Search), None),
            ("Replace", Box::new(ed::Replace), None),
            ("Trigger Suggest", Box::new(ed::ShowCompletions), None),
            ("Select All", Box::new(ed::SelectAll), None),
            ("Undo", Box::new(ed::Undo), None),
            ("Redo", Box::new(ed::Redo), None),
        ];
        entries.retain(|(_, action, _)| !action.as_any().is::<gpui_kit::NoAction>());
        let commands = entries
            .into_iter()
            .map(
                |(label, action, fallback)| crate::workspace::query::palette::Command {
                    label,
                    keys: window
                        .highest_precedence_binding_for_action_in(action.as_ref(), &focus)
                        .map(|b| crate::workspace::query::palette::key_label(&b))
                        .or(fallback),
                    action,
                },
            )
            .collect();
        let palette = cx
            .new(|cx| crate::workspace::query::palette::CommandPalette::new(commands, window, cx));
        let subscription = cx.subscribe_in(
            &palette,
            window,
            |this, _, event: &crate::workspace::query::palette::PaletteEvent, window, cx| {
                this.palette = None;
                this.focus_editor(window, cx);
                if let crate::workspace::query::palette::PaletteEvent::Run(action) = event {
                    window.dispatch_action(action.boxed_clone(), cx);
                }
                cx.notify();
            },
        );
        self.palette = Some((palette, subscription));
        cx.notify();
    }

    /// The caret layer's state (ED-17).
    pub fn caret(&self) -> std::cell::Ref<'_, crate::workspace::query::caret::CaretState> {
        self.caret.borrow()
    }

    /// The open command palette, if any.
    pub fn command_palette(
        &self,
    ) -> Option<&Entity<crate::workspace::query::palette::CommandPalette>> {
        self.palette.as_ref().map(|(p, _)| p)
    }

    /// Ctrl+D: selects the word at the caret, then adds its next occurrence.
    pub fn add_next_occurrence(&mut self, cx: &mut Context<Self>) {
        let (text, current) = {
            let state = self.editor.read(cx);
            let current: Vec<_> = state.selections().into_iter().map(|(r, _)| r).collect();
            (state.value().to_string(), current)
        };
        // Keep the order Ctrl+D added them in while the editor still has exactly those.
        let (order, words) = {
            let (order, words) = &self.occurrences;
            let mut a = order.clone();
            let mut b = current.clone();
            a.sort_by_key(|r| r.start);
            b.sort_by_key(|r| r.start);
            if a == b && !a.is_empty() {
                (order.clone(), *words)
            } else {
                (current[..1].to_vec(), false)
            }
        };
        if let Some((next, words)) =
            crate::workspace::query::editing::add_next_occurrence(&text, &order, words)
        {
            self.apply_selections(&next, cx);
            self.occurrences = (next, words);
        }
    }

    /// Ctrl+Shift+L: selects every occurrence of the selection or of the word at the caret.
    pub fn select_all_occurrences(&mut self, cx: &mut Context<Self>) {
        let (text, active) = {
            let state = self.editor.read(cx);
            (state.value().to_string(), state.selected_range())
        };
        if let Some(all) = crate::workspace::query::editing::all_occurrences(&text, &active) {
            self.apply_selections(&all, cx);
        }
    }

    /// Sets the selections with the newest one active (the editor scrolls to the active one).
    fn apply_selections(&mut self, ranges: &[std::ops::Range<usize>], cx: &mut Context<Self>) {
        let mut ordered: Vec<_> = ranges.iter().cloned().map(|r| (r, false)).collect();
        if let Some(newest) = ordered.pop() {
            ordered.insert(0, newest);
        }
        self.editor
            .update(cx, |e, cx| e.set_selections(ordered, cx));
    }

    /// Runs a whole-line command over the current selections as one undoable change.
    pub(super) fn line_edit(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        command: impl FnOnce(
            &str,
            &[std::ops::Range<usize>],
        ) -> Option<crate::workspace::query::editing::Edit>,
    ) {
        let (text, selections) = {
            let state = self.editor.read(cx);
            let selections: Vec<_> = state.selections().into_iter().map(|(r, _)| r).collect();
            (state.value().to_string(), selections)
        };
        let Some(edit) = command(&text, &selections) else {
            return;
        };
        self.editor.update(cx, |e, cx| {
            e.set_selected_range(edit.range.clone(), cx);
            e.replace(edit.text.clone(), window, cx);
            e.set_selections(
                edit.selections.into_iter().map(|r| (r, false)).collect(),
                cx,
            );
        });
    }

    /// ED-08: starts a snippet's tab stops when an offered snippet was just inserted, and keeps a
    /// running one in step with the edits made in its placeholders.
    pub(super) fn snippet_edits(
        &mut self,
        event: &gpui_kit::component::input::InputEditsEvent,
        cx: &mut Context<Self>,
    ) {
        let edits = event.edits();
        let running = self.snippet.borrow().is_some();
        if running {
            let mut session = self.snippet.borrow_mut();
            let alive = edits.iter().all(|(e, _)| {
                session
                    .as_mut()
                    .is_some_and(|s| s.edited(e.start_byte, e.old_end_byte, e.new_end_byte))
            });
            if !alive {
                session.take();
            }
        } else if let [(edit, after)] = edits {
            if edit.new_end_byte > after.len() || edit.start_byte > edit.new_end_byte {
                return;
            }
            let inserted = after.slice(edit.start_byte..edit.new_end_byte).to_string();
            let found = self.offered_snippets.borrow().iter().find_map(|raw| {
                let parsed = dbplus_core::features::completion::parse_snippet(raw);
                (!parsed.stops.is_empty() && parsed.text == inserted).then_some(parsed)
            });
            if let Some(parsed) = found {
                self.offered_snippets.borrow_mut().clear();
                match crate::workspace::query::snippet::SnippetSession::start(
                    &parsed,
                    edit.start_byte,
                ) {
                    Ok(session) => {
                        *self.snippet.borrow_mut() = Some(session);
                        self.select_snippet_stop(cx);
                    }
                    Err(caret) => self.editor.update(cx, |e, cx| {
                        e.set_selected_range(caret..caret, cx);
                    }),
                }
            }
        }
        self.mark_snippet(cx);
    }

    /// Moves to the next (or previous) tab stop; the final stop ends the snippet.
    fn step_snippet(&mut self, forward: bool, cx: &mut Context<Self>) {
        if let Some(session) = self.snippet.borrow_mut().as_mut() {
            if forward {
                session.next();
            } else {
                session.prev();
            }
        }
        self.select_snippet_stop(cx);
        self.mark_snippet(cx);
    }

    fn select_snippet_stop(&mut self, cx: &mut Context<Self>) {
        let Some((ranges, finished)) = self
            .snippet
            .borrow()
            .as_ref()
            .map(|s| (s.selections().to_vec(), s.finished()))
        else {
            return;
        };
        if finished {
            self.snippet.borrow_mut().take();
        }
        self.editor.update(cx, |e, cx| {
            e.set_selections(ranges.into_iter().map(|r| (r, false)).collect(), cx);
        });
    }

    /// Placeholders still ahead get Monaco's `editor.snippetTabstopHighlightBackground` tint.
    pub(super) fn mark_snippet(&mut self, cx: &mut Context<Self>) {
        let accent = cx.global::<AppTheme>().tokens().accent_primary;
        let marks = self
            .snippet
            .borrow()
            .as_ref()
            .map(|s| {
                s.pending()
                    .filter(|r| !r.is_empty())
                    .map(|r| {
                        RangeDecoration::new(r.clone())
                            .with_style(RangeDecorationStyle::Fill)
                            .with_color(hsla(accent.with_alpha(0.2)))
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.snippet_marks.set(marks, cx);
    }
}

impl QueryView {
    pub fn format_sql(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text(cx);
        if text.trim().is_empty() {
            return;
        }
        let formatted = dbplus_core::services::sql_format::format_sql(&text, 4);
        if formatted != text {
            self.set_text(formatted, window, cx);
        }
    }
}
