//! Writing a tag edit to a file on a volume `std::fs` doesn't reach, the way the copy path stages a
//! write: the file never carries its final name until it is complete and checked.
//!
//! Flow per file: (1) stat it and compare with the fingerprint the session read; (2) download it in
//! 4 MiB windows to a private local scratch folder (disk use = one file, capped at
//! [`STAGE_CAP_BYTES`]; memory = one window); (3) `write_tags` on the scratch copy, which is the engine's own
//! safe overwrite with a strict read-back; (4) stat again, and refuse when the file moved meanwhile;
//! (5) upload the result to `<name>.cmdr-tmp-<id>` beside the original with `CreateNew`, then
//! one `rename(force)` onto the original (atomic on the volumes that publish
//! `supports_atomic_replace_rename`); (6) stat the landed file for its new fingerprint. A failure
//! at any step removes the scratch folder and the temp name; the original stays as it was.
//! Every wait is bounded: a window or upload that gets no answer for [`STALL_LIMIT`] is
//! `Couldn't reach the server`, and the work detaches, never drops (`cmdr_fs::deadline`).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use cmdr_fs::deadline::{Deadline, timeout_detached_within};
use cmdr_fs::volume::{StreamLength, Volume, VolumeError, VolumeReadStream, WriteMode};
use cmdr_media_meta::{ByteSource, ReadError, VolumeByteSource};
use cmdr_tags::{FileTags, Fingerprint, TagError, WriteOptions, write_tags};

use super::remote::{fingerprint_on, runtime_handle, volume_is_down};
use crate::file_system::volume::io_budget_for_volume;

/// The biggest file a tag write stages: an audiobook part is up to a few hundred MB.
pub(super) const STAGE_CAP_BYTES: u64 = 1024 * 1024 * 1024;
/// How many bytes one download window fetches.
const WINDOW: usize = 4 * 1024 * 1024;
/// How long one window or the upload may get no answer.
const STALL_LIMIT: Duration = Duration::from_secs(30);

/// How a remote write ended, besides success.
#[derive(Debug)]
pub(super) enum RemoteWriteError {
    /// The file isn't what the session read (changed, or gone).
    ChangedOnDisk,
    /// The engine refused or failed (a `WouldDrop` included).
    Tags(TagError),
    /// The server didn't answer in time or went away; the original is untouched.
    Unreachable,
    /// The file is over [`STAGE_CAP_BYTES`], so it is never staged.
    TooBig,
    /// The volume refused part of the transfer; the original is untouched.
    Volume,
}

impl RemoteWriteError {
    /// The error a report row shows: typed, and without a path.
    pub(super) fn into_tag_error(self) -> TagError {
        match self {
            Self::Tags(error) => error,
            Self::ChangedOnDisk => TagError::Write("the file changed on the server".to_owned()),
            Self::Unreachable => TagError::Io(std::io::ErrorKind::TimedOut, "Couldn't reach the server".to_owned()),
            Self::TooBig => TagError::Io(
                std::io::ErrorKind::FileTooLarge,
                "the file is too big to write over the network".to_owned(),
            ),
            Self::Volume => TagError::Io(std::io::ErrorKind::Other, "the server refused the upload".to_owned()),
        }
    }
}

/// A private scratch folder, removed on drop (the staged copy never outlives the write).
struct Scratch(tempfile::TempDir);

/// Writes `tags` into the file at `path` on `volume`, which still must have `recorded`.
/// `check_staged` sees the downloaded copy before the write (the app's kind-removal check) and may refuse it
/// by returning an error. Blocking: call it off the async executor. Returns the landed file's fingerprint
/// (`None` when it couldn't be stat'ed right after).
pub(super) fn write_remote(
    volume: &Arc<dyn Volume>,
    volume_id: &str,
    path: &Path,
    recorded: Option<&Fingerprint>,
    tags: &FileTags,
    opts: &WriteOptions,
    check_staged: &dyn Fn(&Path) -> Result<(), RemoteWriteError>,
) -> Result<Option<Fingerprint>, RemoteWriteError> {
    let handle = runtime_handle().ok_or(RemoteWriteError::Volume)?;
    let before = fingerprint_on(volume, volume_id, path).ok_or(RemoteWriteError::ChangedOnDisk)?;
    if recorded != Some(&before) {
        return Err(RemoteWriteError::ChangedOnDisk);
    }
    let (size, _) = super::remote::stat_on(volume, volume_id, path).map_err(|_| RemoteWriteError::Unreachable)?;
    if size > STAGE_CAP_BYTES {
        return Err(RemoteWriteError::TooBig);
    }
    let name = path.file_name().ok_or(RemoteWriteError::Volume)?.to_owned();
    let scratch = Scratch(
        tempfile::Builder::new()
            .prefix(".cmdr-tags-stage-")
            .tempdir()
            .map_err(|_| RemoteWriteError::Volume)?,
    );
    let staged = scratch.0.path().join(&name);
    download(volume, path, size, &staged, &handle, volume_down_marker(volume))?;
    check_staged(&staged)?;
    write_tags(&staged, tags, opts).map_err(RemoteWriteError::Tags)?;
    // The file may have changed while it downloaded and was written: never overwrite what we didn't read.
    if fingerprint_on(volume, volume_id, path).as_ref() != Some(&before) {
        return Err(RemoteWriteError::ChangedOnDisk);
    }
    upload_over(volume, volume_id, path, &staged, &handle)?;
    Ok(fingerprint_on(volume, volume_id, path))
}

fn volume_down_marker(volume: &Arc<dyn Volume>) -> bool {
    volume_is_down(volume)
}

/// Downloads `size` bytes of `path` into `to`, one window at a time, each with its own stall limit.
fn download(
    volume: &Arc<dyn Volume>,
    path: &Path,
    size: u64,
    to: &Path,
    handle: &tokio::runtime::Handle,
    down_at_start: bool,
) -> Result<(), RemoteWriteError> {
    if down_at_start {
        return Err(RemoteWriteError::Unreachable);
    }
    let mut out = std::fs::File::create(to).map_err(|_| RemoteWriteError::Volume)?;
    let mut offset = 0u64;
    while offset < size {
        let want = usize::try_from((size - offset).min(WINDOW as u64)).unwrap_or(WINDOW);
        let source = VolumeByteSource::new(
            Arc::clone(volume),
            path.to_path_buf(),
            size,
            handle.clone(),
            Deadline::new(STALL_LIMIT),
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
        );
        let chunk = source
            .read_at(offset, want)
            .map_err(|error| match ReadError::from_io(error) {
                ReadError::TimedOut => RemoteWriteError::Unreachable,
                _ if volume_is_down(volume) => RemoteWriteError::Unreachable,
                _ => RemoteWriteError::Volume,
            })?;
        if chunk.is_empty() {
            // The file ended before its stat said: it shrank under us.
            return Err(RemoteWriteError::ChangedOnDisk);
        }
        out.write_all(&chunk).map_err(|_| RemoteWriteError::Volume)?;
        offset += chunk.len() as u64;
    }
    out.sync_all().map_err(|_| RemoteWriteError::Volume)
}

/// Uploads `staged` beside `path` under a temp name and renames it over `path`; the temp name goes on any failure.
fn upload_over(
    volume: &Arc<dyn Volume>,
    volume_id: &str,
    path: &Path,
    staged: &Path,
    handle: &tokio::runtime::Handle,
) -> Result<(), RemoteWriteError> {
    let len = std::fs::metadata(staged).map_err(|_| RemoteWriteError::Volume)?.len();
    let temp = temp_name_beside(path);
    let budget = Deadline::new(io_budget_for_volume(volume_id, STALL_LIMIT).max(upload_budget(len)));
    let uploaded = {
        let volume = Arc::clone(volume);
        let temp = temp.clone();
        let staged = staged.to_path_buf();
        handle.block_on(timeout_detached_within(
            &budget,
            || RemoteWriteError::Unreachable,
            |_| RemoteWriteError::Volume,
            async move {
                let stream = LocalFileStream::open(&staged, len).map_err(|_| RemoteWriteError::Volume)?;
                volume
                    .write_from_stream(
                        &temp,
                        WriteMode::CreateNew,
                        StreamLength::Known(len),
                        Box::new(stream),
                        &|_| std::ops::ControlFlow::Continue(()),
                    )
                    .await
                    .map(|_| ())
                    .map_err(|error| match error {
                        VolumeError::DeviceDisconnected(_) | VolumeError::NotConnected(_) => {
                            RemoteWriteError::Unreachable
                        }
                        _ => RemoteWriteError::Volume,
                    })
            },
        ))
    };
    if let Err(error) = uploaded {
        remove_temp(volume, volume_id, &temp, handle);
        return Err(error);
    }
    let renamed = {
        let volume = Arc::clone(volume);
        let (temp, path) = (temp.clone(), path.to_path_buf());
        handle.block_on(timeout_detached_within(
            &Deadline::new(io_budget_for_volume(volume_id, STALL_LIMIT)),
            || RemoteWriteError::Unreachable,
            |_| RemoteWriteError::Volume,
            async move {
                volume.rename(&temp, &path, true).await.map_err(|error| match error {
                    VolumeError::DeviceDisconnected(_) | VolumeError::NotConnected(_) => RemoteWriteError::Unreachable,
                    _ => RemoteWriteError::Volume,
                })
            },
        ))
    };
    if renamed.is_err() {
        remove_temp(volume, volume_id, &temp, handle);
    }
    renamed
}

/// A generous upload budget: the stall limit per 4 MiB, so a 250 MB file may take minutes but a dead link doesn't wait forever.
fn upload_budget(len: u64) -> Duration {
    let windows = len / (WINDOW as u64) + 1;
    STALL_LIMIT.saturating_mul(u32::try_from(windows).unwrap_or(u32::MAX))
}

/// `<name>.cmdr-tmp-<id>` beside `path` (the staging marker, so a leftover is recognisable and listed as ours).
fn temp_name_beside(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    path.with_file_name(format!(
        "{name}{}{}",
        cmdr_fs::staging::STAGING_TEMP_MARKER,
        uuid::Uuid::new_v4().simple()
    ))
}

/// Best-effort removal of our temp name; the original is untouched either way.
fn remove_temp(volume: &Arc<dyn Volume>, volume_id: &str, temp: &Path, handle: &tokio::runtime::Handle) {
    let volume = Arc::clone(volume);
    let temp = temp.to_path_buf();
    let removed = handle.block_on(timeout_detached_within(
        &Deadline::new(io_budget_for_volume(volume_id, STALL_LIMIT)),
        || (),
        |_| (),
        async move { volume.delete(&temp).await.map_err(|_| ()) },
    ));
    if removed.is_err() {
        log::warn!(target: "tag_editor::remote_write", "A temp file from a tag write couldn't be removed from the server; it carries our staging marker");
    }
}

/// A [`VolumeReadStream`] over the staged local file.
struct LocalFileStream {
    file: std::fs::File,
    len: u64,
    read: u64,
}

impl LocalFileStream {
    fn open(path: &Path, len: u64) -> std::io::Result<Self> {
        Ok(Self {
            file: std::fs::File::open(path)?,
            len,
            read: 0,
        })
    }
}

impl VolumeReadStream for LocalFileStream {
    fn next_chunk(&mut self) -> Pin<Box<dyn Future<Output = Option<Result<Vec<u8>, VolumeError>>> + Send + '_>> {
        Box::pin(async move {
            let mut buf = vec![0u8; 1024 * 1024];
            match self.file.read(&mut buf) {
                Ok(0) => None,
                Ok(n) => {
                    buf.truncate(n);
                    self.read += n as u64;
                    Some(Ok(buf))
                }
                Err(error) => Some(Err(VolumeError::from_io_without_path(&error))),
            }
        })
    }

    fn total_size(&self) -> StreamLength {
        StreamLength::Known(self.len)
    }

    fn bytes_read(&self) -> u64 {
        self.read
    }

    fn modified_at(&self) -> Option<SystemTime> {
        None
    }
}
