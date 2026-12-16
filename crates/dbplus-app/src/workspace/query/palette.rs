//! ED-14: the editor's command palette (Monaco's F1 quick pick): a filter field over the editor
//! commands, each with its key binding; Up/Down move, Enter runs, Escape or a click away closes.

use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::gpui_theme::{hsla, AppTheme};
use crate::ui::r;

/// Monaco's quick input: 600 px wide, 22 px rows, at most this many rows before it scrolls.
const WIDTH: f32 = 600.0;
const ROW_HEIGHT: f32 = 22.0;
const VISIBLE_ROWS: usize = 12;

/// One command: its label and the action it dispatches to the editor.
pub struct Command {
    pub label: &'static str,
    pub action: Box<dyn Action>,
    /// The key binding as shown, resolved when the palette opens.
    pub keys: Option<String>,
}

pub enum PaletteEvent {
    /// Run this command (the palette is done).
    Run(Box<dyn Action>),
    Dismiss,
}

impl EventEmitter<PaletteEvent> for CommandPalette {}

pub struct CommandPalette {
    commands: Vec<Command>,
    filter: Entity<InputState>,
    shown: Vec<usize>,
    selected: usize,
    list: UniformListScrollHandle,
    _subscription: Subscription,
}

/// Whether `query` matches `label` (ignoring case and spaces), and how well, best first:
/// 0 the label starts with it, 1 it is made of word prefixes in order (`tlc`, `toglin` for
/// "Toggle Line Comment"), 2 it appears in one piece, 3 its letters appear in order.
pub fn matches(label: &str, query: &str) -> Option<u8> {
    let label = label.to_lowercase();
    let query: String = query
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let compact: String = label.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.starts_with(&query) {
        return Some(0);
    }
    let words: Vec<&str> = label.split_whitespace().collect();
    if word_prefixes(&words, &query) {
        return Some(1);
    }
    if label.contains(&query) {
        return Some(2);
    }
    let mut rest = label.chars();
    query.chars().all(|q| rest.any(|c| c == q)).then_some(3)
}

/// Whether `query` splits into non-empty prefixes of some of `words`, in order.
fn word_prefixes(words: &[&str], query: &str) -> bool {
    if query.is_empty() {
        return true;
    }
    words.iter().enumerate().any(|(i, word)| {
        (1..=word.len().min(query.len()))
            .filter(|n| query.is_char_boundary(*n) && word.is_char_boundary(*n))
            .any(|n| word[..n] == query[..n] && word_prefixes(&words[i + 1..], &query[n..]))
    })
}

/// Shows a keystroke the way Monaco does: `Ctrl+Shift+L`, `Alt+UpArrow`, `F1`; `⇧⌘L` on macOS.
pub fn key_label(binding: &KeyBinding) -> String {
    binding
        .keystrokes()
        .iter()
        .map(|k| {
            let m = k.modifiers();
            let key = match k.key() {
                "up" => "UpArrow".to_string(),
                "down" => "DownArrow".to_string(),
                "left" => "LeftArrow".to_string(),
                "right" => "RightArrow".to_string(),
                "enter" => "Enter".to_string(),
                "space" => "Space".to_string(),
                "escape" => "Escape".to_string(),
                other if other.len() == 1 => other.to_uppercase(),
                other => {
                    let mut c = other.chars();
                    c.next()
                        .map(|f| f.to_uppercase().chain(c).collect())
                        .unwrap_or_default()
                }
            };
            if cfg!(target_os = "macos") {
                let mut s = String::new();
                if m.control {
                    s.push('⌃');
                }
                if m.alt {
                    s.push('⌥');
                }
                if m.shift {
                    s.push('⇧');
                }
                if m.platform {
                    s.push('⌘');
                }
                s + &key
            } else {
                let mut parts: Vec<&str> = Vec::new();
                if m.control {
                    parts.push("Ctrl");
                }
                if m.shift {
                    parts.push("Shift");
                }
                if m.alt {
                    parts.push("Alt");
                }
                if m.platform {
                    parts.push("Super");
                }
                parts.push(&key);
                parts.join("+")
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

impl CommandPalette {
    pub fn new(mut commands: Vec<Command>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        commands.sort_by_key(|c| c.label);
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Type a command"));
        let subscription = cx.subscribe(&filter, |this, _, event: &InputEvent, cx| match event {
            InputEvent::Change => this.refilter(cx),
            InputEvent::PressEnter { .. } => this.run_selected(cx),
            _ => {}
        });
        filter.update(cx, |f, cx| f.focus(window, cx));
        let mut palette = Self {
            shown: (0..commands.len()).collect(),
            commands,
            filter,
            selected: 0,
            list: UniformListScrollHandle::new(),
            _subscription: subscription,
        };
        palette.refilter(cx);
        palette
    }

    /// The labels shown, in order (for tests).
    pub fn shown(&self) -> Vec<&'static str> {
        self.shown.iter().map(|i| self.commands[*i].label).collect()
    }

    pub fn selected(&self) -> usize {
        self.selected
    }

    fn refilter(&mut self, cx: &mut Context<Self>) {
        let query = self.filter.read(cx).value().to_string();
        let mut shown: Vec<(u8, usize)> = self
            .commands
            .iter()
            .enumerate()
            .filter_map(|(i, c)| matches(c.label, &query).map(|at| (at, i)))
            .collect();
        // Better matches first, each kind in list order.
        shown.sort_unstable();
        self.shown = shown.into_iter().map(|(_, i)| i).collect();
        self.selected = 0;
        self.list.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    pub fn move_selection(&mut self, down: bool, cx: &mut Context<Self>) {
        let n = self.shown.len();
        if n == 0 {
            return;
        }
        // Monaco's list wraps at both ends.
        self.selected = if down {
            (self.selected + 1) % n
        } else {
            (self.selected + n - 1) % n
        };
        self.list
            .scroll_to_item(self.selected, ScrollStrategy::Nearest);
        cx.notify();
    }

    pub fn run_selected(&mut self, cx: &mut Context<Self>) {
        if let Some(i) = self.shown.get(self.selected) {
            cx.emit(PaletteEvent::Run(self.commands[*i].action.boxed_clone()));
        }
    }

    fn row(&self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let t = *cx.global::<AppTheme>().tokens();
        let command = &self.commands[self.shown[index]];
        let selected = index == self.selected;
        h_flex()
            .id(("palette-row", index))
            .h(r(ROW_HEIGHT))
            .px(r(11.0))
            .items_center()
            .justify_between()
            .gap(r(12.0))
            .cursor_pointer()
            .when(selected, |el| {
                // `quickInputList.focusBackground` follows the suggest widget's selection tint.
                el.bg(hsla(t.accent_primary.with_alpha(0x30 as f32 / 255.0)))
            })
            .text_color(hsla(t.text_primary))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(command.label),
            )
            .when_some(command.keys.clone(), |el, keys| {
                el.child(
                    div()
                        .flex_none()
                        .px(r(4.0))
                        .rounded(r(3.0))
                        .border_1()
                        .border_color(hsla(t.border_color))
                        .bg(hsla(t.bg_tertiary))
                        .text_size(r(11.0))
                        .text_color(hsla(t.text_secondary))
                        .child(keys),
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.selected = index;
                this.run_selected(cx);
            }))
            .into_any_element()
    }
}

impl Render for CommandPalette {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = *cx.global::<AppTheme>().tokens();
        let rows = self.shown.len();
        let list: AnyElement = if rows == 0 {
            div()
                .px(r(11.0))
                .h(r(ROW_HEIGHT))
                .flex()
                .items_center()
                .text_color(hsla(t.text_muted))
                .child("No matching commands")
                .into_any_element()
        } else {
            uniform_list(
                "palette-commands",
                rows,
                cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                    range.map(|i| this.row(i, cx)).collect::<Vec<_>>()
                }),
            )
            .h(r(ROW_HEIGHT * rows.min(VISIBLE_ROWS) as f32))
            .track_scroll(&self.list)
            .into_any_element()
        };
        v_flex()
            .id("command-palette")
            .key_context("CommandPalette")
            .w(r(WIDTH))
            .max_w(relative(0.9))
            .p(r(6.0))
            .gap(r(4.0))
            .rounded(r(6.0))
            .border_1()
            .border_color(hsla(t.border_color))
            .bg(hsla(t.bg_secondary))
            .shadow(crate::ui::shadow::lg())
            .text_size(r(13.0))
            // Up/Down/Escape reach the palette before the field would handle them.
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let k = &event.keystroke;
                if k.modifiers.modified() {
                    return;
                }
                match k.key.as_str() {
                    "up" => this.move_selection(false, cx),
                    "down" => this.move_selection(true, cx),
                    "escape" => cx.emit(PaletteEvent::Dismiss),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(PaletteEvent::Dismiss)))
            .child(
                div()
                    .px(r(4.0))
                    .rounded(r(2.0))
                    .border_1()
                    .border_color(hsla(t.accent_primary))
                    .bg(hsla(t.input_bg))
                    .child(Input::new(&self.filter).appearance(false).bordered(false)),
            )
            .child(list)
    }
}

#[cfg(test)]
mod tests {
    use super::{key_label, matches};
    use gpui_kit::{KeyBinding, NoAction};

    #[test]
    fn filtering_ranks_prefixes_then_word_starts_then_pieces_then_letters() {
        let label = "Toggle Line Comment";
        assert_eq!(matches(label, "toggle li"), Some(0));
        assert_eq!(matches(label, "tlc"), Some(1));
        assert_eq!(matches(label, "toglin"), Some(1));
        assert_eq!(matches(label, "ine"), Some(2));
        assert_eq!(matches(label, "tgc"), Some(3));
        assert_eq!(matches(label, "ctl"), None);
        assert_eq!(
            matches("Select All Occurrences of Find Match", "tlc"),
            Some(3)
        );
        assert_eq!(matches("Run All", ""), Some(0));
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn key_labels_read_like_monaco() {
        let label = |keys: &'static str| key_label(&KeyBinding::new(keys, NoAction, None));
        assert_eq!(label("ctrl-shift-l"), "Ctrl+Shift+L");
        assert_eq!(label("alt-up"), "Alt+UpArrow");
        assert_eq!(label("f1"), "F1");
        assert_eq!(label("shift-alt-f"), "Shift+Alt+F");
    }
}
