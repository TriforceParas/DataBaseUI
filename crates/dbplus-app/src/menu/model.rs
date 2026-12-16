//! Menu entries and keyboard navigation, free of GPUI. `A` is whatever the caller wants back when
//! an item is chosen.

use crate::ui::icon_names::AppIcon;

#[derive(Clone)]
pub struct ItemSpec<A> {
    pub label: String,
    pub icon: Option<AppIcon>,
    /// Trailing hint, such as a shortcut.
    pub hint: Option<String>,
    /// Destructive action, drawn in the error colour.
    pub danger: bool,
    /// `Some` makes it a radio item; `Some(true)` marks the current choice.
    pub selected: Option<bool>,
    pub disabled: bool,
    pub title: Option<String>,
    pub action: A,
}

impl<A> ItemSpec<A> {
    pub fn new(label: impl Into<String>, action: A) -> Self {
        Self {
            label: label.into(),
            icon: None,
            hint: None,
            danger: false,
            selected: None,
            disabled: false,
            title: None,
            action,
        }
    }

    pub fn icon(mut self, icon: AppIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    pub fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = Some(selected);
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }
}

#[derive(Clone)]
pub enum Entry<A> {
    Item(ItemSpec<A>),
    Separator,
    /// Small uppercase heading (`menuSectionLabel`).
    Section(String),
    /// Italic muted line such as "No saved connections" (`menuEmpty`).
    Empty(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavKey {
    Down,
    Up,
    Home,
    End,
}

fn enabled<A>(entries: &[Entry<A>]) -> Vec<usize> {
    entries
        .iter()
        .enumerate()
        .filter_map(|(i, entry)| match entry {
            Entry::Item(item) if !item.disabled => Some(i),
            _ => None,
        })
        .collect()
}

/// The item highlighted when the menu opens: the current choice if it is enabled, otherwise the
/// first enabled item.
pub fn initial_focus<A>(entries: &[Entry<A>]) -> Option<usize> {
    entries
        .iter()
        .position(|entry| matches!(entry, Entry::Item(item) if item.selected == Some(true) && !item.disabled))
        .or_else(|| enabled(entries).first().copied())
}

/// Arrow / Home / End movement between enabled items, wrapping at both ends. With nothing
/// highlighted yet, Down goes to the first and Up to the last.
pub fn navigate<A>(entries: &[Entry<A>], current: Option<usize>, key: NavKey) -> Option<usize> {
    let items = enabled(entries);
    if items.is_empty() {
        return None;
    }
    let position = current.and_then(|c| items.iter().position(|&i| i == c));
    let next = match key {
        NavKey::Down => position.map_or(0, |p| (p + 1) % items.len()),
        NavKey::Up => position.map_or(items.len() - 1, |p| (p + items.len() - 1) % items.len()),
        NavKey::Home => 0,
        NavKey::End => items.len() - 1,
    };
    Some(items[next])
}

/// What a key press inside an open menu means.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyOutcome {
    /// Not a menu key; let it through.
    Ignored,
    Close,
    Highlight(Option<usize>),
    Pick(usize),
}

/// A menu key, as the popup actions deliver it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuKey {
    Cancel,
    /// Enter or Space: choose the highlighted item.
    Confirm,
    Nav(NavKey),
}

/// What a menu key does with these entries.
pub fn key_outcome<A>(entries: &[Entry<A>], active: Option<usize>, key: MenuKey) -> KeyOutcome {
    match key {
        MenuKey::Cancel => KeyOutcome::Close,
        MenuKey::Confirm => match active {
            Some(i) if matches!(entries.get(i), Some(Entry::Item(item)) if !item.disabled) => {
                KeyOutcome::Pick(i)
            }
            _ => KeyOutcome::Ignored,
        },
        MenuKey::Nav(nav) => KeyOutcome::Highlight(navigate(entries, active, nav)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn menu() -> Vec<Entry<u8>> {
        vec![
            Entry::Item(ItemSpec::new("Open", 0)),
            Entry::Item(ItemSpec::new("Rename", 1).disabled(true)),
            Entry::Separator,
            Entry::Item(ItemSpec::new("Copy", 2)),
            Entry::Item(ItemSpec::new("Delete", 3).danger()),
        ]
    }

    #[test]
    fn down_skips_disabled_items_and_separators_and_wraps() {
        let m = menu();
        assert_eq!(navigate(&m, None, NavKey::Down), Some(0));
        assert_eq!(navigate(&m, Some(0), NavKey::Down), Some(3));
        assert_eq!(navigate(&m, Some(3), NavKey::Down), Some(4));
        assert_eq!(navigate(&m, Some(4), NavKey::Down), Some(0));
    }

    #[test]
    fn up_wraps_backwards_and_starts_from_the_end() {
        let m = menu();
        assert_eq!(navigate(&m, None, NavKey::Up), Some(4));
        assert_eq!(navigate(&m, Some(0), NavKey::Up), Some(4));
        assert_eq!(navigate(&m, Some(3), NavKey::Up), Some(0));
    }

    #[test]
    fn home_and_end_jump_to_the_first_and_last_enabled_item() {
        let m = menu();
        assert_eq!(navigate(&m, Some(3), NavKey::Home), Some(0));
        assert_eq!(navigate(&m, Some(0), NavKey::End), Some(4));
    }

    #[test]
    fn a_menu_with_nothing_enabled_navigates_nowhere() {
        let m: Vec<Entry<u8>> = vec![
            Entry::Item(ItemSpec::new("a", 0).disabled(true)),
            Entry::Separator,
        ];
        assert_eq!(navigate(&m, None, NavKey::Down), None);
        assert_eq!(initial_focus(&m), None);
    }

    #[test]
    fn opening_highlights_the_current_choice_else_the_first_enabled() {
        assert_eq!(initial_focus(&menu()), Some(0));
        let sizes: Vec<Entry<u8>> = vec![
            Entry::Item(ItemSpec::new("100", 0).selected(false)),
            Entry::Item(ItemSpec::new("500", 1).selected(true)),
            Entry::Item(ItemSpec::new("1000", 2).selected(false)),
        ];
        assert_eq!(initial_focus(&sizes), Some(1));
    }

    #[test]
    fn a_disabled_current_choice_is_not_highlighted() {
        let m: Vec<Entry<u8>> = vec![
            Entry::Item(ItemSpec::new("a", 0)),
            Entry::Item(ItemSpec::new("b", 1).selected(true).disabled(true)),
        ];
        assert_eq!(initial_focus(&m), Some(0));
    }

    #[test]
    fn keys_map_to_menu_outcomes() {
        let m = menu();
        assert_eq!(key_outcome(&m, Some(0), MenuKey::Cancel), KeyOutcome::Close);
        assert_eq!(
            key_outcome(&m, Some(0), MenuKey::Nav(NavKey::Down)),
            KeyOutcome::Highlight(Some(3))
        );
        assert_eq!(
            key_outcome(&m, Some(3), MenuKey::Confirm),
            KeyOutcome::Pick(3)
        );
        assert_eq!(
            key_outcome(&m, Some(1), MenuKey::Confirm),
            KeyOutcome::Ignored,
            "disabled items cannot be chosen"
        );
        assert_eq!(key_outcome(&m, None, MenuKey::Confirm), KeyOutcome::Ignored);
    }
}
