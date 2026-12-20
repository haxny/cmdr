//! Where a tag session's files are and what its window may do with them (`Layout`), from the
//! Multi-Rename session's names and volume.

use std::path::PathBuf;

use cmdr_fs::app_path::{AppPath, RelativeAppPath};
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

/// The OS-path form of a session's folder: the native path where it has one, else its app spelling as a path.
pub(crate) fn os_dir(dir: &AppPath) -> PathBuf {
    // allowed-native-text: a remote volume's own path spelling carried as a PathBuf, read back by `AppPathBuf::from_native` as written (see the doc above)
    dir.to_native().unwrap_or_else(|_| PathBuf::from(dir.wire().as_ref()))
}

/// The OS-path form of the session name `name` inside `dir`: the native path where the folder has one, else the
/// app spelling as a path (the remote volumes' own paths, which [`AppPathBuf::from_native`] reads back as written).
pub(super) fn os_path(dir: &AppPath, name: &str) -> PathBuf {
    RelativeAppPath::new(name)
        .ok()
        .and_then(|rel| dir.join_relative(rel).ok())
        .map_or_else(
            // allowed-native-text: a remote volume's own path spelling carried as a PathBuf, read back by `AppPathBuf::from_native` as written (see the doc above)
            || PathBuf::from(dir.wire().as_ref()).join(name),
            |joined| {
                joined
                    .to_native()
                    // allowed-native-text: a remote volume's own path spelling carried as a PathBuf, read back by `AppPathBuf::from_native` as written (see the doc above)
                    .unwrap_or_else(|_| PathBuf::from(joined.wire().as_ref()))
            },
        )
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
            .map(|name| os_path(&files.dir, name))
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
        dir: os_dir(&files.dir),
        tracks,
    }
}

/// Whether `std::fs` reaches the volume's files (an OS-mounted share), so they can be read.
pub(crate) fn volume_gives_local_paths(volume_id: &str) -> bool {
    crate::file_system::volume::manager::get_volume_manager()
        .get(volume_id)
        .is_some_and(|volume| volume.supports_local_fs_access())
}
