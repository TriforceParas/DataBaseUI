use super::*;

#[derive(Clone, Debug, Serialize)]
pub struct DiagnosticStage {
    pub stage: String,
    pub status: String,
    pub message: String,
    pub recovery: String,
    pub duration_ms: u128,
}

pub fn diagnostic(stage: &str, status: &str, message: &str, started: Instant) -> DiagnosticStage {
    DiagnosticStage {
        stage: stage.to_string(),
        status: status.to_string(),
        message: message.to_string(),
        recovery: match (stage, status) {
            (_, "passed") => String::new(),
            ("Configuration", _) => "Review required fields and the displayed safety ranges.".into(),
            ("DNS", _) => "Check the host name, VPN, DNS resolver, and SSH endpoint.".into(),
            ("TCP", _) => "Check the port, firewall, VPN, security group, and database listener.".into(),
            ("SSH authentication", _) => "Confirm the SSH agent or vaulted key, passphrase, username, and host-key policy.".into(),
            ("Port forwarding", _) => "Confirm the database host and port are reachable from the SSH host.".into(),
            ("TLS negotiation", _) => "Confirm the TLS mode, CA trust, client certificate, and server name.".into(),
            ("Database authentication", _) => "Confirm the vaulted credential, TLS profile, database name, and server access policy.".into(),
            _ => "Review the connection profile and retry the diagnostic.".into(),
        },
        duration_ms: started.elapsed().as_millis(),
    }
}

pub async fn wait_for_cancellation(cancelled: Arc<AtomicBool>) {
    while !cancelled.load(Ordering::Acquire) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

pub fn cancelled_stage() -> DiagnosticStage {
    DiagnosticStage {
        stage: "Cancelled".into(),
        status: "cancelled".into(),
        message: "Connection diagnostics were cancelled; no write operation was performed.".into(),
        recovery: "Adjust the connection profile and run diagnostics again when ready.".into(),
        duration_ms: 0,
    }
}

pub struct OperationGuard<'a> {
    state: &'a AppState,
    id: String,
}

impl Drop for OperationGuard<'_> {
    fn drop(&mut self) {
        self.state.finish_operation(&self.id);
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn diagnose_connection_config(
    state: &AppState,
    diagnostic_id: String,
    db_type: String,
    host: String,
    port: i32,
    database_name: Option<String>,
    credential_id: Option<String>,
    ssl_mode: Option<String>,
    tls_certificate_id: Option<String>,
    ssh_enabled: bool,
    ssh_host: Option<String>,
    ssh_port: Option<i32>,
    ssh_username: Option<String>,
    ssh_key_id: Option<String>,
    ssh_host_key_policy: Option<String>,
    ssh_auth_method: String,
    environment: String,
    read_only: bool,
    connect_timeout_seconds: i32,
    query_timeout_seconds: i32,
    query_row_limit: i32,
    query_result_limit_bytes: i32,
    idle_timeout_seconds: i32,
    ssh_timeout_seconds: i32,
    cloud_provider: Option<String>,
) -> CoreResult<Vec<DiagnosticStage>> {
    let cancelled = state.start_cancellable_operation(&diagnostic_id)?;
    let _guard = OperationGuard {
        state,
        id: diagnostic_id,
    };
    let connection = connection_candidate(
        db_type,
        host,
        port,
        database_name,
        credential_id,
        ssl_mode,
        tls_certificate_id,
        ssh_enabled,
        ssh_host,
        ssh_port,
        ssh_username,
        ssh_key_id,
        ssh_host_key_policy,
        ssh_auth_method,
        environment,
        read_only,
        connect_timeout_seconds,
        query_timeout_seconds,
        query_row_limit,
        query_result_limit_bytes,
        idle_timeout_seconds,
        ssh_timeout_seconds,
        cloud_provider,
    );

    let mut stages = Vec::new();
    let started = Instant::now();
    if let Err(error) = validate_connection_config_fields(&connection) {
        stages.push(diagnostic(
            "Configuration",
            "failed",
            error.message(),
            started,
        ));
        return Ok(stages);
    }
    stages.push(diagnostic(
        "Configuration",
        "passed",
        "Connection settings are valid",
        started,
    ));
    let supabase = (connection.engine() == Engine::Postgres)
        .then(|| cloud_postgres::supabase_endpoint(&connection.host, connection.port))
        .flatten();
    if let Some(endpoint) = supabase {
        stages.push(DiagnosticStage {
            stage: "Supabase endpoint".into(),
            status: match endpoint {
                cloud_postgres::SupabaseEndpoint::SessionPooler => "passed",
                _ => "warning",
            }
            .into(),
            message: cloud_postgres::supabase_guidance(endpoint).into(),
            recovery: String::new(),
            duration_ms: 0,
        });
    }
    if cancelled.load(Ordering::Acquire) {
        stages.push(cancelled_stage());
        return Ok(stages);
    }

    if connection.engine() != Engine::Sqlite {
        let target_host = if connection.ssh_enabled {
            connection.ssh_host.as_deref().unwrap_or_default()
        } else {
            &connection.host
        };
        let target_port = if connection.ssh_enabled {
            connection.ssh_port.unwrap_or(22)
        } else {
            connection.port
        };
        let started = Instant::now();
        let resolved = tokio::select! {
            value = tokio::time::timeout(
                Duration::from_secs(connection.connect_timeout_seconds as u64),
                tokio::net::lookup_host((target_host, target_port as u16)),
            ) => value,
            _ = wait_for_cancellation(cancelled.clone()) => {
                stages.push(cancelled_stage());
                return Ok(stages);
            }
        };
        let resolved = match resolved {
            Ok(Ok(mut addresses)) => addresses.next().is_some(),
            _ => false,
        };
        if resolved {
            stages.push(diagnostic("DNS", "passed", "Host name resolved", started));
        } else {
            stages.push(diagnostic(
                "DNS",
                "failed",
                "Host name could not be resolved within the configured timeout",
                started,
            ));
            return Ok(stages);
        }

        let started = Instant::now();
        let tcp_result = tokio::select! {
            value = tokio::time::timeout(
                Duration::from_secs(connection.connect_timeout_seconds as u64),
                tokio::net::TcpStream::connect((target_host, target_port as u16)),
            ) => value,
            _ = wait_for_cancellation(cancelled.clone()) => {
                stages.push(cancelled_stage());
                return Ok(stages);
            }
        };
        match tcp_result {
            Ok(Ok(_)) => stages.push(diagnostic(
                "TCP",
                "passed",
                "Network endpoint accepted a TCP connection",
                started,
            )),
            _ => {
                stages.push(diagnostic(
                    "TCP",
                    "failed",
                    "Network endpoint did not accept a connection within the configured timeout",
                    started,
                ));
                return Ok(stages);
            }
        }
    }

    if connection.ssh_enabled {
        stages.push(DiagnosticStage {
            stage: "SSH authentication".into(),
            status: "pending".into(),
            message: "SSH authentication will be verified without exposing key material".into(),
            recovery: "Confirm the agent is running or the vaulted key and host key are correct."
                .into(),
            duration_ms: 0,
        });
        stages.push(DiagnosticStage {
            stage: "Port forwarding".into(),
            status: "pending".into(),
            message: "The local forward and database destination will be verified".into(),
            recovery: "Confirm the database endpoint is reachable from the SSH host.".into(),
            duration_ms: 0,
        });
    }

    let tls_message = match connection.ssl_mode.as_deref() {
        Some("verify-full" | "verify_identity") => {
            "TLS encryption, CA trust, and server identity verification are required"
        }
        Some("verify-ca" | "verify_ca") => "TLS encryption and CA verification are required",
        Some("require" | "required") => "TLS encryption is required",
        _ if connection.engine() == Engine::Sqlite => "TLS is not applicable to local SQLite files",
        _ => "TLS is optional; use a verification mode for untrusted networks",
    };
    stages.push(DiagnosticStage {
        stage: "TLS negotiation".into(),
        status: if connection.engine() == Engine::Sqlite {
            "passed"
        } else {
            "pending"
        }
        .into(),
        message: tls_message.into(),
        recovery: if connection.engine() != Engine::Sqlite
            && !matches!(
                connection.ssl_mode.as_deref(),
                Some("verify-full" | "verify_identity")
            ) {
            "Use certificate and hostname verification on untrusted or cloud networks.".into()
        } else {
            String::new()
        },
        duration_ms: 0,
    });

    let (username, password) =
        credentials_for_connection(state, connection.credential_id.as_deref()).await?;
    let started = Instant::now();
    let connect_result = tokio::select! {
        value = connect_pool(
            state,
            &connection,
            connection.database_name.as_deref(),
            username.as_ref(),
            password.as_ref(),
        ) => Some(value),
        _ = wait_for_cancellation(cancelled.clone()) => None,
    };
    let Some(connect_result) = connect_result else {
        stages.push(cancelled_stage());
        return Ok(stages);
    };
    match connect_result {
        Ok((pool, _tunnel)) => {
            if connection.ssh_enabled {
                if let Some(stage) = stages
                    .iter_mut()
                    .find(|stage| stage.stage == "SSH authentication")
                {
                    stage.status = "passed".into();
                    stage.message = "SSH authentication succeeded".into();
                    stage.recovery.clear();
                    stage.duration_ms = started.elapsed().as_millis();
                }
                if let Some(stage) = stages
                    .iter_mut()
                    .find(|stage| stage.stage == "Port forwarding")
                {
                    stage.status = "passed".into();
                    stage.message = "SSH port forwarding reached the database endpoint".into();
                    stage.recovery.clear();
                    stage.duration_ms = started.elapsed().as_millis();
                }
            }
            if connection.engine() != Engine::Sqlite {
                if let Some(stage) = stages
                    .iter_mut()
                    .find(|stage| stage.stage == "TLS negotiation")
                {
                    let tls_required = matches!(
                        connection.ssl_mode.as_deref(),
                        Some(
                            "verify-full"
                                | "verify_identity"
                                | "verify-ca"
                                | "verify_ca"
                                | "require"
                                | "required"
                        )
                    );
                    stage.status = if tls_required { "passed" } else { "warning" }.into();
                    stage.message = if tls_required {
                        "The database connection completed with the configured TLS requirement"
                    } else {
                        "The connection succeeded, but TLS verification was not required"
                    }
                    .into();
                    stage.duration_ms = started.elapsed().as_millis();
                }
            }
            let latency = pool
                .ping(connection.connect_timeout_seconds as u64)
                .await
                .unwrap_or_default();
            stages.push(DiagnosticStage {
                stage: "Database authentication".into(),
                status: "passed".into(),
                message: "Database login and a read probe succeeded".into(),
                recovery: String::new(),
                duration_ms: latency,
            });
            stages.push(DiagnosticStage {
                stage: "Privileges & write policy".into(),
                status: if connection.read_only { "passed" } else { "warning" }.into(),
                message: if connection.read_only {
                    "DB+ and the database session enforce read-only behavior"
                } else if connection.environment == "production" {
                    "Production writes are enabled; write privileges were not exercised by diagnostics"
                } else {
                    "Writes are enabled; diagnostics intentionally did not mutate data"
                }
                .into(),
                recovery: if connection.read_only {
                    String::new()
                } else {
                    "Use a least-privilege database account and enable read-only mode when writes are unnecessary.".into()
                },
                duration_ms: 0,
            });
        }
        Err(error) => {
            // The raw error stays private; only a fixed Supabase hint may be derived from it.
            let supabase_hint = supabase
                .map(|endpoint| cloud_postgres::supabase_failure_hint(endpoint, error.message()));
            for stage in stages.iter_mut().filter(|stage| stage.status == "pending") {
                stage.status = "failed".into();
                stage.message = format!(
                    "{} could not be confirmed before the connection failed",
                    stage.stage
                );
                stage.duration_ms = started.elapsed().as_millis();
            }
            stages.push(diagnostic(
                "Database authentication",
                "failed",
                "Database login, TLS negotiation, or SSH forwarding failed",
                started,
            ));
            if let (Some(hint), Some(stage)) = (supabase_hint, stages.last_mut()) {
                stage.recovery = hint.to_string();
            }
        }
    }

    Ok(stages)
}

pub fn cancel_connection_diagnostics(state: &AppState, diagnostic_id: String) -> CoreResult<bool> {
    state.cancel_operation(&diagnostic_id)
}

pub async fn verify_connection_by_id(state: &AppState, connection_id: i64) -> CoreResult<()> {
    let connection = connection_by_id(state, connection_id).await?;
    validate_connection_config_fields(&connection)?;
    let (username, password) =
        credentials_for_connection(state, connection.credential_id.as_deref()).await?;
    connect_pool(
        state,
        &connection,
        connection.database_name.as_deref(),
        username.as_ref(),
        password.as_ref(),
    )
    .await
    .map(|_| ())
}

pub async fn verify_connection_manual(
    state: &AppState,
    connection_id: i64,
    username: String,
    password: String,
) -> CoreResult<()> {
    let username = Zeroizing::new(username);
    let password = Zeroizing::new(password);
    if username.trim().is_empty()
        || username.len() > 256
        || username.chars().any(char::is_control)
        || password.len() > 64 * 1024
    {
        return Err(CoreError::invalid("Invalid manual credentials"));
    }
    let connection = connection_by_id(state, connection_id).await?;
    validate_connection_config_fields(&connection)?;
    connect_pool(
        state,
        &connection,
        connection.database_name.as_deref(),
        Some(&username),
        Some(&password),
    )
    .await
    .map(|_| ())
}
