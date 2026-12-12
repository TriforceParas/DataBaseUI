//! Vault window rules (port of the logic in `VaultWindow.tsx`), free of GPUI.

use dbplus_core::models::{Credential, SshKey, TlsCertificate};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Credential,
    Ssh,
    Tls,
}

impl Kind {
    /// Used in the delete confirmation ("Delete SSH key?").
    pub fn label(self) -> &'static str {
        match self {
            Kind::Tls => "TLS profile",
            Kind::Ssh => "SSH key",
            Kind::Credential => "credential",
        }
    }

    /// Heading of the add form.
    pub fn form_title(self) -> &'static str {
        match self {
            Kind::Credential => "New database credential",
            Kind::Ssh => "New SSH private key",
            Kind::Tls => "New TLS certificate profile",
        }
    }

    pub fn add_button(self) -> &'static str {
        match self {
            Kind::Credential => "Database credential",
            Kind::Ssh => "SSH key",
            Kind::Tls => "TLS profile",
        }
    }
}

/// What the add form holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Draft {
    pub name: String,
    pub username: String,
    pub password: String,
    pub private_key: String,
    pub passphrase: String,
    pub ca_certificate: String,
    pub client_certificate: String,
    pub client_key: String,
}

impl Draft {
    /// The validation message shown inline, or `None` when the draft can be stored.
    pub fn validate(&self, kind: Kind) -> Option<&'static str> {
        match kind {
            Kind::Credential => (self.name.trim().is_empty()
                || self.username.trim().is_empty()
                || self.password.is_empty())
            .then_some("Name, username, and password are required."),
            Kind::Ssh => (self.name.trim().is_empty() || !self.private_key.contains("PRIVATE KEY"))
                .then_some("A name and PEM/OpenSSH private key are required."),
            Kind::Tls => {
                if self.name.trim().is_empty() {
                    Some("A TLS profile name is required.")
                } else if self.ca_certificate.trim().is_empty()
                    && (self.client_certificate.trim().is_empty()
                        || self.client_key.trim().is_empty())
                {
                    Some("Add a CA bundle, a client certificate/key pair, or both.")
                } else {
                    None
                }
            }
        }
    }
}

fn matches(query: &str, haystack: &str) -> bool {
    query.is_empty() || haystack.to_lowercase().contains(query)
}

/// Items left after the search box: credentials match name or username, the rest match the name.
pub fn filter<'a>(
    query: &str,
    credentials: &'a [Credential],
    keys: &'a [SshKey],
    tls: &'a [TlsCertificate],
) -> (
    Vec<&'a Credential>,
    Vec<&'a SshKey>,
    Vec<&'a TlsCertificate>,
) {
    let query = query.trim().to_lowercase();
    (
        credentials
            .iter()
            .filter(|c| matches(&query, &format!("{} {}", c.name, c.username)))
            .collect(),
        keys.iter().filter(|k| matches(&query, &k.name)).collect(),
        tls.iter().filter(|t| matches(&query, &t.name)).collect(),
    )
}

pub fn credential_subtitle(credential: &Credential) -> String {
    format!("Database credential · {}", credential.username)
}

pub fn ssh_subtitle(key: &SshKey) -> String {
    format!(
        "SSH private key · {}",
        if key.is_encrypted {
            "passphrase protected"
        } else {
            "unencrypted"
        }
    )
}

pub fn tls_subtitle(profile: &TlsCertificate) -> String {
    format!(
        "TLS · {}{}{}",
        if profile.has_ca_certificate {
            "CA trust"
        } else {
            ""
        },
        if profile.has_ca_certificate && profile.has_client_key {
            " + "
        } else {
            ""
        },
        if profile.has_client_key {
            "client authentication"
        } else {
            ""
        },
    )
}

pub fn delete_message(name: &str, kind: Kind) -> String {
    format!(
        "“{name}” will be removed from the OS vault. Connections that use it will need a new {}.",
        kind.label()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn credential(name: &str, user: &str) -> Credential {
        Credential {
            id: name.into(),
            name: name.into(),
            username: user.into(),
            created_at: String::new(),
        }
    }

    fn key(name: &str, encrypted: bool) -> SshKey {
        SshKey {
            id: name.into(),
            name: name.into(),
            public_key_fingerprint: None,
            is_encrypted: encrypted,
            created_at: String::new(),
        }
    }

    fn tls(name: &str, ca: bool, client: bool) -> TlsCertificate {
        TlsCertificate {
            id: name.into(),
            name: name.into(),
            has_ca_certificate: ca,
            has_client_certificate: client,
            has_client_key: client,
            created_at: String::new(),
        }
    }

    #[test]
    fn credential_needs_name_username_and_password() {
        let mut d = Draft::default();
        assert_eq!(
            d.validate(Kind::Credential),
            Some("Name, username, and password are required.")
        );
        d.name = "Prod".into();
        d.username = "app".into();
        assert!(
            d.validate(Kind::Credential).is_some(),
            "password still missing"
        );
        d.password = " ".into();
        assert!(
            d.validate(Kind::Credential).is_none(),
            "a password is not trimmed"
        );
        d.username = "  ".into();
        assert!(d.validate(Kind::Credential).is_some());
    }

    #[test]
    fn ssh_key_needs_a_pem_marker() {
        let mut d = Draft {
            name: "k".into(),
            private_key: "garbage".into(),
            ..Draft::default()
        };
        assert_eq!(
            d.validate(Kind::Ssh),
            Some("A name and PEM/OpenSSH private key are required.")
        );
        d.private_key = "-----BEGIN OPENSSH PRIVATE KEY-----\nabc".into();
        assert!(d.validate(Kind::Ssh).is_none());
    }

    #[test]
    fn tls_needs_a_ca_or_a_complete_client_pair() {
        let mut d = Draft::default();
        assert_eq!(
            d.validate(Kind::Tls),
            Some("A TLS profile name is required.")
        );
        d.name = "ca".into();
        assert_eq!(
            d.validate(Kind::Tls),
            Some("Add a CA bundle, a client certificate/key pair, or both.")
        );
        d.client_certificate = "cert".into();
        assert!(
            d.validate(Kind::Tls).is_some(),
            "a certificate alone is not enough"
        );
        d.client_key = "key".into();
        assert!(d.validate(Kind::Tls).is_none());
        d = Draft {
            name: "ca".into(),
            ca_certificate: "pem".into(),
            ..Draft::default()
        };
        assert!(d.validate(Kind::Tls).is_none());
    }

    #[test]
    fn search_matches_credential_names_and_usernames_but_only_names_elsewhere() {
        let credentials = [credential("Prod DB", "alice"), credential("Staging", "bob")];
        let keys = [key("alice-laptop", false)];
        let tls_profiles = [tls("alice CA", true, false)];
        let (c, k, t) = filter("ALICE", &credentials, &keys, &tls_profiles);
        assert_eq!((c.len(), k.len(), t.len()), (1, 1, 1));
        let (c, _, _) = filter("bob", &credentials, &keys, &tls_profiles);
        assert_eq!(c[0].name, "Staging");
        let (c, k, t) = filter("  ", &credentials, &keys, &tls_profiles);
        assert_eq!(
            (c.len(), k.len(), t.len()),
            (2, 1, 1),
            "blank search shows everything"
        );
        let (c, k, t) = filter("zzz", &credentials, &keys, &tls_profiles);
        assert_eq!((c.len(), k.len(), t.len()), (0, 0, 0));
    }

    #[test]
    fn subtitles() {
        assert_eq!(
            credential_subtitle(&credential("a", "alice")),
            "Database credential · alice"
        );
        assert_eq!(
            ssh_subtitle(&key("k", true)),
            "SSH private key · passphrase protected"
        );
        assert_eq!(
            ssh_subtitle(&key("k", false)),
            "SSH private key · unencrypted"
        );
        assert_eq!(tls_subtitle(&tls("t", true, false)), "TLS · CA trust");
        assert_eq!(
            tls_subtitle(&tls("t", false, true)),
            "TLS · client authentication"
        );
        assert_eq!(
            tls_subtitle(&tls("t", true, true)),
            "TLS · CA trust + client authentication"
        );
    }

    #[test]
    fn delete_wording() {
        assert_eq!(
            delete_message("Prod", Kind::Ssh),
            "“Prod” will be removed from the OS vault. Connections that use it will need a new SSH key."
        );
        assert_eq!(Kind::Tls.label(), "TLS profile");
    }
}
