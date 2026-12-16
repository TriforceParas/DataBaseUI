//! Styling helpers of the editor (section titles, notes, notices) and the Supabase project ref.

use super::*;

pub(super) fn section(t: &crate::theme::Tokens, title: &'static str) -> Div {
    v_flex()
        .mb(r(16.0))
        .p(r(16.0))
        .rounded(r(9.0))
        .bg(hsla(t.bg_secondary))
        .border_1()
        .border_color(hsla(t.border_color))
        .child(
            div()
                .mb(r(13.6))
                .text_size(r(14.4))
                .font_weight(FontWeight::BOLD)
                .child(title),
        )
}

pub(super) fn note(t: &crate::theme::Tokens, size: f32, text: impl Into<SharedString>) -> Div {
    div()
        .mt(r(8.0))
        .text_size(r(size))
        .text_color(hsla(t.text_muted))
        .child(text.into())
}

pub(super) fn notice(t: &crate::theme::Tokens, error: bool, text: impl Into<SharedString>) -> Div {
    let (bg, border) = if error {
        (t.error.with_alpha(0.10), t.error.mix(45.0, t.border_color))
    } else {
        (
            t.accent_primary.with_alpha(0.08),
            t.accent_primary.mix(30.0, t.border_color),
        )
    };
    div()
        .mt(r(9.6))
        .px(r(10.0))
        .py(r(8.0))
        .rounded(r(6.0))
        .border_1()
        .border_color(hsla(border))
        .bg(hsla(bg))
        .text_size(r(12.8))
        .line_height(relative(1.45))
        .text_color(hsla(if error {
            t.text_primary
        } else {
            t.text_secondary
        }))
        .child(text.into())
}

/// `db.<ref>.supabase.co` → `<ref>`; pooler hosts carry no ref.
pub(super) fn supabase_project_ref(host: &str) -> Option<String> {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let inner = host.strip_prefix("db.")?.strip_suffix(".supabase.co")?;
    (!inner.is_empty() && inner.bytes().all(|b| b.is_ascii_alphanumeric()))
        .then(|| inner.to_string())
}
