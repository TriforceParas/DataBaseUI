use crate::db::AppState;
use crate::models::SshKey;
use keyring::Entry;
use std::fs::OpenOptions;
use std::io::Write;
use std::net::TcpListener as StdTcpListener;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tauri::State;
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use uuid::Uuid;
use zeroize::Zeroizing;

const SSH_KEY_SERVICE: &str = "com.dbplus.sqlclient.ssh-keys";
const MAX_PRIVATE_KEY_BYTES: usize = 1024 * 1024;

struct TemporaryKeyFile(PathBuf);

impl Drop for TemporaryKeyFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

fn validate_host(value: &str, field: &str) -> Result<(), String> {
    if value.is_empty()
        || value.len() > 253
        || value.starts_with('-')
        || !value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_' | ':' | '[' | ']'))
    {
        return Err(format!("Invalid {}", field));
    }
    Ok(())
}

fn validate_username(value: &str) -> Result<(), String> {
    if value.is_empty()
        || value.len() > 128
        || value.starts_with('-')
        || !value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_' | '@'))
    {
        return Err("Invalid SSH username".to_string());
    }
    Ok(())
}

#[tauri::command]
pub async fn save_ssh_key(
    state: State<'_, AppState>,
    name: String,
    private_key: String,
) -> Result<String, String> {
    let private_key = Zeroizing::new(private_key);
    if name.trim().is_empty()
        || name.len() > 128
        || name.chars().any(char::is_control)
        || private_key.len() > MAX_PRIVATE_KEY_BYTES
        || !private_key.contains("-----BEGIN ")
        || !private_key.contains("PRIVATE KEY-----")
        || !private_key.contains("-----END ")
    {
        return Err("A name and a valid OpenSSH/PEM private key are required".into());
    }

    let id = Uuid::new_v4().to_string();
    let entry = Entry::new(SSH_KEY_SERVICE, &id)
        .map_err(|e| format!("Failed to access the OS vault: {}", e))?;
    entry
        .set_password(private_key.as_str())
        .map_err(|e| format!("Failed to store SSH key in the OS vault: {}", e))?;

    if let Err(error) =
        sqlx::query("INSERT INTO ssh_keys (id, name, public_key_fingerprint) VALUES (?, ?, NULL)")
            .bind(&id)
            .bind(name.trim())
            .execute(&state.db)
            .await
    {
        let _ = entry.delete_credential();
        return Err(format!("Failed to save SSH key metadata: {}", error));
    }

    Ok(id)
}

#[tauri::command]
pub async fn list_ssh_keys(state: State<'_, AppState>) -> Result<Vec<SshKey>, String> {
    sqlx::query_as::<_, SshKey>(
        "SELECT id, name, public_key_fingerprint, datetime(created_at) as created_at
         FROM ssh_keys ORDER BY created_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| format!("Failed to list SSH keys: {}", e))
}

#[tauri::command]
pub async fn delete_ssh_key(state: State<'_, AppState>, id: String) -> Result<(), String> {
    Uuid::parse_str(&id).map_err(|_| "Invalid SSH key ID".to_string())?;
    let entry = Entry::new(SSH_KEY_SERVICE, &id)
        .map_err(|e| format!("Failed to access the OS vault: {}", e))?;
    if let Err(error) = entry.delete_credential() {
        if !matches!(error, keyring::Error::NoEntry) {
            return Err(format!("Failed to delete SSH key from OS vault: {}", error));
        }
    }
    sqlx::query("DELETE FROM ssh_keys WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|e| format!("Failed to delete SSH key metadata: {}", e))?;
    Ok(())
}

fn get_private_key(key_id: &str) -> Result<Zeroizing<String>, String> {
    Uuid::parse_str(key_id).map_err(|_| "Invalid SSH key ID".to_string())?;
    Entry::new(SSH_KEY_SERVICE, key_id)
        .map_err(|e| format!("Failed to access SSH key vault: {}", e))?
        .get_password()
        .map(Zeroizing::new)
        .map_err(|e| format!("Failed to retrieve SSH private key: {}", e))
}

fn write_temporary_key(private_key: &str) -> Result<TemporaryKeyFile, String> {
    let path = std::env::temp_dir().join(format!("dbplus-ssh-{}.key", Uuid::new_v4()));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&path)
        .map_err(|e| format!("Failed to prepare SSH key: {}", e))?;
    file.write_all(private_key.as_bytes())
        .map_err(|e| format!("Failed to prepare SSH key: {}", e))?;
    file.sync_all()
        .map_err(|e| format!("Failed to secure SSH key file: {}", e))?;
    Ok(TemporaryKeyFile(path))
}

pub async fn open_tunnel(
    ssh_host: &str,
    ssh_port: i32,
    ssh_username: &str,
    ssh_key_id: &str,
    host_key_policy: &str,
    database_host: &str,
    database_port: i32,
) -> Result<(u16, Arc<Mutex<Child>>), String> {
    validate_host(ssh_host, "SSH host")?;
    validate_username(ssh_username)?;
    validate_host(database_host, "database host")?;
    if !(1..=65535).contains(&ssh_port) || !(1..=65535).contains(&database_port) {
        return Err("SSH and database ports must be between 1 and 65535".into());
    }

    let policy = match host_key_policy {
        "accept-new" => "accept-new",
        "strict" | "" => "yes",
        _ => return Err("Unsupported SSH host-key policy".into()),
    };
    let private_key = get_private_key(ssh_key_id)?;
    let key_path = write_temporary_key(private_key.as_str())?;

    let reservation = StdTcpListener::bind(("127.0.0.1", 0))
        .map_err(|e| format!("Failed to allocate local tunnel port: {}", e))?;
    let local_port = reservation.local_addr().map_err(|e| e.to_string())?.port();
    drop(reservation);

    let destination = format!("{}@{}", ssh_username, ssh_host);
    let forwarding = format!(
        "127.0.0.1:{}:{}:{}",
        local_port, database_host, database_port
    );
    let mut command = Command::new("ssh");
    command
        .kill_on_drop(true)
        .args(["-N", "-T", "-p", &ssh_port.to_string()])
        .args(["-i", &key_path.0.to_string_lossy()])
        .args(["-L", &forwarding])
        .args(["-o", "BatchMode=yes"])
        .args(["-o", "IdentitiesOnly=yes"])
        .args(["-o", "ClearAllForwardings=yes"])
        .args(["-o", "ExitOnForwardFailure=yes"])
        .args(["-o", "ConnectTimeout=10"])
        .args(["-o", "ServerAliveInterval=30"])
        .args(["-o", "ServerAliveCountMax=3"])
        .args(["-o", &format!("StrictHostKeyChecking={}", policy)])
        .arg(destination)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    let mut child = command.spawn().map_err(|e| {
        format!(
            "Failed to start OpenSSH (ensure the 'ssh' client is installed): {}",
            e
        )
    })?;

    let mut ready = false;
    for _ in 0..100 {
        if let Some(status) = child
            .try_wait()
            .map_err(|e| format!("Failed to monitor SSH tunnel: {}", e))?
        {
            let mut detail = String::new();
            if let Some(mut stderr) = child.stderr.take() {
                let _ = (&mut stderr)
                    .take(16 * 1024)
                    .read_to_string(&mut detail)
                    .await;
            }
            return Err(format!(
                "SSH tunnel exited with {}: {}",
                status,
                detail.trim()
            ));
        }
        if TcpStream::connect(("127.0.0.1", local_port)).await.is_ok() {
            ready = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    if !ready {
        let _ = child.kill().await;
        return Err("Timed out while establishing SSH tunnel".into());
    }

    Ok((local_port, Arc::new(Mutex::new(child))))
}

pub async fn tunnel_for_connection(
    connection: &crate::models::Connection,
) -> Result<(String, i32, Option<Arc<Mutex<Child>>>), String> {
    if !connection.ssh_enabled {
        return Ok((connection.host.clone(), connection.port, None));
    }

    let ssh_host = connection
        .ssh_host
        .as_deref()
        .ok_or("SSH host is required")?;
    let ssh_username = connection
        .ssh_username
        .as_deref()
        .ok_or("SSH username is required")?;
    let ssh_key_id = connection
        .ssh_key_id
        .as_deref()
        .ok_or("A vaulted SSH key is required")?;
    let (local_port, tunnel) = open_tunnel(
        ssh_host,
        connection.ssh_port.unwrap_or(22),
        ssh_username,
        ssh_key_id,
        connection
            .ssh_host_key_policy
            .as_deref()
            .unwrap_or("strict"),
        &connection.host,
        connection.port,
    )
    .await?;

    Ok(("127.0.0.1".into(), i32::from(local_port), Some(tunnel)))
}
