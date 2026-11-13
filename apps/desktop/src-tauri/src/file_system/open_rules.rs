//! Launching a file in the app a person pinned to its file type, with a fallback
//! to the system default when that app is gone.

#[cfg(any(target_os = "macos", test))]
use std::path::PathBuf;

/// How a pinned-app launch ended.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum OpenWithAppOutcome {
    /// The file went to the pinned app.
    Opened,
    /// The pinned app isn't installed, so the system default opened the file.
    /// `app_label` names the missing app for the toast: its bundle id, or the
    /// `.app` file stem for a path.
    #[cfg_attr(
        any(target_os = "linux", target_os = "windows"),
        allow(dead_code, reason = "only macOS has pinned apps that can go missing")
    )]
    AppMissingOpenedDefault { app_label: String },
    /// Nothing opened the file.
    NotOpened,
    /// The launch didn't answer in time and may still go through, so the caller
    /// must NOT fall back to another opener (the file could open twice).
    #[cfg_attr(
        any(target_os = "linux", target_os = "windows"),
        allow(dead_code, reason = "only the macOS launch has a deadline")
    )]
    TimedOut,
}

/// What a stored app choice points at right now.
#[cfg(any(target_os = "macos", test))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ResolvedApp {
    App(PathBuf),
    Missing { label: String },
}

/// Reads a stored app choice: an absolute `.app` path (checked on disk), or a
/// bundle id looked up through `installed`. A bundle id never starts with `/`.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn resolve_app_choice(choice: &str, installed: impl Fn(&str) -> Option<PathBuf>) -> ResolvedApp {
    let choice = choice.trim();
    if choice.starts_with('/') && choice.ends_with(".app") {
        let path = PathBuf::from(choice);
        if path.is_dir() {
            return ResolvedApp::App(path);
        }
        let label = path
            .file_stem()
            .map_or_else(|| choice.to_string(), |s| s.to_string_lossy().into_owned());
        return ResolvedApp::Missing { label };
    }
    match installed(choice).filter(|p| p.is_dir()) {
        Some(path) => ResolvedApp::App(path),
        None => ResolvedApp::Missing {
            label: choice.to_string(),
        },
    }
}

/// Opens `path` in the app `app_choice` names. A gone app falls back to the
/// system default (`open <path>`) and says which app was missing; a launch that
/// errors answers `NotOpened`. Blocking: call it inside `blocking_with_timeout`.
///
/// The `playwright-e2e` build records the file into `crate::open_mock` and
/// answers `Opened`, so a suite run launches nothing.
#[cfg(target_os = "macos")]
pub fn open_with_pinned_app(path: &str, app_choice: &str) -> OpenWithAppOutcome {
    use crate::file_system::open_with::installed_app_path;
    match resolve_app_choice(app_choice, installed_app_path) {
        ResolvedApp::App(app) => launch_in_app(path, &app),
        ResolvedApp::Missing { label } => {
            if launch_default(path) {
                OpenWithAppOutcome::AppMissingOpenedDefault { app_label: label }
            } else {
                OpenWithAppOutcome::NotOpened
            }
        }
    }
}

/// Hands `path` to `app`. The `playwright-e2e` build records instead of launching.
#[cfg(all(target_os = "macos", feature = "playwright-e2e"))]
fn launch_in_app(path: &str, _app: &std::path::Path) -> OpenWithAppOutcome {
    crate::open_mock::record(path.to_string());
    OpenWithAppOutcome::Opened
}

#[cfg(all(target_os = "macos", not(feature = "playwright-e2e")))]
fn launch_in_app(path: &str, app: &std::path::Path) -> OpenWithAppOutcome {
    match crate::file_system::open_with::open_paths_with(&[PathBuf::from(path)], app) {
        Ok(()) => OpenWithAppOutcome::Opened,
        Err(detail) => {
            log::warn!(target: "open_rules", "launching the pinned app failed: {detail}");
            OpenWithAppOutcome::NotOpened
        }
    }
}

/// Opens `path` with the system default. The `playwright-e2e` build records instead.
#[cfg(all(target_os = "macos", feature = "playwright-e2e"))]
fn launch_default(path: &str) -> bool {
    crate::open_mock::record(path.to_string());
    true
}

#[cfg(all(target_os = "macos", not(feature = "playwright-e2e")))]
fn launch_default(path: &str) -> bool {
    match std::process::Command::new("open").arg(path).spawn() {
        Ok(_) => true,
        Err(e) => {
            log::warn!(target: "open_rules", "system default open failed: {e}");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestDir;

    #[test]
    fn resolves_bundle_id_to_installed_path() {
        let dir = TestDir::new("open_rules_bundle");
        let app = dir.join("PDFCraft.app");
        std::fs::create_dir(&app).expect("create app dir");
        let expected = app.clone();
        let got = resolve_app_choice("com.example.pdfcraft", move |id| {
            (id == "com.example.pdfcraft").then(|| expected.clone())
        });
        assert_eq!(got, ResolvedApp::App(app));
    }

    #[test]
    fn missing_bundle_id_reports_missing_with_id_as_label() {
        let got = resolve_app_choice("com.example.gone", |_| None);
        assert_eq!(
            got,
            ResolvedApp::Missing {
                label: "com.example.gone".to_string()
            }
        );
    }

    #[test]
    fn absolute_app_path_that_exists_resolves() {
        let dir = TestDir::new("open_rules_path");
        let app = dir.join("Thing.app");
        std::fs::create_dir(&app).expect("create app dir");
        let got = resolve_app_choice(&app.to_string_lossy(), |_| None);
        assert_eq!(got, ResolvedApp::App(app));
    }

    #[test]
    fn absolute_app_path_gone_is_missing_with_file_stem_label() {
        let dir = TestDir::new("open_rules_gone");
        let app = dir.join("Vanished.app");
        let got = resolve_app_choice(&app.to_string_lossy(), |_| None);
        assert_eq!(
            got,
            ResolvedApp::Missing {
                label: "Vanished".to_string()
            }
        );
    }
}
