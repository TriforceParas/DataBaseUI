//! Connection-string parsing for the connection editor. Supabase/Neon endpoint rules live in
//! `services::cloud_postgres`.

use crate::features::engines::Engine;
use crate::CoreError;
use crate::CoreResult;

#[derive(Debug, PartialEq, Eq)]
pub struct ParsedConnectionUrl {
    pub engine: Engine,
    pub host: String,
    pub port: u16,
    pub database: Option<String>,
    pub username: Option<String>,
    /// The string contained a password. It is never returned; it belongs in a vault credential.
    pub had_password: bool,
}

fn scheme_engine(scheme: &str) -> Option<(Engine, u16)> {
    Some(match scheme {
        "postgres" | "postgresql" => (Engine::Postgres, 5432),
        "mysql" | "mariadb" => (Engine::Mysql, 3306),
        "sqlserver" | "mssql" => (Engine::Mssql, 1433),
        "oracle" => (Engine::Oracle, 1521),
        _ => return None,
    })
}

fn decode(value: &str) -> String {
    urlencoding::decode(value)
        .map(|decoded| decoded.into_owned())
        .unwrap_or_else(|_| value.to_string())
}

pub fn parse_connection_url(input: &str) -> CoreResult<ParsedConnectionUrl> {
    let raw = input.trim();
    let split = raw
        .find("://")
        .filter(|&at| {
            let scheme = &raw[..at];
            scheme
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_alphabetic())
                && scheme
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '.' | '-'))
        })
        .ok_or_else(|| {
            "Expected a URL such as postgresql://user@host:5432/database.".to_string()
        })?;
    let scheme_text = &raw[..split];
    let scheme = scheme_text
        .to_ascii_lowercase()
        .split('+')
        .next()
        .unwrap_or_default()
        .to_string();
    let (engine, default_port) = scheme_engine(&scheme)
        .ok_or_else(|| format!("Unsupported connection string scheme “{scheme_text}”."))?;

    // Parse with a neutral scheme so the WHATWG parser treats it as a hierarchical URL.
    let url = url::Url::parse(&format!("http://{}", &raw[split + 3..]))
        .map_err(|_| CoreError::invalid("The connection string could not be parsed."))?;

    let host = url
        .host_str()
        .unwrap_or_default()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_string();
    if host.is_empty() {
        return Err(CoreError::invalid("The connection string has no host."));
    }
    // `url.port()` is None for an explicit :80 (the neutral scheme's default), exactly like the
    // browser `URL.port` behaviour.
    let port = url.port().unwrap_or(default_port);
    if port == 0 {
        return Err(CoreError::invalid("The port is not valid."));
    }

    let path = decode(
        url.path()
            .trim_start_matches('/')
            .split('/')
            .next()
            .unwrap_or_default(),
    );
    let query = |key: &str| {
        url.query_pairs()
            .find(|(name, _)| name == key)
            .map(|(_, value)| value.into_owned())
    };
    let database = Some(path)
        .filter(|p| !p.is_empty())
        .or_else(|| query("database"))
        .or_else(|| query("dbname"));

    Ok(ParsedConnectionUrl {
        engine,
        host,
        port,
        database,
        username: Some(url.username()).filter(|u| !u.is_empty()).map(decode),
        had_password: url.password().is_some_and(|p| !p.is_empty()),
    })
}

#[cfg(test)]
mod tests {
    use super::{parse_connection_url, Engine};

    #[test]
    fn parses_a_full_postgres_url_without_returning_the_password() {
        let parsed =
            parse_connection_url("postgresql://al%40ice:s3cret@db.example.com:6543/app_db")
                .unwrap();
        assert_eq!(parsed.engine, Engine::Postgres);
        assert_eq!(parsed.host, "db.example.com");
        assert_eq!(parsed.port, 6543);
        assert_eq!(parsed.database.as_deref(), Some("app_db"));
        assert_eq!(parsed.username.as_deref(), Some("al@ice"));
        assert!(parsed.had_password);
    }

    #[test]
    fn defaults_the_port_per_engine_and_accepts_aliases() {
        for (url, engine, port) in [
            ("postgres://h/db", Engine::Postgres, 5432),
            ("mariadb://h/db", Engine::Mysql, 3306),
            ("mysql+pymysql://h/db", Engine::Mysql, 3306),
            ("sqlserver://h", Engine::Mssql, 1433),
            ("oracle://h/FREEPDB1", Engine::Oracle, 1521),
        ] {
            let parsed = parse_connection_url(url).unwrap();
            assert_eq!((parsed.engine, parsed.port), (engine, port), "{url}");
        }
    }

    #[test]
    fn database_falls_back_to_query_parameters() {
        assert_eq!(
            parse_connection_url("sqlserver://h:1433?database=sales")
                .unwrap()
                .database
                .as_deref(),
            Some("sales")
        );
        assert_eq!(
            parse_connection_url("postgres://h?dbname=x")
                .unwrap()
                .database
                .as_deref(),
            Some("x")
        );
        assert_eq!(parse_connection_url("postgres://h").unwrap().database, None);
    }

    #[test]
    fn ipv6_hosts_lose_their_brackets() {
        assert_eq!(
            parse_connection_url("postgres://[::1]:5432/d")
                .unwrap()
                .host,
            "::1"
        );
    }

    #[test]
    fn rejects_bad_input_with_clear_messages() {
        assert_eq!(
            parse_connection_url("not a url").unwrap_err().to_string(),
            "Expected a URL such as postgresql://user@host:5432/database."
        );
        assert_eq!(
            parse_connection_url("redis://h").unwrap_err().to_string(),
            "Unsupported connection string scheme “redis”."
        );
        // `new URL("http://")` throws in browsers too, so this is a parse error.
        assert_eq!(
            parse_connection_url("postgres://").unwrap_err().to_string(),
            "The connection string could not be parsed."
        );
        assert!(parse_connection_url("postgres://h:99999/d").is_err());
        assert_eq!(
            parse_connection_url("postgres://h:0/d")
                .unwrap_err()
                .to_string(),
            "The port is not valid."
        );
    }

    #[test]
    fn password_is_flagged_but_empty_password_is_not() {
        assert!(
            !parse_connection_url("postgres://u:@h/d")
                .unwrap()
                .had_password
        );
        assert!(
            !parse_connection_url("postgres://u@h/d")
                .unwrap()
                .had_password
        );
    }
}
