//! IPC for File > "Send to player": the focused pane's selection, files and folders alike, goes to the app
//! the Tags window plays with, in one launch.

use std::path::PathBuf;

use crate::multi_rename::error::MultiRenameError;
use crate::multi_rename::session::plan_for_tags;
use crate::tag_editor::playback::open_in_player;

/// What became of a "Send to player".
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, specta::Type)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SendToPlayerOutcome {
    /// The launch is asked for; `fell_back` when the chosen app is gone and the defaults were used.
    #[serde(rename_all = "camelCase")]
    Sent { count: usize, fell_back: bool },
    /// The pane shows files no other app can open (a phone or an archive).
    NotOnDisk,
    /// The selection changed or the listing went away since the key was pressed.
    SelectionChanged,
    /// The app didn't start.
    Failed,
}

/// Opens the selected rows of the listing in the app `player` names (a bundle id, or `"default"`).
#[tauri::command]
#[specta::specta]
pub async fn send_selection_to_player(
    app: tauri::AppHandle,
    listing_id: String,
    include_hidden: bool,
    selected_indices: Option<Vec<usize>>,
    expected_sequence: u64,
    player: String,
) -> SendToPlayerOutcome {
    let sent = tauri::async_runtime::spawn_blocking(move || {
        let plan = match plan_for_tags(
            &listing_id,
            include_hidden,
            selected_indices.as_deref(),
            expected_sequence,
        ) {
            Ok(plan) => plan,
            Err(MultiRenameError::SelectionChanged { .. } | MultiRenameError::Gone { .. }) => {
                return SendToPlayerOutcome::SelectionChanged;
            }
            Err(_) => return SendToPlayerOutcome::Failed,
        };
        let (volume_id, entries) = plan.into_selection();
        let visible = crate::file_system::volume::manager::get_volume_manager()
            .get(&volume_id)
            .is_some_and(|volume| volume.paths_are_os_visible());
        if !visible {
            return SendToPlayerOutcome::NotOnDisk;
        }
        let Ok(paths) = entries
            .iter()
            .map(|entry| entry.path.to_native())
            .collect::<Result<Vec<PathBuf>, _>>()
        else {
            return SendToPlayerOutcome::NotOnDisk;
        };
        let count = paths.len();
        match open_in_player(&app, paths, &player) {
            Ok(opened) => SendToPlayerOutcome::Sent {
                count,
                fell_back: opened.fell_back,
            },
            Err(_) => SendToPlayerOutcome::Failed,
        }
    })
    .await;
    sent.unwrap_or(SendToPlayerOutcome::Failed)
}
