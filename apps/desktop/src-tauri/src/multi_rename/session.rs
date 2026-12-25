//! Free-function view of the app's one Multi-Rename engine (`app_multi_rename()`), for the fork's
//! Tags window, which grew up against the old global session table. The sessions themselves live
//! in the `cmdr-multi-rename` crate; this file only forwards to them, plus the Tags window's own
//! way of opening one (`session_tags.rs`).

use std::sync::Arc;

pub use cmdr_multi_rename::session::*;

use super::app_host::app_multi_rename;
use super::error::MultiRenameError;
use super::media::SessionMedia;

// Fork: what the tag editor's Tags window needs of a session, kept apart so the rest of the
// app talks to the engine directly.
#[path = "session_tags.rs"]
mod tags;
#[cfg(test)]
pub(crate) use tags::open_for_tags;
pub(crate) use tags::{OpenHandshake, TagsOpened, plan_for_tags};

#[cfg(test)]
#[path = "session_tags_test.rs"]
mod tags_test;

/// [`MultiRename::open`] on the app's engine.
#[cfg(test)]
pub(crate) fn open(
    listing_id: &cmdr_listing::ListingId,
    include_hidden: bool,
    selected: Option<&[usize]>,
    expected_sequence: u64,
) -> Result<MultiRenameOpened, MultiRenameError> {
    app_multi_rename().open(listing_id, include_hidden, selected, expected_sequence)
}

pub(crate) fn close(session_id: &str) {
    app_multi_rename().close(session_id);
}

pub(crate) fn files_of(session_id: &str) -> Result<SessionFiles, MultiRenameError> {
    app_multi_rename().files_of(session_id)
}

#[cfg(test)]
pub(crate) fn move_row(session_id: &str, row: usize, direction: RowMove) -> Result<usize, MultiRenameError> {
    app_multi_rename().move_row(session_id, row, direction)
}

pub(crate) fn media_over(volume_id: &str, dir: &cmdr_fs::app_path::AppPath) -> Vec<Arc<SessionMedia>> {
    app_multi_rename().media_over(volume_id, dir)
}

/// A Tags window owns the session: eviction passes it by. The window itself holds through
/// [`hold_with_twin`]; tests hold with this alone.
#[cfg(test)]
pub(crate) fn hold(session_id: &str) -> Result<(), MultiRenameError> {
    app_multi_rename().hold(session_id)
}

pub(crate) fn release(session_id: &str) {
    app_multi_rename().release(session_id);
}

pub(crate) fn is_held(session_id: &str) -> bool {
    app_multi_rename().is_held(session_id)
}

#[cfg(test)]
pub(crate) fn held_twin(session_id: &str) -> Option<String> {
    app_multi_rename().held_twin(session_id)
}

/// Holds the session and names the window that already shows the same files, as one step.
pub(crate) fn hold_with_twin(session_id: &str) -> Result<Option<String>, MultiRenameError> {
    app_multi_rename().hold_with_twin(session_id)
}

pub(crate) fn set_order(session_id: &str, names: Vec<String>) -> Result<(), MultiRenameError> {
    app_multi_rename().set_order(session_id, names)
}

/// A new session over the same files minus the folders, its media cache empty.
pub(crate) fn reopen(session_id: &str) -> Result<MultiRenameOpened, MultiRenameError> {
    app_multi_rename().reopen_files_only(session_id)
}

// Test-only free functions for the fork's tests, which grew up against the old global table.
#[cfg(test)]
pub(crate) fn preview_session(
    session_id: &str,
    spec: &super::plan::MultiRenameSpec,
) -> Result<MultiRenamePreview, MultiRenameError> {
    app_multi_rename().preview(session_id, spec)
}

#[cfg(test)]
pub(crate) fn page(
    session_id: &str,
    preview_id: u64,
    offset: usize,
    limit: usize,
    filter: PreviewFilter,
) -> Result<Vec<super::plan::PreviewRow>, MultiRenameError> {
    app_multi_rename().page(session_id, preview_id, offset, limit, filter)
}

#[cfg(test)]
pub(crate) fn start_media(session_id: &str, emit: super::media::ProgressEmit) -> Result<(), MultiRenameError> {
    app_multi_rename().start_media(session_id, emit)
}

#[cfg(test)]
pub(crate) fn start_media_with(session_id: &str, loader: super::media::Loader) -> Result<(), MultiRenameError> {
    app_multi_rename().start_media_with(session_id, loader)
}

#[cfg(test)]
pub(crate) fn media_progress(session_id: &str) -> Result<super::media::MediaProgress, MultiRenameError> {
    app_multi_rename().media_progress(session_id)
}

#[cfg(test)]
pub(crate) fn media_overview(session_id: &str) -> Result<super::media::MediaOverview, MultiRenameError> {
    app_multi_rename().media_overview(session_id)
}
