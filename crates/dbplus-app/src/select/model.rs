//! Option handling, keyboard rules and menu placement of the themed select, free of GPUI.

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectOption {
    pub value: String,
    pub label: String,
    pub disabled: bool,
}

impl SelectOption {
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            disabled: false,
        }
    }

    pub fn disabled(mut self) -> Self {
        self.disabled = true;
        self
    }
}

/// The option shown in the trigger: the selected one, else the first.
pub fn displayed(options: &[SelectOption], value: &str) -> Option<usize> {
    options
        .iter()
        .position(|o| o.value == value)
        .or(if options.is_empty() { None } else { Some(0) })
}

/// Arrow movement: the next enabled option in `direction` (+1/-1), wrapping; stays put if none.
pub fn move_active(options: &[SelectOption], active: usize, direction: i32) -> usize {
    let n = options.len() as i32;
    if n == 0 {
        return active;
    }
    let mut next = active as i32;
    for _ in 0..n {
        next = (next + direction + n) % n;
        if !options[next as usize].disabled {
            return next as usize;
        }
    }
    active
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyAction {
    Open,
    Close,
    Move(i32),
    Choose,
}

/// A select key, as the popup actions deliver it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectKey {
    Next,
    Previous,
    /// Enter or Space.
    Confirm,
    /// Escape or Tab.
    Close,
}

/// What a key pressed on the trigger does.
pub fn key_action(key: SelectKey, open: bool, has_active: bool) -> KeyAction {
    match key {
        SelectKey::Next | SelectKey::Previous if !open => KeyAction::Open,
        SelectKey::Next => KeyAction::Move(1),
        SelectKey::Previous => KeyAction::Move(-1),
        SelectKey::Confirm if open && has_active => KeyAction::Choose,
        SelectKey::Confirm => KeyAction::Open,
        SelectKey::Close => KeyAction::Close,
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuPlacement {
    pub top: f32,
    pub left: f32,
    pub width: f32,
    pub max_height: f32,
}

/// Where the option list goes: below the trigger, or above when there is not enough room below and
/// more above; as wide as the trigger; kept 8 px inside the viewport.
pub fn menu_placement(
    trigger: Rect,
    viewport: (f32, f32),
    option_count: usize,
    compact: bool,
) -> MenuPlacement {
    let pad = 8.0;
    let option_height = if compact { 34.0 } else { 42.0 };
    let estimated = (option_count as f32 * option_height + 10.0).min(260.0);
    let bottom = trigger.top + trigger.height;
    let space_below = viewport.1 - bottom - pad;
    let open_above = space_below < estimated && trigger.top > space_below;
    let top = if open_above {
        (trigger.top - estimated - 4.0).max(pad)
    } else {
        (bottom + 4.0).min(viewport.1 - pad)
    };
    let width = trigger.width.min(viewport.0 - pad * 2.0);
    let left = trigger
        .left
        .max(pad)
        .min((viewport.0 - width - pad).max(pad));
    MenuPlacement {
        top,
        left,
        width,
        max_height: estimated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts() -> Vec<SelectOption> {
        vec![
            SelectOption::new("a", "A"),
            SelectOption::new("b", "B").disabled(),
            SelectOption::new("c", "C"),
        ]
    }

    #[test]
    fn the_trigger_shows_the_selected_option_else_the_first() {
        assert_eq!(displayed(&opts(), "c"), Some(2));
        assert_eq!(displayed(&opts(), "zzz"), Some(0));
        assert_eq!(displayed(&[], "a"), None);
    }

    #[test]
    fn arrows_skip_disabled_options_and_wrap() {
        let o = opts();
        assert_eq!(move_active(&o, 0, 1), 2);
        assert_eq!(move_active(&o, 2, 1), 0);
        assert_eq!(move_active(&o, 0, -1), 2);
        assert_eq!(move_active(&o, 2, -1), 0);
    }

    #[test]
    fn with_nothing_enabled_the_highlight_stays() {
        let o = vec![SelectOption::new("a", "A").disabled()];
        assert_eq!(move_active(&o, 0, 1), 0);
        assert_eq!(move_active(&[], 0, 1), 0);
    }

    #[test]
    fn trigger_keys() {
        assert_eq!(key_action(SelectKey::Next, false, true), KeyAction::Open);
        assert_eq!(key_action(SelectKey::Next, true, true), KeyAction::Move(1));
        assert_eq!(
            key_action(SelectKey::Previous, true, true),
            KeyAction::Move(-1)
        );
        assert_eq!(key_action(SelectKey::Confirm, false, true), KeyAction::Open);
        assert_eq!(
            key_action(SelectKey::Confirm, true, true),
            KeyAction::Choose
        );
        assert_eq!(key_action(SelectKey::Confirm, true, false), KeyAction::Open);
        assert_eq!(key_action(SelectKey::Close, true, true), KeyAction::Close);
    }

    #[test]
    fn the_list_opens_below_when_there_is_room() {
        let p = menu_placement(
            Rect {
                left: 100.0,
                top: 100.0,
                width: 200.0,
                height: 40.0,
            },
            (1000.0, 800.0),
            3,
            false,
        );
        assert_eq!((p.top, p.left, p.width), (144.0, 100.0, 200.0));
        assert_eq!(p.max_height, 3.0 * 42.0 + 10.0);
    }

    #[test]
    fn it_opens_above_near_the_bottom_when_there_is_more_room_there() {
        let p = menu_placement(
            Rect {
                left: 100.0,
                top: 700.0,
                width: 200.0,
                height: 40.0,
            },
            (1000.0, 800.0),
            10,
            false,
        );
        assert_eq!(p.max_height, 260.0, "tall lists are capped");
        assert_eq!(p.top, 700.0 - 260.0 - 4.0);
    }

    #[test]
    fn it_stays_below_when_neither_side_fits_but_below_has_more() {
        let p = menu_placement(
            Rect {
                left: 10.0,
                top: 20.0,
                width: 100.0,
                height: 30.0,
            },
            (400.0, 120.0),
            10,
            false,
        );
        assert_eq!(p.top, 54.0_f32.min(120.0 - 8.0));
    }

    #[test]
    fn the_list_is_kept_inside_the_viewport_horizontally() {
        let p = menu_placement(
            Rect {
                left: 950.0,
                top: 10.0,
                width: 200.0,
                height: 30.0,
            },
            (1000.0, 800.0),
            2,
            true,
        );
        assert_eq!(p.width, 200.0);
        assert_eq!(p.left, 1000.0 - 200.0 - 8.0);
        let p = menu_placement(
            Rect {
                left: -50.0,
                top: 10.0,
                width: 2000.0,
                height: 30.0,
            },
            (1000.0, 800.0),
            2,
            true,
        );
        assert_eq!((p.left, p.width), (8.0, 984.0));
        assert_eq!(p.max_height, 2.0 * 34.0 + 10.0);
    }
}
