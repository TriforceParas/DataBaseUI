use crate::db::AppState;
use crate::models::SshKey;
use crate::{CoreError, CoreResult, ErrorKind};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use keyring::Entry;
use std::fs::OpenOptions;
use std::io::Write;
use std::net::TcpListener as StdTcpListener;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;
use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use uuid::Uuid;
use zeroize::Zeroizing;

pub const SSH_KEY_SERVICE: &str = "com.dbplus.sqlclient.ssh-keys";

pub const SSH_PASSPHRASE_SERVICE: &str = "com.dbplus.sqlclient.ssh-passphrases";

pub const MAX_PRIVATE_KEY_BYTES: usize = 1024 * 1024;

pub const MAX_PASSPHRASE_BYTES: usize = 64 * 1024;

pub fn private_key_is_encrypted(private_key: &str) -> CoreResult<bool> {
    if private_key.contains("-----BEGIN ENCRYPTED PRIVATE KEY-----")
        || private_key.contains("Proc-Type: 4,ENCRYPTED")
    {
        return Ok(true);
    }
    if !private_key.contains("-----BEGIN OPENSSH PRIVATE KEY-----") {
        return Ok(false);
    }

    let encoded: String = private_key
        .lines()
        .filter(|line| !line.starts_with("-----"))
        .map(str::trim)
        .collect();
    let decoded = STANDARD
        .decode(encoded)
        .map_err(|_| CoreError::invalid("The OpenSSH private key payload is invalid"))?;
    const MAGIC: &[u8] = b"openssh-key-v1\0";
    if !decoded.starts_with(MAGIC) || decoded.len() < MAGIC.len() + 4 {
        return Err(CoreError::invalid(
            "The OpenSSH private key header is invalid",
        ));
    }
    let offset = MAGIC.len();
    let length = u32::from_be_bytes(
        decoded[offset..offset + 4]
            .try_into()
            .map_err(|_| CoreError::invalid("The OpenSSH private key header is invalid"))?,
    ) as usize;
    let start = offset + 4;
    let end = start.saturating_add(length);
    let cipher = decoded
        .get(start..end)
        .and_then(|value| std::str::from_utf8(value).ok())
        .ok_or_else(|| CoreError::invalid("The OpenSSH private key cipher header is invalid"))?;
    Ok(cipher != "none")
}

pub struct TemporaryKeyFile(PathBuf);

impl Drop for TemporaryKeyFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

pub fn validate_host(value: &str, field: &str) -> CoreResult<()> {
    if value.is_empty()
        || value.len() > 253
        || value.starts_with('-')
        || !value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_' | ':' | '[' | ']'))
    {
        return Err(CoreError::invalid(format!("Invalid {}", field)));
    }
    Ok(())
}

pub fn validate_username(value: &str) -> CoreResult<()> {
    if value.is_empty()
        || value.len() > 128
        || value.starts_with('-')
        || !value
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_' | '@'))
    {
        return Err(CoreError::invalid("Invalid SSH username"));
    }
    Ok(())
}

pub async fn save_ssh_key(
    state: &AppState,
    name: String,
    private_key: String,
    passphrase: Option<String>,
) -> CoreResult<String> {
    let private_key = Zeroizing::new(private_key);
    let passphrase = passphrase
        .filter(|value| !value.is_empty())
        .map(Zeroizing::new);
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
    if passphrase
        .as_ref()
        .is_some_and(|value| value.len() > MAX_PASSPHRASE_BYTES)
    {
        return Err("SSH key passphrase exceeds the 64 KiB safety limit".into());
    }
    let is_encrypted = private_key_is_encrypted(private_key.as_str())?;
    if is_encrypted && passphrase.is_none() {
        return Err("This private key is encrypted; its passphrase is required".into());
    }
    if !is_encrypted && passphrase.is_some() {
        return Err("This private key is not encrypted; leave the passphrase empty".into());
    }

    let id = Uuid::new_v4().to_string();
    let entry = Entry::new(SSH_KEY_SERVICE, &id)
        .map_err(|e| CoreError::from(e).context("Failed to access the OS vault"))?;
    entry
        .set_password(private_key.as_str())
        .map_err(|e| CoreError::from(e).context("Failed to store SSH key in the OS vault"))?;

    let passphrase_entry = Entry::new(SSH_PASSPHRASE_SERVICE, &id).map_err(|_| {
        CoreError::new(
            ErrorKind::Keyring,
            "Failed to access the SSH passphrase vault",
        )
    })?;
    if let Some(passphrase) = &passphrase {
        if let Err(error) = passphrase_entry.set_password(passphrase.as_str()) {
            let _ = entry.delete_credential();
            return Err(CoreError::from(error).context("Failed to store SSH key passphrase"));
        }
    }

    if let Err(error) = validate_stored_private_key(&id, private_key.as_str(), is_encrypted).await {
        let _ = entry.delete_credential();
        let _ = passphrase_entry.delete_credential();
        return Err(error);
    }

    if let Err(error) = sqlx::query(
        "INSERT INTO ssh_keys (id, name, public_key_fingerprint, is_encrypted)
         VALUES (?, ?, NULL, ?)",
    )
    .bind(&id)
    .bind(name.trim())
    .bind(is_encrypted)
    .execute(&state.db)
    .await
    {
        let _ = entry.delete_credential();
        let _ = passphrase_entry.delete_credential();
        return Err(CoreError::from(error).context("Failed to save SSH key metadata"));
    }

    Ok(id)
}

pub async fn validate_stored_private_key(
    key_id: &str,
    private_key: &str,
    is_encrypted: bool,
) -> CoreResult<()> {
    let key_file = write_temporary_key(private_key)?;
    let mut command = Command::new("ssh-keygen");
    command
        .args(["-y", "-f", &key_file.0.to_string_lossy()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if is_encrypted {
        let askpass = std::env::current_exe()
            .map_err(|_| CoreError::other("Failed to locate the DB+ SSH passphrase helper"))?;
        command
            .env("SSH_ASKPASS", askpass)
            .env("SSH_ASKPASS_REQUIRE", "force")
            .env("DISPLAY", "dbplus-askpass")
            .env("DBPLUS_SSH_ASKPASS_KEY_ID", key_id);
    }
    let status = tokio::time::timeout(Duration::from_secs(15), command.status())
        .await
        .map_err(|_| CoreError::timeout("SSH key validation timed out"))?
        .map_err(|_| {
            CoreError::invalid("OpenSSH ssh-keygen is required to validate private keys")
        })?;
    if !status.success() {
        return Err(CoreError::invalid(
            "The SSH private key or its passphrase is invalid",
        ));
    }
    Ok(())
}

pub async fn list_ssh_keys(state: &AppState) -> CoreResult<Vec<SshKey>> {
    sqlx::query_as::<_, SshKey>(
        "SELECT id, name, public_key_fingerprint, is_encrypted,
         datetime(created_at) as created_at
         FROM ssh_keys ORDER BY created_at DESC",
    )
    .fetch_all(&state.db)
    .await
    .map_err(|e| CoreError::from(e).context("Failed to list SSH keys"))
}

pub async fn delete_ssh_key(state: &AppState, id: String) -> CoreResult<()> {
    Uuid::parse_str(&id).map_err(|_| CoreError::invalid("Invalid SSH key ID"))?;
    let entry = Entry::new(SSH_KEY_SERVICE, &id)
        .map_err(|e| CoreError::from(e).context("Failed to access the OS vault"))?;
    if let Err(error) = entry.delete_credential() {
        if !matches!(error, keyring::Error::NoEntry) {
            return Err(CoreError::from(error).context("Failed to delete SSH key from OS vault"));
        }
    }
    let passphrase_entry = Entry::new(SSH_PASSPHRASE_SERVICE, &id).map_err(|_| {
        CoreError::new(
            ErrorKind::Keyring,
            "Failed to access the SSH passphrase vault",
        )
    })?;
    if let Err(error) = passphrase_entry.delete_credential() {
        if !matches!(error, keyring::Error::NoEntry) {
            return Err(CoreError::other(
                "Failed to delete SSH passphrase from the OS vault",
            ));
        }
    }
    sqlx::query("DELETE FROM ssh_keys WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|e| CoreError::from(e).context("Failed to delete SSH key metadata"))?;
    Ok(())
}

pub fn get_private_key(key_id: &str) -> CoreResult<Zeroizing<String>> {
    Uuid::parse_str(key_id).map_err(|_| CoreError::invalid("Invalid SSH key ID"))?;
    Entry::new(SSH_KEY_SERVICE, key_id)
        .map_err(|e| CoreError::from(e).context("Failed to access SSH key vault"))?
        .get_password()
        .map(Zeroizing::new)
        .map_err(|e| CoreError::from(e).context("Failed to retrieve SSH private key"))
}

pub fn has_passphrase(key_id: &str) -> CoreResult<bool> {
    Uuid::parse_str(key_id).map_err(|_| CoreError::invalid("Invalid SSH key ID"))?;
    let entry = Entry::new(SSH_PASSPHRASE_SERVICE, key_id).map_err(|_| {
        CoreError::new(
            ErrorKind::Keyring,
            "Failed to access the SSH passphrase vault",
        )
    })?;
    match entry.get_password() {
        Ok(passphrase) => {
            let passphrase = Zeroizing::new(passphrase);
            Ok(!passphrase.is_empty())
        }
        Err(keyring::Error::NoEntry) => Ok(false),
        Err(_) => Err(CoreError::other("Failed to retrieve SSH key passphrase")),
    }
}

pub fn run_askpass_helper(key_id: &str) -> CoreResult<()> {
    Uuid::parse_str(key_id).map_err(|_| CoreError::invalid("Invalid SSH key ID"))?;
    let passphrase = Entry::new(SSH_PASSPHRASE_SERVICE, key_id)
        .map_err(|_| {
            CoreError::new(
                ErrorKind::Keyring,
                "Failed to access the SSH passphrase vault",
            )
        })?
        .get_password()
        .map(Zeroizing::new)
        .map_err(|_| CoreError::new(ErrorKind::Keyring, "SSH key passphrase is unavailable"))?;
    use std::io::Write as _;
    std::io::stdout()
        .write_all(passphrase.as_bytes())
        .map_err(|_| CoreError::other("Failed to provide the SSH key passphrase"))
}

pub fn write_temporary_key(private_key: &str) -> CoreResult<TemporaryKeyFile> {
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
        .map_err(|e| CoreError::from(e).context("Failed to prepare SSH key"))?;
    file.write_all(private_key.as_bytes())
        .map_err(|e| CoreError::from(e).context("Failed to prepare SSH key"))?;
    file.sync_all()
        .map_err(|e| CoreError::from(e).context("Failed to secure SSH key file"))?;
    Ok(TemporaryKeyFile(path))
}

pub struct SshTunnelConfig<'a> {
    ssh_host: &'a str,
    ssh_port: i32,
    ssh_username: &'a str,
    ssh_key_id: Option<&'a str>,
    auth_method: &'a str,
    host_key_policy: &'a str,
    database_host: &'a str,
    database_port: i32,
    timeout_seconds: u64,
}

pub async fn open_tunnel(config: SshTunnelConfig<'_>) -> CoreResult<(u16, Arc<Mutex<Child>>)> {
    let SshTunnelConfig {
        ssh_host,
        ssh_port,
        ssh_username,
        ssh_key_id,
        auth_method,
        host_key_policy,
        database_host,
        database_port,
        timeout_seconds,
    } = config;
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
    if !matches!(auth_method, "key" | "agent") {
        return Err("Unsupported SSH authentication method".into());
    }
    let (key_file, key_id, uses_passphrase) = if auth_method == "key" {
        let key_id = ssh_key_id.ok_or("A vaulted SSH key is required")?;
        let private_key = get_private_key(key_id)?;
        let file = write_temporary_key(private_key.as_str())?;
        (Some(file), Some(key_id), has_passphrase(key_id)?)
    } else {
        (None, None, false)
    };

    let reservation = StdTcpListener::bind(("127.0.0.1", 0))
        .map_err(|e| CoreError::from(e).context("Failed to allocate local tunnel port"))?;
    let local_port = reservation.local_addr().map_err(CoreError::from)?.port();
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
        .args(["-L", &forwarding])
        .args(["-o", "ClearAllForwardings=yes"])
        .args(["-o", "ExitOnForwardFailure=yes"])
        .args(["-o", &format!("ConnectTimeout={timeout_seconds}")])
        .args(["-o", "ServerAliveInterval=30"])
        .args(["-o", "ServerAliveCountMax=3"])
        .args(["-o", "PasswordAuthentication=no"])
        .args(["-o", "KbdInteractiveAuthentication=no"])
        .args(["-o", "PreferredAuthentications=publickey"])
        .args(["-o", &format!("StrictHostKeyChecking={}", policy)])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());

    if let Some(key_file) = &key_file {
        command
            .args(["-i", &key_file.0.to_string_lossy()])
            .args(["-o", "IdentitiesOnly=yes"]);
    }
    if uses_passphrase {
        let askpass = std::env::current_exe()
            .map_err(|_| CoreError::other("Failed to locate the DB+ SSH passphrase helper"))?;
        command
            .env("SSH_ASKPASS", askpass)
            .env("SSH_ASKPASS_REQUIRE", "force")
            .env("DISPLAY", "dbplus-askpass")
            .env("DBPLUS_SSH_ASKPASS_KEY_ID", key_id.unwrap_or_default())
            .args(["-o", "BatchMode=no"]);
    } else {
        command.args(["-o", "BatchMode=yes"]);
    }
    command.arg(destination);

    let mut child = command.spawn().map_err(|e| {
        format!(
            "Failed to start OpenSSH (ensure the 'ssh' client is installed): {}",
            e
        )
    })?;

    let mut ready = false;
    let attempts = timeout_seconds.saturating_mul(20).clamp(60, 2_400);
    for _ in 0..attempts {
        if let Some(status) = child
            .try_wait()
            .map_err(|e| CoreError::from(e).context("Failed to monitor SSH tunnel"))?
        {
            let mut detail = String::new();
            if let Some(mut stderr) = child.stderr.take() {
                let _ = (&mut stderr)
                    .take(16 * 1024)
                    .read_to_string(&mut detail)
                    .await;
            }
            return Err(CoreError::other(format!(
                "SSH tunnel exited with {}: {}",
                status,
                detail.trim()
            )));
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
) -> CoreResult<(String, i32, Option<Arc<Mutex<Child>>>)> {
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
    let ssh_key_id = connection.ssh_key_id.as_deref();
    let (local_port, tunnel) = open_tunnel(SshTunnelConfig {
        ssh_host,
        ssh_port: connection.ssh_port.unwrap_or(22),
        ssh_username,
        ssh_key_id,
        auth_method: &connection.ssh_auth_method,
        host_key_policy: connection
            .ssh_host_key_policy
            .as_deref()
            .unwrap_or("strict"),
        database_host: &connection.host,
        database_port: connection.port,
        timeout_seconds: connection.ssh_timeout_seconds as u64,
    })
    .await?;

    Ok(("127.0.0.1".into(), i32::from(local_port), Some(tunnel)))
}

#[cfg(test)]
mod tests {
    use super::private_key_is_encrypted;
    use base64::{engine::general_purpose::STANDARD, Engine as _};

    fn openssh_key(cipher: &str) -> String {
        let mut payload = b"openssh-key-v1\0".to_vec();
        payload.extend_from_slice(&(cipher.len() as u32).to_be_bytes());
        payload.extend_from_slice(cipher.as_bytes());
        format!(
            "-----BEGIN OPENSSH PRIVATE KEY-----\n{}\n-----END OPENSSH PRIVATE KEY-----",
            STANDARD.encode(payload)
        )
    }

    #[test]
    fn detects_encrypted_private_key_formats() {
        assert!(private_key_is_encrypted(&openssh_key("aes256-ctr")).unwrap());
        assert!(!private_key_is_encrypted(&openssh_key("none")).unwrap());
        assert!(private_key_is_encrypted(
            "-----BEGIN ENCRYPTED PRIVATE KEY-----\nAA==\n-----END ENCRYPTED PRIVATE KEY-----"
        )
        .unwrap());
        assert!(!private_key_is_encrypted(
            "-----BEGIN PRIVATE KEY-----\nAA==\n-----END PRIVATE KEY-----"
        )
        .unwrap());
    }
}
