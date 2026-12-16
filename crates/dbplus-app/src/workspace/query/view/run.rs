//! Running SQL: the statement at the caret, all statements, relaxed limits, and showing the result.

use super::*;

impl QueryView {
    /// Ctrl+Enter: the selection, or the statement at the caret.
    pub fn run_current(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (text, caret, range) = {
            let state = self.editor.read(cx);
            (
                state.value().to_string(),
                state.cursor(),
                state.selected_range(),
            )
        };
        let engine = self.engine(cx);
        if let Some(query) = model::statement_to_run(&text, caret, (range.start, range.end), engine)
        {
            self.run(query, None, window, cx);
        }
    }

    /// Ctrl+Shift+Enter: every statement in the editor.
    pub fn run_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text(cx);
        if !text.trim().is_empty() {
            self.run(text, None, window, cx);
        }
    }

    pub fn run_relaxed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.text(cx);
        if !text.trim().is_empty() {
            self.run(text, Some(RELAX_CONFIRMATION.into()), window, cx);
        }
    }

    pub fn run(
        &mut self,
        query: String,
        budget_override: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if query.trim().is_empty() || self.output.loading {
            return;
        }
        let Some(session_id) = self.session.read(cx).session_id().cloned() else {
            return;
        };
        self.output = Output {
            loading: true,
            ..Output::default()
        };
        self.sequence += 1;
        let sequence = self.sequence;
        let started = Instant::now();
        let backend = cx.global::<Services>().backend.clone();
        let first = {
            let (id, q, b) = (session_id.clone(), query.clone(), budget_override.clone());
            backend.call(move |s| async move {
                dbplus_core::ops::db_ops::execute_query(&s, id, q, b, None).await
            })
        };
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let mut result = first.await;
            if let Err(error) = &result {
                if let Some((phrase, reason)) = model::parse_safety_confirmation(error.message()) {
                    let ask = this.update_in(cx, |_, window, cx| {
                        dialogs::typed_confirm(
                            window,
                            cx,
                            DialogOptions::new("Confirm risky query", reason)
                                .confirm_label("Run query")
                                .danger(),
                            phrase.clone(),
                        )
                    });
                    let confirmed = match ask {
                        Ok(ask) => ask.await,
                        Err(_) => return,
                    };
                    result = if confirmed {
                        let (id, q, b, p) = (
                            session_id.clone(),
                            query.clone(),
                            budget_override.clone(),
                            phrase,
                        );
                        backend
                            .call(move |s| async move {
                                dbplus_core::ops::db_ops::execute_query(&s, id, q, b, Some(p)).await
                            })
                            .await
                    } else {
                        Err(dbplus_core::CoreError::cancelled(
                            "Risky query cancelled because the confirmation phrase did not match.",
                        ))
                    };
                }
            }
            let duration = started.elapsed().as_millis() as u64;
            let _ = this.update(cx, |this, cx| {
                if this.sequence != sequence {
                    return;
                }
                let rows = result
                    .as_ref()
                    .ok()
                    .and_then(|sets| sets.last())
                    .map_or(0, |set| set.rows.len());
                let error = result.as_ref().err().map(ToString::to_string);
                this.output = match result {
                    Ok(sets) => Output {
                        loading: false,
                        sets,
                        error: None,
                        duration_ms: Some(duration),
                    },
                    Err(error) => Output {
                        loading: false,
                        sets: Vec::new(),
                        error: Some(error.into_message()),
                        duration_ms: Some(duration),
                    },
                };
                this.show_run(cx);
                cx.emit(QueryViewEvent::Logged {
                    query,
                    ok: error.is_none(),
                    error,
                    rows,
                });
                cx.notify();
            });
        })
        .detach();
    }

    fn show_run(&mut self, cx: &mut Context<Self>) {
        self.view = model::view_after_run(&self.output);
        self.load_grid(cx);
        self.rebuild_menus(cx);
    }

    fn load_grid(&mut self, cx: &mut Context<Self>) {
        let set = match self.view {
            View::Set(i) => self.output.sets.get(i).cloned(),
            View::Messages => None,
        };
        let (columns, rows) = set.map_or((Vec::new(), Vec::new()), |s| (s.columns, s.rows));
        self.grid
            .update(cx, |g, cx| g.set_data(columns, rows, &[], &[], false, cx));
    }

    pub fn select_view(&mut self, view: View, cx: &mut Context<Self>) {
        self.view = view;
        self.load_grid(cx);
        self.rebuild_menus(cx);
        cx.notify();
    }

    pub(super) fn current_set(&self) -> Option<&QueryResult> {
        match self.view {
            View::Set(i) => self.output.sets.get(i),
            View::Messages => None,
        }
    }
}
