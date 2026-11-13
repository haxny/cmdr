//! IPC commands for the "Go to path" dialog.
//!
//! Thin pass-throughs over the `go_to_path` module. `resolve_go_to_path` touches
//! the filesystem (`metadata` / `exists`), so it runs on the blocking pool with a
//! timeout: a hung mount must never freeze IPC.

use tokio::time::Duration;

use crate::go_to_path::command_line_history::{
    COMMAND_LINE_HISTORY, CommandLineHistoryEntry, MAX_COMMAND_LINE_HISTORY,
};
use crate::go_to_path::history::{MAX_RECENTS, RECENT_PATHS, RecentPathEntry};
use crate::go_to_path::{self, GoToPathResolution};
use cmdr_fs::deadline::{DeadlineError, blocking_typed_result_with_timeout};

/// 2s matches the read timeout other filesystem-touching commands use.
const RESOLVE_TIMEOUT: Duration = Duration::from_secs(2);

/// Resolves a typed input against the focused pane's `base_dir`. Serves the
/// live as-you-type warning, the actual jump, and the clipboard-prefill check.
///
/// `go_to_path::resolve` always answers (an unreachable path is a `GoToPathResolution`
/// variant, not an error), so a missed deadline is the only thing this can report.
#[tauri::command]
#[specta::specta]
pub async fn resolve_go_to_path(input: String, base_dir: String) -> Result<GoToPathResolution, DeadlineError> {
    blocking_typed_result_with_timeout(
        RESOLVE_TIMEOUT,
        || DeadlineError::TimedOut,
        |detail| DeadlineError::Unexpected { detail },
        move || Ok(go_to_path::resolve(&input, &base_dir)),
    )
    .await
}

/// Folder names completing `input` for `cd` Tab completion (see `go_to_path::complete`).
/// Reads a directory, so it shares the blocking pool and 2s deadline with resolve.
#[tauri::command]
#[specta::specta]
pub async fn complete_go_to_path(input: String, base_dir: String) -> Result<Vec<String>, DeadlineError> {
    blocking_typed_result_with_timeout(
        RESOLVE_TIMEOUT,
        || DeadlineError::TimedOut,
        |detail| DeadlineError::Unexpected { detail },
        move || {
            let collator = crate::listing_host::listings().collator();
            Ok(go_to_path::complete(&input, &base_dir, &collator))
        },
    )
    .await
}

/// Reads the persisted recent-path entries (newest first).
#[tauri::command]
#[specta::specta]
pub fn get_recent_paths() -> Vec<RecentPathEntry> {
    RECENT_PATHS.entries(None)
}

/// Adds a recent-path entry. Dedupes by resolved path, moves the match to the
/// top, and trims to the fixed cap.
#[tauri::command]
#[specta::specta]
pub fn add_recent_path(app: tauri::AppHandle, entry: RecentPathEntry) -> Result<(), String> {
    RECENT_PATHS.add(&app, entry, MAX_RECENTS);
    Ok(())
}

/// Removes a recent-path entry by id. No-op when the id isn't present.
#[tauri::command]
#[specta::specta]
pub fn remove_recent_path(app: tauri::AppHandle, id: String) -> Result<(), String> {
    RECENT_PATHS.remove(&app, &id);
    Ok(())
}

/// Clears every recent-path entry.
#[tauri::command]
#[specta::specta]
pub fn clear_recent_paths(app: tauri::AppHandle) -> Result<(), String> {
    RECENT_PATHS.clear(&app);
    Ok(())
}

/// Reads the command line's persisted history (newest first).
#[tauri::command]
#[specta::specta]
pub fn get_command_line_history() -> Vec<CommandLineHistoryEntry> {
    COMMAND_LINE_HISTORY.entries(None)
}

/// Adds a command-line entry. Dedupes by text, moves the match to the top, and
/// trims to the fixed cap.
#[tauri::command]
#[specta::specta]
pub fn add_command_line_history(app: tauri::AppHandle, entry: CommandLineHistoryEntry) -> Result<(), String> {
    COMMAND_LINE_HISTORY.add(&app, entry, MAX_COMMAND_LINE_HISTORY);
    Ok(())
}

/// Clears the command line's history.
#[tauri::command]
#[specta::specta]
pub fn clear_command_line_history(app: tauri::AppHandle) -> Result<(), String> {
    COMMAND_LINE_HISTORY.clear(&app);
    Ok(())
}
