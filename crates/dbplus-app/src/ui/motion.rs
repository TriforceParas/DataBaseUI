//! Follows the system "reduce motion" preference, as the React app did through
//! `@media (prefers-reduced-motion: reduce)`. GPUI only keeps a flag
//! ([`App::reduce_motion`]); nothing sets it from the OS, so this does, at startup and whenever
//! the preference changes. Every animation in the app already checks that flag.
//!
//! - Linux: the desktop portal's `org.freedesktop.appearance` `reduced-motion`, GNOME's
//!   `enable-animations` and KDE's `AnimationDurationFactor`, read through the portal (which works
//!   inside Flatpak too) and followed through its `SettingChanged` signal.
//! - Windows: "Animation effects" (`SPI_GETCLIENTAREAANIMATION`), checked every two seconds.
//! - macOS: "Reduce motion" (`NSWorkspace.accessibilityDisplayShouldReduceMotion`), likewise.

use gpui_kit::App;

/// What the Linux desktop reports. Any one source asking for less motion is enough: GNOME's
/// portal does not always mirror `enable-animations` into the freedesktop key.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct LinuxMotion {
    /// `org.freedesktop.appearance` `reduced-motion` is 1.
    pub freedesktop_reduced: Option<bool>,
    /// `org.gnome.desktop.interface` `enable-animations`.
    pub gnome_animations: Option<bool>,
    /// `org.kde.kdeglobals.KDE` `AnimationDurationFactor` (0 turns animations off).
    pub kde_factor: Option<f64>,
}

impl LinuxMotion {
    pub fn reduce(&self) -> bool {
        self.freedesktop_reduced == Some(true)
            || self.gnome_animations == Some(false)
            || self.kde_factor.is_some_and(|f| f <= 0.0)
    }
}

/// Environment override, mainly for trying the reduced-motion paths: `DBPLUS_REDUCE_MOTION=1`
/// forces it on, `0` forces it off.
fn forced() -> Option<bool> {
    parse_forced(std::env::var("DBPLUS_REDUCE_MOTION").ok().as_deref())
}

pub fn parse_forced(value: Option<&str>) -> Option<bool> {
    match value?.trim() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// Starts following the system preference. Call once at startup.
pub fn follow_system(cx: &mut App) {
    if let Some(reduce) = forced() {
        cx.set_reduce_motion(reduce);
        return;
    }
    platform::follow(cx);
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod platform {
    use super::LinuxMotion;
    use ashpd::desktop::settings::{ReducedMotion, Settings, APPEARANCE_NAMESPACE};
    use futures::StreamExt as _;
    use gpui_kit::App;

    const GNOME: &str = "org.gnome.desktop.interface";
    const KDE: &str = "org.kde.kdeglobals.KDE";

    async fn read(settings: &Settings) -> LinuxMotion {
        LinuxMotion {
            freedesktop_reduced: settings
                .reduced_motion()
                .await
                .ok()
                .map(|m| m == ReducedMotion::ReducedMotion),
            gnome_animations: settings.read::<bool>(GNOME, "enable-animations").await.ok(),
            kde_factor: settings
                .read::<f64>(KDE, "AnimationDurationFactor")
                .await
                .ok(),
        }
    }

    pub fn follow(cx: &mut App) {
        let (tx, mut rx) = futures::channel::mpsc::unbounded::<bool>();
        // zbus runs on its own reactor, so the portal is watched off the main thread (as GPUI
        // does for the colour scheme) and each answer is applied on it.
        cx.background_executor()
            .spawn(async move {
                let Ok(settings) = Settings::new().await else {
                    log::debug!("no desktop portal; animations follow the app default");
                    return;
                };
                let _ = tx.unbounded_send(read(&settings).await.reduce());
                let Ok(mut changes) = settings.receive_setting_changed().await else {
                    return;
                };
                while let Some(change) = changes.next().await {
                    let relevant = matches!(
                        (change.namespace(), change.key()),
                        (APPEARANCE_NAMESPACE, "reduced-motion")
                            | (GNOME, "enable-animations")
                            | (KDE, "AnimationDurationFactor")
                    );
                    if relevant && tx.unbounded_send(read(&settings).await.reduce()).is_err() {
                        return;
                    }
                }
            })
            .detach();
        cx.spawn(async move |cx| {
            while let Some(reduce) = rx.next().await {
                cx.update(|cx| cx.set_reduce_motion(reduce));
            }
        })
        .detach();
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
mod platform {
    use gpui_kit::App;
    use std::time::Duration;

    #[cfg(target_os = "windows")]
    fn system_reduces_motion() -> bool {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION,
        };
        let mut enabled: i32 = 1;
        // SAFETY: SPI_GETCLIENTAREAANIMATION writes one BOOL to `pvparam`.
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_GETCLIENTAREAANIMATION,
                0,
                (&mut enabled as *mut i32).cast(),
                0,
            )
        };
        ok != 0 && enabled == 0
    }

    #[cfg(target_os = "macos")]
    fn system_reduces_motion() -> bool {
        objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
    }

    pub fn follow(cx: &mut App) {
        cx.set_reduce_motion(system_reduces_motion());
        cx.spawn(async move |cx| loop {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            let reduce = system_reduces_motion();
            cx.update(|cx| {
                if cx.reduce_motion() != reduce {
                    cx.set_reduce_motion(reduce);
                }
            });
        })
        .detach();
    }
}

#[cfg(not(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "windows",
    target_os = "macos"
)))]
mod platform {
    pub fn follow(_: &mut gpui_kit::App) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_linux_source_asking_for_less_motion_wins() {
        assert!(!LinuxMotion::default().reduce());
        let off = LinuxMotion {
            freedesktop_reduced: Some(false),
            gnome_animations: Some(true),
            kde_factor: Some(1.0),
        };
        assert!(!off.reduce());
        for on in [
            LinuxMotion {
                freedesktop_reduced: Some(true),
                ..off
            },
            LinuxMotion {
                gnome_animations: Some(false),
                ..off
            },
            LinuxMotion {
                kde_factor: Some(0.0),
                ..off
            },
        ] {
            assert!(on.reduce(), "{on:?}");
        }
    }

    #[test]
    fn the_environment_can_force_it_either_way() {
        assert_eq!(parse_forced(Some("1")), Some(true));
        assert_eq!(parse_forced(Some(" off ")), Some(false));
        assert_eq!(parse_forced(Some("maybe")), None);
        assert_eq!(parse_forced(None), None);
    }
}
