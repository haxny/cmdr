//! macOS: Finder reveals, Finder's Get Info window, and the text editor LaunchServices names.

use cmdr_fs::deadline::blocking_typed_result_with_timeout;
use std::path::{Path, PathBuf};

use cmdr_fs::log_error::LogError;
use cmdr_fs::log_private::LogPrivate;
use tauri::AppHandle;
use tauri_specta::Event as _;

use super::OpenRoutedError;
use crate::file_system::default_app::{OpenPathError, open_with_default_app};
use crate::file_viewer::open_with_extract::{OpenWithCopyLaunched, OpenWithCopyRefused, launch_paths};
use tokio::time::Duration;

use crate::file_system::get_info::GetInfoError;
use crate::file_system::text_editor::{EditorOpenReport, OpenInEditorError};

/// Get Info is one no-prompt permission read and one `spawn` of `osascript`. The
/// window, or the first-time prompt, appears after the command has answered.
const GET_INFO_TIMEOUT: Duration = Duration::from_secs(5);

/// Opening a file is one `spawn` of `open`; the wait is for the installed-app
/// lookup in front of it and the name read behind it.
const OPEN_IN_EDITOR_TIMEOUT: Duration = Duration::from_secs(5);

/// A volume's Trash is a folder a pane lists (`get_trash_dir`), so there's no view to open.
pub(crate) fn open_trash_view(
    _path: &cmdr_fs::app_path::AppPath,
) -> Result<super::TrashView, cmdr_operations::MutationError> {
    Ok(super::TrashView::NoView)
}

/// Reveals `path` in Finder. The E2E build records it instead: Finder would take the front
/// position and write a `.DS_Store` into the fixture tree.
/// Finder shows it from a thread of its own, so this answers once that thread has started.
pub(crate) async fn reveal_in_file_manager(path: String) -> Result<(), super::RevealError> {
    // A path with no native form (a scheme path, a `..`) names nothing Finder can show.
    let native = crate::commands::wire_path::native(&path).map_err(|_| super::RevealError::NoPath)?;
    let path = native.to_string_lossy().into_owned();
    #[cfg(feature = "playwright-e2e")]
    {
        crate::open_mock::record(path);
        Ok(())
    }
    #[cfg(not(feature = "playwright-e2e"))]
    {
        crate::reveal::finder_handoff::reveal_in_finder(&path).map_err(|why| {
            log::warn!(target: "reveal", "Finder wasn't asked to show the item: {why}");
            super::RevealError::NotShown
        })
    }
}

/// Finder's Get Info window, under a timeout.
pub(crate) async fn get_info(path: String) -> Result<(), GetInfoError> {
    blocking_typed_result_with_timeout(
        GET_INFO_TIMEOUT,
        || GetInfoError::TimedOut,
        |detail| {
            crate::log_error!(target: "file_actions", "get_info panicked: {detail}");
            GetInfoError::TimedOut
        },
        // A path with no native form has no Finder window to ask for: nothing launches.
        move || match crate::commands::wire_path::native(&path) {
            Ok(native) => crate::file_system::get_info::open_get_info(&native),
            Err(_) => Err(GetInfoError::LaunchRefused { errno: None }),
        },
    )
    .await
}

/// The chosen editor, through `file_system::text_editor` (which records instead of launching in
/// the E2E build).
pub(crate) async fn open_in_editor(
    path: String,
    app_choice: String,
    ask_about_other_editors: bool,
) -> Result<EditorOpenReport, OpenInEditorError> {
    blocking_typed_result_with_timeout(
        OPEN_IN_EDITOR_TIMEOUT,
        || OpenInEditorError::TimedOut,
        |detail| {
            crate::log_error!(target: "file_actions", "open_in_editor panicked: {detail}");
            OpenInEditorError::TimedOut
        },
        // A path with no native form has no file an editor opens: nothing launches.
        move || match crate::commands::wire_path::native(&path) {
            Ok(native) => {
                crate::file_system::text_editor::platform::open_in_editor(&native, &app_choice, ask_about_other_editors)
            }
            Err(_) => Err(OpenInEditorError::LaunchRefused { errno: None }),
        },
    )
    .await
}

// ---- Opening a file inside an archive ----
//
// Enter, double-click, and the context menu's Open on a file only a ROUTE serves (an archive entry):
// pull a fresh read-only copy with the "Open with" machinery (`open_with_extract::launch_paths`: same
// dir, sweep, reaper and `0o444` copy) and hand that copy to `default_app::open_with_default_app`,
// which follows Cmdr's open rules (a rule's app, else the system default). The inner path doesn't
// exist on disk, so the OS open would be a silent no-op. A pull that can't finish launches nothing and
// answers a typed `OpenWithCopyRefused`; a launch emits `OpenWithCopyLaunched`, so the person hears
// that what the app saves won't reach the archive.

/// Shown when no app name can be found for the toast (no default handler registered).
const UNKNOWN_APP_NAME: &str = "macOS";

/// The app's display name a toast names: the app an open rule names for the file, else the
/// default handler for the file's extension, else [`UNKNOWN_APP_NAME`]. Blocking
/// (rules file read, LaunchServices lookups).
fn app_name_for(path: &Path) -> String {
    use crate::file_system::open_with::read_app_display_name;

    if let Some(name) = path
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(crate::file_system::open_rules::host::rule_app_name_for)
    {
        return name;
    }
    path.extension()
        .and_then(|ext| ext.to_str())
        .and_then(crate::macos_icons::default_app_path_for_extension)
        .map_or_else(|| UNKNOWN_APP_NAME.to_string(), |app| read_app_display_name(&app))
}

/// Opens `path` (a file inside an archive) in its default app. See the section comment above.
pub(crate) async fn open_routed_file(app: AppHandle, path: String) -> Result<(), OpenRoutedError> {
    let row = PathBuf::from(&path);
    let pulled = vec![row.clone()];
    let pull = tauri::async_runtime::spawn_blocking(move || {
        let name = app_name_for(&pulled[0]);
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
            return Err(OpenRoutedError::CopyRefused(OpenWithCopyRefused::new(
                &refused, app_name,
            )));
        }
        Err(e) => {
            log::warn!(target: "file_actions", "Open: the copy task didn't finish: {e}");
            return Err(OpenRoutedError::Open(OpenPathError::NotOpened { exit_code: None }));
        }
    };
    let Some(copy) = copies.first() else {
        return Err(OpenRoutedError::Open(OpenPathError::NotOpened { exit_code: None }));
    };
    let copy_str = copy.to_string_lossy().into_owned();
    open_with_default_app(copy_str, None)
        .await
        .map_err(OpenRoutedError::Open)?;
    if let Some(notice) = OpenWithCopyLaunched::new(std::slice::from_ref(&row), &copies, app_name)
        && let Err(e) = notice.emit(&app)
    {
        log::warn!(target: "file_actions", "Open: couldn't tell the main window the app got a copy: {e}");
    }
    Ok(())
}
