//! The error type of `dbplus-core`.
//!
//! Every failure carries the message the user sees (unchanged from the string errors it replaced)
//! and an [`ErrorKind`] the UI can act on without reading the text: offer the foreign-key retry,
//! treat a cancelled query as quiet, explain a read-only block.

use std::fmt;

/// What went wrong, as far as the caller needs to know.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// A foreign-key constraint rejected the statement.
    ForeignKey,
    /// A unique or primary-key constraint rejected the statement.
    Unique,
    /// A NOT NULL or CHECK constraint rejected the statement.
    Constraint,
    /// Any other error reported by the database server (syntax, permissions, missing objects).
    Database,
    /// The server could not be reached, or the connection or TLS handshake failed.
    Connection,
    /// The statement or connection ran past its time limit.
    Timeout,
    /// The user or the app stopped the operation.
    Cancelled,
    /// The session is read-only, or the query policy blocked the statement.
    Blocked,
    /// The engine does not support this operation.
    NotSupported,
    /// The input was rejected before reaching the database (names, IDs, paths, settings).
    InvalidInput,
    /// The connection, session or saved item no longer exists.
    NotFound,
    /// The OS keyring could not be read or written.
    Keyring,
    /// Reading or writing a file failed.
    Io,
    /// Anything else.
    Other,
}

/// A failure in `dbplus-core`: a kind and the message shown to the user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoreError {
    kind: ErrorKind,
    message: String,
}

/// `Result` with [`CoreError`].
pub type CoreResult<T> = Result<T, CoreError>;

impl CoreError {
    pub fn new(kind: ErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }

    /// An error of kind [`ErrorKind::Other`].
    pub fn other(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Other, message)
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::InvalidInput, message)
    }

    pub fn not_found(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::NotFound, message)
    }

    pub fn blocked(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Blocked, message)
    }

    pub fn not_supported(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::NotSupported, message)
    }

    pub fn timeout(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Timeout, message)
    }

    pub fn cancelled(message: impl Into<String>) -> Self {
        Self::new(ErrorKind::Cancelled, message)
    }

    pub fn kind(&self) -> ErrorKind {
        self.kind
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn into_message(self) -> String {
        self.message
    }

    /// Prefixes the message (`"{prefix}: {message}"`), keeping the kind.
    pub fn context(self, prefix: impl fmt::Display) -> Self {
        Self {
            kind: self.kind,
            message: format!("{prefix}: {}", self.message),
        }
    }

    /// Replaces the message, keeping the kind (for messages that must not echo the source).
    pub fn with_message(self, message: impl Into<String>) -> Self {
        Self {
            kind: self.kind,
            message: message.into(),
        }
    }

    pub fn is_foreign_key(&self) -> bool {
        self.kind == ErrorKind::ForeignKey
    }
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for CoreError {}

impl From<CoreError> for String {
    fn from(error: CoreError) -> Self {
        error.message
    }
}

/// Plain messages become [`ErrorKind::Other`]; prefer a constructor that names the kind.
impl From<String> for CoreError {
    fn from(message: String) -> Self {
        Self::other(message)
    }
}

impl From<&str> for CoreError {
    fn from(message: &str) -> Self {
        Self::other(message)
    }
}

impl From<sqlx::Error> for CoreError {
    fn from(error: sqlx::Error) -> Self {
        let kind = match &error {
            sqlx::Error::Database(db) => match db.kind() {
                sqlx::error::ErrorKind::ForeignKeyViolation => ErrorKind::ForeignKey,
                sqlx::error::ErrorKind::UniqueViolation => ErrorKind::Unique,
                sqlx::error::ErrorKind::NotNullViolation
                | sqlx::error::ErrorKind::CheckViolation => ErrorKind::Constraint,
                _ => foreign_key_by_code(db.code().as_deref()).unwrap_or(ErrorKind::Database),
            },
            sqlx::Error::Io(_) | sqlx::Error::Tls(_) | sqlx::Error::Protocol(_) => {
                ErrorKind::Connection
            }
            sqlx::Error::PoolTimedOut => ErrorKind::Timeout,
            sqlx::Error::PoolClosed | sqlx::Error::WorkerCrashed => ErrorKind::Connection,
            sqlx::Error::Configuration(_) => ErrorKind::InvalidInput,
            sqlx::Error::RowNotFound => ErrorKind::NotFound,
            _ => ErrorKind::Other,
        };
        Self::new(kind, error.to_string())
    }
}

/// MySQL reports some foreign-key failures under codes sqlx does not classify.
fn foreign_key_by_code(code: Option<&str>) -> Option<ErrorKind> {
    match code? {
        // MySQL: cannot delete/update a parent row, cannot add/update a child row.
        "1451" | "1452" | "1216" | "1217" => Some(ErrorKind::ForeignKey),
        // Postgres: foreign_key_violation.
        "23503" => Some(ErrorKind::ForeignKey),
        _ => None,
    }
}

impl From<tiberius::error::Error> for CoreError {
    fn from(error: tiberius::error::Error) -> Self {
        let kind = match &error {
            tiberius::error::Error::Server(token) => match token.code() {
                547 => ErrorKind::ForeignKey,
                2601 | 2627 => ErrorKind::Unique,
                515 => ErrorKind::Constraint,
                _ => ErrorKind::Database,
            },
            tiberius::error::Error::Io { .. }
            | tiberius::error::Error::Tls(_)
            | tiberius::error::Error::Routing { .. } => ErrorKind::Connection,
            _ => ErrorKind::Other,
        };
        Self::new(kind, error.to_string())
    }
}

impl From<oracle::Error> for CoreError {
    fn from(error: oracle::Error) -> Self {
        let kind = match error.db_error().map(|db| db.code()) {
            // ORA-02291 parent key not found, ORA-02292 child record found.
            Some(2291) | Some(2292) => ErrorKind::ForeignKey,
            Some(1) => ErrorKind::Unique,
            Some(1400) | Some(2290) => ErrorKind::Constraint,
            Some(_) => ErrorKind::Database,
            None => ErrorKind::Other,
        };
        Self::new(kind, error.to_string())
    }
}

impl From<keyring::Error> for CoreError {
    fn from(error: keyring::Error) -> Self {
        Self::new(ErrorKind::Keyring, error.to_string())
    }
}

impl From<std::io::Error> for CoreError {
    fn from(error: std::io::Error) -> Self {
        let kind = match error.kind() {
            std::io::ErrorKind::TimedOut => ErrorKind::Timeout,
            std::io::ErrorKind::NotFound => ErrorKind::NotFound,
            _ => ErrorKind::Io,
        };
        Self::new(kind, error.to_string())
    }
}

impl From<serde_json::Error> for CoreError {
    fn from(error: serde_json::Error) -> Self {
        Self::invalid(error.to_string())
    }
}

impl From<tokio::time::error::Elapsed> for CoreError {
    fn from(error: tokio::time::error::Elapsed) -> Self {
        Self::timeout(error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_message_is_what_the_user_sees_and_context_prefixes_it() {
        let error = CoreError::new(ErrorKind::ForeignKey, "Cannot delete a parent row");
        assert_eq!(error.to_string(), "Cannot delete a parent row");
        let error = error.context("Query failed");
        assert_eq!(
            error.to_string(),
            "Query failed: Cannot delete a parent row"
        );
        assert!(error.is_foreign_key());
        assert_eq!(
            String::from(error),
            "Query failed: Cannot delete a parent row"
        );
    }

    #[test]
    fn plain_strings_are_other_and_io_errors_are_classified() {
        assert_eq!(CoreError::from("boom").kind(), ErrorKind::Other);
        let missing = std::io::Error::new(std::io::ErrorKind::NotFound, "gone");
        assert_eq!(CoreError::from(missing).kind(), ErrorKind::NotFound);
        assert_eq!(
            CoreError::from(sqlx::Error::PoolTimedOut).kind(),
            ErrorKind::Timeout
        );
        assert_eq!(
            CoreError::from(sqlx::Error::RowNotFound).kind(),
            ErrorKind::NotFound
        );
    }

    #[test]
    fn foreign_key_codes_cover_mysql_and_postgres() {
        assert_eq!(
            foreign_key_by_code(Some("1451")),
            Some(ErrorKind::ForeignKey)
        );
        assert_eq!(
            foreign_key_by_code(Some("23503")),
            Some(ErrorKind::ForeignKey)
        );
        assert_eq!(foreign_key_by_code(Some("42601")), None);
        assert_eq!(foreign_key_by_code(None), None);
    }
}
