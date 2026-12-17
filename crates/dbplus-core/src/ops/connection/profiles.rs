use super::*;

pub const CONNECTION_PROFILE_BUNDLE_VERSION: u32 = 1;

pub const MAX_CONNECTION_PROFILE_IMPORT_BYTES: usize = 1024 * 1024;

pub const MAX_CONNECTION_PROFILE_COUNT: usize = 1_000;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VaultLinkHints {
    pub(super) credential_name: Option<String>,
    pub(super) tls_certificate_name: Option<String>,
    pub(super) ssh_key_name: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SanitizedConnectionProfile {
    pub(super) name: String,
    pub(super) db_type: String,
    pub(super) host: String,
    pub(super) port: i32,
    pub(super) database_name: Option<String>,
    pub(super) ssl_mode: Option<String>,
    pub(super) ssh_enabled: bool,
    pub(super) ssh_host: Option<String>,
    pub(super) ssh_port: Option<i32>,
    pub(super) ssh_username: Option<String>,
    pub(super) ssh_host_key_policy: Option<String>,
    pub(super) ssh_auth_method: String,
    pub(super) environment: String,
    pub(super) read_only: bool,
    pub(super) connect_timeout_seconds: i32,
    pub(super) query_timeout_seconds: i32,
    pub(super) query_row_limit: i32,
    pub(super) query_result_limit_bytes: i32,
    pub(super) idle_timeout_seconds: i32,
    pub(super) ssh_timeout_seconds: i32,
    pub(super) cloud_provider: Option<String>,
    pub(super) vault_link_hints: VaultLinkHints,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectionProfileBundle {
    pub(super) format: String,
    pub(super) version: u32,
    pub(super) profiles: Vec<SanitizedConnectionProfile>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ConnectionProfileImportResult {
    pub imported: usize,
    pub relinked_credentials: usize,
    pub relinked_tls_profiles: usize,
    pub relinked_ssh_keys: usize,
    pub needs_secret_relink: usize,
}

pub async fn export_connection_profiles(
    state: &AppState,
    connection_ids: Option<Vec<i64>>,
) -> CoreResult<String> {
    let selected: Option<HashSet<i64>> = connection_ids
        .filter(|ids| !ids.is_empty())
        .map(|ids| ids.into_iter().collect());
    if selected.as_ref().is_some_and(|ids| {
        ids.len() > MAX_CONNECTION_PROFILE_COUNT || ids.iter().any(|id| *id <= 0)
    }) {
        return Err(CoreError::invalid(
            "Connection export selection is invalid or too large",
        ));
    }

    let connections = list_connections(state).await?;
    let connections: Vec<_> = connections
        .into_iter()
        .filter(|connection| {
            selected
                .as_ref()
                .is_none_or(|ids| ids.contains(&connection.id))
        })
        .collect();
    if let Some(selected) = &selected {
        if connections.len() != selected.len() {
            return Err(CoreError::not_found(
                "One or more selected connections no longer exist",
            ));
        }
    }

    let mut profiles = Vec::with_capacity(connections.len());
    for connection in connections {
        let vault_link_hints = VaultLinkHints {
            credential_name: vault_item_name(
                &state.db,
                "credentials",
                connection.credential_id.as_deref(),
            )
            .await,
            tls_certificate_name: vault_item_name(
                &state.db,
                "tls_certificates",
                connection.tls_certificate_id.as_deref(),
            )
            .await,
            ssh_key_name: vault_item_name(&state.db, "ssh_keys", connection.ssh_key_id.as_deref())
                .await,
        };
        profiles.push(SanitizedConnectionProfile {
            name: connection.name,
            db_type: connection.db_type,
            host: connection.host,
            port: connection.port,
            database_name: connection.database_name,
            ssl_mode: connection.ssl_mode,
            ssh_enabled: connection.ssh_enabled,
            ssh_host: connection.ssh_host,
            ssh_port: connection.ssh_port,
            ssh_username: connection.ssh_username,
            ssh_host_key_policy: connection.ssh_host_key_policy,
            ssh_auth_method: connection.ssh_auth_method,
            environment: connection.environment,
            read_only: connection.read_only,
            connect_timeout_seconds: connection.connect_timeout_seconds,
            query_timeout_seconds: connection.query_timeout_seconds,
            query_row_limit: connection.query_row_limit,
            query_result_limit_bytes: connection.query_result_limit_bytes,
            idle_timeout_seconds: connection.idle_timeout_seconds,
            ssh_timeout_seconds: connection.ssh_timeout_seconds,
            cloud_provider: connection.cloud_provider,
            vault_link_hints,
        });
    }

    serde_json::to_string_pretty(&ConnectionProfileBundle {
        format: "dbplus.connection-profiles".to_string(),
        version: CONNECTION_PROFILE_BUNDLE_VERSION,
        profiles,
    })
    .map_err(|_| CoreError::other("Failed to serialize connection profiles"))
}

pub async fn import_connection_profiles(
    state: &AppState,
    content: String,
    relink_vault_items: bool,
) -> CoreResult<ConnectionProfileImportResult> {
    if content.is_empty() || content.len() > MAX_CONNECTION_PROFILE_IMPORT_BYTES {
        return Err(CoreError::invalid(
            "Connection profile bundle must be between 1 byte and 1 MiB",
        ));
    }
    let bundle: ConnectionProfileBundle = serde_json::from_str(&content)
        .map_err(|_| CoreError::invalid("Connection profile bundle is invalid"))?;
    if bundle.format != "dbplus.connection-profiles"
        || bundle.version != CONNECTION_PROFILE_BUNDLE_VERSION
    {
        return Err(CoreError::invalid(
            "Unsupported connection profile bundle format or version",
        ));
    }
    if bundle.profiles.is_empty() || bundle.profiles.len() > MAX_CONNECTION_PROFILE_COUNT {
        return Err(CoreError::other(
            "Connection profile bundle must contain between 1 and 1000 profiles",
        ));
    }

    let mut used_names: HashSet<String> = list_connections(state)
        .await?
        .into_iter()
        .map(|connection| connection.name.to_lowercase())
        .collect();
    let mut candidates = Vec::with_capacity(bundle.profiles.len());
    let mut result = ConnectionProfileImportResult {
        imported: 0,
        relinked_credentials: 0,
        relinked_tls_profiles: 0,
        relinked_ssh_keys: 0,
        needs_secret_relink: 0,
    };

    for profile in bundle.profiles {
        for hint in [
            profile.vault_link_hints.credential_name.as_deref(),
            profile.vault_link_hints.tls_certificate_name.as_deref(),
            profile.vault_link_hints.ssh_key_name.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            if hint.is_empty() || hint.len() > 128 || hint.chars().any(char::is_control) {
                return Err(CoreError::other(
                    "Connection profile contains an invalid vault link hint",
                ));
            }
        }

        let credential_id = if relink_vault_items {
            vault_item_id(
                &state.db,
                "credentials",
                profile.vault_link_hints.credential_name.as_deref(),
            )
            .await
        } else {
            None
        };
        let tls_certificate_id = if relink_vault_items {
            vault_item_id(
                &state.db,
                "tls_certificates",
                profile.vault_link_hints.tls_certificate_name.as_deref(),
            )
            .await
        } else {
            None
        };
        let ssh_key_id = if relink_vault_items {
            vault_item_id(
                &state.db,
                "ssh_keys",
                profile.vault_link_hints.ssh_key_name.as_deref(),
            )
            .await
        } else {
            None
        };
        result.relinked_credentials += usize::from(credential_id.is_some());
        result.relinked_tls_profiles += usize::from(tls_certificate_id.is_some());
        result.relinked_ssh_keys += usize::from(ssh_key_id.is_some());
        let needs_relink = (profile.vault_link_hints.credential_name.is_some()
            && credential_id.is_none())
            || (profile.vault_link_hints.tls_certificate_name.is_some()
                && tls_certificate_id.is_none())
            || (profile.vault_link_hints.ssh_key_name.is_some() && ssh_key_id.is_none());
        result.needs_secret_relink += usize::from(needs_relink);

        let base_name = profile.name.trim();
        let mut imported_name = base_name.to_string();
        let mut suffix = 2;
        while used_names.contains(&imported_name.to_lowercase()) {
            imported_name = format!("{base_name} (imported {suffix})");
            suffix += 1;
        }
        used_names.insert(imported_name.to_lowercase());

        let ssh_enabled =
            profile.ssh_enabled && (profile.ssh_auth_method == "agent" || ssh_key_id.is_some());
        let candidate = Connection {
            id: 0,
            name: imported_name,
            db_type: profile.db_type,
            host: profile.host,
            port: profile.port,
            database_name: profile.database_name,
            credential_id,
            ssl_mode: profile.ssl_mode,
            tls_certificate_id,
            ssh_enabled,
            ssh_host: profile.ssh_host,
            ssh_port: profile.ssh_port,
            ssh_username: profile.ssh_username,
            ssh_key_id,
            ssh_host_key_policy: profile.ssh_host_key_policy,
            ssh_auth_method: profile.ssh_auth_method,
            environment: profile.environment,
            read_only: profile.read_only,
            connect_timeout_seconds: profile.connect_timeout_seconds,
            query_timeout_seconds: profile.query_timeout_seconds,
            query_row_limit: profile.query_row_limit,
            query_result_limit_bytes: profile.query_result_limit_bytes,
            idle_timeout_seconds: profile.idle_timeout_seconds,
            ssh_timeout_seconds: profile.ssh_timeout_seconds,
            cloud_provider: profile.cloud_provider,
            last_opened_at: None,
            created_at: String::new(),
        };
        validate_connection_config_fields(&candidate)?;
        candidates.push(candidate);
    }

    let mut transaction = state
        .db
        .begin()
        .await
        .map_err(|_| CoreError::other("Failed to start connection profile import"))?;
    for candidate in &candidates {
        insert_connection_record(&mut *transaction, candidate).await?;
        result.imported += 1;
    }
    transaction
        .commit()
        .await
        .map_err(|_| CoreError::other("Failed to commit connection profile import"))?;
    Ok(result)
}
