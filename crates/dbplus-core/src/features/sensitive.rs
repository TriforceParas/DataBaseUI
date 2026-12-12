//! Likely-sensitive column detection for the clipboard guard (port of `utils/sensitiveData.ts`).
//! The confirmation dialog and the 60 s auto-clear are UI concerns; this is the shared rule.

use regex::Regex;
use std::sync::OnceLock;
use std::time::Duration;

/// A copied sensitive value is cleared from the clipboard after this long if still unchanged.
pub const CLIPBOARD_CLEAR_AFTER: Duration = Duration::from_secs(60);

fn patterns() -> &'static [Regex] {
    static PATTERNS: OnceLock<Vec<Regex>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        [
            r"(?i)(^|_)(password|passwd|pwd|passphrase)($|_)",
            r"(?i)(^|_)(secret|token|api_?key|access_?key|private_?key)($|_)",
            r"(?i)(^|_)(ssn|social_?security|national_?id|tax_?id)($|_)",
            r"(?i)(^|_)(credit_?card|card_?number|cvv|cvc|iban|routing_?number|bank_?account)($|_)",
            r"(?i)(^|_)(email|phone|mobile|date_?of_?birth|dob)($|_)",
        ]
        .into_iter()
        .map(|p| Regex::new(p).expect("valid regex"))
        .collect()
    })
}

pub fn find_sensitive_columns<S: AsRef<str>>(columns: &[S]) -> Vec<String> {
    columns
        .iter()
        .map(|c| c.as_ref())
        .filter(|column| patterns().iter().any(|p| p.is_match(column.trim())))
        .map(str::to_string)
        .collect()
}

/// The body of the "Copy sensitive data?" confirmation.
pub fn copy_warning(sensitive: &[String]) -> String {
    format!(
        "The selection includes likely sensitive fields: {}.\n\nCopy them to the system clipboard? DB+ will clear this value after {} seconds if it has not changed.",
        sensitive.join(", "),
        CLIPBOARD_CLEAR_AFTER.as_secs()
    )
}

#[cfg(test)]
mod tests {
    use super::{copy_warning, find_sensitive_columns};

    #[test]
    fn flags_credentials_pii_and_financial_columns() {
        let found = find_sensitive_columns(&[
            "id",
            "user_password",
            "API_KEY",
            "apikey",
            "ssn",
            "credit_card",
            "Email",
            "phone_number",
            "date_of_birth",
            "dob",
            "iban",
        ]);
        assert_eq!(
            found,
            [
                "user_password",
                "API_KEY",
                "apikey",
                "ssn",
                "credit_card",
                "Email",
                "phone_number",
                "date_of_birth",
                "dob",
                "iban"
            ]
        );
    }

    #[test]
    fn does_not_flag_look_alikes() {
        // `token` followed by `_` is a whole-word match (as in the React rule), the rest are not.
        assert_eq!(
            find_sensitive_columns(&[
                "passwordless_login_count",
                "mailbox",
                "emailed_at_epoch_x",
                "token_count_per_day"
            ]),
            ["token_count_per_day"]
        );
        assert!(
            find_sensitive_columns(&["description", "status", "created_at", "pwdx"]).is_empty()
        );
    }

    #[test]
    fn warning_mentions_the_columns_and_timeout() {
        let text = copy_warning(&["email".into(), "ssn".into()]);
        assert!(text.contains("email, ssn"));
        assert!(text.contains("after 60 seconds"));
    }
}
