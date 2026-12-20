//! "Repair cover marker": for MP4 files a write refused as `DamagedCoverMarker` (the cover picture's type
//! marker is damaged), rewrite just that marker (`cmdr_tags::repair_cover_marker`, a safe overwrite that
//! reads the result back). The session then follows the disk for what the user never edited, so pending edits
//! stay pending and the picture shows as the cover. Local files only, like every write.
//!
//! No undo record: the repair changes four bytes per picture and loses nothing, and nothing the user sees
//! as an edit moves.

use std::path::PathBuf;

use serde::Serialize;

use cmdr_tags::repair_cover_marker;

use super::apply::{FailedRow, panicked, reread_media, shown};
use super::session::{LOCAL_VOLUME_ID, TagEditorError, reload, require_editable, with_session};
use crate::crash_reporter::contain_panics;

/// What a repair did, per file; paths as the view shows them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct RepairReport {
    pub repaired: Vec<String>,
    pub failed: Vec<FailedRow>,
}

/// Repairs the cover marker of each of `paths`, which must be tracks of the session. Blocking file work.
pub fn repair_cover_markers(session_id: &str, paths: &[String]) -> Result<RepairReport, TagEditorError> {
    let targets: Vec<PathBuf> = with_session(session_id, |layout, session| {
        require_editable(layout)?;
        // The repair rewrites the file in place by its path: a file on a share never goes through its OS mount.
        if !matches!(layout.source, super::remote::Source::Local) {
            return Err(TagEditorError::ReadOnly);
        }
        paths
            .iter()
            .map(|shown_path| {
                // allowed-native-text: the native path the session showed
                let path = PathBuf::from(shown_path);
                session
                    .by_path
                    .contains_key(&path)
                    .then_some(path)
                    .ok_or(TagEditorError::UnknownTrack)
            })
            .collect()
    })?;
    let mut report = RepairReport::default();
    for path in targets {
        match contain_panics(|| repair_cover_marker(&path)).unwrap_or_else(|| Err(panicked())) {
            Ok(()) => report.repaired.push(shown(&path)),
            Err(error) => report.failed.push(FailedRow {
                path: shown(&path),
                error,
            }),
        }
    }
    // allowed-native-text: the native paths of the files the repair wrote
    let repaired: Vec<PathBuf> = report.repaired.iter().map(PathBuf::from).collect();
    reload(&repaired, None);
    reread_media(LOCAL_VOLUME_ID, &repaired);
    Ok(report)
}
