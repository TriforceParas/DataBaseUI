use crate::db::AppState;
use crate::models::TlsCertificate;
pub use crate::models::TlsMaterial;
use crate::{CoreError, CoreResult, ErrorKind};
use keyring::Entry;
use uuid::Uuid;
use zeroize::Zeroizing;

pub const TLS_SERVICE: &str = "com.dbplus.sqlclient.tls";

pub const MAX_TLS_SECRET_BYTES: usize = 2 * 1024 * 1024;

pub fn entry(id: &str, kind: &str) -> CoreResult<Entry> {
    Uuid::parse_str(id).map_err(|_| CoreError::invalid("Invalid TLS certificate ID"))?;
    Entry::new(TLS_SERVICE, &format!("{id}:{kind}"))
        .map_err(|_| CoreError::other("Failed to access the operating-system TLS vault"))
}

pub fn validate_optional_pem(
    value: &Option<Zeroizing<String>>,
    begin_markers: &[&str],
    label: &str,
) -> CoreResult<()> {
    let Some(value) = value else {
        return Ok(());
    };
    if value.is_empty() || value.len() > MAX_TLS_SECRET_BYTES {
        return Err(CoreError::invalid(format!(
            "{label} must be between 1 byte and 2 MiB"
        )));
    }
    if !begin_markers.iter().any(|marker| value.contains(marker)) || !value.contains("-----END ") {
        return Err(CoreError::invalid(format!("{label} must be PEM encoded")));
    }
    Ok(())
}

pub fn store_secret(id: &str, kind: &str, value: &Zeroizing<String>) -> CoreResult<()> {
    entry(id, kind)?.set_password(value.as_str()).map_err(|_| {
        CoreError::new(
            ErrorKind::Keyring,
            "Failed to store TLS material in the operating-system vault",
        )
    })
}

pub fn delete_secret(id: &str, kind: &str) -> CoreResult<()> {
    match entry(id, kind)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(_) => Err(CoreError::new(
            ErrorKind::Keyring,
            "Failed to delete TLS material from the operating-system vault",
        )),
    }
}

pub async fn save_tls_certificate(
    state: &AppState,
    name: String,
    ca_certificate: Option<String>,
    client_certificate: Option<String>,
    client_key: Option<String>,
) -> CoreResult<String> {
    if name.trim().is_empty() || name.len() > 128 || name.chars().any(char::is_control) {
        return Err("TLS profile name must be between 1 and 128 printable characters".into());
    }

    let ca_certificate = ca_certificate
        .filter(|value| !value.trim().is_empty())
        .map(Zeroizing::new);
    let client_certificate = client_certificate
        .filter(|value| !value.trim().is_empty())
        .map(Zeroizing::new);
    let client_key = client_key
        .filter(|value| !value.trim().is_empty())
        .map(Zeroizing::new);

    validate_optional_pem(
        &ca_certificate,
        &["-----BEGIN CERTIFICATE-----"],
        "CA bundle",
    )?;
    validate_optional_pem(
        &client_certificate,
        &["-----BEGIN CERTIFICATE-----"],
        "Client certificate",
    )?;
    validate_optional_pem(
        &client_key,
        &[
            "-----BEGIN PRIVATE KEY-----",
            "-----BEGIN RSA PRIVATE KEY-----",
            "-----BEGIN EC PRIVATE KEY-----",
        ],
        "Client private key",
    )?;

    if client_certificate.is_some() != client_key.is_some() {
        return Err("A client certificate and its private key must be stored together".into());
    }
    if ca_certificate.is_none() && client_certificate.is_none() {
        return Err("Store a CA bundle, a client certificate/key pair, or both".into());
    }

    let id = Uuid::new_v4().to_string();
    let mut stored_kinds = Vec::new();
    for (kind, value) in [
        ("ca", ca_certificate.as_ref()),
        ("cert", client_certificate.as_ref()),
        ("key", client_key.as_ref()),
    ] {
        if let Some(value) = value {
            if let Err(error) = store_secret(&id, kind, value) {
                for stored_kind in stored_kinds {
                    let _ = delete_secret(&id, stored_kind);
                }
                return Err(error);
            }
            stored_kinds.push(kind);
        }
    }

    let insert = sqlx::query(
        "INSERT INTO tls_certificates (
            id, name, has_ca_certificate, has_client_certificate, has_client_key
         ) VALUES (?, ?, ?, ?, ?)",
    )
    .bind(&id)
    .bind(name.trim())
    .bind(ca_certificate.is_some())
    .bind(client_certificate.is_some())
    .bind(client_key.is_some())
    .execute(&state.db)
    .await;

    if let Err(error) = insert {
        for kind in stored_kinds {
            let _ = delete_secret(&id, kind);
        }
        return Err(CoreError::from(error).context("Failed to save TLS profile metadata"));
    }

    Ok(id)
}

pub async fn list_tls_certificates(state: &AppState) -> CoreResult<Vec<TlsCertificate>> {
    sqlx::query_as::<_, TlsCertificate>(
        "SELECT id, name, has_ca_certificate, has_client_certificate, has_client_key,
         datetime(created_at) AS created_at
         FROM tls_certificates ORDER BY created_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .map_err(|error| CoreError::from(error).context("Failed to list TLS profiles"))
}

pub async fn delete_tls_certificate(state: &AppState, id: String) -> CoreResult<()> {
    Uuid::parse_str(&id).map_err(|_| CoreError::invalid("Invalid TLS certificate ID"))?;
    for kind in ["ca", "cert", "key"] {
        delete_secret(&id, kind)?;
    }
    sqlx::query("DELETE FROM tls_certificates WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|error| CoreError::from(error).context("Failed to delete TLS profile metadata"))?;
    Ok(())
}

pub fn read_secret(id: &str, kind: &str, present: bool) -> CoreResult<Option<Zeroizing<String>>> {
    if !present {
        return Ok(None);
    }
    entry(id, kind)?
        .get_password()
        .map(Zeroizing::new)
        .map(Some)
        .map_err(|_| {
            CoreError::new(
                ErrorKind::Keyring,
                "TLS material is missing from the operating-system vault",
            )
        })
}

pub async fn get_tls_material(
    state: &AppState,
    tls_certificate_id: Option<&str>,
) -> CoreResult<TlsMaterial> {
    let Some(id) = tls_certificate_id else {
        return Ok(TlsMaterial::default());
    };
    Uuid::parse_str(id).map_err(|_| CoreError::invalid("Invalid TLS certificate ID"))?;
    let metadata = sqlx::query_as::<_, TlsCertificate>(
        "SELECT id, name, has_ca_certificate, has_client_certificate, has_client_key,
         datetime(created_at) AS created_at FROM tls_certificates WHERE id = ?",
    )
    .bind(id)
    .fetch_one(&state.db)
    .await
    .map_err(|_| CoreError::not_found("TLS profile not found"))?;

    Ok(TlsMaterial {
        ca_certificate: read_secret(id, "ca", metadata.has_ca_certificate)?,
        client_certificate: read_secret(id, "cert", metadata.has_client_certificate)?,
        client_key: read_secret(id, "key", metadata.has_client_key)?,
    })
}
