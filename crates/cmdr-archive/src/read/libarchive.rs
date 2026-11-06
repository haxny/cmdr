//! A minimal, safe wrapper over the SYSTEM libarchive (macOS `/usr/lib/libarchive.2.dylib`),
//! read side only, RAR and RAR5 formats only.
//!
//! Why the system library and not a crate: no pure-Rust RAR decoder exists, the C
//! `unrar` source carries a licence that forbids writing a RAR compressor from it,
//! and macOS ships libarchive (the same one `bsdtar` uses), so linking it adds no
//! dependency to the build or the bundle. `crates/cmdr-archive/DETAILS.md` §
//! "RAR through the system libarchive" holds the decision and its evidence.
//!
//! The bytes come from an [`ArchiveByteSource`] through read / skip / seek / close
//! callbacks over a boxed [`SourceReader`], so a remote archive reads through its
//! parent volume exactly like every other format. The seek callback lets RAR5 jump
//! over entry data instead of reading it.
//!
//! Every FFI signature below was checked against libarchive v3.7.4's
//! `libarchive/archive.h` and `libarchive/archive_entry.h` (the version macOS
//! ships; verified on macOS 27.0.1, `bsdtar --version` = libarchive 3.7.4,
//! 2026-11-06). On macOS `la_ssize_t` is `ssize_t` (`isize`), `la_int64_t` is
//! `int64_t`, `time_t` is `i64`, and `mode_t` is `u16`.
//!
//! Errors are classified by return code, by the I/O error our own callback
//! recorded, by the entry's encryption flag, and by `archive_errno`; never by the
//! text of `archive_error_string`, which only reaches logs and the
//! [`ArchiveError::Corrupt`] detail.

use std::ffi::{CStr, c_char, c_int, c_void};
use std::io::{self, Read, Seek, SeekFrom};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use super::error::ArchiveError;
use super::source::{ArchiveByteSource, SourceReader};

/// Opaque `struct archive`.
#[repr(C)]
struct RawArchive {
    _private: [u8; 0],
}

/// Opaque `struct archive_entry`.
#[repr(C)]
struct RawEntry {
    _private: [u8; 0],
}

const ARCHIVE_EOF: c_int = 1;
const ARCHIVE_OK: c_int = 0;
const ARCHIVE_WARN: c_int = -20;
const ARCHIVE_FATAL: c_int = -30;

/// `AE_IFMT`, `AE_IFDIR`, `AE_IFLNK` from `archive_entry.h` (`mode_t` = `u16`).
const AE_IFMT: u16 = 0o170_000;
const AE_IFDIR: u16 = 0o040_000;
const AE_IFLNK: u16 = 0o120_000;

/// `ENOMEM` on Darwin (`<sys/errno.h>`): libarchive reports an allocation refusal
/// with it, which is a resource cap, not damage.
const ENOMEM: c_int = 12;

/// `SEEK_SET` / `SEEK_CUR` / `SEEK_END` on Darwin (`<stdio.h>`).
const SEEK_SET: c_int = 0;
const SEEK_CUR: c_int = 1;
const SEEK_END: c_int = 2;

/// The read callback's error return: "-1 on error" per libarchive's
/// `archive_read_callback` contract (any negative value is fatal to it).
const READ_CALLBACK_ERROR: isize = -1;

/// Default size of one read callback block. Large enough that a local read is a
/// handful of syscalls per MiB, small enough to stay cheap per open.
const DEFAULT_BLOCK_SIZE: usize = 64 * 1024;

type ReadCallback = unsafe extern "C" fn(*mut RawArchive, *mut c_void, *mut *const c_void) -> isize;
type SkipCallback = unsafe extern "C" fn(*mut RawArchive, *mut c_void, i64) -> i64;
type SeekCallback = unsafe extern "C" fn(*mut RawArchive, *mut c_void, i64, c_int) -> i64;
type CloseCallback = unsafe extern "C" fn(*mut RawArchive, *mut c_void) -> c_int;
type SwitchCallback = unsafe extern "C" fn(*mut RawArchive, *mut c_void, *mut c_void) -> c_int;

#[link(name = "archive")]
unsafe extern "C" {
    fn archive_read_new() -> *mut RawArchive;
    fn archive_read_support_format_rar(a: *mut RawArchive) -> c_int;
    fn archive_read_support_format_rar5(a: *mut RawArchive) -> c_int;
    fn archive_read_set_read_callback(a: *mut RawArchive, cb: Option<ReadCallback>) -> c_int;
    fn archive_read_set_seek_callback(a: *mut RawArchive, cb: Option<SeekCallback>) -> c_int;
    fn archive_read_set_skip_callback(a: *mut RawArchive, cb: Option<SkipCallback>) -> c_int;
    fn archive_read_set_close_callback(a: *mut RawArchive, cb: Option<CloseCallback>) -> c_int;
    fn archive_read_set_switch_callback(a: *mut RawArchive, cb: Option<SwitchCallback>) -> c_int;
    fn archive_read_set_callback_data(a: *mut RawArchive, data: *mut c_void) -> c_int;
    fn archive_read_append_callback_data(a: *mut RawArchive, data: *mut c_void) -> c_int;
    fn archive_read_open1(a: *mut RawArchive) -> c_int;
    fn archive_read_next_header(a: *mut RawArchive, entry: *mut *mut RawEntry) -> c_int;
    fn archive_read_data(a: *mut RawArchive, buf: *mut c_void, len: usize) -> isize;
    fn archive_read_data_skip(a: *mut RawArchive) -> c_int;
    fn archive_read_free(a: *mut RawArchive) -> c_int;
    fn archive_error_string(a: *mut RawArchive) -> *const c_char;
    fn archive_errno(a: *mut RawArchive) -> c_int;
    fn archive_entry_pathname_utf8(e: *mut RawEntry) -> *const c_char;
    fn archive_entry_pathname(e: *mut RawEntry) -> *const c_char;
    fn archive_entry_size(e: *mut RawEntry) -> i64;
    fn archive_entry_size_is_set(e: *mut RawEntry) -> c_int;
    fn archive_entry_mtime(e: *mut RawEntry) -> i64;
    fn archive_entry_mtime_is_set(e: *mut RawEntry) -> c_int;
    fn archive_entry_filetype(e: *mut RawEntry) -> u16;
    fn archive_entry_perm(e: *mut RawEntry) -> u16;
    fn archive_entry_is_encrypted(e: *mut RawEntry) -> c_int;
}

/// One entry header, copied out of libarchive's `archive_entry` (which it reuses
/// for the next header, so nothing here borrows from it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct EntryMeta {
    /// The raw (unsanitized) path: `pathname_utf8`, else the raw bytes, lossy.
    pub path: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    /// Uncompressed size, `0` when the header recorded none.
    pub size: u64,
    pub mtime: Option<i64>,
    /// The low nine permission bits, `None` when they're all zero.
    pub mode: Option<u32>,
    /// Data or metadata encrypted: reading it needs a password we can't pass.
    pub encrypted: bool,
}

/// What the callbacks own, one per volume (part) of the archive: the byte
/// cursor, the block the read callback last handed out (it must stay valid
/// until the next callback call), the I/O error that made a callback fail, so
/// the failure maps to a typed [`ArchiveError::Io`] instead of libarchive's
/// generic `ARCHIVE_FATAL`, and whether the read callback reached this part's
/// end.
struct CallbackData {
    reader: SourceReader,
    size: u64,
    block: Vec<u8>,
    failure: Option<CallbackFailure>,
    reached_end: bool,
}

enum CallbackFailure {
    Io(io::Error),
    Panicked,
}

impl CallbackData {
    fn new(source: Arc<dyn ArchiveByteSource>, block_size: usize) -> Self {
        Self {
            size: source.size(),
            reader: SourceReader::new(source),
            block: vec![0; block_size.max(1)],
            failure: None,
            reached_end: false,
        }
    }

    fn record(&mut self, failure: CallbackFailure) {
        // Keep the FIRST failure: later ones are usually its echo.
        if self.failure.is_none() {
            self.failure = Some(failure);
        }
    }
}

/// An open libarchive read handle over one [`ArchiveByteSource`], or over every
/// part of a multi-volume set when the source carries
/// [`ArchiveByteSource::volume_parts`].
///
/// Neither `Send` nor `Sync` (it holds raw pointers): build it, drive it, and
/// drop it on the one `spawn_blocking` thread that needs it.
pub(super) struct LibArchive {
    archive: *mut RawArchive,
    /// `Box::into_raw` of each part's callback data, part 1 first; never empty.
    /// Each is freed exactly once in `Drop`, AFTER `archive_read_free`, so it
    /// outlives every callback call.
    data: Vec<*mut CallbackData>,
    /// The source is a multi-volume set (named so), so running off the end of
    /// its last part means the next part is missing.
    is_set: bool,
    /// The encryption flag of the entry the last `next_entry` returned.
    current_encrypted: bool,
}

impl LibArchive {
    /// Opens `source` for reading as RAR (v1.5–4) or RAR5.
    pub(super) fn open(source: Arc<dyn ArchiveByteSource>) -> Result<Self, ArchiveError> {
        Self::open_with_block_size(source, DEFAULT_BLOCK_SIZE)
    }

    /// [`Self::open`] with an explicit read block size (tests use a small one to
    /// tell a skip from a read).
    pub(super) fn open_with_block_size(
        source: Arc<dyn ArchiveByteSource>,
        block_size: usize,
    ) -> Result<Self, ArchiveError> {
        let (parts, is_set) = match source.volume_parts() {
            Some(parts) if !parts.is_empty() => (parts.to_vec(), true),
            _ => (vec![source], false),
        };
        // Owned by `this` from here on, so every return below (and a panic)
        // frees each box exactly once, in `Drop`.
        let data: Vec<*mut CallbackData> = parts
            .into_iter()
            .map(|part| Box::into_raw(Box::new(CallbackData::new(part, block_size))))
            .collect();
        let mut this = Self {
            archive: std::ptr::null_mut(),
            data,
            is_set,
            current_encrypted: false,
        };
        // SAFETY: `archive_read_new` has no preconditions; it returns NULL only
        // when allocation fails, which is checked right below.
        this.archive = unsafe { archive_read_new() };
        let archive = this.archive;
        if archive.is_null() {
            return Err(ArchiveError::TooLarge("libarchive could not allocate a reader".into()));
        }
        // SAFETY: `archive` is a live, not-yet-opened reader (non-null above), and
        // every `data` box stays allocated until `Drop`, which frees the reader
        // first. Each callback has the exact `archive.h` v3.7.4 signature.
        let mut setup = unsafe {
            vec![
                archive_read_support_format_rar(archive),
                archive_read_support_format_rar5(archive),
                archive_read_set_read_callback(archive, Some(read_callback)),
                archive_read_set_skip_callback(archive, Some(skip_callback)),
                archive_read_set_seek_callback(archive, Some(seek_callback)),
                archive_read_set_close_callback(archive, Some(close_callback)),
                archive_read_set_switch_callback(archive, Some(switch_callback)),
            ]
        };
        // Part 1 is node 0; each later part is appended after it, in order.
        // libarchive moves to the next node when a part's read callback reports
        // its end (`__archive_read_filter_ahead`, archive_read.c v3.7.4).
        for (index, &part) in this.data.iter().enumerate() {
            // SAFETY: as above: a live, unopened reader and a box `Drop` frees
            // only after the reader is gone.
            setup.push(unsafe {
                if index == 0 {
                    archive_read_set_callback_data(archive, part.cast::<c_void>())
                } else {
                    archive_read_append_callback_data(archive, part.cast::<c_void>())
                }
            });
        }
        if let Some(&code) = setup.iter().find(|&&code| code != ARCHIVE_OK) {
            return Err(this.failure(code));
        }
        // SAFETY: `archive` is configured above with a read callback and its data.
        let code = unsafe { archive_read_open1(archive) };
        if code != ARCHIVE_OK {
            return Err(this.failure(code));
        }
        Ok(this)
    }

    /// Reads the next entry header, or `None` at the end of the archive. Unread
    /// data of the previous entry is skipped by libarchive itself.
    pub(super) fn next_entry(&mut self) -> Result<Option<EntryMeta>, ArchiveError> {
        let mut entry: *mut RawEntry = std::ptr::null_mut();
        // SAFETY: `self.archive` is an open reader; `entry` is a valid out-pointer.
        let code = unsafe { archive_read_next_header(self.archive, &mut entry) };
        match code {
            ARCHIVE_EOF => Ok(None),
            ARCHIVE_OK | ARCHIVE_WARN => {
                if code == ARCHIVE_WARN {
                    log::debug!(target: "archive", "RAR header warning: {}", self.error_text());
                }
                if entry.is_null() {
                    return Err(ArchiveError::Corrupt("RAR: libarchive returned no entry".into()));
                }
                // SAFETY: `entry` is the non-null header libarchive just filled; it
                // stays valid until the next `next_header` call, and `read_meta`
                // copies everything out before returning.
                let meta = unsafe { read_meta(entry) };
                self.current_encrypted = meta.encrypted;
                Ok(Some(meta))
            }
            _ => {
                // A header that failed BECAUSE it's encrypted (RAR4 with encrypted
                // headers) still carries the flag on the entry libarchive cleared
                // and filled for this call (`_archive_read_next_header` hands it
                // back on every return).
                // SAFETY: as above; a non-null `entry` is libarchive's own entry
                // object, alive until the reader is freed.
                let encrypted = !entry.is_null() && unsafe { archive_entry_is_encrypted(entry) } != 0;
                self.current_encrypted = encrypted;
                Err(self.failure(code))
            }
        }
    }

    /// Reads the current entry's data into `buf`, returning the bytes read (`0`
    /// at the end of the entry). An encrypted entry is refused up front with
    /// [`ArchiveError::EncryptedUnsupported`]: libarchive's RAR reader has no
    /// decryption at all ("RAR encryption support unavailable" in
    /// `archive_read_support_format_rar.c` v3.7.4), so no password would help.
    pub(super) fn read_data(&mut self, buf: &mut [u8]) -> Result<usize, ArchiveError> {
        if self.current_encrypted {
            return Err(ArchiveError::EncryptedUnsupported);
        }
        // SAFETY: `buf` is a live, writable slice of exactly `buf.len()` bytes,
        // and `self.archive` is an open reader positioned on an entry.
        let n = unsafe { archive_read_data(self.archive, buf.as_mut_ptr().cast::<c_void>(), buf.len()) };
        match usize::try_from(n) {
            Ok(read) => Ok(read),
            // Negative: an `ARCHIVE_*` status code.
            Err(_) => Err(self.failure(c_int::try_from(n).unwrap_or(ARCHIVE_FATAL))),
        }
    }

    /// Skips the current entry's data. For a non-solid archive this seeks past
    /// it; a solid one has to decode it.
    pub(super) fn skip_data(&mut self) -> Result<(), ArchiveError> {
        // SAFETY: `self.archive` is an open reader.
        let code = unsafe { archive_read_data_skip(self.archive) };
        if code == ARCHIVE_OK || code == ARCHIVE_WARN {
            Ok(())
        } else {
            Err(self.failure(code))
        }
    }

    /// The reader's last error text, for logs and the `Corrupt` detail only.
    fn error_text(&self) -> String {
        // SAFETY: `self.archive` is a live reader; the returned pointer is NULL or
        // a NUL-terminated string owned by the reader, copied out at once.
        let ptr = unsafe { archive_error_string(self.archive) };
        if ptr.is_null() {
            return String::from("no detail");
        }
        // SAFETY: non-null, NUL-terminated, alive until the next libarchive call.
        unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned()
    }

    /// Classifies a failed call. A callback's recorded failure wins (a live I/O
    /// fault stays typed); then the entry's encryption flag; then a set that ran
    /// off the end of its last part; then `errno`.
    fn failure(&mut self, code: c_int) -> ArchiveError {
        // SAFETY: each `self.data` box is live (freed only in `Drop`), and no
        // libarchive call is running, so no callback holds a reference to it.
        let recorded = self.data.iter().find_map(|&part| unsafe { (*part).failure.take() });
        // SAFETY: as above.
        let last_part_ended = self.data.last().is_some_and(|&part| unsafe { (*part).reached_end });
        let missing_part = (self.is_set && last_part_ended).then_some(self.data.len() + 1);
        // SAFETY: `self.archive` is a live reader (`failure` is never called on NULL).
        let errno = unsafe { archive_errno(self.archive) };
        let detail = self.error_text();
        log::debug!(target: "archive", "RAR read stopped (code {code}, errno {errno}): {detail}");
        classify(recorded, self.current_encrypted, missing_part, errno, detail)
    }
}

/// The pure part of [`LibArchive::failure`], so the order of precedence is
/// unit-tested. `missing_part` is the 1-based number of the part a set needed
/// next when the read ran off the end of the last part it has.
fn classify(
    recorded: Option<CallbackFailure>,
    encrypted: bool,
    missing_part: Option<usize>,
    errno: c_int,
    detail: String,
) -> ArchiveError {
    match recorded {
        Some(CallbackFailure::Io(err)) => return ArchiveError::from(err),
        Some(CallbackFailure::Panicked) => {
            return ArchiveError::Corrupt("RAR: the byte source panicked mid-read".into());
        }
        None => {}
    }
    if encrypted {
        return ArchiveError::EncryptedUnsupported;
    }
    if let Some(part) = missing_part {
        return ArchiveError::Corrupt(format!("RAR: part {part} of the set is missing"));
    }
    if errno == ENOMEM {
        return ArchiveError::TooLarge(format!("RAR: {detail}"));
    }
    ArchiveError::Corrupt(format!("RAR: {detail}"))
}

impl Drop for LibArchive {
    fn drop(&mut self) {
        if !self.archive.is_null() {
            // SAFETY: `self.archive` came from `archive_read_new` and is freed
            // exactly once, here. It calls the close callback once per part,
            // which touches nothing, while every `self.data` box is still alive.
            unsafe { archive_read_free(self.archive) };
        }
        for part in self.data.drain(..) {
            // SAFETY: each pointer came from `Box::into_raw` in
            // `open_with_block_size`, appears once in `self.data`, and is
            // reclaimed exactly once (drained), after the reader (its only other
            // user) is gone.
            drop(unsafe { Box::from_raw(part) });
        }
    }
}

/// Copies one header's fields out of libarchive.
///
/// # Safety
///
/// `entry` must be a non-null `archive_entry` libarchive just returned, not yet
/// invalidated by another `next_header` call.
unsafe fn read_meta(entry: *mut RawEntry) -> EntryMeta {
    // SAFETY: the caller guarantees `entry` is live; every accessor
    // only reads it, and each returned string pointer is NULL or NUL-terminated and
    // owned by the entry, copied before return.
    unsafe {
        let utf8 = archive_entry_pathname_utf8(entry);
        let path = if utf8.is_null() {
            let raw = archive_entry_pathname(entry);
            if raw.is_null() {
                String::new()
            } else {
                String::from_utf8_lossy(CStr::from_ptr(raw).to_bytes()).into_owned()
            }
        } else {
            String::from_utf8_lossy(CStr::from_ptr(utf8).to_bytes()).into_owned()
        };
        let filetype = archive_entry_filetype(entry) & AE_IFMT;
        let size = if archive_entry_size_is_set(entry) != 0 {
            u64::try_from(archive_entry_size(entry)).unwrap_or(0)
        } else {
            0
        };
        let mtime = (archive_entry_mtime_is_set(entry) != 0).then(|| archive_entry_mtime(entry));
        let perm = u32::from(archive_entry_perm(entry)) & 0o777;
        EntryMeta {
            path,
            is_dir: filetype == AE_IFDIR,
            is_symlink: filetype == AE_IFLNK,
            size,
            mtime,
            mode: (perm != 0).then_some(perm),
            encrypted: archive_entry_is_encrypted(entry) != 0,
        }
    }
}

/// Runs `body` over the callback data, catching a panic so it never unwinds into
/// C; a panic is recorded and turns into `on_error`.
///
/// # Safety
///
/// `client_data` must be one of the `CallbackData` pointers registered with
/// `archive_read_set_callback_data` / `archive_read_append_callback_data`, with
/// no other live reference to it.
unsafe fn with_data<T>(client_data: *mut c_void, on_error: T, body: impl FnOnce(&mut CallbackData) -> T) -> T {
    if client_data.is_null() {
        return on_error;
    }
    // SAFETY: per the caller contract, `client_data` is our live, exclusively
    // accessed `CallbackData` (libarchive is single-threaded per reader and calls
    // one callback at a time; Rust touches the box only between libarchive calls).
    let data = unsafe { &mut *client_data.cast::<CallbackData>() };
    match catch_unwind(AssertUnwindSafe(|| body(&mut *data))) {
        Ok(value) => value,
        Err(_) => {
            data.record(CallbackFailure::Panicked);
            on_error
        }
    }
}

/// `archive_read_callback`: hands libarchive the next block. Returns its length,
/// `0` at end of file, `-1` on error.
unsafe extern "C" fn read_callback(_a: *mut RawArchive, client_data: *mut c_void, buffer: *mut *const c_void) -> isize {
    // SAFETY: libarchive passes back the data pointer we registered.
    unsafe {
        with_data(client_data, READ_CALLBACK_ERROR, |data| {
            match data.reader.read(&mut data.block) {
                Ok(n) => {
                    if n == 0 {
                        data.reached_end = true;
                    }
                    if !buffer.is_null() {
                        // SAFETY: `buffer` is libarchive's non-null out-pointer. The
                        // block lives in `data` and isn't touched until the next
                        // callback call, as the contract requires.
                        *buffer = data.block.as_ptr().cast::<c_void>();
                    }
                    isize::try_from(n).unwrap_or(READ_CALLBACK_ERROR)
                }
                Err(err) => {
                    data.record(CallbackFailure::Io(err));
                    READ_CALLBACK_ERROR
                }
            }
        })
    }
}

/// What the skip callback returns on any failure: "skipped nothing". libarchive's
/// `client_skip_proxy` (archive_read.c v3.7.4) reads ANY return as a byte count
/// and loops on it, so a negative `ARCHIVE_FATAL` would be misread; `0` makes it
/// fall back to the read callback, which surfaces the recorded failure as `-1`.
const SKIP_CALLBACK_FAILED: i64 = 0;

/// `archive_skip_callback`: skips up to `request` bytes without reading them,
/// returning how many it skipped (never past the end of the file), `0` on failure.
unsafe extern "C" fn skip_callback(_a: *mut RawArchive, client_data: *mut c_void, request: i64) -> i64 {
    // SAFETY: libarchive passes back the data pointer we registered.
    unsafe {
        with_data(client_data, SKIP_CALLBACK_FAILED, |data| {
            if request <= 0 {
                return 0;
            }
            let pos = match data.reader.stream_position() {
                Ok(pos) => pos,
                Err(err) => {
                    data.record(CallbackFailure::Io(err));
                    return SKIP_CALLBACK_FAILED;
                }
            };
            let skip = (request as u64).min(data.size.saturating_sub(pos));
            match data.reader.seek(SeekFrom::Current(skip as i64)) {
                Ok(_) => skip as i64,
                Err(err) => {
                    data.record(CallbackFailure::Io(err));
                    SKIP_CALLBACK_FAILED
                }
            }
        })
    }
}

/// `archive_seek_callback`: moves to `offset` from `whence`, returning the new
/// position or `ARCHIVE_FATAL`.
unsafe extern "C" fn seek_callback(_a: *mut RawArchive, client_data: *mut c_void, offset: i64, whence: c_int) -> i64 {
    // SAFETY: libarchive passes back the data pointer we registered.
    unsafe {
        with_data(client_data, i64::from(ARCHIVE_FATAL), |data| {
            let from = match whence {
                SEEK_SET => match u64::try_from(offset) {
                    Ok(start) => SeekFrom::Start(start),
                    Err(_) => return i64::from(ARCHIVE_FATAL),
                },
                SEEK_CUR => SeekFrom::Current(offset),
                SEEK_END => SeekFrom::End(offset),
                _ => return i64::from(ARCHIVE_FATAL),
            };
            match data.reader.seek(from) {
                Ok(pos) => i64::try_from(pos).unwrap_or(i64::from(ARCHIVE_FATAL)),
                Err(err) => {
                    data.record(CallbackFailure::Io(err));
                    i64::from(ARCHIVE_FATAL)
                }
            }
        })
    }
}

/// `archive_switch_callback`: libarchive moves from one part of a set to
/// another (`client_switch_proxy`, archive_read.c v3.7.4). The part it moves TO
/// restarts at its first byte, as libarchive's own file-set reader reopens it
/// (`file_switch`, archive_read_open_filename.c); a seek that follows positions
/// it anyway. The part it leaves keeps its state.
unsafe extern "C" fn switch_callback(_a: *mut RawArchive, _from: *mut c_void, to: *mut c_void) -> c_int {
    // SAFETY: libarchive passes one of the data pointers we registered as `to`;
    // `_from` is never touched, so only one reference to a box is live.
    unsafe {
        with_data(to, ARCHIVE_FATAL, |data| match data.reader.seek(SeekFrom::Start(0)) {
            Ok(_) => {
                data.reached_end = false;
                ARCHIVE_OK
            }
            Err(err) => {
                data.record(CallbackFailure::Io(err));
                ARCHIVE_FATAL
            }
        })
    }
}

/// `archive_close_callback`: nothing to release (the data box is freed by
/// `LibArchive::drop`, after `archive_read_free` returns).
unsafe extern "C" fn close_callback(_a: *mut RawArchive, _client_data: *mut c_void) -> c_int {
    ARCHIVE_OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recorded_io_failure_beats_every_other_signal() {
        let io = io::Error::new(io::ErrorKind::PermissionDenied, "denied");
        let err = classify(Some(CallbackFailure::Io(io)), true, Some(2), ENOMEM, "x".into());
        assert!(matches!(err, ArchiveError::Io(_)), "got {err:?}");
    }

    #[test]
    fn a_short_read_is_damage_not_a_live_fault() {
        let io = io::Error::new(io::ErrorKind::UnexpectedEof, "short");
        assert!(matches!(
            classify(Some(CallbackFailure::Io(io)), false, None, 0, "x".into()),
            ArchiveError::Corrupt(_)
        ));
    }

    #[test]
    fn an_encrypted_entry_is_the_no_password_helps_signal() {
        // Never `Encrypted`: that prompts, and libarchive can't use a RAR password.
        assert_eq!(
            classify(None, true, Some(2), 79, "x".into()),
            ArchiveError::EncryptedUnsupported
        );
    }

    #[test]
    fn a_failed_skip_reports_nothing_skipped_never_a_negative_count() {
        // A missing callback box is the failure path `with_data` takes; libarchive
        // reads the return as a byte count, so it must be 0, not ARCHIVE_FATAL.
        // SAFETY: a NULL archive and NULL data: `skip_callback` touches neither
        // (`with_data` returns its on-error value for NULL data).
        let skipped = unsafe { skip_callback(std::ptr::null_mut(), std::ptr::null_mut(), 4096) };
        assert_eq!(skipped, 0);
    }

    #[test]
    fn a_set_that_ran_out_of_parts_names_the_missing_one() {
        assert_eq!(
            classify(None, false, Some(3), ENOMEM, "x".into()),
            ArchiveError::Corrupt("RAR: part 3 of the set is missing".into())
        );
    }

    #[test]
    fn out_of_memory_is_too_large_and_the_rest_is_corrupt() {
        assert!(matches!(
            classify(None, false, None, ENOMEM, "x".into()),
            ArchiveError::TooLarge(_)
        ));
        assert!(matches!(
            classify(None, false, None, 79, "x".into()),
            ArchiveError::Corrupt(_)
        ));
        assert!(matches!(
            classify(Some(CallbackFailure::Panicked), false, None, 0, "x".into()),
            ArchiveError::Corrupt(_)
        ));
    }
}
