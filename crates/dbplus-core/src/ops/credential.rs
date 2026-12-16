use crate::db::AppState;
use crate::features::engines::Engine;
use crate::models::Credential;
use crate::{CoreError, CoreResult};
use keyring::Entry;
use uuid::Uuid;
use zeroize::Zeroizing;

pub const SERVICE_NAME: &str = "com.dbplus.sqlclient";

pub const MAX_SECRET_BYTES: usize = 64 * 1024;

pub fn validate_credential_fields(name: &str, username: &str, password: &str) -> CoreResult<()> {
    if name.trim().is_empty() || name.len() > 128 {
        return Err(CoreError::invalid(
            "Credential name must be between 1 and 128 characters",
        ));
    }
    if username.trim().is_empty() || username.len() > 256 || username.chars().any(char::is_control)
    {
        return Err(CoreError::invalid("Credential username is invalid"));
    }
    if password.len() > MAX_SECRET_BYTES {
        return Err(CoreError::invalid(
            "Credential password exceeds the 64 KiB safety limit",
        ));
    }
    Ok(())
}

pub async fn save_credential(
    state: &AppState,
    name: String,
    username: String,
    password: String,
) -> CoreResult<String> {
    let password = Zeroizing::new(password);
    validate_credential_fields(&name, &username, &password)?;
    // Generate a unique ID for this credential
    let id = Uuid::new_v4().to_string();

    // Store password in OS keyring
    let entry = Entry::new(SERVICE_NAME, &id)
        .map_err(|e| CoreError::from(e).context("Failed to create keyring entry"))?;

    entry
        .set_password(password.as_str())
        .map_err(|e| CoreError::from(e).context("Failed to store password in keyring"))?;

    // Store credential metadata in SQLite (not the password!)
    if let Err(error) = sqlx::query("INSERT INTO credentials (id, name, username) VALUES (?, ?, ?)")
        .bind(&id)
        .bind(&name)
        .bind(&username)
        .execute(&state.db)
        .await
    {
        let _ = entry.delete_credential();
        return Err(CoreError::from(error).context("Failed to save credential"));
    }

    Ok(id)
}

pub async fn list_credentials(state: &AppState) -> CoreResult<Vec<Credential>> {
    sqlx::query_as::<_, Credential>(
        "SELECT id, name, username, datetime(created_at) as created_at FROM credentials ORDER BY created_at DESC"
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| CoreError::from(e).context("Failed to list credentials"))
}

pub async fn delete_credential(state: &AppState, id: String) -> CoreResult<()> {
    Uuid::parse_str(&id).map_err(|_| CoreError::invalid("Invalid credential ID"))?;
    // Delete from keyring
    let entry = Entry::new(SERVICE_NAME, &id)
        .map_err(|e| CoreError::from(e).context("Failed to access keyring"))?;

    if let Err(error) = entry.delete_credential() {
        if !matches!(error, keyring::Error::NoEntry) {
            return Err(CoreError::from(error).context("Failed to delete password from keyring"));
        }
    }

    // Delete from database
    sqlx::query("DELETE FROM credentials WHERE id = ?")
        .bind(&id)
        .execute(&state.db)
        .await
        .map_err(|e| CoreError::from(e).context("Failed to delete credential"))?;

    Ok(())
}

pub fn get_password_from_keyring(credential_id: &str) -> CoreResult<String> {
    Uuid::parse_str(credential_id).map_err(|_| CoreError::invalid("Invalid credential ID"))?;
    let entry = Entry::new(SERVICE_NAME, credential_id)
        .map_err(|e| CoreError::from(e).context("Failed to access keyring"))?;

    entry
        .get_password()
        .map_err(|e| CoreError::from(e).context("Failed to retrieve password"))
}

pub fn build_connection_string(
    engine: Engine,
    host: &str,
    port: i32,
    database_name: Option<&str>,
    username: Option<&str>,
    password: Option<&str>,
    ssl_mode: Option<&str>,
) -> CoreResult<String> {
    let mut url = match engine {
        Engine::Mysql => "mysql://".to_string(),
        Engine::Postgres => "postgres://".to_string(),
        Engine::Sqlite => return Ok(format!("sqlite://{}", host)),
        _ => return Err(CoreError::not_supported("Unsupported database type")),
    };

    // Add credentials if present
    if let (Some(user), Some(pass)) = (username, password) {
        url.push_str(&format!(
            "{}:{}@",
            urlencoding::encode(user),
            urlencoding::encode(pass)
        ));
    } else if let Some(user) = username {
        url.push_str(&format!("{}@", urlencoding::encode(user)));
    }

    // Add host and port
    url.push_str(&format!("{}:{}", host, port));

    // Add database name if present
    if let Some(db) = database_name {
        url.push_str(&format!("/{}", urlencoding::encode(db)));
    }

    // Add SSL mode if present
    if let Some(ssl) = ssl_mode {
        url.push_str(&format!("?sslmode={}", urlencoding::encode(ssl)));
    }

    Ok(url)
}
