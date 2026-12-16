//! State and rules of the connection editor form, free of GPUI so every rule can be tested.

use dbplus_core::features::connection_url::parse_connection_url;
use dbplus_core::features::engines::{Capability, Engine};
use dbplus_core::models::Connection;
use dbplus_core::services::cloud_postgres::{
    is_transaction_pooler, supabase_endpoint, SupabaseEndpoint,
};

use super::presets::{self, CloudPreset};

pub const ENGINES: [Engine; 5] = [
    Engine::Mysql,
    Engine::Postgres,
    Engine::Sqlite,
    Engine::Mssql,
    Engine::Oracle,
];

pub const ENVIRONMENTS: [(&str, &str); 4] = [
    ("development", "Development"),
    ("test", "Test"),
    ("staging", "Staging"),
    ("production", "Production"),
];

/// Allowed range of a numeric field.
#[derive(Clone, Copy, Debug)]
pub struct Range {
    pub min: i64,
    pub max: i64,
}

pub const PORT: Range = Range { min: 1, max: 65535 };
pub const CONNECT_SECONDS: Range = Range { min: 3, max: 120 };
pub const QUERY_SECONDS: Range = Range { min: 1, max: 3600 };
pub const ROW_LIMIT: Range = Range {
    min: 100,
    max: 100_000,
};
pub const RESULT_MIB: Range = Range { min: 1, max: 100 };
pub const IDLE_SECONDS: Range = Range {
    min: 30,
    max: 86_400,
};
pub const SSH_SECONDS: Range = Range { min: 3, max: 120 };

/// What typing `raw` into a numeric field does: digits only (anything else is ignored), empty
/// becomes the minimum, and the value is clamped to the range (`boundedNumber`).
pub fn bounded_number(raw: &str, range: Range) -> Option<i64> {
    if !raw.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    if raw.is_empty() {
        return Some(range.min);
    }
    let value = raw.parse::<i64>().unwrap_or(range.max);
    Some(value.clamp(range.min, range.max))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidationError {
    pub title: &'static str,
    pub message: &'static str,
}

/// Outcome of "Fill fields".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UrlNotice {
    pub error: bool,
    pub text: String,
}

/// Everything the editor sends to the backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Payload {
    pub db_type: String,
    pub host: String,
    pub port: i32,
    pub database_name: Option<String>,
    pub credential_id: Option<String>,
    pub ssl_mode: Option<String>,
    pub tls_certificate_id: Option<String>,
    pub ssh_enabled: bool,
    pub ssh_host: Option<String>,
    pub ssh_port: Option<i32>,
    pub ssh_username: Option<String>,
    pub ssh_key_id: Option<String>,
    pub ssh_host_key_policy: Option<String>,
    pub ssh_auth_method: String,
    pub environment: String,
    pub read_only: bool,
    pub connect_timeout_seconds: i32,
    pub query_timeout_seconds: i32,
    pub query_row_limit: i32,
    pub query_result_limit_bytes: i32,
    pub idle_timeout_seconds: i32,
    pub ssh_timeout_seconds: i32,
    pub cloud_provider: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionForm {
    pub engine: Engine,
    pub name: String,
    pub host: String,
    pub port: i64,
    pub database_name: String,
    pub credential_id: String,
    pub ssl_mode: String,
    pub tls_certificate_id: String,
    pub cloud_preset_id: String,
    pub cloud_provider: Option<String>,
    pub environment: String,
    pub read_only: bool,
    pub ssh_enabled: bool,
    pub ssh_host: String,
    pub ssh_port: i64,
    pub ssh_username: String,
    pub ssh_key_id: String,
    /// `key` or `agent`.
    pub ssh_auth_method: String,
    /// `strict` or `accept-new`.
    pub ssh_host_key_policy: String,
    pub connect_timeout_seconds: i64,
    pub query_timeout_seconds: i64,
    pub query_row_limit: i64,
    pub query_result_limit_mb: i64,
    pub idle_timeout_seconds: i64,
    pub ssh_timeout_seconds: i64,
}

impl Default for ConnectionForm {
    fn default() -> Self {
        Self {
            engine: Engine::Mysql,
            name: String::new(),
            host: "localhost".into(),
            port: 3306,
            database_name: String::new(),
            credential_id: String::new(),
            ssl_mode: "preferred".into(),
            tls_certificate_id: String::new(),
            cloud_preset_id: String::new(),
            cloud_provider: None,
            environment: "development".into(),
            read_only: false,
            ssh_enabled: false,
            ssh_host: String::new(),
            ssh_port: 22,
            ssh_username: String::new(),
            ssh_key_id: String::new(),
            ssh_auth_method: "key".into(),
            ssh_host_key_policy: "strict".into(),
            connect_timeout_seconds: 15,
            query_timeout_seconds: 120,
            query_row_limit: 10_000,
            query_result_limit_mb: 10,
            idle_timeout_seconds: 600,
            ssh_timeout_seconds: 10,
        }
    }
}

fn none_if_empty(value: &str) -> Option<String> {
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

impl ConnectionForm {
    /// Prefills every field from a saved profile (editing).
    pub fn from_connection(connection: &Connection) -> Self {
        let engine = Engine::from_id(&connection.db_type).unwrap_or(Engine::Mysql);
        let defaults = Self::default();
        Self {
            engine,
            name: connection.name.clone(),
            host: connection.host.clone(),
            port: i64::from(connection.port),
            database_name: connection.database_name.clone().unwrap_or_default(),
            credential_id: connection.credential_id.clone().unwrap_or_default(),
            ssl_mode: connection
                .ssl_mode
                .clone()
                .or_else(|| {
                    engine
                        .definition()
                        .tls_modes
                        .first()
                        .map(|m| m.value.to_string())
                })
                .unwrap_or_default(),
            tls_certificate_id: connection.tls_certificate_id.clone().unwrap_or_default(),
            cloud_preset_id: presets::matching(connection.cloud_provider.as_deref(), engine)
                .map(|p| p.id.to_string())
                .unwrap_or_default(),
            cloud_provider: connection.cloud_provider.clone(),
            environment: connection.environment.clone(),
            read_only: connection.read_only,
            ssh_enabled: connection.ssh_enabled,
            ssh_host: connection.ssh_host.clone().unwrap_or_default(),
            ssh_port: connection.ssh_port.map_or(defaults.ssh_port, i64::from),
            ssh_username: connection.ssh_username.clone().unwrap_or_default(),
            ssh_key_id: connection.ssh_key_id.clone().unwrap_or_default(),
            ssh_auth_method: connection.ssh_auth_method.clone(),
            ssh_host_key_policy: connection
                .ssh_host_key_policy
                .clone()
                .unwrap_or_else(|| defaults.ssh_host_key_policy.clone()),
            connect_timeout_seconds: i64::from(connection.connect_timeout_seconds),
            query_timeout_seconds: i64::from(connection.query_timeout_seconds),
            query_row_limit: i64::from(connection.query_row_limit),
            query_result_limit_mb: (i64::from(connection.query_result_limit_bytes) as f64
                / (1024.0 * 1024.0))
                .round() as i64,
            idle_timeout_seconds: i64::from(connection.idle_timeout_seconds),
            ssh_timeout_seconds: i64::from(connection.ssh_timeout_seconds),
        }
    }

    pub fn supports(&self, capability: Capability) -> bool {
        self.engine.supports(capability)
    }

    /// Picks an engine: its default port and first TLS mode, no preset, and options the engine
    /// lacks are switched off.
    pub fn change_engine(&mut self, engine: Engine) {
        let definition = engine.definition();
        self.engine = engine;
        self.cloud_preset_id.clear();
        self.cloud_provider = None;
        self.port = i64::from(definition.default_port);
        self.ssl_mode = definition
            .tls_modes
            .first()
            .map(|m| m.value.to_string())
            .unwrap_or_default();
        if !engine.supports(Capability::TlsCertificates) {
            self.tls_certificate_id.clear();
        }
        if !engine.supports(Capability::SshTunnel) {
            self.ssh_enabled = false;
        }
    }

    /// Selecting a TLS mode by hand detaches the profile from any cloud preset.
    pub fn set_tls_mode(&mut self, mode: &str) {
        self.ssl_mode = mode.to_string();
        self.cloud_provider = None;
        self.cloud_preset_id.clear();
    }

    /// Applies a cloud preset ("" or an unknown id means custom / self-hosted).
    pub fn apply_preset(&mut self, id: &str) {
        self.cloud_preset_id = id.to_string();
        let Some(preset) = presets::by_id(id) else {
            self.cloud_provider = None;
            return;
        };
        self.cloud_provider = Some(preset.provider.to_string());
        self.engine = preset.engine;
        self.port = i64::from(preset.port);
        self.ssl_mode = preset.ssl_mode.to_string();
        if self.host == "localhost" {
            self.host.clear();
        }
    }

    pub fn preset(&self) -> Option<&'static CloudPreset> {
        presets::by_id(&self.cloud_preset_id)
    }

    /// "Fill fields": host, port and database from a pasted connection string. The string itself
    /// (and any password in it) is never kept.
    pub fn apply_url(&mut self, input: &str) -> UrlNotice {
        let parsed = match parse_connection_url(input) {
            Ok(parsed) => parsed,
            Err(error) => {
                return UrlNotice {
                    error: true,
                    text: error.into_message(),
                }
            }
        };
        if parsed.engine != self.engine {
            self.change_engine(parsed.engine);
        }
        self.host = parsed.host.clone();
        self.port = i64::from(parsed.port);
        if let Some(database) = parsed.database.as_deref().filter(|d| !d.is_empty()) {
            self.database_name = database.to_string();
        }
        if parsed.engine == Engine::Postgres
            && supabase_endpoint(&parsed.host, i32::from(parsed.port)).is_some()
        {
            self.cloud_preset_id = "supabase:postgres".into();
            self.cloud_provider = Some("supabase".into());
            self.ssl_mode = "verify-full".into();
        }
        let mut notes = vec!["Host, port, and database filled in.".to_string()];
        if let Some(username) = parsed.username.as_deref().filter(|u| !u.is_empty()) {
            notes.push(format!(
                "Use username “{username}” in the vault credential you select below."
            ));
        }
        if parsed.had_password {
            notes.push(
                "The password in the string was not saved; keep it in a vault credential.".into(),
            );
        }
        UrlNotice {
            error: false,
            text: notes.join(" "),
        }
    }

    /// The Supabase endpoint kind for the current host (Postgres only).
    pub fn supabase(&self) -> Option<SupabaseEndpoint> {
        if self.engine == Engine::Postgres {
            supabase_endpoint(&self.host, self.port as i32)
        } else {
            None
        }
    }

    /// Show the Supabase guide panel.
    pub fn shows_supabase_guide(&self) -> bool {
        self.engine == Engine::Postgres
            && (self.cloud_provider.as_deref() == Some("supabase") || self.supabase().is_some())
    }

    /// Read-only profiles cannot use a transaction-mode pooler (Neon `-pooler` hosts).
    pub fn shows_pooler_warning(&self) -> bool {
        self.engine == Engine::Postgres
            && self.supabase().is_none()
            && self.read_only
            && is_transaction_pooler(&self.host, self.port as i32)
    }

    /// Checks required fields before saving.
    pub fn validate(&self) -> Result<(), ValidationError> {
        if self.name.trim().is_empty() || self.host.trim().is_empty() {
            return Err(ValidationError {
                title: "Validation Error",
                message: "Connection name and database host/path are required.",
            });
        }
        if self.ssh_enabled
            && (self.ssh_host.trim().is_empty()
                || self.ssh_username.trim().is_empty()
                || (self.ssh_auth_method == "key" && self.ssh_key_id.is_empty()))
        {
            return Err(ValidationError {
                title: "Validation Error",
                message: "SSH host, username, and the selected authentication method are required.",
            });
        }
        Ok(())
    }

    /// Saving a writable production profile asks for the name to be typed.
    pub fn needs_production_confirmation(&self) -> bool {
        self.environment == "production" && !self.read_only
    }

    pub fn trimmed_name(&self) -> &str {
        self.name.trim()
    }

    /// The backend payload. SQLite never carries TLS or SSH options; SSH fields exist only when
    /// the tunnel is on, and the key only for key authentication.
    pub fn payload(&self) -> Payload {
        let sqlite = self.engine == Engine::Sqlite;
        let ssh = self.ssh_enabled;
        Payload {
            db_type: self.engine.id().to_string(),
            host: self.host.clone(),
            port: self.port as i32,
            database_name: none_if_empty(&self.database_name),
            credential_id: none_if_empty(&self.credential_id),
            ssl_mode: if sqlite {
                None
            } else {
                none_if_empty(&self.ssl_mode)
            },
            tls_certificate_id: if sqlite {
                None
            } else {
                none_if_empty(&self.tls_certificate_id)
            },
            ssh_enabled: if sqlite { false } else { ssh },
            ssh_host: if ssh {
                none_if_empty(&self.ssh_host)
            } else {
                None
            },
            ssh_port: ssh.then_some(self.ssh_port as i32),
            ssh_username: if ssh {
                none_if_empty(&self.ssh_username)
            } else {
                None
            },
            ssh_key_id: if ssh && self.ssh_auth_method == "key" {
                none_if_empty(&self.ssh_key_id)
            } else {
                None
            },
            ssh_host_key_policy: ssh.then(|| self.ssh_host_key_policy.clone()),
            ssh_auth_method: self.ssh_auth_method.clone(),
            environment: self.environment.clone(),
            read_only: self.read_only,
            connect_timeout_seconds: self.connect_timeout_seconds as i32,
            query_timeout_seconds: self.query_timeout_seconds as i32,
            query_row_limit: self.query_row_limit as i32,
            query_result_limit_bytes: (self.query_result_limit_mb * 1024 * 1024) as i32,
            idle_timeout_seconds: self.idle_timeout_seconds as i32,
            ssh_timeout_seconds: self.ssh_timeout_seconds as i32,
            cloud_provider: self.cloud_provider.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form() -> ConnectionForm {
        ConnectionForm::default()
    }

    #[test]
    fn numbers_accept_digits_only_clamp_and_empty_means_minimum() {
        assert_eq!(bounded_number("8080", PORT), Some(8080));
        assert_eq!(bounded_number("99999", PORT), Some(65535));
        assert_eq!(bounded_number("0", PORT), Some(1));
        assert_eq!(bounded_number("", PORT), Some(1));
        assert_eq!(bounded_number("", CONNECT_SECONDS), Some(3));
        assert_eq!(bounded_number("12a", PORT), None);
        assert_eq!(bounded_number("-5", PORT), None);
        assert_eq!(bounded_number("99999999999999999999999", PORT), Some(65535));
    }

    #[test]
    fn defaults_match_the_react_window() {
        let f = form();
        assert_eq!(
            (f.engine, f.host.as_str(), f.port, f.ssl_mode.as_str()),
            (Engine::Mysql, "localhost", 3306, "preferred")
        );
        assert_eq!(
            (
                f.connect_timeout_seconds,
                f.query_timeout_seconds,
                f.query_row_limit,
                f.query_result_limit_mb,
                f.idle_timeout_seconds,
                f.ssh_timeout_seconds
            ),
            (15, 120, 10_000, 10, 600, 10)
        );
        assert_eq!(
            (
                f.ssh_port,
                f.ssh_auth_method.as_str(),
                f.ssh_host_key_policy.as_str()
            ),
            (22, "key", "strict")
        );
    }

    #[test]
    fn switching_engine_resets_port_tls_and_unsupported_options() {
        let mut f = form();
        f.tls_certificate_id = "cert".into();
        f.ssh_enabled = true;
        f.cloud_preset_id = "aws-rds:mysql".into();
        f.cloud_provider = Some("aws-rds".into());

        f.change_engine(Engine::Postgres);
        assert_eq!((f.port, f.ssl_mode.as_str()), (5432, "disable"));
        assert!(f.cloud_preset_id.is_empty() && f.cloud_provider.is_none());
        assert_eq!(
            f.tls_certificate_id, "cert",
            "Postgres supports TLS profiles"
        );
        assert!(f.ssh_enabled);

        f.change_engine(Engine::Sqlite);
        assert!(!f.ssh_enabled, "SQLite has no SSH tunnel");
        assert_eq!(f.tls_certificate_id, "");
        assert_eq!(f.ssl_mode, "");
    }

    #[test]
    fn mssql_drops_tls_profiles() {
        let mut f = form();
        f.tls_certificate_id = "cert".into();
        f.change_engine(Engine::Mssql);
        assert_eq!(f.tls_certificate_id, "");
        assert_eq!(f.port, 1433);
    }

    #[test]
    fn a_preset_sets_engine_port_tls_and_clears_a_default_host() {
        let mut f = form();
        f.apply_preset("neon:postgres");
        assert_eq!(
            (f.engine, f.port, f.ssl_mode.as_str()),
            (Engine::Postgres, 5432, "verify-full")
        );
        assert_eq!(f.cloud_provider.as_deref(), Some("neon"));
        assert_eq!(f.host, "", "the placeholder localhost is cleared");

        let mut g = form();
        g.host = "db.mine.example".into();
        g.apply_preset("aws-rds:mysql");
        assert_eq!(g.host, "db.mine.example", "a real host is kept");

        g.apply_preset("");
        assert!(g.cloud_provider.is_none());
        assert_eq!(g.port, 3306, "going back to custom keeps the fields");
    }

    #[test]
    fn choosing_a_tls_mode_detaches_the_preset() {
        let mut f = form();
        f.apply_preset("aws-rds:mysql");
        f.set_tls_mode("required");
        assert!(f.cloud_preset_id.is_empty() && f.cloud_provider.is_none());
        assert_eq!(f.ssl_mode, "required");
    }

    #[test]
    fn a_pasted_url_fills_fields_and_reports_what_it_ignored() {
        let mut f = form();
        let notice = f.apply_url("postgresql://alice:s3cret@db.example.com:5433/shop");
        assert!(!notice.error);
        assert_eq!(
            (f.engine, f.host.as_str(), f.port, f.database_name.as_str()),
            (Engine::Postgres, "db.example.com", 5433, "shop")
        );
        assert!(notice.text.contains("Host, port, and database filled in."));
        assert!(notice
            .text
            .contains("Use username “alice” in the vault credential you select below."));
        assert!(notice
            .text
            .contains("The password in the string was not saved"));
        assert!(
            !format!("{f:?}").contains("s3cret"),
            "the password is never kept"
        );
    }

    #[test]
    fn a_bad_url_changes_nothing() {
        let mut f = form();
        let before = f.clone();
        let notice = f.apply_url("not a url");
        assert!(notice.error);
        assert_eq!(f, before);
    }

    #[test]
    fn a_supabase_url_selects_the_supabase_preset() {
        let mut f = form();
        f.apply_url("postgresql://postgres@db.abcdefghijklmnop.supabase.co:5432/postgres");
        assert_eq!(f.cloud_preset_id, "supabase:postgres");
        assert_eq!(f.cloud_provider.as_deref(), Some("supabase"));
        assert_eq!(f.ssl_mode, "verify-full");
        assert!(f.shows_supabase_guide());
    }

    #[test]
    fn the_pooler_warning_is_for_read_only_postgres_on_transaction_poolers() {
        let mut f = form();
        f.change_engine(Engine::Postgres);
        f.host = "ep-cool-123-pooler.us-east-2.aws.neon.tech".into();
        assert!(
            !f.shows_pooler_warning(),
            "writable profiles may use a pooler"
        );
        f.read_only = true;
        assert!(f.shows_pooler_warning());
        f.host = "ep-cool-123.us-east-2.aws.neon.tech".into();
        assert!(!f.shows_pooler_warning());
    }

    #[test]
    fn validation_requires_name_and_host_and_complete_ssh() {
        let mut f = form();
        assert_eq!(
            f.validate().unwrap_err().message,
            "Connection name and database host/path are required."
        );
        f.name = "  ".into();
        assert!(f.validate().is_err());
        f.name = "Shop".into();
        assert!(f.validate().is_ok());

        f.ssh_enabled = true;
        assert_eq!(
            f.validate().unwrap_err().message,
            "SSH host, username, and the selected authentication method are required."
        );
        f.ssh_host = "bastion".into();
        f.ssh_username = "deploy".into();
        assert!(f.validate().is_err(), "key auth needs a key");
        f.ssh_key_id = "key-1".into();
        assert!(f.validate().is_ok());
        f.ssh_key_id.clear();
        f.ssh_auth_method = "agent".into();
        assert!(f.validate().is_ok(), "agent auth needs no key");
    }

    #[test]
    fn writable_production_needs_confirmation() {
        let mut f = form();
        assert!(!f.needs_production_confirmation());
        f.environment = "production".into();
        assert!(f.needs_production_confirmation());
        f.read_only = true;
        assert!(!f.needs_production_confirmation());
    }

    #[test]
    fn the_payload_drops_what_does_not_apply() {
        let mut f = form();
        f.name = "Shop".into();
        f.credential_id = "cred".into();
        f.ssh_host = "bastion".into();
        f.ssh_username = "deploy".into();
        f.ssh_key_id = "key".into();
        let p = f.payload();
        assert_eq!(
            (
                p.ssh_enabled,
                p.ssh_host,
                p.ssh_port,
                p.ssh_key_id,
                p.ssh_host_key_policy
            ),
            (false, None, None, None, None)
        );
        assert_eq!(p.credential_id.as_deref(), Some("cred"));
        assert_eq!(p.database_name, None, "empty database is null");

        f.ssh_enabled = true;
        let p = f.payload();
        assert_eq!(
            (
                p.ssh_enabled,
                p.ssh_host.as_deref(),
                p.ssh_port,
                p.ssh_key_id.as_deref(),
                p.ssh_host_key_policy.as_deref()
            ),
            (true, Some("bastion"), Some(22), Some("key"), Some("strict"))
        );
        f.ssh_auth_method = "agent".into();
        assert_eq!(f.payload().ssh_key_id, None, "agent auth sends no key");

        f.change_engine(Engine::Sqlite);
        f.host = "/tmp/a.db".into();
        let p = f.payload();
        assert_eq!(
            (p.ssl_mode, p.tls_certificate_id, p.ssh_enabled),
            (None, None, false)
        );
        assert_eq!(p.db_type, "sqlite");
    }

    #[test]
    fn result_budget_is_sent_in_bytes() {
        let mut f = form();
        f.query_result_limit_mb = 25;
        assert_eq!(f.payload().query_result_limit_bytes, 25 * 1024 * 1024);
    }
}
