use super::*;

pub fn validate_network_host(host: &str, field: &str) -> CoreResult<()> {
    if host.is_empty()
        || host.len() > 253
        || host.starts_with('-')
        || !host
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_' | ':' | '[' | ']'))
    {
        return Err(CoreError::invalid(format!("Invalid {field}")));
    }
    Ok(())
}

pub fn validate_ssl_mode(engine: Engine, ssl_mode: Option<&str>) -> CoreResult<()> {
    let mode = ssl_mode.unwrap_or_default();
    if mode.is_empty() {
        return Ok(());
    }
    let allowed = match engine {
        Engine::Postgres => matches!(
            mode,
            "disable" | "allow" | "prefer" | "require" | "verify-ca" | "verify-full"
        ),
        Engine::Mysql => matches!(
            mode,
            "disabled" | "preferred" | "required" | "verify_ca" | "verify_identity"
        ),
        Engine::Mssql => matches!(mode, "required" | "trust-server-certificate"),
        Engine::Oracle => matches!(mode, "required" | "disabled"),
        Engine::Sqlite => false,
    };
    if allowed {
        Ok(())
    } else {
        Err(CoreError::invalid(
            "Unsupported TLS mode for the selected database engine",
        ))
    }
}

pub fn validate_connection_config_fields(connection: &Connection) -> CoreResult<()> {
    if connection.name.trim().is_empty() || connection.name.len() > 128 {
        return Err(CoreError::invalid(
            "Connection name must be between 1 and 128 characters",
        ));
    }
    if !matches!(
        connection.db_type.as_str(),
        "mysql" | "postgres" | "sqlite" | "mssql" | "oracle"
    ) {
        return Err(CoreError::not_supported("Unsupported database type"));
    }
    if !(1..=65535).contains(&connection.port) && connection.engine() != Engine::Sqlite {
        return Err(CoreError::invalid(
            "Database port must be between 1 and 65535",
        ));
    }
    if connection.engine() == Engine::Postgres
        && connection.read_only
        && cloud_postgres::is_transaction_pooler(&connection.host, connection.port)
    {
        return Err(CoreError::other(
            cloud_postgres::TRANSACTION_POOLER_READ_ONLY_ERROR.to_string(),
        ));
    }
    if connection.engine() == Engine::Sqlite {
        if connection.host.trim().is_empty()
            || connection.host.len() > 4096
            || connection.host.chars().any(char::is_control)
        {
            return Err(CoreError::invalid("Invalid SQLite database path"));
        }
    } else {
        validate_network_host(&connection.host, "database host")?;
    }
    if connection
        .database_name
        .as_deref()
        .is_some_and(|name| name.len() > 256 || name.chars().any(char::is_control))
    {
        return Err(CoreError::invalid("Invalid database name"));
    }
    if connection.engine() == Engine::Oracle
        && connection
            .database_name
            .as_deref()
            .is_none_or(|name| name.trim().is_empty())
    {
        return Err(CoreError::invalid("Oracle service name is required"));
    }
    validate_ssl_mode(
        Engine::parse(&connection.db_type)?,
        connection.ssl_mode.as_deref(),
    )?;

    if let Some(id) = &connection.credential_id {
        Uuid::parse_str(id).map_err(|_| CoreError::invalid("Invalid credential ID"))?;
    }
    if let Some(id) = &connection.tls_certificate_id {
        Uuid::parse_str(id)
            .map_err(|_| CoreError::invalid("Invalid TLS certificate profile ID"))?;
        if matches!(
            connection.engine(),
            Engine::Sqlite | Engine::Mssql | Engine::Oracle
        ) {
            return Err(CoreError::other(format!(
                "{} connections do not use DB+ PEM certificate profiles",
                connection.db_type
            )));
        }
    }

    if !matches!(
        connection.environment.as_str(),
        "development" | "test" | "staging" | "production"
    ) {
        return Err(CoreError::invalid("Unsupported environment label"));
    }
    if !(3..=120).contains(&connection.connect_timeout_seconds)
        || !(1..=3600).contains(&connection.query_timeout_seconds)
        || !(100..=100_000).contains(&connection.query_row_limit)
        || !(1024 * 1024..=100 * 1024 * 1024).contains(&connection.query_result_limit_bytes)
        || !(30..=86_400).contains(&connection.idle_timeout_seconds)
        || !(3..=120).contains(&connection.ssh_timeout_seconds)
    {
        return Err(
            CoreError::other("Connection budgets are out of range (connect/SSH 3-120s, query 1-3600s, rows 100-100000, result size 1-100 MiB, idle 30-86400s)"
                .to_string()),
        );
    }

    if let Some(provider) = connection.cloud_provider.as_deref() {
        if !matches!(
            provider,
            "aws-rds"
                | "cloud-sql"
                | "azure"
                | "neon"
                | "supabase"
                | "planetscale"
                | "oracle-cloud"
        ) {
            return Err(CoreError::invalid("Unsupported cloud preset"));
        }
        let verifies_identity = matches!(
            (connection.db_type.as_str(), connection.ssl_mode.as_deref()),
            ("postgres", Some("verify-full"))
                | ("mysql", Some("verify_identity"))
                | ("mssql", Some("required"))
                | ("oracle", Some("required"))
        );
        if !verifies_identity {
            return Err(CoreError::other(
                "Cloud presets require TLS certificate and hostname verification",
            ));
        }
    }

    if connection.ssh_enabled {
        validate_network_host(
            connection.ssh_host.as_deref().unwrap_or_default(),
            "SSH host",
        )?;
        if !(1..=65535).contains(&connection.ssh_port.unwrap_or(22)) {
            return Err(CoreError::invalid("SSH port must be between 1 and 65535"));
        }
        if connection
            .ssh_username
            .as_deref()
            .unwrap_or_default()
            .is_empty()
        {
            return Err(CoreError::invalid("SSH username is required"));
        }
        if !matches!(connection.ssh_auth_method.as_str(), "key" | "agent") {
            return Err(CoreError::invalid("Unsupported SSH authentication method"));
        }
        if connection.ssh_auth_method == "key" {
            let key_id = connection
                .ssh_key_id
                .as_deref()
                .ok_or_else(|| CoreError::invalid("A vaulted SSH key is required"))?;
            Uuid::parse_str(key_id).map_err(|_| CoreError::invalid("Invalid SSH key ID"))?;
        }
        if !matches!(
            connection
                .ssh_host_key_policy
                .as_deref()
                .unwrap_or("strict"),
            "strict" | "accept-new" | ""
        ) {
            return Err(CoreError::invalid("Unsupported SSH host-key policy"));
        }
    }
    Ok(())
}
