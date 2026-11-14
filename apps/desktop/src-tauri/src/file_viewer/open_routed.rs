//! Enter, double-click, and the context menu's Open on a file only a ROUTE serves (an
//! archive entry): pull a fresh read-only copy with the "Open with" machinery
//! (`open_with_extract::launch_paths`, same dir, sweep, reaper and `0o444` copy) and hand
//! that copy to the app an open rule pins, else to the system default app.
//!
//! The frontend can't open the inner path itself: it doesn't exist on disk, so the OS
//! open would be a silent no-op. This is the plain-open sibling of the menu's
//! `launch_with`, minus the picked app: the launch reuses `open_path_with_app` (pinned
//! app) and `default_app::open_with_default_app` (everything else), so the e2e mock, the
//! deadlines and the typed refusals stay in one place.
//!
//! A pull that can't finish launches nothing and answers a typed [`OpenWithCopyRefused`],
//! the same payload the menu path emits as an event, so the frontend words it with the
//! one toast it already has. After a launch it also emits `OpenWithCopyLaunched`, so
//! the person hears that what the app saves won't reach the archive.
//!
//! macOS-only, like the "Open with" extraction it rides on.

use std::path::{Path, PathBuf};

use cmdr_fs::log_error::LogError;
use cmdr_fs::log_private::LogPrivate;
use tauri::AppHandle;
use tauri_specta::Event as _;

use super::open_with_extract::{OpenWithCopyLaunched, OpenWithCopyRefused, launch_paths};
use crate::file_system::default_app::{OpenPathError, open_with_default_app};
use crate::file_system::open_rules::{OpenWithAppOutcome, ResolvedApp, resolve_app_choice};

/// Shown when no app name can be found for the toast (no default handler registered).
const UNKNOWN_APP_NAME: &str = "macOS";

/// How a default-app open ended, in the pinned-app launch's terms.
fn outcome_of_default_open(result: Result<(), OpenPathError>) -> OpenWithAppOutcome {
    match result {
        Ok(()) => OpenWithAppOutcome::Opened,
        Err(OpenPathError::TimedOut) => OpenWithAppOutcome::TimedOut,
        Err(_) => OpenWithAppOutcome::NotOpened,
    }
}

/// The app's display name a toast names: the pinned app when it's installed, else the
/// default handler for the file's extension, else [`UNKNOWN_APP_NAME`]. Blocking
/// (LaunchServices lookups).
fn app_name_for(path: &Path, app_choice: Option<&str>) -> String {
    use crate::file_system::open_with::{installed_app_path, read_app_display_name};

    if let Some(choice) = app_choice
        && let ResolvedApp::App(app) = resolve_app_choice(choice, installed_app_path)
    {
        return read_app_display_name(&app);
    }
    path.extension()
        .and_then(|ext| ext.to_str())
        .and_then(crate::macos_icons::default_app_path_for_extension)
        .map_or_else(|| UNKNOWN_APP_NAME.to_string(), |app| read_app_display_name(&app))
}

/// Opens `path` (a file inside an archive) in the pinned app `app_choice`, or in its
/// default app when `None`. See the module doc.
pub(crate) async fn open_routed_file(
    app: AppHandle,
    path: String,
    app_choice: Option<String>,
) -> Result<OpenWithAppOutcome, OpenWithCopyRefused> {
    let row = PathBuf::from(&path);
    let pulled = vec![row.clone()];
    let choice = app_choice.clone();
    let pull = tauri::async_runtime::spawn_blocking(move || {
        let name = app_name_for(&pulled[0], choice.as_deref());
        match launch_paths(&pulled) {
            Ok(copies) => Ok((copies, name)),
            Err(refused) => Err((refused, name)),
        }
    })
    .await;
    let (copies, app_name) = match pull {
        Ok(Ok(pulled)) => pulled,
        Ok(Err((refused, app_name))) => {
            log::warn!(
                target: "file_actions",
                "Open: couldn't copy {} out of its archive: {}",
                LogPrivate::path(&refused.path),
                LogError(&refused.error)
            );
            return Err(OpenWithCopyRefused::with_app_name(&refused, app_name));
        }
        Err(e) => {
            log::warn!(target: "file_actions", "Open: the copy task didn't finish: {e}");
            return Ok(OpenWithAppOutcome::NotOpened);
        }
    };
    let Some(copy) = copies.first() else {
        return Ok(OpenWithAppOutcome::NotOpened);
    };
    let copy_str = copy.to_string_lossy().into_owned();
    let outcome = match app_choice {
        Some(choice) => crate::commands::file_actions::open_path_with_app(copy_str, choice).await,
        None => outcome_of_default_open(open_with_default_app(copy_str, None).await),
    };
    if matches!(
        outcome,
        OpenWithAppOutcome::Opened | OpenWithAppOutcome::AppMissingOpenedDefault { .. }
    ) && let Some(notice) = OpenWithCopyLaunched::with_app_name(std::slice::from_ref(&row), &copies, app_name)
        && let Err(e) = notice.emit(&app)
    {
        log::warn!(target: "file_actions", "Open: couldn't tell the main window the app got a copy: {e}");
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_default_open_maps_onto_the_pinned_launch_outcomes() {
        assert_eq!(outcome_of_default_open(Ok(())), OpenWithAppOutcome::Opened);
        assert_eq!(
            outcome_of_default_open(Err(OpenPathError::TimedOut)),
            OpenWithAppOutcome::TimedOut
        );
        assert_eq!(
            outcome_of_default_open(Err(OpenPathError::NotOpened { exit_code: Some(1) })),
            OpenWithAppOutcome::NotOpened
        );
    }
}
