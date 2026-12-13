//! SQL formatting for the editor's "Format" action (`sql-formatter` in the React app): keywords in
//! upper case, two blank lines between statements, indentation of `tab_width` spaces.

use sqlformat::{FormatOptions, Indent, QueryParams};

pub fn format_sql(sql: &str, tab_width: u8) -> String {
    let options = FormatOptions {
        indent: Indent::Spaces(tab_width.max(1)),
        uppercase: Some(true),
        lines_between_queries: 2,
        ignore_case_convert: None,
    };
    sqlformat::format(sql, &QueryParams::None, &options)
}

#[cfg(test)]
mod tests {
    use super::format_sql;

    #[test]
    fn keywords_are_upper_case_and_clauses_get_their_own_lines() {
        let out = format_sql("select id, name from users where id = 1", 4);
        assert!(out.contains("SELECT"), "{out}");
        assert!(out.contains("\nFROM"), "{out}");
        assert!(out.contains("\nWHERE"), "{out}");
    }

    #[test]
    fn statements_are_separated_by_a_blank_line() {
        let out = format_sql("select 1; select 2", 2);
        assert!(out.contains(";\n\n"), "{out:?}");
    }
}
