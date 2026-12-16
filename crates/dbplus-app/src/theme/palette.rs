//! Fixed colours that do not come from the theme (UI_PARITY_SPEC TOK-02, TOK-03, TOK-04).
//! One place for each value, so a view never spells a semantic colour by hand.

use super::Color;

const fn rgb(hex: u32) -> Color {
    rgba(hex, 255)
}

const fn rgba(hex: u32, a: u8) -> Color {
    Color {
        r: (hex >> 16) as u8,
        g: (hex >> 8) as u8,
        b: hex as u8,
        a,
    }
}

/// CSS alpha (0.0–1.0) as the byte the browser rounds it to.
const fn alpha(percent: u32) -> u8 {
    ((percent * 255 + 50) / 100) as u8
}

// TOK-02: fixed semantic colours.
/// Primary-key icon (`.pkIcon`).
pub const PK: Color = rgb(0xf59e0b);
/// Foreign-key icon (`.fkIcon`).
pub const FK: Color = rgb(0x3b82f6);
/// READ ONLY badge.
pub const READ_ONLY: Color = rgb(0xb45309);
/// Connection health: ok, pending, down.
pub const HEALTH_OK: Color = rgb(0x10b981);
pub const HEALTH_PENDING: Color = rgb(0xf59e0b);
pub const HEALTH_DOWN: Color = rgb(0xef4444);
/// Toast borders.
pub const TOAST_ERROR: Color = rgb(0xef4444);
pub const TOAST_INFO: Color = rgb(0x3b82f6);
pub const TOAST_SUCCESS: Color = rgb(0x22c55e);
/// Connection diagnostics.
pub const DIAG_PASSED: Color = rgb(0x22c55e);
pub const DIAG_FAILED: Color = rgb(0xef4444);
pub const DIAG_WARNING: Color = rgb(0xf59e0b);
/// Window close button hover.
pub const CLOSE_HOVER: Color = rgb(0xef4444);
/// Danger text and borders (`#ef4444`: logs filter, column picker, destructive actions).
pub const DANGER: Color = rgb(0xef4444);
/// Table creator focus border and new-row green (`TableCreator.module.css`).
pub const INPUT_FOCUS: Color = rgb(0x3b82f6);
pub const NEW_ROW: Color = rgb(0x22c55e);

// TOK-03: pending-change colours.
/// Grid: updated cell `rgba(255,230,0,0.2)`, inserted row `0.15`, deleted row `rgba(255,77,77,0.15)`.
pub const GRID_UPDATED: Color = rgba(0xffe600, alpha(20));
pub const GRID_INSERTED: Color = rgba(0xffe600, alpha(15));
pub const GRID_DELETED: Color = rgba(0xff4d4d, alpha(15));
/// Changelog kinds: update, insert, delete (solid and the 0.2 badge background).
pub const CHANGE_UPDATE: Color = rgb(0xf59e0b);
pub const CHANGE_UPDATE_BG: Color = rgba(0xf59e0b, alpha(20));
pub const CHANGE_INSERT: Color = rgb(0x22c55e);
pub const CHANGE_INSERT_BG: Color = rgba(0x22c55e, alpha(20));
pub const CHANGE_DELETE: Color = rgb(0xff4d4d);
pub const CHANGE_DELETE_BG: Color = rgba(0xff4d4d, alpha(20));
/// Changelog values: new and old.
pub const VALUE_NEW: Color = rgb(0x34d399);
pub const VALUE_OLD: Color = rgb(0xff6b6b);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_match_the_parity_spec() {
        for (color, hex) in [
            (PK, "#f59e0b"),
            (FK, "#3b82f6"),
            (READ_ONLY, "#b45309"),
            (HEALTH_OK, "#10b981"),
            (HEALTH_PENDING, "#f59e0b"),
            (HEALTH_DOWN, "#ef4444"),
            (TOAST_ERROR, "#ef4444"),
            (TOAST_INFO, "#3b82f6"),
            (TOAST_SUCCESS, "#22c55e"),
            (CLOSE_HOVER, "#ef4444"),
            (CHANGE_UPDATE, "#f59e0b"),
            (CHANGE_INSERT, "#22c55e"),
            (CHANGE_DELETE, "#ff4d4d"),
            (VALUE_NEW, "#34d399"),
            (VALUE_OLD, "#ff6b6b"),
        ] {
            assert_eq!(color.hex(), hex);
        }
        assert_eq!(GRID_UPDATED.a, 51);
        assert_eq!(GRID_INSERTED.a, 38);
        assert_eq!(GRID_DELETED.a, 38);
        assert_eq!(
            (GRID_DELETED.r, GRID_DELETED.g, GRID_DELETED.b),
            (255, 77, 77)
        );
        assert_eq!(
            (GRID_UPDATED.r, GRID_UPDATED.g, GRID_UPDATED.b),
            (255, 230, 0)
        );
        assert_eq!(CHANGE_DELETE_BG.a, 51);
    }
}
