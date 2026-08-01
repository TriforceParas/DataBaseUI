use crate::db::AppState;
use crate::models::Credential;
use keyring::Entry;
use tauri::State;
use uuid::Uuid;
use zeroize::Zeroizing;

const SERVICE_NAME: &str = "com.dbplus.sqlclient";
const MAX_SECRET_BYTES: usize = 64 * 1024;

fn validate_credential_fields(name: &str, username: &str, password: &str) -> Result<(), String> {
    if name.trim().is_empty() || name.len() > 128 {
        return Err("Credential name must be between 1 and 128 characters".to_string());
    }
    if username.trim().is_empty() || username.len() > 256 || username.chars().any(char::is_control)
    {
        return Err("Credential username is invalid".to_string());
    }
    if password.len() > MAX_SECRET_BYTES {
        return Err("Credential password exceeds the 64 KiB safety limit".to_string());
    }
    Ok(())
}

/// Store a credential in the OS keyring
#[tauri::command]
pub async fn save_credential(
    state: State<'_, AppState>,
    name: String,
    username: String,
    password: String,
) -> Result<String, String> {
    let password = Zeroizing::new(password);
    validate_credential_fields(&name, &username, &password)?;
    // Generate a unique ID for this credential
    let id = Uuid::new_v4().to_string();

    // Store password in OS keyring
    let entry = Entry::new(SERVICE_NAME, &id)
        .map_err(|e| format!("Failed to create keyring entry: {}", e))?;

    entry
        .set_password(password.as_str())
        .map_err(|e| format!("Failed to store password in keyring: {}", e))?;

    // Store credential metadata in SQLite (not the password!)
    if let Err(error) = sqlx::query("INSERT INTO credentials (id, name, username) VALUES (?, ?, ?)")
        .bind(&id)
        .bind(&name)
        .bind(&username)
        .execute(&state.db)
        .await
    {
        let _ = entry.delete_credential();
        return Err(format!("Failed to save credential: {}", error));
    }

    Ok(id)
}

/// List all credentials (without passwords)
#[tauri::command]
pub async fn list_credentials(state: State<'_, AppState>) -> Result<Vec<Credential>, String> {
    sqlx::query_as::<_, Credential>(
        "SELECT id, name, username, datetime(created_at) as created_at FROM credentials ORDER BY created_at DESC"
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| format!("Failed to list credentials: {}", e))
}

/// Delete a credential from both keyring and database
#[tauri::command]
pub async fn delete_credential(state: State<'_, AppState>, id: String) -> Result<(), String> {
    Uuid::parse_str(&id).map_err(|_| "Invalid credential ID".to_string())?;
    // Delete from keyring
    let entry =
        Entry::new(SERVICE_NAME, &id).map_err(|e| format!("Failed to access keyring: {}", e))?;

    if let Err(error) = entry.delete_credential() {
        if !matches!(error, keyring::Error::NoEntry) {
            return Err(format!("Failed to delete password from keyring: {}", error));
        }
    }

    // Delete from database
    sqlx::query("DELETE FROM credentials WHERE id = ?")
        .bind(&id)
        .execute(&state.db)
        .await
        .map_err(|e| format!("Failed to delete credential: {}", e))?;

    Ok(())
}

/// Update a credential (name, username, and optionally password)
#[tauri::command]
pub async fn update_credential(
    state: State<'_, AppState>,
    id: String,
    name: String,
    username: String,
    password: Option<String>,
) -> Result<(), String> {
    Uuid::parse_str(&id).map_err(|_| "Invalid credential ID".to_string())?;
    if name.trim().is_empty() || name.len() > 128 {
        return Err("Credential name must be between 1 and 128 characters".to_string());
    }
    if username.trim().is_empty() || username.len() > 256 || username.chars().any(char::is_control)
    {
        return Err("Credential username is invalid".to_string());
    }
    // If password provided, update in keyring
    if let Some(pwd) = password {
        let pwd = Zeroizing::new(pwd);
        if pwd.len() > MAX_SECRET_BYTES {
            return Err("Credential password exceeds the 64 KiB safety limit".to_string());
        }
        let entry = Entry::new(SERVICE_NAME, &id)
            .map_err(|e| format!("Failed to access keyring: {}", e))?;

        entry
            .set_password(pwd.as_str())
            .map_err(|e| format!("Failed to update password: {}", e))?;
    }

    // Update metadata in database
    sqlx::query("UPDATE credentials SET name = ?, username = ? WHERE id = ?")
        .bind(&name)
        .bind(&username)
        .bind(&id)
        .execute(&state.db)
        .await
        .map_err(|e| format!("Failed to update credential: {}", e))?;

    Ok(())
}

/// Get password from keyring (internal use only, not exposed to frontend directly)
pub fn get_password_from_keyring(credential_id: &str) -> Result<String, String> {
    Uuid::parse_str(credential_id).map_err(|_| "Invalid credential ID".to_string())?;
    let entry = Entry::new(SERVICE_NAME, credential_id)
        .map_err(|e| format!("Failed to access keyring: {}", e))?;

    entry
        .get_password()
        .map_err(|e| format!("Failed to retrieve password: {}", e))
}

/// Build a connection string from connection metadata and credentials
pub fn build_connection_string(
    db_type: &str,
    host: &str,
    port: i32,
    database_name: Option<&str>,
    username: Option<&str>,
    password: Option<&str>,
    ssl_mode: Option<&str>,
) -> Result<String, String> {
    let mut url = match db_type {
        "mysql" => "mysql://".to_string(),
        "postgres" => "postgres://".to_string(),
        "sqlite" => return Ok(format!("sqlite://{}", host)),
        _ => return Err("Unsupported database type".to_string()),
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
