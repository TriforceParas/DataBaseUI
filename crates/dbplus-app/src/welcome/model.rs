//! Welcome-screen logic: ranking, the "Continue" hero, filtering and endpoint text.

use chrono::{DateTime, Utc};
use dbplus_core::features::engines::Engine;
use dbplus_core::models::Connection;

use super::relative_time::parse_sqlite_utc;

#[derive(Clone, Debug)]
pub struct Ranked {
    pub connection: Connection,
    pub opened_at: Option<DateTime<Utc>>,
}

/// Most recently opened first; never-opened connections follow alphabetically.
pub fn rank(connections: Vec<Connection>) -> Vec<Ranked> {
    let mut ranked: Vec<Ranked> = connections
        .into_iter()
        .map(|connection| {
            let opened_at = parse_sqlite_utc(connection.last_opened_at.as_deref());
            Ranked {
                connection,
                opened_at,
            }
        })
        .collect();
    ranked.sort_by(|a, b| {
        b.opened_at
            .map(|t| t.timestamp_millis())
            .unwrap_or(0)
            .cmp(&a.opened_at.map(|t| t.timestamp_millis()).unwrap_or(0))
            .then_with(|| {
                a.connection
                    .name
                    .to_lowercase()
                    .cmp(&b.connection.name.to_lowercase())
            })
    });
    ranked
}

/// The connection offered under "Continue": the most recent one, if it was ever opened.
pub fn hero(ranked: &[Ranked]) -> Option<&Ranked> {
    ranked.first().filter(|r| r.opened_at.is_some())
}

/// The "Other connections" list: everything but the hero, narrowed by `filter` (matches name, host,
/// database and engine, case-insensitively).
pub fn others<'a>(ranked: &'a [Ranked], filter: &str) -> Vec<&'a Ranked> {
    let rest = if hero(ranked).is_some() {
        &ranked[1..]
    } else {
        ranked
    };
    let query = filter.trim().to_lowercase();
    rest.iter()
        .filter(|r| {
            query.is_empty() || {
                let c = &r.connection;
                [
                    c.name.as_str(),
                    c.host.as_str(),
                    c.database_name.as_deref().unwrap_or(""),
                    c.db_type.as_str(),
                ]
                .iter()
                .any(|field| field.to_lowercase().contains(&query))
            }
        })
        .collect()
}

/// Whether there are connections besides the hero (shows the list header and filter).
pub fn has_others(ranked: &[Ranked]) -> bool {
    ranked.len() > usize::from(hero(ranked).is_some())
}

/// `host:port/database`, or just the file name for SQLite.
pub fn format_endpoint(connection: &Connection) -> String {
    if connection.engine() == Engine::Sqlite {
        let name = connection.host.rsplit(['/', '\\']).next().unwrap_or("");
        return if name.is_empty() {
            connection.host.clone()
        } else {
            name.to_string()
        };
    }
    match connection.database_name.as_deref() {
        Some(db) if !db.is_empty() => format!("{}:{}/{db}", connection.host, connection.port),
        _ => format!("{}:{}", connection.host, connection.port),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn conn(name: &str, engine: Engine, opened: Option<&str>) -> Connection {
        Connection {
            id: 0,
            name: name.into(),
            db_type: engine.id().into(),
            host: "db.local".into(),
            port: 5432,
            database_name: Some("app".into()),
            credential_id: None,
            ssl_mode: None,
            tls_certificate_id: None,
            ssh_enabled: false,
            ssh_host: None,
            ssh_port: None,
            ssh_username: None,
            ssh_key_id: None,
            ssh_host_key_policy: None,
            ssh_auth_method: "key".into(),
            environment: "development".into(),
            read_only: false,
            connect_timeout_seconds: 10,
            query_timeout_seconds: 30,
            query_row_limit: 1000,
            query_result_limit_bytes: 0,
            idle_timeout_seconds: 0,
            ssh_timeout_seconds: 10,
            cloud_provider: None,
            last_opened_at: opened.map(str::to_string),
            created_at: "2026-01-01 00:00:00".into(),
        }
    }

    fn names(list: &[&Ranked]) -> Vec<String> {
        list.iter().map(|r| r.connection.name.clone()).collect()
    }

    #[test]
    fn recent_first_then_never_opened_alphabetically() {
        let ranked = rank(vec![
            conn("zeta", Engine::Postgres, None),
            conn("old", Engine::Mysql, Some("2026-01-01 10:00:00")),
            conn("Alpha", Engine::Sqlite, None),
            conn("new", Engine::Postgres, Some("2026-12-01 10:00:00")),
        ]);
        let order: Vec<_> = ranked.iter().map(|r| r.connection.name.as_str()).collect();
        assert_eq!(order, ["new", "old", "Alpha", "zeta"]);
    }

    #[test]
    fn the_hero_is_the_latest_opened_connection_only() {
        let ranked = rank(vec![
            conn("a", Engine::Postgres, None),
            conn("b", Engine::Mysql, Some("2026-12-01 10:00:00")),
        ]);
        assert_eq!(hero(&ranked).unwrap().connection.name, "b");
        assert_eq!(names(&others(&ranked, "")), ["a"]);

        let never = rank(vec![
            conn("a", Engine::Postgres, None),
            conn("b", Engine::Mysql, None),
        ]);
        assert!(hero(&never).is_none());
        assert_eq!(
            names(&others(&never, "")),
            ["a", "b"],
            "with no hero everything is listed"
        );
    }

    #[test]
    fn has_others_ignores_the_hero() {
        assert!(!has_others(&rank(vec![conn(
            "a",
            Engine::Postgres,
            Some("2026-12-01 10:00:00")
        )])));
        assert!(has_others(&rank(vec![conn("a", Engine::Postgres, None)])));
        assert!(has_others(&rank(vec![
            conn("a", Engine::Postgres, Some("2026-12-01 10:00:00")),
            conn("b", Engine::Mysql, None)
        ])));
        assert!(!has_others(&[]));
    }

    #[test]
    fn the_filter_matches_name_host_database_and_engine_case_insensitively() {
        let mut staging = conn("Staging", Engine::Mysql, None);
        staging.host = "stage.example.com".into();
        staging.database_name = Some("Orders".into());
        let ranked = rank(vec![staging, conn("Prod", Engine::Postgres, None)]);
        assert_eq!(names(&others(&ranked, "  STAG ")), ["Staging"]);
        assert_eq!(names(&others(&ranked, "example")), ["Staging"]);
        assert_eq!(names(&others(&ranked, "orders")), ["Staging"]);
        assert_eq!(names(&others(&ranked, "postgres")), ["Prod"]);
        assert!(others(&ranked, "nothing").is_empty());
    }

    #[test]
    fn endpoints() {
        assert_eq!(
            format_endpoint(&conn("a", Engine::Postgres, None)),
            "db.local:5432/app"
        );
        let mut no_db = conn("a", Engine::Postgres, None);
        no_db.database_name = None;
        assert_eq!(format_endpoint(&no_db), "db.local:5432");
        let mut file = conn("a", Engine::Sqlite, None);
        file.host = "/home/me/data/app.db".into();
        assert_eq!(format_endpoint(&file), "app.db");
        file.host = r"C:\data\app.db".into();
        assert_eq!(format_endpoint(&file), "app.db");
        file.host = "trailing/".into();
        assert_eq!(format_endpoint(&file), "trailing/");
    }
}
