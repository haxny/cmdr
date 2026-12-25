//! Disc images (`.iso`), read-only: ISO 9660 (with Joliet and Rock Ridge) and UDF,
//! read in place, without mounting.
//!
//! A file on a disc is one or more byte ranges ([`Extent`]), so indexing walks
//! directories only and a read seeks straight to its ranges: random access, like a
//! zip. A disc that carries both file systems (a "UDF bridge", every Windows and
//! most video discs) is read as UDF, because its ISO 9660 side is often a stub
//! holding one "this disc needs UDF" note.
//!
//! Every number here comes from an untrusted file. The walks are bounded
//! ([`Budget`]), a folder already walked isn't walked again, and each offset is
//! checked before it's used.

mod ecma119;
mod udf;

use std::collections::HashMap;
use std::io::{self, Read};
use std::sync::Arc;

use cmdr_fs::rt::Runtime;

use super::error::ArchiveError;
use super::link_target::LinkTarget;
use super::raw::{MAX_TREE_NODES, RawEntry};
use super::reader::{ArchiveEntryReader, pump_read};
use super::source::{ArchiveByteSource, ReadWindow};

/// A logical sector, the unit every offset on a disc image is counted in.
pub(super) const SECTOR: u64 = 2048;
/// Where the volume descriptors start: sector 16, past the boot area.
const DESCRIPTORS_AT: u64 = 16 * SECTOR;
/// How many descriptor sectors are looked at before giving up.
const MAX_DESCRIPTORS: u64 = 64;
/// The most bytes [`starts_a_disc_image`] needs: up to the first identifier.
pub(crate) const ISO_MAGIC_PREFIX_LEN: usize = 16 * 2048 + 6;
/// How much the directory walk reads at a time: directories sit close together, so
/// a remote image costs far fewer reads than folders.
const WALK_WINDOW: usize = 64 * 1024;
/// The largest single directory read.
const MAX_DIRECTORY_BYTES: u64 = 16 * 1024 * 1024;
/// The most directory bytes one image may make the walk read.
const MAX_ALL_DIRECTORY_BYTES: u64 = 256 * 1024 * 1024;
/// The most ranges one file may be split into.
pub(super) const MAX_EXTENTS: usize = 100_000;
/// The most bytes of paths one image may hold.
const MAX_PATH_BYTES: usize = 256 * 1024 * 1024;
/// The most ranges all files together may hold.
const MAX_ALL_EXTENTS: usize = 2 * MAX_TREE_NODES;

/// Whether `header` (a file's first [`ISO_MAGIC_PREFIX_LEN`] bytes) starts a disc
/// image: the standard identifier of the first volume descriptor.
pub(crate) fn starts_a_disc_image(header: &[u8]) -> bool {
    matches!(header.get(32769..32774), Some(b"CD001" | b"BEA01"))
}

/// One run of a file's bytes. `offset` is `None` for a run the disc records no
/// bytes for, which reads as zeros (UDF's unrecorded extents).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Extent {
    pub offset: Option<u64>,
    pub len: u64,
}

/// One file's read handle.
#[derive(Debug, Clone, Default)]
pub(super) struct IsoFile {
    extents: Vec<Extent>,
}

/// The disc image entry store: each file's ranges by its sanitized inner path.
pub(super) struct IsoStore {
    files: HashMap<Arc<str>, IsoFile>,
}

impl IsoStore {
    pub(super) fn new(files: HashMap<Arc<str>, IsoFile>) -> Self {
        Self { files }
    }

    /// Opens a streaming reader over the file at `inner`.
    pub(super) fn open_read(
        &self,
        inner: &str,
        total: u64,
        source: Arc<dyn ArchiveByteSource>,
        runtime: &Runtime,
    ) -> Result<ArchiveEntryReader, ArchiveError> {
        let file = self
            .files
            .get(inner)
            .cloned()
            .ok_or_else(|| ArchiveError::NotFound(inner.to_string()))?;
        Ok(ArchiveEntryReader::spawn_with(runtime, Some(total), move |tx| {
            let reader = ExtentReader::new(source, file.extents);
            pump_read(reader, &tx, None, ArchiveError::from);
        }))
    }
}

/// Reads a file's extents one after another.
struct ExtentReader {
    source: Arc<dyn ArchiveByteSource>,
    extents: std::vec::IntoIter<Extent>,
    current: Extent,
}

impl ExtentReader {
    fn new(source: Arc<dyn ArchiveByteSource>, extents: Vec<Extent>) -> Self {
        Self {
            source,
            extents: extents.into_iter(),
            current: Extent { offset: None, len: 0 },
        }
    }
}

impl Read for ExtentReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        while self.current.len == 0 {
            match self.extents.next() {
                Some(next) => self.current = next,
                None => return Ok(0),
            }
        }
        let want = usize::try_from(self.current.len).unwrap_or(usize::MAX).min(buf.len());
        let buf = &mut buf[..want];
        let n = match self.current.offset {
            Some(offset) => {
                let n = self.source.read_at(offset, buf)?;
                if n == 0 && want > 0 {
                    // The image ends inside this file: a cut-off download.
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                self.current.offset = Some(offset + n as u64);
                n
            }
            None => {
                buf.fill(0);
                want
            }
        };
        self.current.len -= n as u64;
        Ok(n)
    }
}

/// What a walk may still take: folders, entries, path bytes, and extents.
pub(super) struct Budget {
    directory_bytes: u64,
    entries: usize,
    path_bytes: usize,
    extents: usize,
}

impl Budget {
    fn new() -> Self {
        Self {
            directory_bytes: MAX_ALL_DIRECTORY_BYTES,
            entries: MAX_TREE_NODES,
            path_bytes: MAX_PATH_BYTES,
            extents: MAX_ALL_EXTENTS,
        }
    }

    pub(super) fn directory(&mut self, len: u64) -> Result<(), ArchiveError> {
        if len > MAX_DIRECTORY_BYTES || len > self.directory_bytes {
            return Err(ArchiveError::TooLarge(
                "the disc image's folders are too large".to_string(),
            ));
        }
        self.directory_bytes -= len;
        Ok(())
    }

    pub(super) fn extents(&mut self, count: usize) -> Result<(), ArchiveError> {
        self.extents = self
            .extents
            .checked_sub(count)
            .ok_or_else(|| ArchiveError::TooLarge("the disc image's files are too fragmented".to_string()))?;
        Ok(())
    }

    fn entry(&mut self, path: &str) -> Result<(), ArchiveError> {
        self.entries = self
            .entries
            .checked_sub(1)
            .ok_or_else(|| ArchiveError::TooLarge("the disc image holds too many items".to_string()))?;
        self.path_bytes = self
            .path_bytes
            .checked_sub(path.len())
            .ok_or_else(|| ArchiveError::TooLarge("the disc image's paths are too long".to_string()))?;
        Ok(())
    }
}

/// One entry as either file system's walk found it.
pub(super) struct Found {
    /// The full inner path.
    pub path: String,
    pub is_dir: bool,
    pub is_symlink: bool,
    pub size: u64,
    pub modified: Option<i64>,
    pub mode: Option<u32>,
    pub extents: Vec<Extent>,
}

/// What a walk collects, and the budget it collects under.
pub(super) struct Walk {
    pub budget: Budget,
    entries: Vec<(RawEntry, IsoFile)>,
    /// Some file's bytes lie past the image's end.
    ends_early: bool,
    size: u64,
}

impl Walk {
    fn new(size: u64) -> Self {
        Self {
            budget: Budget::new(),
            entries: Vec::new(),
            ends_early: false,
            size,
        }
    }

    pub(super) fn add(&mut self, found: Found) -> Result<(), ArchiveError> {
        self.budget.entry(&found.path)?;
        self.ends_early |= found.extents.iter().any(|extent| {
            extent
                .offset
                .is_some_and(|offset| offset.saturating_add(extent.len) > self.size)
        });
        let raw = RawEntry {
            name: found.path,
            is_dir: found.is_dir,
            // A link's target isn't read from a disc, so it lists as a link that points nowhere.
            link: found.is_symlink.then_some(LinkTarget::Unreadable),
            size: Some(if found.is_dir { 0 } else { found.size }),
            compressed_size: if found.is_dir { 0 } else { found.size },
            modified: found.modified,
            // Disc images have no encryption of their own.
            encrypted: false,
            mode: found.mode.map(|mode| mode & 0o777).filter(|mode| *mode != 0),
            xattrs: Vec::new(),
            sidecar_xattrs: None,
        };
        self.entries.push((raw, IsoFile { extents: found.extents }));
        Ok(())
    }
}

/// `parent`'s path with `name` under it. A `/` inside one name would forge a folder
/// level, so it reads as `_`.
pub(super) fn join(parent: &str, name: &str) -> String {
    let name = name.replace('/', "_");
    if parent.is_empty() {
        name
    } else {
        format!("{parent}/{name}")
    }
}

/// `len` bytes at `offset`, or `Corrupt` when the image ends first.
pub(super) fn exactly<'w>(window: &'w mut ReadWindow<'_>, offset: u64, len: u64) -> Result<&'w [u8], ArchiveError> {
    let len = usize::try_from(len).map_err(|_| ArchiveError::TooLarge("a disc structure is too large".to_string()))?;
    let bytes = window.view(offset, len)?;
    if bytes.len() < len {
        return Err(ArchiveError::Corrupt(
            "the disc image ends inside its file system".to_string(),
        ));
    }
    Ok(bytes)
}

pub(super) fn le16(bytes: &[u8], at: usize) -> u16 {
    bytes.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
}

pub(super) fn le32(bytes: &[u8], at: usize) -> u32 {
    bytes
        .get(at..at + 4)
        .map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

pub(super) fn le64(bytes: &[u8], at: usize) -> u64 {
    u64::from(le32(bytes, at)) | (u64::from(le32(bytes, at + 4)) << 32)
}

/// A recorded wall clock and its offset from UTC in minutes as Unix seconds, or
/// `None` when it isn't a date.
pub(super) fn unix_time(
    (year, month, day): (i64, u8, u8),
    (hour, minute, second): (u8, u8, u8),
    offset_minutes: i64,
) -> Option<i64> {
    if !(1..=9999).contains(&year)
        || !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }
    // Days from the civil date (Howard Hinnant's algorithm).
    let month = i64::from(month);
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + i64::from(day) - 1;
    let day_of_era = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    Some(days * 86_400 + i64::from(hour) * 3600 + i64::from(minute) * 60 + i64::from(second) - offset_minutes * 60)
}

/// Parses a disc image into the format-neutral entry list. Also says whether some
/// file's bytes lie past the image's end.
pub(super) fn parse(source: &dyn ArchiveByteSource) -> Result<(Vec<(RawEntry, IsoFile)>, bool), ArchiveError> {
    let size = source.size();
    let mut window = ReadWindow::new(source, WALK_WINDOW);

    // The descriptors say which file systems the disc carries.
    let mut primary = None;
    let mut joliet = None;
    let mut has_udf = false;
    for index in 0..MAX_DESCRIPTORS {
        let offset = DESCRIPTORS_AT + index * SECTOR;
        let sector = window.view(offset, SECTOR as usize)?;
        if sector.len() < SECTOR as usize {
            break;
        }
        match &sector[1..6] {
            b"CD001" => match sector[0] {
                1 if primary.is_none() => primary = Some(sector.to_vec()),
                // A supplementary descriptor whose escape sequences name UCS-2
                // is Joliet's.
                2 if matches!(&sector[88..91], b"%/@" | b"%/C" | b"%/E") => joliet = Some(sector.to_vec()),
                _ => {}
            },
            b"NSR02" | b"NSR03" => has_udf = true,
            b"BEA01" | b"BOOT2" | b"TEA01" | b"CDW02" => {}
            _ => break,
        }
    }
    if primary.is_none() && !has_udf {
        return Err(ArchiveError::NotAnArchive);
    }

    if has_udf {
        let mut walk = Walk::new(size);
        match udf::walk(&mut window, size, &mut walk) {
            Ok(()) => return Ok((walk.entries, walk.ends_early)),
            // A UDF variant this reader doesn't know: a bridge disc still has its
            // ISO 9660 side.
            Err(err) if primary.is_none() => return Err(err),
            Err(err) => {
                log::warn!(target: "archive", "Reading the ISO 9660 side of a disc whose UDF side didn't open: {err}")
            }
        }
    }
    let Some(primary) = primary else {
        return Err(ArchiveError::NotAnArchive);
    };
    let mut walk = Walk::new(size);
    ecma119::walk(&mut window, &primary, joliet.as_deref(), &mut walk)?;
    Ok((walk.entries, walk.ends_early))
}

#[cfg(test)]
#[path = "iso_test.rs"]
mod tests;
