//! The eight window types and their exact sizes and flags (`UI_PARITY_SPEC.md` WIN-01..08).

use gpui_kit::{
    px, size, App, Bounds, SharedString, TitlebarOptions, WindowBackgroundAppearance, WindowBounds,
    WindowDecorations, WindowKind as GpuiWindowKind, WindowOptions,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowKind {
    Main,
    Workspace,
    ConnectionEditor,
    Vault,
    CredentialPrompt,
    Error,
    UpdateNotification,
    Processing,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindowSpec {
    pub width: f32,
    pub height: f32,
    pub min: Option<(f32, f32)>,
    pub resizable: bool,
    pub always_on_top: bool,
    /// `None`: the window draws its own chrome (workspace title bar, processing card).
    pub native_title_bar: bool,
    pub transparent: bool,
}

const fn spec(width: f32, height: f32) -> WindowSpec {
    WindowSpec {
        width,
        height,
        min: None,
        resizable: true,
        always_on_top: false,
        native_title_bar: true,
        transparent: false,
    }
}

impl WindowKind {
    pub fn spec(self) -> WindowSpec {
        match self {
            WindowKind::Main => WindowSpec {
                min: Some((600.0, 300.0)),
                ..spec(1000.0, 700.0)
            },
            WindowKind::Workspace => WindowSpec {
                min: Some((1000.0, 700.0)),
                native_title_bar: false,
                ..spec(1200.0, 800.0)
            },
            WindowKind::ConnectionEditor => spec(800.0, 700.0),
            WindowKind::Vault => spec(800.0, 600.0),
            WindowKind::CredentialPrompt => WindowSpec {
                resizable: false,
                ..spec(400.0, 500.0)
            },
            WindowKind::Error => WindowSpec {
                resizable: false,
                always_on_top: true,
                ..spec(450.0, 300.0)
            },
            WindowKind::UpdateNotification => WindowSpec {
                min: Some((520.0, 360.0)),
                ..spec(640.0, 480.0)
            },
            WindowKind::Processing => WindowSpec {
                resizable: false,
                always_on_top: true,
                native_title_bar: false,
                transparent: true,
                ..spec(400.0, 250.0)
            },
        }
    }

    /// Default title. Windows that name their subject (editor: "New Connection" / "Edit Connection")
    /// pass their own.
    pub fn default_title(self) -> &'static str {
        match self {
            WindowKind::Main => "SQL UI",
            WindowKind::Workspace => "DB+ SQL Manager",
            WindowKind::ConnectionEditor => "New Connection",
            WindowKind::Vault => "Credential Vault",
            WindowKind::CredentialPrompt => "Authentication Required",
            WindowKind::Error => "Application Error",
            WindowKind::UpdateNotification => "Update Available",
            WindowKind::Processing => "Creating your diagram",
        }
    }

    pub fn options(self, title: Option<&str>, cx: &App) -> WindowOptions {
        let spec = self.spec();
        let title: SharedString = title.unwrap_or(self.default_title()).to_string().into();
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(spec.width), px(spec.height)),
                cx,
            ))),
            titlebar: spec.native_title_bar.then(|| TitlebarOptions {
                title: Some(title),
                ..Default::default()
            }),
            // No native frame: the workspace draws its own title bar, the processing card is a card.
            window_decorations: (!spec.native_title_bar).then_some(WindowDecorations::Client),
            window_min_size: spec.min.map(|(w, h)| size(px(w), px(h))),
            is_resizable: spec.resizable,
            kind: if spec.always_on_top {
                GpuiWindowKind::PopUp
            } else {
                GpuiWindowKind::Normal
            },
            window_background: if spec.transparent {
                WindowBackgroundAppearance::Transparent
            } else {
                WindowBackgroundAppearance::Opaque
            },
            ..Default::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::WindowKind::*;

    #[test]
    fn sizes_match_the_parity_spec() {
        for (kind, w, h) in [
            (Main, 1000.0, 700.0),
            (Workspace, 1200.0, 800.0),
            (ConnectionEditor, 800.0, 700.0),
            (Vault, 800.0, 600.0),
            (CredentialPrompt, 400.0, 500.0),
            (Error, 450.0, 300.0),
            (UpdateNotification, 640.0, 480.0),
            (Processing, 400.0, 250.0),
        ] {
            let spec = kind.spec();
            assert_eq!((spec.width, spec.height), (w, h), "{kind:?}");
        }
    }

    #[test]
    fn minimum_sizes_and_resizability() {
        assert_eq!(Main.spec().min, Some((600.0, 300.0)));
        assert_eq!(Workspace.spec().min, Some((1000.0, 700.0)));
        assert_eq!(UpdateNotification.spec().min, Some((520.0, 360.0)));
        for kind in [CredentialPrompt, Error, Processing] {
            assert!(!kind.spec().resizable, "{kind:?} is fixed size");
        }
        for kind in [Main, Workspace, ConnectionEditor, Vault, UpdateNotification] {
            assert!(kind.spec().resizable, "{kind:?} is resizable");
        }
    }

    #[test]
    fn only_error_and_processing_stay_on_top() {
        for kind in [
            Main,
            Workspace,
            ConnectionEditor,
            Vault,
            CredentialPrompt,
            UpdateNotification,
        ] {
            assert!(!kind.spec().always_on_top, "{kind:?}");
        }
        assert!(Error.spec().always_on_top && Processing.spec().always_on_top);
    }

    #[test]
    fn custom_chrome_only_where_the_spec_says_so() {
        assert!(!Workspace.spec().native_title_bar);
        assert!(!Processing.spec().native_title_bar && Processing.spec().transparent);
        for kind in [
            Main,
            ConnectionEditor,
            Vault,
            CredentialPrompt,
            Error,
            UpdateNotification,
        ] {
            assert!(kind.spec().native_title_bar, "{kind:?}");
            assert!(!kind.spec().transparent);
        }
    }

    #[test]
    fn titles_match_the_react_app() {
        assert_eq!(Main.default_title(), "SQL UI");
        assert_eq!(Vault.default_title(), "Credential Vault");
        assert_eq!(CredentialPrompt.default_title(), "Authentication Required");
        assert_eq!(Error.default_title(), "Application Error");
        assert_eq!(UpdateNotification.default_title(), "Update Available");
    }
}
