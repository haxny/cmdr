//! Where a tag session's files are and what its window may do with them (`Layout`), from the
//! Multi-Rename session's names and volume.

use std::path::PathBuf;

use cmdr_tags::format_of;

use super::remote::{Source, remote_writable, source_of};
use super::session::LOCAL_VOLUME_ID;
use super::view::{Access, EmptyReason, ReadOnlyReason};
use crate::multi_rename::session::SessionFiles;

/// The session's audio files in its current order, where they are, and what the window may do
/// with them.
pub(super) struct Layout {
    pub(super) access: Access,
    /// Where the files are read from.
    pub(super) source: Source,
    /// Why no track is listed, when none is.
    pub(super) empty: Option<EmptyReason>,
    pub(super) volume_id: String,
    /// The folder the session's names are relative to.
    pub(super) dir: PathBuf,
    pub(super) tracks: Vec<PathBuf>,
}

pub(super) fn layout_of(files: &SessionFiles) -> Layout {
    let local = files.volume_id == LOCAL_VOLUME_ID;
    let source = if local {
        Source::Local
    } else {
        source_of(&files.volume_id)
    };
    let reachable = !matches!(source, Source::Unavailable);
    let tracks: Vec<PathBuf> = if reachable {
        files
            .names
            .iter()
            .filter(|name| format_of(name).is_some())
            .map(|name| files.dir.join(name))
            .collect()
    } else {
        Vec::new()
    };
    // Only the root volume and a remote volume that can replace a file atomically are written.
    let editable = local || matches!(&source, Source::Remote(volume) if remote_writable(volume.as_ref()));
    let empty = tracks.is_empty().then_some({
        if reachable {
            EmptyReason::NoAudioFiles
        } else {
            EmptyReason::VolumeUnavailable
        }
    });
    Layout {
        access: Access {
            editable,
            reason: (!editable).then_some(ReadOnlyReason::RemoteVolume),
        },
        source,
        empty,
        volume_id: files.volume_id.clone(),
        dir: files.dir.clone(),
        tracks,
    }
}

/// Whether `std::fs` reaches the volume's files (an OS-mounted share), so they can be read.
pub(crate) fn volume_gives_local_paths(volume_id: &str) -> bool {
    crate::file_system::volume::manager::get_volume_manager()
        .get(volume_id)
        .is_some_and(|volume| volume.supports_local_fs_access())
}
