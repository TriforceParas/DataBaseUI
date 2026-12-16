//! D-05: the updater (port of `updateManager.ts` and the install half of
//! `UpdateNotificationWindow.tsx`, which used `tauri-plugin-updater`).
//!
//! It reads the same `latest.json` with the same key as the Tauri updater
//! (`dbplus_core::features::updater`), so either app can update to a release built by the other.
//! At launch (main window only) a quiet check opens the update window unless the version was
//! skipped; "Check for updates" on the welcome screen checks on demand and always opens it. The
//! window's Update button downloads with progress, verifies the minisign signature, installs the
//! way the Tauri updater does for this kind of install, and relaunches.

use std::path::{Path, PathBuf};

use dbplus_core::features::updater::{self as manifest, Artifact, Installer};
use futures::StreamExt as _;
use gpui_kit::{App, Entity};

use crate::aux_windows::{UpdateEvent, UpdateWindow};
use crate::services::Services;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

/// A newer release for this install.
#[derive(Clone, Debug)]
pub struct Found {
    pub version: String,
    pub notes: String,
    pub artifact: Artifact,
}

#[derive(Clone, Debug)]
pub enum Check {
    UpToDate,
    Available(Found),
    /// Newer, but the user chose to skip it (only for quiet checks).
    Skipped(Found),
}

/// How this copy was installed, which decides how it is replaced.
pub fn installer() -> Option<Installer> {
    if cfg!(target_os = "windows") {
        Some(Installer::Nsis)
    } else if cfg!(target_os = "macos") {
        Some(Installer::App)
    } else if std::env::var_os("APPIMAGE").is_some() {
        Some(Installer::AppImage)
    } else {
        let exe = std::env::current_exe().ok()?;
        if !exe.starts_with("/usr") {
            return None; // A development build or a copied binary: nothing to replace.
        }
        if Path::new("/usr/bin/dpkg").exists() && Path::new("/var/lib/dpkg").exists() {
            Some(Installer::Deb)
        } else if Path::new("/usr/bin/rpm").exists() {
            Some(Installer::Rpm)
        } else {
            None
        }
    }
}

fn client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("DB+ SQL Manager/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(std::time::Duration::from_secs(10))
        // Release metadata and downloads come over HTTPS only; plain HTTP is allowed just for the
        // local test endpoint. Downloads are signature-checked either way.
        .https_only(std::env::var_os("DBPLUS_UPDATE_ENDPOINT").is_none())
        .build()
        .map_err(|e| e.to_string())
}

/// Fetches the manifest and picks the release for this install.
pub async fn check(skipped: Option<String>, manual: bool) -> Result<Check, String> {
    // For testing an update end to end against a local manifest; the signature is still checked
    // against the built-in key, so this cannot install anything the release key did not sign.
    let endpoint =
        std::env::var("DBPLUS_UPDATE_ENDPOINT").unwrap_or_else(|_| manifest::ENDPOINT.to_string());
    let response = client()?
        .get(endpoint)
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .map_err(|e| format!("GitHub could not be reached: {e}"))?;
    if !response.status().is_success() {
        return Err(format!(
            "No release information was found (HTTP {}).",
            response.status().as_u16()
        ));
    }
    let text = response.text().await.map_err(|e| e.to_string())?;
    let m = manifest::parse_manifest(&text)?;
    decide(&m, CURRENT_VERSION, skipped.as_deref(), manual, installer())
}

/// The pure half of [`check`].
pub fn decide(
    m: &manifest::Manifest,
    current: &str,
    skipped: Option<&str>,
    manual: bool,
    installer: Option<Installer>,
) -> Result<Check, String> {
    if !manifest::is_newer(current, &m.version) {
        return Ok(Check::UpToDate);
    }
    let target = manifest::target(std::env::consts::OS, std::env::consts::ARCH)
        .ok_or("Updates are not published for this platform.")?;
    let artifact = manifest::artifact(m, &target, installer)
        .ok_or_else(|| format!("Version {} has no download for {target}.", m.version))?;
    let found = Found {
        version: m.version.trim_start_matches('v').to_string(),
        notes: m.notes.clone().unwrap_or_default(),
        artifact: artifact.clone(),
    };
    Ok(if !manual && skipped == Some(found.version.as_str()) {
        Check::Skipped(found)
    } else {
        Check::Available(found)
    })
}

/// Downloads `url`, reporting whole percentages when the size is known.
async fn download(url: &str, mut progress: impl FnMut(u8) + Send) -> Result<Vec<u8>, String> {
    let response = client()?
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| format!("The download failed: {e}"))?;
    let total = response.content_length();
    let mut bytes = Vec::with_capacity(total.unwrap_or(0) as usize);
    let mut stream = response.bytes_stream();
    let mut last = 0;
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| format!("The download failed: {e}"))?;
        bytes.extend_from_slice(&chunk);
        if let Some(total) = total.filter(|t| *t > 0) {
            let percent = ((bytes.len() as u64 * 100) / total).min(100) as u8;
            if percent != last {
                last = percent;
                progress(percent);
            }
        }
    }
    Ok(bytes)
}

/// Downloads an artifact and checks it against its signature with `public_key` (the release key
/// in the app; a test key in tests).
pub async fn download_verified(
    artifact: &Artifact,
    public_key: &str,
    progress: impl FnMut(u8) + Send,
) -> Result<Vec<u8>, String> {
    let bytes = download(&artifact.url, progress).await?;
    manifest::verify(&bytes, &artifact.signature, public_key)?;
    Ok(bytes)
}

/// What to start once the new version is in place.
pub enum Restart {
    /// Run this program (Linux, macOS `open`).
    Program(PathBuf, Vec<String>),
    /// The installer relaunches the app itself (Windows NSIS `/R`).
    ByInstaller,
}

/// Writes a verified download into a fresh, randomly named, owner-only folder in the temp
/// directory. A shared, predictable path (`/tmp/dbplus-update-<pid>`) would let another local
/// user create that folder first and swap the package between the signature check and the
/// install, which for .deb / .rpm runs as root.
fn temp_file(name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = private_dir(&std::env::temp_dir())?;
    let path = dir.join(name);
    write_new(&path, bytes).map_err(|e| format!("The update could not be saved: {e}"))?;
    Ok(path)
}

/// Creates `<parent>/dbplus-update-<random>`, failing if anything is already there; on Unix only
/// the owner may enter it.
pub fn private_dir(parent: &Path) -> Result<PathBuf, String> {
    let dir = parent.join(format!("dbplus-update-{}", uuid::Uuid::new_v4().simple()));
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        builder.mode(0o700);
    }
    builder
        .create(&dir)
        .map_err(|e| format!("The update could not be saved: {e}"))?;
    Ok(dir)
}

/// Writes a file that must not exist yet (never follows a planted link).
fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

/// Puts the verified update in place, as the Tauri updater does for each kind of install.
pub fn install(bytes: &[u8], installer: Installer) -> Result<Restart, String> {
    match installer {
        Installer::AppImage => {
            let target = PathBuf::from(
                std::env::var_os("APPIMAGE").ok_or("This copy is not running as an AppImage.")?,
            );
            replace_file(&target, bytes)?;
            Ok(Restart::Program(target, Vec::new()))
        }
        Installer::Deb | Installer::Rpm => {
            let (name, args): (&str, &[&str]) = if installer == Installer::Deb {
                ("update.deb", &["dpkg", "-i"])
            } else {
                ("update.rpm", &["rpm", "-U"])
            };
            let file = temp_file(name, bytes)?;
            // The system asks for the administrator password (the window's Linux hint says so).
            let status = std::process::Command::new("pkexec")
                .args(args)
                .arg(&file)
                .status()
                .map_err(|e| format!("The package could not be installed: {e}"))?;
            let _ = std::fs::remove_file(&file);
            if !status.success() {
                return Err("The package was not installed (the password prompt was cancelled or the install failed).".into());
            }
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            Ok(Restart::Program(exe, Vec::new()))
        }
        Installer::Nsis | Installer::Msi => {
            let file = temp_file("DB+ SQL Manager setup.exe", bytes)?;
            // Tauri's passive mode: a progress bar, no questions; /R starts the app afterwards.
            std::process::Command::new(&file)
                .args(["/P", "/R"])
                .spawn()
                .map_err(|e| format!("The installer could not be started: {e}"))?;
            Ok(Restart::ByInstaller)
        }
        Installer::App => {
            let archive = temp_file("update.app.tar.gz", bytes)?;
            let unpacked = archive.with_file_name("unpacked");
            std::fs::create_dir_all(&unpacked).map_err(|e| e.to_string())?;
            let status = std::process::Command::new("/usr/bin/tar")
                .arg("-xzf")
                .arg(&archive)
                .arg("-C")
                .arg(&unpacked)
                .status()
                .map_err(|e| format!("The update could not be unpacked: {e}"))?;
            if !status.success() {
                return Err("The update could not be unpacked.".into());
            }
            let new_app = std::fs::read_dir(&unpacked)
                .map_err(|e| e.to_string())?
                .filter_map(Result::ok)
                .map(|e| e.path())
                .find(|p| p.extension().is_some_and(|x| x == "app"))
                .ok_or("The update has no application bundle.")?;
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let bundle = exe
                .ancestors()
                .find(|p| p.extension().is_some_and(|x| x == "app"))
                .ok_or("This copy is not running from an application bundle.")?
                .to_path_buf();
            let backup = archive.with_file_name("previous.app");
            std::fs::rename(&bundle, &backup)
                .map_err(|e| format!("The application could not be replaced: {e}"))?;
            if let Err(e) = std::fs::rename(&new_app, &bundle) {
                let _ = std::fs::rename(&backup, &bundle);
                return Err(format!("The application could not be replaced: {e}"));
            }
            let _ = std::fs::remove_dir_all(&backup);
            Ok(Restart::Program(
                PathBuf::from("/usr/bin/open"),
                vec!["-n".into(), bundle.to_string_lossy().into_owned()],
            ))
        }
    }
}

/// Replaces `target` with `bytes` atomically (a file beside it, renamed over it), keeping it
/// executable.
pub fn replace_file(target: &Path, bytes: &[u8]) -> Result<(), String> {
    let staged = target.with_extension("update");
    // A leftover from an interrupted update is replaced, never written through.
    let _ = std::fs::remove_file(&staged);
    write_new(&staged, bytes).map_err(|e| format!("The update could not be saved: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755))
            .map_err(|e| e.to_string())?;
    }
    std::fs::rename(&staged, target).map_err(|e| {
        let _ = std::fs::remove_file(&staged);
        format!("The application could not be replaced: {e}")
    })
}

/// Checks for an update in the background; an available one opens the update window, and the
/// outcome goes to `on_result` (the welcome screen's footer label). Offline or GitHub errors only
/// reach `on_result`: start-up stays quiet, as in the Tauri app.
pub fn check_and_prompt(
    manual: bool,
    on_result: impl FnOnce(Result<&Check, &str>, &mut App) + 'static,
    cx: &mut App,
) {
    let services = cx.global::<Services>();
    let skipped = services.prefs.skipped_update_version.clone();
    let task = services
        .backend
        .call(move |_| async move { check(skipped, manual).await });
    cx.spawn(async move |cx| {
        let result = task.await;
        cx.update(|cx| match &result {
            Ok(check) => {
                if let Check::Available(found) = check {
                    open(found.clone(), cx);
                }
                on_result(Ok(check), cx);
            }
            Err(error) => {
                log::warn!("update check failed: {error}");
                on_result(Err(error), cx);
            }
        });
    })
    .detach();
}

/// The welcome footer's label for a check (`updateManager.ts` `UPDATE_LABELS`), and whether an
/// update is ready.
pub fn footer_label(result: Result<&Check, &str>) -> (String, bool) {
    match result {
        Ok(Check::Available(_)) => ("Update available".into(), true),
        Ok(Check::Skipped(_)) => ("Update available".into(), false),
        Ok(Check::UpToDate) => ("Up to date".into(), false),
        Err(_) => ("Couldn\u{2019}t check for updates".into(), false),
    }
}

/// Opens the update window for `found` and carries out its Update button.
pub fn open(found: Found, cx: &mut App) {
    let version = found.version.clone();
    crate::shell::open_update_window(
        CURRENT_VERSION.to_string(),
        version.clone(),
        move |view, cx| {
            view.update(cx, |w, cx| {
                w.set_ready(CURRENT_VERSION, &version, &found.notes, cx)
            });
            cx.subscribe(view, move |view, event: &UpdateEvent, cx| {
                if let UpdateEvent::Install = event {
                    run_install(view, found.clone(), cx);
                }
            })
            .detach();
        },
        cx,
    );
}

fn run_install(window: Entity<UpdateWindow>, found: Found, cx: &mut App) {
    let Some(kind) = installer() else {
        window.update(cx, |w, cx| {
            w.set_error(
                "This copy was not installed by an installer DB+ can update. Download the new version from the releases page.",
                cx,
            )
        });
        return;
    };
    let (progress_tx, mut progress_rx) = futures::channel::mpsc::unbounded::<u8>();
    let artifact = found.artifact.clone();
    let task = cx.global::<Services>().backend.call(move |_| async move {
        download_verified(&artifact, manifest::PUBLIC_KEY, move |p| {
            let _ = progress_tx.unbounded_send(p);
        })
        .await
    });
    let progress_window = window.downgrade();
    cx.spawn(async move |cx| {
        while let Some(p) = progress_rx.next().await {
            let _ = progress_window.update(cx, |w, cx| w.set_progress(p, cx));
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        let bytes = match task.await {
            Ok(bytes) => bytes,
            Err(error) => {
                window.update(cx, |w, cx| w.set_error(error, cx));
                return;
            }
        };
        window.update(cx, |w, cx| w.set_installing(cx));
        // Installing can wait on a password prompt or a large copy: off the UI thread.
        let installed = cx
            .background_executor()
            .spawn(async move { install(&bytes, kind) })
            .await;
        match installed {
            Ok(restart) => {
                window.update(cx, |w, cx| w.set_restarting(cx));
                cx.update(|cx| {
                    if let Restart::Program(program, args) = restart {
                        if let Err(e) = std::process::Command::new(program).args(args).spawn() {
                            log::warn!("relaunch failed: {e}");
                        }
                    }
                    cx.quit();
                });
            }
            Err(error) => {
                window.update(cx, |w, cx| w.set_error(error, cx));
            }
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::{decide, footer_label, replace_file, Check};
    use dbplus_core::features::updater::{parse_manifest, Installer};

    fn manifest(version: &str) -> dbplus_core::features::updater::Manifest {
        let target =
            dbplus_core::features::updater::target(std::env::consts::OS, std::env::consts::ARCH)
                .unwrap();
        parse_manifest(&format!(
            r#"{{ "version": "{version}", "notes": "n",
                 "platforms": {{ "{target}": {{ "signature": "s", "url": "u" }} }} }}"#
        ))
        .unwrap()
    }

    #[test]
    fn quiet_checks_respect_a_skipped_version_and_manual_ones_do_not() {
        let m = manifest("v2.0.0");
        assert!(matches!(
            decide(&m, "1.0.0", None, false, Some(Installer::AppImage)),
            Ok(Check::Available(f)) if f.version == "2.0.0"
        ));
        assert!(matches!(
            decide(&m, "1.0.0", Some("2.0.0"), false, None),
            Ok(Check::Skipped(_))
        ));
        assert!(matches!(
            decide(&m, "1.0.0", Some("2.0.0"), true, None),
            Ok(Check::Available(_))
        ));
        assert!(matches!(
            decide(&m, "2.0.0", None, true, None),
            Ok(Check::UpToDate)
        ));
    }

    #[test]
    fn the_welcome_footer_says_what_the_check_found() {
        let m = manifest("9.0.0");
        let found = decide(&m, "1.0.0", None, false, None).unwrap();
        assert_eq!(footer_label(Ok(&found)), ("Update available".into(), true));
        assert_eq!(
            footer_label(Ok(&Check::UpToDate)),
            ("Up to date".into(), false)
        );
        assert_eq!(
            footer_label(Err("offline")),
            ("Couldn\u{2019}t check for updates".into(), false)
        );
    }

    #[test]
    fn downloads_go_to_a_new_private_folder() {
        let parent = std::env::temp_dir().join(format!("dbplus-private-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&parent).unwrap();
        let a = super::private_dir(&parent).unwrap();
        let b = super::private_dir(&parent).unwrap();
        assert_ne!(a, b, "a new name each time");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&a).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        let _ = std::fs::remove_dir_all(parent);
    }

    #[test]
    fn a_file_is_replaced_in_one_step_and_stays_executable() {
        let dir = std::env::temp_dir().join(format!("dbplus-replace-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("app.AppImage");
        std::fs::write(&target, b"old").unwrap();
        replace_file(&target, b"new").unwrap();
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&target).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o755);
        }
        assert!(!dir.join("app.update").exists(), "no staged file left");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Network: reads the real `latest.json` and checks its signature format against the key.
    /// `cargo test --release --lib updater::tests::the_published_manifest -- --ignored`
    #[test]
    #[ignore]
    fn the_published_manifest_parses_for_this_platform() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let result = runtime.block_on(super::check(None, true));
        eprintln!("{result:?}");
        // Until a full (not pre-) release publishes latest.json, GitHub answers 404.
        assert!(
            result.is_ok() || result.as_ref().is_err_and(|e| e.contains("HTTP 404")),
            "{result:?}"
        );
    }

    /// The whole update path short of the window: check a served manifest, download, verify with
    /// the signing key, and swap an "installed" AppImage. Serve a directory with `latest.json`
    /// (version above this build, `linux-x86_64-appimage` pointing at a file beside it, signed by
    /// `cargo packager signer sign`), then run with `DBPLUS_UPDATE_ENDPOINT=<url of latest.json>
    /// DBPLUS_SIGNING_PUBKEY=<key.pub file> ... -- --ignored an_update_installs`.
    #[test]
    #[ignore]
    fn an_update_installs_end_to_end() {
        let key = std::fs::read_to_string(std::env::var("DBPLUS_SIGNING_PUBKEY").unwrap()).unwrap();
        let dir = std::env::temp_dir().join(format!("dbplus-e2e-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let installed = dir.join("DB+.AppImage");
        std::fs::write(&installed, b"old version").unwrap();
        // The app reads $APPIMAGE; this test process is the only reader.
        std::env::set_var("APPIMAGE", &installed);
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let found = match runtime.block_on(super::check(None, true)).unwrap() {
            Check::Available(found) => found,
            other => panic!("expected an update, got {other:?}"),
        };
        let mut seen = Vec::new();
        let bytes = runtime
            .block_on(super::download_verified(&found.artifact, &key, |p| {
                seen.push(p)
            }))
            .unwrap();
        assert_eq!(seen.last(), Some(&100), "progress reaches 100%: {seen:?}");
        let release_key = dbplus_core::features::updater::PUBLIC_KEY;
        assert!(
            runtime
                .block_on(super::download_verified(
                    &found.artifact,
                    release_key,
                    |_| {}
                ))
                .is_err(),
            "a file signed by another key is refused"
        );

        match super::install(&bytes, Installer::AppImage).unwrap() {
            super::Restart::Program(program, _) => assert_eq!(program, installed),
            super::Restart::ByInstaller => panic!("an AppImage restarts itself"),
        }
        assert_eq!(std::fs::read(&installed).unwrap(), bytes);
        let _ = std::fs::remove_dir_all(dir);
    }
}
