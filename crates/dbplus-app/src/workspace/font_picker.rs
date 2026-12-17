//! One font chooser in Preferences > Fonts (GPUI-only feature, tracker G-07): a search field and a
//! list of every installed font, each shown with a sample in that font. Choosing one saves it and
//! applies it to every window at once.

use std::rc::Rc;

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::settings::{update_settings, Settings};
use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::ui::fonts::{self, DEFAULT_CODE_FONT, DEFAULT_UI_FONT};
use crate::ui::icon_names::AppIcon;
use crate::ui::{icon, r};

const ROW_HEIGHT: f32 = 34.0;
const VISIBLE_ROWS: f32 = 7.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FontKind {
    Interface,
    Code,
}

impl FontKind {
    pub fn default_family(self) -> &'static str {
        match self {
            FontKind::Interface => DEFAULT_UI_FONT,
            FontKind::Code => DEFAULT_CODE_FONT,
        }
    }

    fn title(self) -> &'static str {
        match self {
            FontKind::Interface => "Interface font",
            FontKind::Code => "Code font",
        }
    }

    fn description(self) -> &'static str {
        match self {
            FontKind::Interface => "Menus, labels, tables and dialogs.",
            FontKind::Code => {
                "The SQL editor, cell editor, generated SQL and other code text. A monospaced font works best."
            }
        }
    }

    fn sample(self) -> &'static str {
        match self {
            FontKind::Interface => "Aa Bb 123",
            FontKind::Code => "SELECT 0Oo1lI;",
        }
    }

    fn preview(self) -> &'static str {
        match self {
            FontKind::Interface => "The quick brown fox jumps over the lazy dog. 0123456789",
            FontKind::Code => "SELECT id, name FROM users WHERE created_at >= '2026-01-01';",
        }
    }

    /// The stored choice; empty means the default.
    pub fn chosen(self, cx: &App) -> String {
        let prefs = Settings::get(cx);
        match self {
            FontKind::Interface => prefs.ui_font.clone(),
            FontKind::Code => prefs.code_font.clone(),
        }
    }
}

/// Fonts whose name contains `query` (case-insensitive), in their original order.
pub fn matching(all: &[SharedString], query: &str) -> Vec<SharedString> {
    let query = query.trim().to_lowercase();
    all.iter()
        .filter(|name| query.is_empty() || name.to_lowercase().contains(&query))
        .cloned()
        .collect()
}

pub struct FontPicker {
    kind: FontKind,
    search: Entity<InputState>,
    all: Rc<Vec<SharedString>>,
    shown: Vec<SharedString>,
    list: UniformListScrollHandle,
    _subscription: Subscription,
}

impl FontPicker {
    pub fn new(
        kind: FontKind,
        all: Rc<Vec<SharedString>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search fonts..."));
        let subscription = cx.subscribe(&search, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.filter(cx);
            }
        });
        let shown = all.as_ref().clone();
        Self {
            kind,
            search,
            all,
            shown,
            list: UniformListScrollHandle::new(),
            _subscription: subscription,
        }
    }

    pub fn shown(&self) -> &[SharedString] {
        &self.shown
    }

    pub fn set_search(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.search
            .update(cx, |search, cx| search.set_value(text, window, cx));
        self.filter(cx);
    }

    fn filter(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).value().to_string();
        self.shown = matching(&self.all, &query);
        self.list.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    /// Saves `family` (empty for the default) and applies it everywhere.
    pub fn choose(&mut self, family: &str, cx: &mut Context<Self>) {
        let kind = self.kind;
        update_settings(cx, |prefs| match kind {
            FontKind::Interface => prefs.set_ui_font(family),
            FontKind::Code => prefs.set_code_font(family),
        });
        cx.notify();
    }

    fn row(&self, index: usize, current: &str, cx: &mut Context<Self>) -> AnyElement {
        let t = *cx.global::<AppTheme>().tokens();
        let name = self.shown[index].clone();
        let selected = name.as_ref() == current;
        let is_default = name.as_ref() == self.kind.default_family();
        let family = name.clone();
        h_flex()
            .id(("font", index))
            .h(r(ROW_HEIGHT))
            .px(r(12.0))
            .gap(r(10.0))
            .items_center()
            .cursor_pointer()
            .when(selected, |el| el.bg(hsla(t.bg_tertiary)))
            .hover(move |s| s.bg(hsla(t.bg_tertiary)))
            .child(div().w(r(16.0)).flex_none().when(selected, |el| {
                el.child(icon(AppIcon::RiCheckLine, 16.0, hsla(t.accent_primary)))
            }))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_color(hsla(t.text_primary))
                    .child(if is_default {
                        format!("{name} (default)")
                    } else {
                        name.to_string()
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .font_family(name.clone())
                    .text_color(hsla(t.text_secondary))
                    .child(self.kind.sample()),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                let choice = if family.as_ref() == this.kind.default_family() {
                    ""
                } else {
                    family.as_ref()
                };
                this.choose(choice, cx);
            }))
            .into_any_element()
    }
}

impl Render for FontPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let kind = self.kind;
        let chosen = kind.chosen(cx);
        // What is actually drawn: a chosen font that is no longer installed shows the default.
        let current = fonts::effective(&chosen, kind.default_family(), &self.all);
        let missing = !chosen.is_empty() && current.as_ref() != chosen;
        let rows = self.shown.len();

        let list: AnyElement = if rows == 0 {
            div()
                .p(r(16.0))
                .text_color(hsla(t.text_muted))
                .child("No fonts match your search.")
                .into_any_element()
        } else {
            let current = current.clone();
            uniform_list(
                SharedString::from(format!("fonts-{kind:?}")),
                rows,
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    range
                        .map(|index| this.row(index, &current, cx))
                        .collect::<Vec<_>>()
                }),
            )
            .h(r(ROW_HEIGHT * VISIBLE_ROWS))
            .track_scroll(&self.list)
            .into_any_element()
        };

        v_flex()
            .gap(r(10.0))
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap(r(12.0))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(r(17.6))
                            .font_weight(FontWeight::MEDIUM)
                            .child(kind.title()),
                    )
                    .when(!chosen.is_empty(), |el| {
                        el.child(
                            h_flex()
                                .id(SharedString::from(format!("font-reset-{kind:?}")))
                                .flex_none()
                                .items_center()
                                .gap(r(6.0))
                                .px(r(10.0))
                                .py(r(4.0))
                                .rounded(r(6.0))
                                .border_1()
                                .border_color(hsla(t.border_color))
                                .bg(hsla(t.bg_tertiary))
                                .cursor_pointer()
                                .child(icon(AppIcon::RiArrowGoBackLine, 14.0, hsla(t.text_primary)))
                                .child(format!("Use {}", kind.default_family()))
                                .on_click(cx.listener(|this, _, _, cx| this.choose("", cx))),
                        )
                    }),
            )
            .child(
                div()
                    .text_color(hsla(t.text_secondary))
                    .child(kind.description()),
            )
            .when(missing, |el| {
                el.child(div().text_color(hsla(t.error)).child(format!(
                    "\u{201c}{chosen}\u{201d} is not installed on this computer, so {} is used.",
                    kind.default_family()
                )))
            })
            .child(
                v_flex()
                    .rounded(r(6.0))
                    .border_1()
                    .border_color(hsla(t.border_color))
                    .bg(hsla(t.bg_secondary))
                    .overflow_hidden()
                    .child(
                        h_flex()
                            .gap(r(6.0))
                            .px(r(10.0))
                            .py(r(6.0))
                            .border_b_1()
                            .border_color(hsla(t.border_color))
                            .bg(hsla(t.input_bg))
                            .items_center()
                            .child(icon(AppIcon::IoSearchOutline, 14.0, hsla(t.text_muted)))
                            .child(
                                div().flex_1().child(
                                    Input::new(&self.search).appearance(false).bordered(false),
                                ),
                            ),
                    )
                    .child(list),
            )
            .child(
                div()
                    .px(r(12.0))
                    .py(r(10.0))
                    .rounded(r(6.0))
                    .bg(hsla(t.bg_tertiary))
                    .font_family(current)
                    .text_color(hsla(t.text_primary))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(kind.preview()),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::matching;
    use gpui_kit::SharedString;

    #[test]
    fn search_is_case_insensitive_and_keeps_order() {
        let all: Vec<SharedString> = vec![
            "DejaVu Sans Mono".into(),
            "Inter".into(),
            "JetBrains Mono".into(),
        ];
        assert_eq!(
            matching(&all, "  MONO "),
            vec![all[0].clone(), all[2].clone()]
        );
        assert_eq!(matching(&all, "").len(), 3);
        assert!(matching(&all, "zzz").is_empty());
    }
}
