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
//! Every wait is bounded by [`Limits`] (a window 90 s, the upload its size over a 50 KB/s floor, 30 min at most):
//! one that runs out is `Couldn't reach the server`, and the work detaches, never drops (`cmdr_fs::deadline`).
//! A replace that gets no answer is classified by a stat before the temp name is touched.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;
use std::time::{Duration, SystemTime};

use cmdr_fs::app_path::AppPathBuf;
use cmdr_fs::deadline::{Deadline, timeout_detached_within};
use cmdr_fs::log_private::LogPrivate;
use cmdr_fs::volume::{StreamLength, StreamWriteProgress, Volume, VolumeError, VolumeReadStream, WriteMode};
use cmdr_media_meta::{ByteSource, ReadError, VolumeByteSource};
use cmdr_tags::{FileTags, Fingerprint, TagError, WriteOptions, write_tags_repairing};

use super::progress::Tracker;
use super::remote::NET;
use super::remote::{fingerprint_on, runtime_handle, stat_on, volume_is_down};

/// A remote write that landed.
#[derive(Debug)]
pub(super) struct Landed {
    /// The landed file's fingerprint (`None` when it couldn't be stat'ed right after).
    pub fingerprint: Option<Fingerprint>,
    /// The write repaired a damaged cover marker on the way.
    pub repaired_cover: bool,
}

/// How a remote write ended, besides success.
#[derive(Debug)]
pub(super) enum RemoteWriteError {
    /// The file isn't what the session read (changed, or gone).
    ChangedOnDisk,
    /// The volume reports no modified time, so a change can't be told from the size alone: nothing is written.
    CantTell,
    /// The engine refused or failed (a `WouldDrop` included).
    Tags(TagError),
    /// The server didn't answer in time or went away; the original is untouched.
    Unreachable,
    /// The file is over the stage cap, so it is never staged.
    TooBig,
    /// The volume refused part of the transfer; the original is untouched.
    Volume,
    /// The temporary copy on this computer couldn't be made or written (a full disk, say); the server was not touched.
    ScratchIo,
    /// The replace didn't answer, and the file on the server is no longer as it was read: the swap may have landed.
    /// The temp name beside it is left alone.
    Unsure,
    /// The write was cancelled before the replace; the original is untouched.
    Cancelled,
}

impl RemoteWriteError {
    /// The error a report row shows: typed, and without a path.
    pub(super) fn into_tag_error(self) -> TagError {
        use std::io::ErrorKind;
        match self {
            Self::Tags(error) => error,
            Self::ChangedOnDisk => TagError::Write("the file changed on the server".to_owned()),
            Self::CantTell => TagError::Write(
                "the server gives no modified time, so a change can't be told; the file isn't written".to_owned(),
            ),
            Self::Unreachable => TagError::Io(ErrorKind::TimedOut, "Couldn't reach the server".to_owned()),
            Self::TooBig => TagError::Io(
                ErrorKind::FileTooLarge,
                "the file is too big to write over the network".to_owned(),
            ),
            Self::Volume => TagError::Io(ErrorKind::Other, "the server refused the transfer".to_owned()),
            Self::ScratchIo => TagError::Io(
                ErrorKind::StorageFull,
                "the temporary copy on this computer couldn't be made; is the disk full?".to_owned(),
            ),
            Self::Unsure => TagError::Write(
                "the server didn't confirm the replace, and the file may have been replaced; reopen the window to check"
                    .to_owned(),
            ),
            Self::Cancelled => TagError::Io(ErrorKind::Interrupted, "cancelled before the file was replaced".to_owned()),
        }
    }
}

/// The limits one remote write works within. [`Limits::standard`] is the app's; tests shrink them.
#[derive(Clone, Copy, Debug)]
pub(super) struct Limits {
    /// The biggest file staged: an audiobook part is up to a few hundred MB.
    pub stage_cap: u64,
    /// How long one download window may take. 4 MiB at the slowest link we serve (50 KB/s) is 84 s.
    pub window_budget: Duration,
    /// The slowest upload we wait for, in bytes a second: the upload's budget is its size over this.
    pub upload_floor: u64,
    /// The most an upload may take, however big the file: a link slower than the floor over this is "unreachable".
    pub upload_ceiling: Duration,
    /// How long the stat, the rename, and the temp delete may each take.
    pub call_budget: Duration,
}

impl Limits {
    pub(super) const fn standard() -> Self {
        Self {
            stage_cap: STAGE_CAP_BYTES,
            window_budget: Duration::from_secs(90),
            upload_floor: 50_000,
            upload_ceiling: Duration::from_secs(30 * 60),
            call_budget: Duration::from_secs(30),
        }
    }

    pub(super) fn upload_budget(&self, len: u64) -> Duration {
        Duration::from_secs(len / self.upload_floor.max(1))
            .saturating_add(self.call_budget)
            .min(self.upload_ceiling)
    }
}

/// The file to write and what to write into it.
#[derive(Clone, Copy)]
pub(super) struct Job<'a> {
    pub path: &'a Path,
    /// The fingerprint the session read; the file must still have it.
    pub recorded: Option<&'a Fingerprint>,
    pub tags: &'a FileTags,
    pub opts: &'a WriteOptions,
}

/// What a remote write is told besides the file: whether to stop, and its limits.
pub(super) struct Control<'a> {
    pub cancel: &'a AtomicBool,
    pub limits: Limits,
    /// Where the bytes moved are counted.
    pub tracker: Option<Arc<Tracker>>,
}

/// The biggest file a tag write stages.
pub(super) const STAGE_CAP_BYTES: u64 = 1024 * 1024 * 1024;
/// How many bytes one download window fetches.
const WINDOW: usize = 4 * 1024 * 1024;
/// Room beyond twice the file the scratch disk must have (the engine's safe overwrite clones the staged file).
const SCRATCH_HEADROOM: u64 = 64 * 1024 * 1024;

/// A private scratch folder, removed on drop (the staged copy never outlives the write).
struct Scratch(tempfile::TempDir);

/// Whether a scratch disk with `available` bytes holds a `size`-byte file twice (copy and clone) with headroom.
pub(super) fn scratch_has_room(available: u64, size: u64) -> bool {
    available >= size.saturating_mul(2).saturating_add(SCRATCH_HEADROOM)
}

/// Writes `tags` into the file at `path` on `volume`, which still must have `recorded`.
/// `check_staged` sees the downloaded copy before the write (the app's kind-removal check) and may refuse it
/// by returning an error. Blocking: call it off the async executor. Returns the landed file's fingerprint
/// (`None` when it couldn't be stat'ed right after) and whether a damaged cover marker was repaired.
///
/// The replace is classified before anything is deleted: a rename that gets no answer is followed by a stat,
/// and only a file still exactly as it was read lets the temp name go; anything else is [`RemoteWriteError::Unsure`].
pub(super) fn write_remote(
    volume: &Arc<dyn Volume>,
    volume_id: &str,
    job: &Job<'_>,
    ctl: &Control<'_>,
    check_staged: &dyn Fn(&Path) -> Result<(), RemoteWriteError>,
) -> Result<Landed, RemoteWriteError> {
    let Job {
        path,
        recorded,
        tags,
        opts,
    } = *job;
    let handle = runtime_handle().ok_or(RemoteWriteError::Volume)?;
    let (size, modified) = stat_on(volume, volume_id, path).map_err(|_| RemoteWriteError::Unreachable)?;
    if modified.is_none() {
        return Err(RemoteWriteError::CantTell);
    }
    let before = Fingerprint::remote(size, modified);
    if recorded != Some(&before) {
        return Err(RemoteWriteError::ChangedOnDisk);
    }
    if size > ctl.limits.stage_cap {
        return Err(RemoteWriteError::TooBig);
    }
    if let Some(available) = cmdr_local::space::get_space_info_for_path(&std::env::temp_dir())
        .ok()
        .and_then(|space| space.available_bytes())
        && !scratch_has_room(available, size)
    {
        return Err(RemoteWriteError::ScratchIo);
    }
    let name = path.file_name().ok_or(RemoteWriteError::Volume)?.to_owned();
    let scratch = Scratch(
        tempfile::Builder::new()
            .prefix(".cmdr-tags-stage-")
            .tempdir()
            .map_err(|_| RemoteWriteError::ScratchIo)?,
    );
    let staged = scratch.0.path().join(&name);
    let started = Instant::now();
    log::debug!(target: NET, "write {} on {volume_id}: downloading {size} bytes", LogPrivate::file_path(path));
    download(volume, path, size, &staged, &handle, ctl)
        .inspect_err(|error| log_step(path, "download", started, error))?;
    log::debug!(target: NET, "downloaded {size} bytes in {} ms", started.elapsed().as_millis());
    check_staged(&staged)?;
    let done = write_tags_repairing(&staged, tags, opts).map_err(RemoteWriteError::Tags)?;
    // The file may have changed while it downloaded and was written: never overwrite what we didn't read.
    if fingerprint_on(volume, volume_id, path).as_ref() != Some(&before) {
        return Err(RemoteWriteError::ChangedOnDisk);
    }
    if ctl.cancel.load(Ordering::Relaxed) {
        return Err(RemoteWriteError::Cancelled);
    }
    let started = Instant::now();
    upload_over(volume, volume_id, path, &before, &staged, &handle, ctl)
        .inspect_err(|error| log_step(path, "upload and replace", started, error))?;
    log::debug!(
        target: NET,
        "uploaded and replaced {} in {} ms",
        LogPrivate::file_path(path),
        started.elapsed().as_millis()
    );
    Ok(Landed {
        fingerprint: fingerprint_on(volume, volume_id, path),
        repaired_cover: done.repaired_covers > 0,
    })
}

fn log_step(path: &Path, step: &str, started: Instant, error: &RemoteWriteError) {
    // A tag error's message may quote a value, so only its kind goes in.
    let kind = match error {
        RemoteWriteError::Tags(_) => "Tags".to_string(),
        other => format!("{other:?}"),
    };
    log::warn!(
        target: NET,
        "{step} of {} stopped after {} ms: {kind}",
        LogPrivate::file_path(path),
        started.elapsed().as_millis()
    );
}

/// Downloads `size` bytes of `path` into `to`, one window at a time, each within the window budget.
fn download(
    volume: &Arc<dyn Volume>,
    path: &Path,
    size: u64,
    to: &Path,
    handle: &tokio::runtime::Handle,
    ctl: &Control<'_>,
) -> Result<(), RemoteWriteError> {
    if volume_is_down(volume) {
        return Err(RemoteWriteError::Unreachable);
    }
    let app_path = AppPathBuf::from_native(path).map_err(|_| RemoteWriteError::Volume)?;
    let mut out = std::fs::File::create(to).map_err(|_| RemoteWriteError::ScratchIo)?;
    let mut offset = 0u64;
    while offset < size {
        if ctl.cancel.load(Ordering::Relaxed) {
            return Err(RemoteWriteError::Cancelled);
        }
        let want = usize::try_from((size - offset).min(WINDOW as u64)).unwrap_or(WINDOW);
        let source = VolumeByteSource::new(
            Arc::clone(volume),
            app_path.clone(),
            size,
            handle.clone(),
            Deadline::new(ctl.limits.window_budget),
            Arc::new(AtomicBool::new(false)),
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
        out.write_all(&chunk).map_err(|_| RemoteWriteError::ScratchIo)?;
        offset += chunk.len() as u64;
        if let Some(tracker) = &ctl.tracker {
            tracker.add_bytes(chunk.len() as u64);
        }
    }
    out.sync_all().map_err(|_| RemoteWriteError::ScratchIo)
}

/// Uploads `staged` beside `path` under a temp name and renames it over `path`.
/// A failed or timed-out upload deletes the temp name (and logs when that is refused); a replace that gets
/// no answer is classified by a stat against `before` first.
fn upload_over(
    volume: &Arc<dyn Volume>,
    volume_id: &str,
    path: &Path,
    before: &Fingerprint,
    staged: &Path,
    handle: &tokio::runtime::Handle,
    ctl: &Control<'_>,
) -> Result<(), RemoteWriteError> {
    let len = std::fs::metadata(staged)
        .map_err(|_| RemoteWriteError::ScratchIo)?
        .len();
    let temp = temp_name_beside(path);
    let (Ok(app_temp), Ok(app_path)) = (AppPathBuf::from_native(&temp), AppPathBuf::from_native(path)) else {
        return Err(RemoteWriteError::Volume);
    };
    let uploaded = {
        let volume = Arc::clone(volume);
        let temp = app_temp.clone();
        let staged = staged.to_path_buf();
        let cancel_flag = ctl.cancel;
        let cancelled = Arc::new(AtomicBool::new(cancel_flag.load(Ordering::Relaxed)));
        let watch = Arc::clone(&cancelled);
        let tracker = ctl.tracker.clone();
        handle.block_on(timeout_detached_within(
            &Deadline::new(ctl.limits.upload_budget(len)),
            || RemoteWriteError::Unreachable,
            |_| RemoteWriteError::Volume,
            async move {
                let stream = LocalFileStream::open(&staged, len).map_err(|_| RemoteWriteError::ScratchIo)?;
                volume
                    .write_from_stream(
                        &temp,
                        WriteMode::CreateNew,
                        StreamLength::Known(len),
                        Box::new(stream),
                        &{
                            let sent = AtomicU64::new(0);
                            move |progress: StreamWriteProgress| {
                                if let Some(tracker) = &tracker {
                                    let before = sent.swap(progress.bytes_written, Ordering::Relaxed);
                                    tracker.add_bytes(progress.bytes_written.saturating_sub(before));
                                }
                                if watch.load(Ordering::Relaxed) {
                                    std::ops::ControlFlow::Break(())
                                } else {
                                    std::ops::ControlFlow::Continue(())
                                }
                            }
                        },
                    )
                    .await
                    .map(|_| ())
                    .map_err(|error| match error {
                        VolumeError::DeviceDisconnected(_) | VolumeError::NotConnected(_) => {
                            RemoteWriteError::Unreachable
                        }
                        VolumeError::Cancelled(_) => RemoteWriteError::Cancelled,
                        _ => RemoteWriteError::Volume,
                    })
            },
        ))
    };
    if let Err(error) = uploaded {
        // A timed-out upload may still land late: the temp name is asked to go, and a refusal is logged.
        remove_temp(volume, &temp, handle, ctl);
        return Err(error);
    }
    let renamed = {
        let volume = Arc::clone(volume);
        let (temp, path) = (app_temp.clone(), app_path.clone());
        handle.block_on(timeout_detached_within(
            &Deadline::new(ctl.limits.call_budget),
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
    let Err(refusal) = renamed else {
        return Ok(());
    };
    // Classify before acting: a reply that never came doesn't say the swap didn't happen.
    if fingerprint_on(volume, volume_id, path).as_ref() == Some(before) {
        remove_temp(volume, &temp, handle, ctl);
        return Err(refusal);
    }
    log::warn!(
        target: "tag_editor::remote_write",
        "The replace of a tag-written file got no answer and the file on the server is no longer as it was read, so it may have been replaced; the temp name beside it ({}) is left alone",
        cmdr_fs::staging::STAGING_TEMP_MARKER
    );
    Err(RemoteWriteError::Unsure)
}

/// `<name>.cmdr-tmp-<id>` beside `path` (the staging marker, so a leftover is recognisable and listed as ours).
/// A live upload keeps the temp's modified time moving, so the copy path's age-gated stale-temp reap (one hour,
/// `transfer/volume/cleanup.rs`) never takes it mid-upload.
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

/// Best-effort removal of our temp name; the original is untouched either way. A refusal is logged, not hidden.
fn remove_temp(volume: &Arc<dyn Volume>, temp: &Path, handle: &tokio::runtime::Handle, ctl: &Control<'_>) {
    let volume = Arc::clone(volume);
    let Ok(temp) = AppPathBuf::from_native(temp) else {
        return;
    };
    let removed = handle.block_on(timeout_detached_within(
        &Deadline::new(ctl.limits.call_budget),
        || (),
        |_| (),
        async move { volume.delete(&temp).await.map_err(|_| ()) },
    ));
    if removed.is_err() {
        log::warn!(
            target: "tag_editor::remote_write",
            "A temp file from a tag write couldn't be removed from the server (or didn't answer); it carries our staging marker ({})",
            cmdr_fs::staging::STAGING_TEMP_MARKER
        );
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
