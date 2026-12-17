//! Per-engine capability matrix. The UI gates features on this instead of branching on the engine
//! name.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Engine {
    Mysql,
    Postgres,
    Sqlite,
    Mssql,
    Oracle,
}

impl Engine {
    pub const ALL: [Engine; 5] = [
        Engine::Mysql,
        Engine::Postgres,
        Engine::Sqlite,
        Engine::Mssql,
        Engine::Oracle,
    ];

    /// The id stored in connection profiles (`db_type`).
    pub fn id(self) -> &'static str {
        match self {
            Engine::Mysql => "mysql",
            Engine::Postgres => "postgres",
            Engine::Sqlite => "sqlite",
            Engine::Mssql => "mssql",
            Engine::Oracle => "oracle",
        }
    }

    pub fn from_id(id: &str) -> Option<Engine> {
        Engine::ALL.into_iter().find(|engine| engine.id() == id)
    }

    /// [`Engine::from_id`] for input from outside the core (profiles, imports, the UI).
    pub fn parse(id: &str) -> crate::CoreResult<Engine> {
        Engine::from_id(id)
            .ok_or_else(|| crate::CoreError::not_supported("Unsupported database type"))
    }

    pub fn definition(self) -> &'static EngineDefinition {
        match self {
            Engine::Mysql => &MYSQL,
            Engine::Postgres => &POSTGRES,
            Engine::Sqlite => &SQLITE,
            Engine::Mssql => &MSSQL,
            Engine::Oracle => &ORACLE,
        }
    }

    pub fn supports(self, capability: Capability) -> bool {
        self.definition().capabilities.has(capability)
    }
}

/// The stored id (`mysql`, `postgres`, …), as in messages and profiles.
impl std::fmt::Display for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.id())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Capability {
    Browse,
    Query,
    GridRead,
    GridWrite,
    SchemaRead,
    SchemaWrite,
    DatabaseManagement,
    TlsCertificates,
    SshTunnel,
    QueryCancellation,
    ExplainPlan,
    Operations,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Capabilities {
    pub browse: bool,
    pub query: bool,
    pub grid_read: bool,
    pub grid_write: bool,
    pub schema_read: bool,
    pub schema_write: bool,
    pub database_management: bool,
    pub tls_certificates: bool,
    pub ssh_tunnel: bool,
    pub query_cancellation: bool,
    pub explain_plan: bool,
    pub operations: bool,
}

impl Capabilities {
    pub fn has(&self, capability: Capability) -> bool {
        match capability {
            Capability::Browse => self.browse,
            Capability::Query => self.query,
            Capability::GridRead => self.grid_read,
            Capability::GridWrite => self.grid_write,
            Capability::SchemaRead => self.schema_read,
            Capability::SchemaWrite => self.schema_write,
            Capability::DatabaseManagement => self.database_management,
            Capability::TlsCertificates => self.tls_certificates,
            Capability::SshTunnel => self.ssh_tunnel,
            Capability::QueryCancellation => self.query_cancellation,
            Capability::ExplainPlan => self.explain_plan,
            Capability::Operations => self.operations,
        }
    }
}

const FULL_SQL: Capabilities = Capabilities {
    browse: true,
    query: true,
    grid_read: true,
    grid_write: true,
    schema_read: true,
    schema_write: true,
    database_management: true,
    tls_certificates: true,
    ssh_tunnel: true,
    query_cancellation: false,
    explain_plan: false,
    operations: false,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TlsMode {
    pub value: &'static str,
    pub label: &'static str,
}

#[derive(Debug)]
pub struct EngineDefinition {
    pub id: &'static str,
    pub label: &'static str,
    pub short_label: &'static str,
    pub default_port: u16,
    pub database_field_label: &'static str,
    pub database_placeholder: &'static str,
    pub tls_modes: &'static [TlsMode],
    pub capabilities: Capabilities,
    pub runtime_requirement: Option<&'static str>,
}

const fn mode(value: &'static str, label: &'static str) -> TlsMode {
    TlsMode { value, label }
}

static MYSQL: EngineDefinition = EngineDefinition {
    id: "mysql",
    label: "MySQL",
    short_label: "MySQL",
    default_port: 3306,
    database_field_label: "Database",
    database_placeholder: "application_db",
    tls_modes: &[
        mode("disabled", "Disabled"),
        mode("preferred", "Prefer encrypted"),
        mode("required", "Require encryption"),
        mode("verify_ca", "Verify certificate authority"),
        mode("verify_identity", "Verify CA + hostname"),
    ],
    capabilities: FULL_SQL,
    runtime_requirement: None,
};

static POSTGRES: EngineDefinition = EngineDefinition {
    id: "postgres",
    label: "PostgreSQL",
    short_label: "Postgres",
    default_port: 5432,
    database_field_label: "Database",
    database_placeholder: "postgres",
    tls_modes: &[
        mode("disable", "Disabled"),
        mode("prefer", "Prefer encrypted"),
        mode("require", "Require encryption"),
        mode("verify-ca", "Verify certificate authority"),
        mode("verify-full", "Verify CA + hostname"),
    ],
    capabilities: FULL_SQL,
    runtime_requirement: None,
};

static SQLITE: EngineDefinition = EngineDefinition {
    id: "sqlite",
    label: "SQLite",
    short_label: "SQLite",
    default_port: 0,
    database_field_label: "Database file",
    database_placeholder: "/path/to/database.sqlite",
    tls_modes: &[],
    capabilities: Capabilities {
        database_management: false,
        tls_certificates: false,
        ssh_tunnel: false,
        ..FULL_SQL
    },
    runtime_requirement: None,
};

static MSSQL: EngineDefinition = EngineDefinition {
    id: "mssql",
    label: "Microsoft SQL Server",
    short_label: "SQL Server",
    default_port: 1433,
    database_field_label: "Database",
    database_placeholder: "master",
    tls_modes: &[
        mode("required", "Require encryption and verify certificate"),
        mode(
            "trust-server-certificate",
            "Encrypt and trust server certificate",
        ),
    ],
    capabilities: Capabilities {
        grid_write: false,
        schema_write: false,
        database_management: false,
        tls_certificates: false,
        ..FULL_SQL
    },
    runtime_requirement: None,
};

static ORACLE: EngineDefinition = EngineDefinition {
    id: "oracle",
    label: "Oracle Database",
    short_label: "Oracle",
    default_port: 1521,
    database_field_label: "Service name",
    database_placeholder: "FREEPDB1",
    tls_modes: &[
        mode("required", "Oracle Net encryption / TCPS"),
        mode("disabled", "Unencrypted TCP"),
    ],
    capabilities: Capabilities {
        grid_write: false,
        schema_write: false,
        database_management: false,
        tls_certificates: false,
        ..FULL_SQL
    },
    runtime_requirement: Some(
        "Oracle Instant Client 11.2 or newer must be installed and discoverable.",
    ),
};

#[cfg(test)]
mod tests {
    use super::{Capability, Engine};

    #[test]
    fn ids_round_trip() {
        for engine in Engine::ALL {
            assert_eq!(Engine::from_id(engine.id()), Some(engine));
            assert_eq!(engine.definition().id, engine.id());
        }
        assert_eq!(Engine::from_id("duckdb"), None);
    }

    #[test]
    fn write_workflows_are_off_for_sql_server_and_oracle() {
        for engine in [Engine::Mssql, Engine::Oracle] {
            assert!(!engine.supports(Capability::GridWrite));
            assert!(!engine.supports(Capability::SchemaWrite));
            assert!(engine.supports(Capability::Query));
        }
        for engine in [Engine::Mysql, Engine::Postgres, Engine::Sqlite] {
            assert!(engine.supports(Capability::GridWrite));
            assert!(engine.supports(Capability::SchemaWrite));
        }
    }

    #[test]
    fn sqlite_has_no_network_features() {
        let sqlite = Engine::Sqlite;
        assert!(!sqlite.supports(Capability::SshTunnel));
        assert!(!sqlite.supports(Capability::TlsCertificates));
        assert!(!sqlite.supports(Capability::DatabaseManagement));
        assert!(sqlite.definition().tls_modes.is_empty());
        assert_eq!(sqlite.definition().default_port, 0);
    }

    #[test]
    fn ports_and_tls_modes_match_the_react_matrix() {
        assert_eq!(Engine::Mysql.definition().default_port, 3306);
        assert_eq!(Engine::Postgres.definition().default_port, 5432);
        assert_eq!(Engine::Mssql.definition().default_port, 1433);
        assert_eq!(Engine::Oracle.definition().default_port, 1521);
        assert_eq!(Engine::Mysql.definition().tls_modes.len(), 5);
        assert_eq!(
            Engine::Postgres.definition().tls_modes[3].value,
            "verify-ca"
        );
        assert!(Engine::Oracle.definition().runtime_requirement.is_some());
        assert!(Engine::Mysql.definition().runtime_requirement.is_none());
    }
}
