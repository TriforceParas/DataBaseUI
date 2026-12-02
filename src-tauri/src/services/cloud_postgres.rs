//! Managed-PostgreSQL endpoint rules (Supabase, Neon).
//!
//! Pure functions over the profile's host/port so they can be unit tested and applied before a
//! connection exists. Hints returned here are fixed strings; raw driver errors never pass through.

/// Which Supabase endpoint a host/port pair points at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SupabaseEndpoint {
    /// `db.<project-ref>.supabase.co:5432` — IPv6-only unless the IPv4 add-on is enabled.
    Direct,
    /// `<region>.pooler.supabase.com:5432` — Supavisor session mode; behaves like a normal server.
    SessionPooler,
    /// `<region>.pooler.supabase.com:6543` — Supavisor transaction mode.
    TransactionPooler,
}

fn normalized(host: &str) -> String {
    host.trim().trim_end_matches('.').to_ascii_lowercase()
}

pub(crate) fn supabase_endpoint(host: &str, port: i32) -> Option<SupabaseEndpoint> {
    let host = normalized(host);
    if host.ends_with(".pooler.supabase.com") {
        Some(if port == 6543 {
            SupabaseEndpoint::TransactionPooler
        } else {
            SupabaseEndpoint::SessionPooler
        })
    } else if host.starts_with("db.") && host.ends_with(".supabase.co") {
        Some(SupabaseEndpoint::Direct)
    } else {
        None
    }
}

/// True when the endpoint hands each transaction to a different server connection
/// (PgBouncer/Supavisor transaction mode). Prepared-statement caches and session `SET`s are not
/// kept between transactions there.
pub(crate) fn is_transaction_pooler(host: &str, port: i32) -> bool {
    let host = normalized(host);
    supabase_endpoint(&host, port) == Some(SupabaseEndpoint::TransactionPooler)
        || (host.ends_with(".neon.tech")
            && host
                .split('.')
                .next()
                .is_some_and(|label| label.ends_with("-pooler")))
}

pub(crate) const TRANSACTION_POOLER_READ_ONLY_ERROR: &str = "Read-only profiles cannot use a transaction-mode pooler (Supabase port 6543 or a Neon -pooler host): the database's read-only session setting is not kept between transactions there. Use the session pooler (Supabase port 5432) or a direct connection.";

/// Guidance shown in diagnostics for a Supabase endpoint before connecting.
pub(crate) fn supabase_guidance(endpoint: SupabaseEndpoint) -> &'static str {
    match endpoint {
        SupabaseEndpoint::Direct => "Direct connection. Supabase serves these over IPv6 only unless the project has the IPv4 add-on; if your network has no IPv6, use the Session pooler host instead.",
        SupabaseEndpoint::SessionPooler => "Session pooler (IPv4). Use the username postgres.<project-ref> shown in Supabase's connection settings.",
        SupabaseEndpoint::TransactionPooler => "Transaction pooler. DB+ disables prepared-statement caching for this endpoint; read-only profiles require the session pooler. Use the username postgres.<project-ref>.",
    }
}

/// A specific recovery hint for a failed Supabase connection, chosen from the driver error text.
/// Only the returned fixed string is shown; the error itself stays private.
pub(crate) fn supabase_failure_hint(endpoint: SupabaseEndpoint, error: &str) -> &'static str {
    let error = error.to_ascii_lowercase();
    if error.contains("unknownissuer")
        || error.contains("unknown issuer")
        || error.contains("certificate")
        || error.contains("invalid peer")
    {
        "Supabase certificates are issued by Supabase's own CA. Download it from Project Settings → Database → SSL Configuration, add it as a TLS profile in the vault, and select that profile here."
    } else if error.contains("tenant or user not found") {
        "The pooler could not match the username. Pooler connections use postgres.<project-ref> as the username, not plain postgres."
    } else if error.contains("password authentication failed") {
        "Supabase rejected the password. Reset the database password in Project Settings → Database if needed, then update the vaulted credential."
    } else if endpoint == SupabaseEndpoint::Direct
        && (error.contains("network is unreachable")
            || error.contains("no route to host")
            || error.contains("timed out")
            || error.contains("os error 101"))
    {
        "Supabase direct connections are IPv6-only. Use the Session pooler host (<region>.pooler.supabase.com, port 5432) from your network."
    } else {
        "Check the host, port, database (usually postgres), username, and TLS profile against Supabase's connection settings."
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_supabase_endpoints() {
        assert_eq!(
            supabase_endpoint("db.abcdefghijkl.supabase.co", 5432),
            Some(SupabaseEndpoint::Direct)
        );
        assert_eq!(
            supabase_endpoint("aws-0-eu-central-1.pooler.supabase.com", 5432),
            Some(SupabaseEndpoint::SessionPooler)
        );
        assert_eq!(
            supabase_endpoint("AWS-0-us-east-1.pooler.supabase.com.", 6543),
            Some(SupabaseEndpoint::TransactionPooler)
        );
        assert_eq!(supabase_endpoint("supabase.co.evil.example", 5432), None);
        assert_eq!(supabase_endpoint("localhost", 54322), None);
    }

    #[test]
    fn detects_transaction_poolers_only() {
        assert!(is_transaction_pooler(
            "aws-0-us-east-1.pooler.supabase.com",
            6543
        ));
        assert!(is_transaction_pooler(
            "ep-cool-darkness-123456-pooler.us-east-2.aws.neon.tech",
            5432
        ));
        assert!(!is_transaction_pooler(
            "aws-0-us-east-1.pooler.supabase.com",
            5432
        ));
        assert!(!is_transaction_pooler(
            "ep-cool-darkness-123456.us-east-2.aws.neon.tech",
            5432
        ));
        assert!(!is_transaction_pooler("db.abcdefghijkl.supabase.co", 5432));
        assert!(!is_transaction_pooler("my-pooler.example.com", 6543));
    }

    #[test]
    fn maps_failures_to_specific_hints() {
        let ca = supabase_failure_hint(
            SupabaseEndpoint::Direct,
            "error with configuration: invalid peer certificate: UnknownIssuer",
        );
        assert!(ca.contains("SSL Configuration"));
        let user = supabase_failure_hint(
            SupabaseEndpoint::SessionPooler,
            "error returned from database: Tenant or user not found",
        );
        assert!(user.contains("postgres.<project-ref>"));
        let ipv6 = supabase_failure_hint(
            SupabaseEndpoint::Direct,
            "Network is unreachable (os error 101)",
        );
        assert!(ipv6.contains("IPv6-only"));
        let pooled =
            supabase_failure_hint(SupabaseEndpoint::SessionPooler, "Network is unreachable");
        assert!(!pooled.contains("IPv6-only"));
    }
}
