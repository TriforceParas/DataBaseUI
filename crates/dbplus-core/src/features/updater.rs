//! D-05 / D-06: reading the release manifest the Tauri updater reads, so the GPUI app and the last
//! Tauri release update through the same endpoint, key and files.
//!
//! The manifest is Tauri v2's `latest.json` (published by `tauri-action`):
//! `{ "version", "notes", "pub_date", "platforms": { "<os>-<arch>[-<installer>]": { "signature",
//! "url" } } }`. `signature` is the base64 of a minisign signature file; the public key is the
//! base64 of a minisign public key file (the Tauri app's `plugins.updater.pubkey`).

use crate::{CoreError, CoreResult};
use std::collections::BTreeMap;

use base64::Engine as _;
use serde::Deserialize;

/// The update endpoint and public key, unchanged from the Tauri app's updater config (so its
/// installs and these builds update from the same releases).
pub const ENDPOINT: &str =
    "https://github.com/TriforceParas/DataBaseUI/releases/latest/download/latest.json";
pub const PUBLIC_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDFERjg4QTMyNzQwNEUxNjQKUldSazRRUjBNb3I0SFVpREFYUlp5cXEvVTJOaGVja2FCRkRETnlOK0xkUlZTeGIxcjZMclgxaXIK";

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Manifest {
    pub version: String,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub pub_date: Option<String>,
    pub platforms: BTreeMap<String, Artifact>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Artifact {
    pub signature: String,
    pub url: String,
}

pub fn parse_manifest(json: &str) -> CoreResult<Manifest> {
    serde_json::from_str(json)
        .map_err(|e| CoreError::from(e).context("The update manifest is not valid"))
}

/// The installer kind this build is updated with, as Tauri names it in platform keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Installer {
    AppImage,
    Deb,
    Rpm,
    Nsis,
    Msi,
    App,
}

impl Installer {
    fn suffix(self) -> &'static str {
        match self {
            Installer::AppImage => "appimage",
            Installer::Deb => "deb",
            Installer::Rpm => "rpm",
            Installer::Nsis => "nsis",
            Installer::Msi => "msi",
            Installer::App => "app",
        }
    }
}

/// Tauri's target name for an OS and CPU (`std::env::consts` values).
pub fn target(os: &str, arch: &str) -> Option<String> {
    let os = match os {
        "linux" => "linux",
        "windows" => "windows",
        "macos" => "darwin",
        _ => return None,
    };
    let arch = match arch {
        "x86_64" => "x86_64",
        "aarch64" => "aarch64",
        "x86" => "i686",
        "arm" => "armv7",
        _ => return None,
    };
    Some(format!("{os}-{arch}"))
}

/// The artifact for `target` and `installer`, as the Tauri updater picks it: the installer-specific
/// key first (`windows-x86_64-nsis`), then the bare target (`windows-x86_64`).
pub fn artifact<'a>(
    manifest: &'a Manifest,
    target: &str,
    installer: Option<Installer>,
) -> Option<&'a Artifact> {
    installer
        .and_then(|i| manifest.platforms.get(&format!("{target}-{}", i.suffix())))
        .or_else(|| manifest.platforms.get(target))
}

/// Whether `candidate` is newer than `current` (semver; a pre-release sorts before its release,
/// and a leading `v` is allowed). Unparseable versions are never newer.
pub fn is_newer(current: &str, candidate: &str) -> bool {
    let parse = |v: &str| semver::Version::parse(v.trim().trim_start_matches('v')).ok();
    match (parse(current), parse(candidate)) {
        (Some(current), Some(candidate)) => candidate > current,
        _ => false,
    }
}

fn base64_text(value: &str, what: &str) -> CoreResult<String> {
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(value.trim())
        .map_err(|_| CoreError::invalid(format!("The {what} is not valid base64.")))?;
    String::from_utf8(bytes).map_err(|_| CoreError::invalid(format!("The {what} is not text.")))
}

/// Checks `data` against a Tauri updater signature with the Tauri public key (both base64 of the
/// minisign files), as `tauri-plugin-updater` does.
pub fn verify(data: &[u8], signature_b64: &str, public_key_b64: &str) -> CoreResult<()> {
    let key = minisign_verify::PublicKey::decode(&base64_text(public_key_b64, "public key")?)
        .map_err(|e| CoreError::invalid(format!("The update public key is not valid: {e}")))?;
    let signature =
        minisign_verify::Signature::decode(&base64_text(signature_b64, "signature")?)
            .map_err(|e| CoreError::invalid(format!("The update signature is not valid: {e}")))?;
    key.verify(data, &signature, true)
        .map_err(|_| CoreError::other("The downloaded update does not match its signature."))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn b64(s: &str) -> String {
        base64::engine::general_purpose::STANDARD.encode(s)
    }

    // minisign-verify's own test vector, wrapped as Tauri wraps key and signature files.
    const KEY_FILE: &str = "untrusted comment: minisign public key\nRWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3\n";
    const SIG_FILE: &str = "untrusted comment: signature from minisign secret key
RWQf6LRCGA9i59SLOFxz6NxvASXDJeRtuZykwQepbDEGt87ig1BNpWaVWuNrm73YiIiJbq71Wi+dP9eKL8OC351vwIasSSbXxwA=
trusted comment: timestamp:1555779966\tfile:test
QtKMXWyYcwdpZAlPF7tE2ENJkRd1ujvKjlj1m9RtHTBnZPa5WKU5uWRs5GoP5M/VqE81QFuMKI5k/SfNQUaOAA==";

    #[test]
    fn signatures_verify_as_the_tauri_updater_checks_them() {
        assert_eq!(verify(b"test", &b64(SIG_FILE), &b64(KEY_FILE)), Ok(()));
        assert!(verify(b"Test", &b64(SIG_FILE), &b64(KEY_FILE)).is_err());
        assert!(verify(b"test", "not base64!", &b64(KEY_FILE)).is_err());
    }

    #[test]
    fn the_app_key_is_the_tauri_key() {
        let text = base64_text(PUBLIC_KEY, "public key").unwrap();
        assert!(text.starts_with("untrusted comment: minisign public key: 1DF88A327404E164"));
        assert!(minisign_verify::PublicKey::decode(&text).is_ok());
    }

    #[test]
    fn the_tauri_manifest_parses_and_the_installer_key_wins() {
        let m = parse_manifest(
            r#"{
              "version": "1.0.1",
              "notes": "Fixes",
              "pub_date": "2026-12-20T10:00:00Z",
              "platforms": {
                "windows-x86_64": { "signature": "a", "url": "https://x/msi" },
                "windows-x86_64-nsis": { "signature": "b", "url": "https://x/setup.exe" },
                "linux-x86_64": { "signature": "c", "url": "https://x/app.AppImage" },
                "darwin-aarch64": { "signature": "d", "url": "https://x/app.tar.gz" }
              }
            }"#,
        )
        .unwrap();
        let win = target("windows", "x86_64").unwrap();
        assert_eq!(
            artifact(&m, &win, Some(Installer::Nsis)).unwrap().signature,
            "b"
        );
        assert_eq!(
            artifact(&m, &win, Some(Installer::Msi)).unwrap().signature,
            "a"
        );
        let linux = target("linux", "x86_64").unwrap();
        assert_eq!(
            artifact(&m, &linux, Some(Installer::AppImage))
                .unwrap()
                .signature,
            "c"
        );
        assert_eq!(
            target("macos", "aarch64").as_deref(),
            Some("darwin-aarch64")
        );
        assert!(artifact(&m, "darwin-x86_64", None).is_none());
        assert!(parse_manifest("{}").is_err());
    }

    #[test]
    fn versions_compare_as_semver() {
        assert!(is_newer("1.0.0", "1.0.1"));
        assert!(is_newer("0.1.0", "v1.0.0-Snapshot-1"));
        assert!(
            is_newer("1.0.0-Snapshot-1", "1.0.0"),
            "a release follows its pre-release"
        );
        assert!(!is_newer("1.0.0", "1.0.0"));
        assert!(!is_newer("1.0.1", "1.0.0"));
        assert!(!is_newer("1.0.0", "latest"));
    }

    /// Checks a file signed by the release tooling (`cargo packager signer sign`) against its key:
    /// `DBPLUS_SIGNED_FILE=<file> DBPLUS_SIGNING_PUBKEY=<file.pub> cargo test --release --lib
    /// updater::tests::a_release_signature -- --ignored` (the `.sig` sits beside the file).
    #[test]
    #[ignore]
    fn a_release_signature_verifies() {
        let file = std::env::var("DBPLUS_SIGNED_FILE").expect("DBPLUS_SIGNED_FILE");
        let key = std::env::var("DBPLUS_SIGNING_PUBKEY").expect("DBPLUS_SIGNING_PUBKEY");
        let data = std::fs::read(&file).unwrap();
        let signature = std::fs::read_to_string(format!("{file}.sig")).unwrap();
        let key = std::fs::read_to_string(key).unwrap();
        assert_eq!(verify(&data, &signature, &key), Ok(()));
        let mut tampered = data.clone();
        tampered[0] ^= 1;
        assert!(verify(&tampered, &signature, &key).is_err());
    }
}
