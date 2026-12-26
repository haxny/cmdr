//! Tag files on a volume `std::fs` doesn't reach (a share over the app's own SMB session, an SFTP
//! server, ...): which volumes the Tags window can read and write, and the read itself.
//!
//! Reads go through `Volume::read_range` in 64 KiB blocks (`cmdr_media_meta::BlockReader`), so lofty
//! fetches the tag header, a cover, and a trailing tag, never an audiobook's audio (a file's size
//! is its stat; a seek past the audio costs nothing). One file's fetch is capped at
//! [`FETCH_CAP_BYTES`] and its time at the volume's I/O budget. A file never reads through an OS
//! mount path.
//!
//! The write is in `remote_write.rs`.

use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, UNIX_EPOCH};

use cmdr_fs::app_path::AppPathBuf;
use cmdr_fs::deadline::Deadline;
use cmdr_fs::log_private::LogPrivate;
use cmdr_fs::volume::{Volume, VolumeError};
use cmdr_media_meta::{BlockReader, ByteSource, ReadError, VolumeByteSource};
use cmdr_tags::{Fingerprint, TagError, read_audio_info_from, read_tags_from};

use super::session::{Entry, Loaded};
use super::view::ReadErrorCode;
use crate::crash_reporter::contain_panics;
use crate::file_system::volume::io_budget_for_volume;
use crate::ignore_poison::IgnorePoison;
use crate::volume_registry::get_volume_manager;

/// The most bytes one file's read fetches: a cover is the only big thing a tag read needs, and a
/// cover is capped far below this; a file whose tags hide behind more is refused, not downloaded.
pub(super) const FETCH_CAP_BYTES: u64 = 32 * 1024 * 1024;

/// The log target of every network step.
pub(super) const NET: &str = "tag_editor::net";

/// One file's time budget on a local-speed volume; a volume with a live session gets more.
const READ_BUDGET: Duration = Duration::from_secs(10);

/// Where a session's files are read from.
#[derive(Clone)]
pub(super) enum Source {
    /// `std::fs` (the local disk, or an OS-mounted drive).
    Local,
    /// A volume with its own protocol layer, read through `read_range`.
    Remote(Arc<dyn Volume>),
    /// No volume answers for the session's volume id (a disconnected server).
    Unavailable,
}

/// What reads the files of `volume_id`: `std::fs` for the root volume and for an OS-mounted one, the
/// volume's own layer for the rest, nothing for a volume that isn't registered.
pub(super) fn source_of(volume_id: &str) -> Source {
    if volume_id == super::session::LOCAL_VOLUME_ID {
        return Source::Local;
    }
    match get_volume_manager().get(volume_id) {
        None => Source::Unavailable,
        Some(volume) if volume.supports_local_fs_access() => Source::Local,
        Some(volume) => Source::Remote(volume),
    }
}

/// Whether a tag write to `volume` is safe: the volume takes a streamed upload and replaces a file with
/// one atomic rename, so a cut-off write leaves a temp name beside the original, never a partial file
/// at its name. Today only SMB says so (`supports_atomic_replace_rename`); the rest stay read-only.
pub(super) fn remote_writable(volume: &dyn Volume) -> bool {
    volume.is_writable() && volume.supports_streaming() && volume.supports_atomic_replace_rename()
}

/// The runtime the volume layer's futures run on. A blocking-pool thread carries it.
pub(super) fn runtime_handle() -> Option<tokio::runtime::Handle> {
    tokio::runtime::Handle::try_current().ok()
}

/// The fingerprint of the file at `path` on `volume` (its size and modified time), or `None` when it
/// can't be stat'ed in the volume's I/O budget. Blocking: call it off the async executor.
pub(super) fn fingerprint_on(volume: &Arc<dyn Volume>, volume_id: &str, path: &Path) -> Option<Fingerprint> {
    let (size, modified) = stat_on(volume, volume_id, path).ok()?;
    Some(Fingerprint::remote(size, modified))
}

/// Whether the file at `path` still has `recorded`.
pub(super) fn holds_on(volume: &Arc<dyn Volume>, volume_id: &str, recorded: Option<&Fingerprint>, path: &Path) -> bool {
    recorded.is_some_and(|recorded| fingerprint_on(volume, volume_id, path).as_ref() == Some(recorded))
}

/// A file's size and modified time on the volume.
pub(super) fn stat_on(
    volume: &Arc<dyn Volume>,
    volume_id: &str,
    path: &Path,
) -> Result<(u64, Option<std::time::SystemTime>), ReadError> {
    let handle = runtime_handle().ok_or_else(|| ReadError::Io("no runtime".to_string()))?;
    let deadline = Deadline::new(io_budget_for_volume(volume_id, READ_BUDGET));
    let volume = Arc::clone(volume);
    let started = Instant::now();
    let path_for_log = path.to_path_buf();
    // The tag editor keeps OS paths; a volume is asked in app paths.
    let path = AppPathBuf::from_native(path).map_err(|_| ReadError::Io("not a path the volume knows".to_string()))?;
    let entry = handle
        .block_on(cmdr_fs::deadline::timeout_detached_within(
            &deadline,
            || ReadError::TimedOut,
            ReadError::Io,
            async move {
                volume.get_metadata(&path).await.map_err(|error| match error {
                    VolumeError::NotSupported => ReadError::NotSupported,
                    _ => ReadError::Io("the volume refused a stat".to_string()),
                })
            },
        ))
        .inspect_err(|error| {
            log::warn!(
                target: NET,
                "stat {} on {volume_id}: {error:?} after {} ms",
                LogPrivate::file_path(path_for_log.as_path()),
                started.elapsed().as_millis()
            );
        })?;
    if entry.is_directory {
        return Err(ReadError::Io("not a file".to_string()));
    }
    log::debug!(
        target: NET,
        "stat {} on {volume_id}: {:?} bytes in {} ms",
        LogPrivate::file_path(path_for_log.as_path()),
        entry.size,
        started.elapsed().as_millis()
    );
    let modified = entry.modified_at.map(|secs| UNIX_EPOCH + Duration::from_secs(secs));
    Ok((entry.size.unwrap_or(0), modified))
}

/// A [`ByteSource`] that notes the volume's refusal (lofty hides it inside its own error).
struct Noting<S: ByteSource> {
    inner: S,
    refusal: Arc<Mutex<Option<ReadError>>>,
}

impl<S: ByteSource> ByteSource for Noting<S> {
    fn size(&self) -> u64 {
        self.inner.size()
    }

    fn read_at(&self, offset: u64, len: usize) -> std::io::Result<Vec<u8>> {
        self.inner.read_at(offset, len).inspect_err(|error| {
            let noted = ReadError::from_io_ref(error);
            *self.refusal.lock_ignore_poison() = Some(noted);
        })
    }
}

/// Reads one file of `volume`: its tags and duration through block reads, with its fingerprint taken first.
/// A failure is a row with a code, never a panic: the parse is contained, and a volume that went away or
/// stopped answering is `Unreachable`, one that can't read ranges is `VolumeCantRead`.
pub(super) fn read_entry_on(volume: &Arc<dyn Volume>, volume_id: &str, path: &Path) -> Entry {
    let started = Instant::now();
    let entry = read_entry_over(volume, volume_id, path);
    let outcome = match &entry {
        Entry::Loaded(_) => None,
        Entry::Unreadable(code) => Some(*code),
    };
    log::debug!(
        target: NET,
        "read tags of {} on {volume_id}: {} in {} ms",
        LogPrivate::file_path(path),
        outcome.map_or_else(|| "ok".to_string(), |code| format!("{code:?}")),
        started.elapsed().as_millis()
    );
    entry
}

fn read_entry_over(volume: &Arc<dyn Volume>, volume_id: &str, path: &Path) -> Entry {
    let Some(handle) = runtime_handle() else {
        return Entry::Unreadable(ReadErrorCode::Io);
    };
    let Ok(app_path) = AppPathBuf::from_native(path) else {
        return Entry::Unreadable(ReadErrorCode::Io);
    };
    let (size, modified) = match stat_on(volume, volume_id, path) {
        Ok(stat) => stat,
        Err(error) => return Entry::Unreadable(code_of_refusal(&error, volume)),
    };
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let source = VolumeByteSource::new(
        Arc::clone(volume),
        app_path,
        size,
        handle,
        Deadline::new(io_budget_for_volume(volume_id, READ_BUDGET)),
        Arc::new(AtomicBool::new(false)),
    );
    let refusal = Arc::new(Mutex::new(None));
    let mut reader = BlockReader::new(Noting {
        inner: source,
        refusal: Arc::clone(&refusal),
    })
    .with_fetch_cap(FETCH_CAP_BYTES);
    let read = contain_panics(|| read_tags_from(&mut reader, &name));
    let tags = match read {
        None => return Entry::Unreadable(ReadErrorCode::Unreadable),
        Some(Ok(tags)) => tags,
        Some(Err(error)) => {
            let noted = refusal.lock_ignore_poison().clone();
            return Entry::Unreadable(match noted {
                Some(refused @ (ReadError::NotSupported | ReadError::TimedOut)) => code_of_refusal(&refused, volume),
                _ => code_of_tag_error(&error, volume),
            });
        }
    };
    // The same reader again from the start: the blocks it kept make the second pass cheap.
    let info = std::io::Seek::rewind(&mut reader)
        .ok()
        .and_then(|()| contain_panics(|| read_audio_info_from(&mut reader, &name)).flatten());
    let (duration_ms, quality) = super::session::audio_facts(info, Some(size));
    Entry::Loaded(Box::new(Loaded {
        cover_key: tags.cover.as_ref().map(super::view::cover_key),
        disk: tags.clone(),
        edited: tags,
        duration_ms,
        quality,
        fingerprint: Some(Fingerprint::remote(size, modified)),
        // A walk of the boxes over the network would cost round trips per file: a write still repairs it.
        damaged_cover: false,
    }))
}

fn code_of_refusal(error: &ReadError, volume: &Arc<dyn Volume>) -> ReadErrorCode {
    match error {
        ReadError::NotSupported => ReadErrorCode::VolumeCantRead,
        ReadError::TimedOut => ReadErrorCode::Unreachable,
        _ if volume_is_down(volume) => ReadErrorCode::Unreachable,
        _ => ReadErrorCode::Io,
    }
}

fn code_of_tag_error(error: &TagError, volume: &Arc<dyn Volume>) -> ReadErrorCode {
    match error {
        TagError::NotSupported => ReadErrorCode::Unsupported,
        TagError::Io(..) if volume_is_down(volume) => ReadErrorCode::Unreachable,
        TagError::Io(..) => ReadErrorCode::Io,
        TagError::Parse(_) if volume_is_down(volume) => ReadErrorCode::Unreachable,
        TagError::Parse(_) => ReadErrorCode::Parse,
        _ => ReadErrorCode::Unreadable,
    }
}

/// Whether the volume's connection is known to be down.
pub(super) fn volume_is_down(volume: &Arc<dyn Volume>) -> bool {
    volume.connection_state().is_some_and(|state| !state.is_live())
}
