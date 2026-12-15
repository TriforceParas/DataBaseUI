//! Keyboard labels for hints and menus. macOS shows its own key names (⌘ ⇧ ⌥ Return), and every
//! other platform shows Ctrl / Shift / Alt / Enter, matching the shortcuts bound in `app.rs` and
//! `workspace/query/view.rs`.

/// Key names for one platform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Keys {
    /// The shortcut modifier: Cmd on macOS, Ctrl elsewhere.
    pub primary: &'static str,
    pub shift: &'static str,
    pub alt: &'static str,
    pub enter: &'static str,
    pub escape: &'static str,
}

impl Keys {
    pub const fn for_platform(mac: bool) -> Self {
        if mac {
            Keys {
                primary: "⌘",
                shift: "⇧",
                alt: "⌥",
                enter: "Return",
                escape: "Esc",
            }
        } else {
            Keys {
                primary: "Ctrl",
                shift: "Shift",
                alt: "Alt",
                enter: "Enter",
                escape: "Esc",
            }
        }
    }

    /// A modifier and a key in one label, as menus show it: `⌘C` on macOS, `Ctrl+C` elsewhere.
    pub fn chord(&self, key: &str) -> String {
        if self.primary == "⌘" {
            format!("⌘{key}")
        } else {
            format!("{}+{key}", self.primary)
        }
    }
}

/// The key names of the platform this build runs on.
pub const KEYS: Keys = Keys::for_platform(cfg!(target_os = "macos"));

#[cfg(test)]
mod tests {
    use super::Keys;

    #[test]
    fn mac_uses_its_own_key_names() {
        let mac = Keys::for_platform(true);
        assert_eq!(
            (mac.primary, mac.shift, mac.alt, mac.enter),
            ("⌘", "⇧", "⌥", "Return")
        );
        assert_eq!(mac.chord("C"), "⌘C");
    }

    #[test]
    fn other_platforms_spell_the_keys_out() {
        let pc = Keys::for_platform(false);
        assert_eq!(
            (pc.primary, pc.shift, pc.alt, pc.enter),
            ("Ctrl", "Shift", "Alt", "Enter")
        );
        assert_eq!(pc.chord("C"), "Ctrl+C");
    }
}
