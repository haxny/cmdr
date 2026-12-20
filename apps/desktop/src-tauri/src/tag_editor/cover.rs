//! Cover images from the session's folder: which files can be one, and reading one.
//!
//! A cover is named by a plain file name and resolved strictly inside the session's folder:
//! no separators, no `..`, and a symlink that leads out of the folder is refused too. Only a
//! regular file is read, and its type comes from its first bytes (JPEG, PNG, WebP), never its
//! name.

use std::io::Read;
use std::path::{Component, Path};
use std::sync::atomic::{AtomicU64, Ordering};

use cmdr_tags::Cover;
use serde::Serialize;

use super::session::TagEditorError;

/// The largest cover file read.
pub(crate) const MAX_COVER_BYTES: u64 = 10 * 1024 * 1024;

/// An image file of the session's folder that can become the cover.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct CoverCandidate {
    pub file_name: String,
    pub size: u64,
}

/// The MIME type a supported image extension suggests. It only picks the candidates; what a
/// cover is comes from its bytes ([`image_mime`]).
fn mime_of(name: &str) -> Option<&'static str> {
    // allowed-native-text: only the extension of a file name is read
    let extension = Path::new(name).extension()?.to_str()?.to_ascii_lowercase();
    match extension.as_str() {
        "jpg" | "jpeg" => Some("image/jpeg"),
        "png" => Some("image/png"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

/// The folder the session's tracks share: `dir` for tracks directly in it, `dir/Book` for a book's
/// `Book/Disc 1/01.mp3` and `Book/Disc 2/01.mp3`. The covers of the session are looked for there, not
/// in the listing's folder the book sits in. `dir` when there is no track.
pub(crate) fn tracks_folder<'a>(dir: &Path, names: impl IntoIterator<Item = &'a String>) -> std::path::PathBuf {
    let mut common: Option<Vec<std::ffi::OsString>> = None;
    for name in names.into_iter().filter(|name| cmdr_tags::format_of(name).is_some()) {
        // allowed-native-text: a native track path's parent folders
        let parents: Vec<std::ffi::OsString> = Path::new(name)
            .parent()
            .map(|parent| parent.components().map(|c| c.as_os_str().to_os_string()).collect())
            .unwrap_or_default();
        common = Some(match common {
            None => parents,
            Some(so_far) => so_far
                .into_iter()
                .zip(parents)
                .take_while(|(a, b)| a == b)
                .map(|(a, _)| a)
                .collect(),
        });
    }
    common
        .unwrap_or_default()
        .iter()
        .fold(dir.to_path_buf(), |folder, part| folder.join(part))
}

/// The jpg, jpeg, png and webp files directly in `dir`, by name. Blocking file work.
pub(crate) fn candidates_in(dir: &Path) -> Result<Vec<CoverCandidate>, TagEditorError> {
    let entries = std::fs::read_dir(dir).map_err(|_| TagEditorError::CoverUnreadable)?;
    let mut found: Vec<CoverCandidate> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let file_name = entry.file_name().into_string().ok()?;
            mime_of(&file_name)?;
            let meta = entry.metadata().ok().filter(std::fs::Metadata::is_file)?;
            Some(CoverCandidate {
                file_name,
                size: meta.len(),
            })
        })
        .collect();
    found.sort_by(|a, b| a.file_name.cmp(&b.file_name));
    Ok(found)
}

/// Whether `name` is exactly one plain path component.
fn is_plain_name(name: &str) -> bool {
    if name.is_empty() || name.contains(['/', '\\', '\0']) {
        return false;
    }
    // allowed-native-text: a bare file name checked for being one path component, not app text
    let mut components = Path::new(name).components();
    matches!(
        (components.next(), components.next()),
        (Some(Component::Normal(_)), None)
    )
}

/// The image type of `data`, from its first bytes: JPEG, PNG, or WebP. The name says nothing
/// (a WebP saved as `.jpg` is common with web cover art; an HTML error page can be too).
pub(crate) fn image_mime(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some("image/jpeg")
    } else if data.starts_with(b"\x89PNG\r\n\x1A\n") {
        Some("image/png")
    } else if data.len() >= 12 && data.starts_with(b"RIFF") && &data[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// The cover as a `data:` URL for the thumbnail (the app's CSP allows `data:` images, not
/// `blob:`), typed by its bytes; `None` when they aren't a JPEG, PNG, or WebP image.
pub(crate) fn thumbnail_url(data: &[u8]) -> Option<String> {
    use base64::Engine;
    let mime = image_mime(data)?;
    Some(format!(
        "data:{mime};base64,{}",
        base64::prelude::BASE64_STANDARD.encode(data)
    ))
}

/// Reads the image `file_name` of `dir` as a cover, its MIME type taken from its bytes. Blocking
/// file work.
///
/// Only a regular file is opened (a FIFO named `x.jpg` would block a pool thread forever), and
/// it is opened at its resolved path with `O_NOFOLLOW | O_NONBLOCK`, so a symlink or FIFO
/// swapped in after the checks fails instead of leading out of the folder or blocking. A symlink
/// whose target sits directly in the folder reads that target.
pub(crate) fn read_cover(dir: &Path, file_name: &str) -> Result<Cover, TagEditorError> {
    if !is_plain_name(file_name) {
        return Err(TagEditorError::BadCoverName);
    }
    mime_of(file_name).ok_or(TagEditorError::CoverUnreadable)?;
    let path = dir.join(file_name);
    // Resolved, the file must still sit directly in the folder (a symlink out is refused).
    let resolved = path.canonicalize().map_err(|_| TagEditorError::CoverUnreadable)?;
    let folder = dir.canonicalize().map_err(|_| TagEditorError::CoverUnreadable)?;
    if resolved.parent() != Some(folder.as_path()) {
        return Err(TagEditorError::BadCoverName);
    }
    let regular = std::fs::symlink_metadata(&resolved).is_ok_and(|meta| meta.file_type().is_file());
    if !regular {
        return Err(TagEditorError::CoverUnreadable);
    }
    let file = open_no_follow(&resolved).map_err(|_| TagEditorError::CoverUnreadable)?;
    read_open(file, TagEditorError::CoverUnreadable, &AtomicU64::new(0))
}

/// [`read_dropped_counted`] with no one watching its progress.
#[cfg(test)]
pub(crate) fn read_dropped(path: &Path) -> Result<Cover, TagEditorError> {
    read_dropped_counted(path, &AtomicU64::new(0))
}

/// Reads a dropped picture file as a cover (from anywhere: the user dragged it here), adding every
/// byte read to `progress`, so a waiter can tell a slow read from a stalled one
/// (`cover_choices::set_from_path_within`). Blocking file work. Only a regular file at an absolute
/// path: a folder, FIFO, symlink, or device is `CoverNotAFile`. It is opened with
/// `O_NOFOLLOW | O_NONBLOCK` and checked again on the open file, so one swapped in after the check
/// fails instead of being followed or blocking. Then the same size cap and type sniff as a folder
/// cover.
pub(crate) fn read_dropped_counted(path: &Path, progress: &AtomicU64) -> Result<Cover, TagEditorError> {
    if !path.is_absolute() {
        return Err(TagEditorError::CoverUnreadable);
    }
    let meta = std::fs::symlink_metadata(path).map_err(|_| TagEditorError::CoverUnreadable)?;
    if !meta.file_type().is_file() {
        return Err(TagEditorError::CoverNotAFile);
    }
    let file = open_no_follow(path).map_err(|_| TagEditorError::CoverUnreadable)?;
    read_open(file, TagEditorError::CoverNotAFile, progress)
}

/// The largest pasted TIFF taken: it is converted ([`super::cover_image::cover_from_tiff`]), and an uncompressed
/// clipboard TIFF of a photo is far bigger than the cover it becomes.
pub(crate) const MAX_PASTED_TIFF_BYTES: u64 = 40 * 1024 * 1024;

/// A pasted picture's base64 text as bytes. A text longer than the largest paste taken
/// ([`MAX_PASTED_TIFF_BYTES`], the TIFF cap, above the 10 MiB cover cap) could encode to is
/// `CoverTooLarge` before any decoding; text that isn't base64 is `PastedNotAnImage`. Blocking
/// work for a large paste: call it off the IPC thread.
pub(crate) fn decode_pasted(text: &str) -> Result<Vec<u8>, TagEditorError> {
    use base64::Engine as _;
    let cap = usize::try_from(MAX_PASTED_TIFF_BYTES.max(MAX_COVER_BYTES)).unwrap_or(usize::MAX);
    let longest = base64::encoded_len(cap, true).unwrap_or(usize::MAX);
    if text.len() > longest {
        return Err(TagEditorError::CoverTooLarge);
    }
    base64::prelude::BASE64_STANDARD
        .decode(text)
        .map_err(|_| TagEditorError::PastedNotAnImage)
}

/// A pasted picture as a cover. A JPEG or PNG by its first bytes is taken as it is (a WebP becomes a PNG), at most 10 MiB
/// (`CoverTooLarge`); a TIFF (at most 40 MiB) becomes a PNG, or a JPEG when the PNG is over 10 MiB; anything else is
/// `PastedNotAnImage` (a paste has no file name to blame).
pub(crate) fn cover_from_bytes(data: Vec<u8>) -> Result<Cover, TagEditorError> {
    let len = u64::try_from(data.len()).unwrap_or(u64::MAX);
    if super::cover_image::is_tiff(&data) {
        if len > MAX_PASTED_TIFF_BYTES {
            return Err(TagEditorError::CoverTooLarge);
        }
        return super::cover_image::cover_from_tiff(&data);
    }
    sniffed(data).map_err(|error| match error {
        TagEditorError::CoverNotAnImage => TagEditorError::PastedNotAnImage,
        other => other,
    })
}

/// `data` as a cover: at most 10 MiB (`CoverTooLarge`), and a JPEG, PNG, or WebP image by its first bytes
/// (`CoverNotAnImage`), whatever it was called. A WebP is converted to a PNG (or JPEG).
fn sniffed(data: Vec<u8>) -> Result<Cover, TagEditorError> {
    if u64::try_from(data.len()).unwrap_or(u64::MAX) > MAX_COVER_BYTES {
        return Err(TagEditorError::CoverTooLarge);
    }
    let mime = image_mime(&data).ok_or(TagEditorError::CoverNotAnImage)?;
    // The one place the file-and-paste routes (picker, drop, paste) pass: an MP4 book can't hold a WebP cover, so a
    // WebP becomes a PNG (or JPEG) here. A WebP that doesn't decode isn't an image. "Use for all" takes its cover from
    // a file's tags instead and converts in `cover_choices::use_for_all`.
    if mime == "image/webp" {
        return super::cover_image::cover_from_webp(&data);
    }
    Ok(Cover {
        mime: mime.to_owned(),
        data: data.into(),
    })
}

/// The cover in an opened file: `not_regular` when it isn't a regular file after all, then the
/// size cap (on the stat and on the read) and the type sniff.
fn read_open(file: std::fs::File, not_regular: TagEditorError, progress: &AtomicU64) -> Result<Cover, TagEditorError> {
    let meta = file.metadata().map_err(|_| TagEditorError::CoverUnreadable)?;
    if !meta.is_file() {
        return Err(not_regular);
    }
    if meta.len() > MAX_COVER_BYTES {
        return Err(TagEditorError::CoverTooLarge);
    }
    sniffed(read_counted(file, MAX_COVER_BYTES, progress)?)
}

/// Opens `path` for reading without following a symlink at its last component and without
/// blocking on a FIFO.
fn open_no_follow(path: &Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
}

/// [`read_counted`] with no one watching its progress.
#[cfg(test)]
pub(crate) fn read_capped(file: impl Read, limit: u64) -> Result<Vec<u8>, TagEditorError> {
    read_counted(file, limit, &AtomicU64::new(0))
}

/// The chunk a cover is read in: each one moves `progress`.
const READ_CHUNK: usize = 64 * 1024;

/// Reads at most `limit` bytes (more is `CoverTooLarge`: the file grew since the stat), in chunks,
/// adding each chunk's length to `progress` as it lands.
pub(crate) fn read_counted(mut file: impl Read, limit: u64, progress: &AtomicU64) -> Result<Vec<u8>, TagEditorError> {
    let mut data = Vec::new();
    let mut chunk = vec![0u8; READ_CHUNK];
    loop {
        let read = match file.read(&mut chunk) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return Err(TagEditorError::CoverUnreadable),
        };
        data.extend_from_slice(&chunk[..read]);
        progress.fetch_add(u64::try_from(read).unwrap_or(u64::MAX), Ordering::Relaxed);
        if u64::try_from(data.len()).unwrap_or(u64::MAX) > limit {
            return Err(TagEditorError::CoverTooLarge);
        }
    }
    Ok(data)
}
