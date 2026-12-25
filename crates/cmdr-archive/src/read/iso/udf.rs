//! The UDF side of a disc (ECMA-167 as OSTA UDF profiles it), revisions 1.02 to
//! 2.60: plain, and with the metadata partition that 2.50 added. Virtual and
//! sparable partitions (packet-written rewritable discs) aren't read.
//!
//! The way in: an anchor names the volume descriptor sequence, which gives the
//! partition and the logical volume; the logical volume names the file set, whose
//! root directory's ICB starts the tree. Every descriptor starts with a checked tag.

use std::collections::{HashSet, VecDeque};

use super::super::error::ArchiveError;
use super::super::link_target::LinkTarget;
use super::super::source::ReadWindow;
use super::{Extent, Found, MAX_EXTENTS, SECTOR, Walk, exactly, join, le16, le32, le64, unix_time};

const TAG_ANCHOR: u16 = 2;
const TAG_PARTITION: u16 = 5;
const TAG_LOGICAL_VOLUME: u16 = 6;
const TAG_TERMINATOR: u16 = 8;
const TAG_FILE_SET: u16 = 256;
const TAG_FILE_IDENTIFIER: u16 = 257;
const TAG_ALLOCATION_EXTENT: u16 = 258;
const TAG_FILE_ENTRY: u16 = 261;
const TAG_EXTENDED_FILE_ENTRY: u16 = 266;

const FILE_TYPE_DIRECTORY: u8 = 4;
const FILE_TYPE_SYMLINK: u8 = 12;

/// The most descriptors read from a volume descriptor sequence.
const MAX_SEQUENCE: u64 = 64;
/// How many allocation extent descriptors one file's list may chain through.
const MAX_ALLOCATION_CHAIN: usize = 4096;

fn corrupt(what: &str) -> ArchiveError {
    ArchiveError::Corrupt(format!("the disc's {what} is damaged"))
}

/// Whether `bytes` starts a descriptor tagged `id`, its checksum right.
fn tagged(bytes: &[u8], id: u16) -> bool {
    bytes.len() >= 16
        && le16(bytes, 0) == id
        && bytes[..16]
            .iter()
            .enumerate()
            .filter(|(at, _)| *at != 4)
            .fold(0u8, |sum, (_, byte)| sum.wrapping_add(*byte))
            == bytes[4]
}

/// How a logical block number becomes a place in the image, per partition
/// reference.
enum Partition {
    /// Blocks count from the partition's first sector.
    Physical { start: u64 },
    /// Blocks count through the metadata file's extents.
    Metadata { extents: Vec<Extent> },
}

struct Volume {
    partitions: Vec<Partition>,
}

/// A place a logical extent points at: a partition reference and a block in it.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Address {
    block: u32,
    partition: u16,
}

impl Volume {
    /// The runs `len` bytes at `address` take in the image: one for a physical
    /// partition, as many as the metadata file is split into for that one.
    fn resolve(&self, address: Address, len: u64) -> Result<Vec<Extent>, ArchiveError> {
        let at = u64::from(address.block) * SECTOR;
        match self.partitions.get(usize::from(address.partition)) {
            Some(Partition::Physical { start }) => Ok(vec![Extent {
                offset: Some(start.saturating_mul(SECTOR).saturating_add(at)),
                len,
            }]),
            Some(Partition::Metadata { extents }) => {
                let (mut skip, mut left, mut out) = (at, len, Vec::new());
                for extent in extents {
                    if left == 0 {
                        break;
                    }
                    if skip >= extent.len {
                        skip -= extent.len;
                        continue;
                    }
                    let take = (extent.len - skip).min(left);
                    out.push(Extent {
                        offset: extent.offset.map(|offset| offset.saturating_add(skip)),
                        len: take,
                    });
                    left -= take;
                    skip = 0;
                }
                if left > 0 {
                    return Err(corrupt("metadata partition"));
                }
                Ok(out)
            }
            None => Err(corrupt("partition reference")),
        }
    }

    /// The bytes of the block at `address`.
    fn block(&self, window: &mut ReadWindow<'_>, address: Address) -> Result<Vec<u8>, ArchiveError> {
        let runs = self.resolve(address, SECTOR)?;
        read_runs(window, &runs)
    }
}

/// The bytes of `runs` together. The caller has bounded their total.
fn read_runs(window: &mut ReadWindow<'_>, runs: &[Extent]) -> Result<Vec<u8>, ArchiveError> {
    let mut out = Vec::new();
    for run in runs {
        match run.offset {
            Some(offset) => out.extend_from_slice(exactly(window, offset, run.len)?),
            None => out.resize(out.len() + usize::try_from(run.len).map_err(|_| corrupt("extent"))?, 0),
        }
    }
    Ok(out)
}

/// What one file entry (ICB) says.
struct Icb {
    file_type: u8,
    size: u64,
    mode: Option<u32>,
    modified: Option<i64>,
    extents: Vec<Extent>,
}

/// The 12-byte timestamp: a type and zone word, then the wall clock.
fn timestamp(bytes: &[u8]) -> Option<i64> {
    let zone = le16(bytes, 0);
    // Twelve signed bits of minutes from UTC; -2047 means "not recorded".
    let minutes = i64::from((((zone & 0x0fff) << 4) as i16) >> 4);
    let minutes = if (zone >> 12) == 1 && minutes != -2047 {
        minutes
    } else {
        0
    };
    unix_time(
        (i64::from(le16(bytes, 2) as i16), *bytes.get(4)?, *bytes.get(5)?),
        (*bytes.get(6)?, *bytes.get(7)?, *bytes.get(8)?),
        minutes,
    )
}

/// UDF permissions (five bits each for other, group, owner) as POSIX bits.
fn posix_mode(permissions: u32) -> u32 {
    let triple = |shift: u32| {
        let bits = permissions >> shift;
        ((bits & 4 != 0) as u32) << 2 | ((bits & 2 != 0) as u32) << 1 | (bits & 1 != 0) as u32
    };
    triple(10) << 6 | triple(5) << 3 | triple(0)
}

/// Reads the file entry at `address`, with its whole allocation list.
fn icb(window: &mut ReadWindow<'_>, volume: &Volume, address: Address, walk: &mut Walk) -> Result<Icb, ArchiveError> {
    let block = volume.block(window, address)?;
    // Where the extended attribute length sits, per kind of entry.
    let (lengths_at, modified_at) = if tagged(&block, TAG_FILE_ENTRY) {
        (168, 84)
    } else if tagged(&block, TAG_EXTENDED_FILE_ENTRY) {
        (208, 92)
    } else {
        return Err(corrupt("file entry"));
    };
    let file_type = block[27];
    let flags = le16(&block, 34);
    let size = le64(&block, 56);
    let ea_len = le32(&block, lengths_at) as usize;
    let ad_len = le32(&block, lengths_at + 4) as usize;
    let start = (lengths_at + 8)
        .checked_add(ea_len)
        .ok_or_else(|| corrupt("file entry"))?;
    let descriptors = start
        .checked_add(ad_len)
        .and_then(|end| block.get(start..end))
        .ok_or_else(|| corrupt("file entry"))?;

    let kind = flags & 0x07;
    let mut extents = Vec::new();
    // A small file's bytes can live in the entry itself.
    if kind == 3 {
        if size > descriptors.len() as u64 {
            return Err(corrupt("embedded file"));
        }
        // The entry's own block, at the data's place in it.
        let mut skip = start as u64;
        let mut left = size;
        for run in volume.resolve(address, SECTOR)? {
            if skip >= run.len {
                skip -= run.len;
                continue;
            }
            let take = (run.len - skip).min(left);
            extents.push(Extent {
                offset: run.offset.map(|offset| offset + skip),
                len: take,
            });
            left -= take;
            skip = 0;
        }
    } else {
        let step = match kind {
            0 => 8,
            1 => 16,
            _ => return Err(ArchiveError::Unsupported("a UDF allocation type".to_string())),
        };
        let mut list = descriptors.to_vec();
        let mut chained = 0;
        let mut left = size;
        let mut at = 0;
        while left > 0 && at + step <= list.len() {
            let raw = le32(&list, at);
            let (len, state) = (u64::from(raw & 0x3fff_ffff), raw >> 30);
            let target = Address {
                block: le32(&list, at + 4),
                partition: if step == 16 {
                    le16(&list, at + 8)
                } else {
                    address.partition
                },
            };
            at += step;
            if len == 0 {
                break;
            }
            if state == 3 {
                // The list goes on in an allocation extent descriptor.
                chained += 1;
                if chained > MAX_ALLOCATION_CHAIN {
                    return Err(corrupt("allocation list"));
                }
                let next = volume.block(window, target)?;
                if !tagged(&next, TAG_ALLOCATION_EXTENT) {
                    return Err(corrupt("allocation list"));
                }
                let more = le32(&next, 20) as usize;
                list = next
                    .get(24..24usize.saturating_add(more))
                    .ok_or_else(|| corrupt("allocation list"))?
                    .to_vec();
                at = 0;
                continue;
            }
            let take = len.min(left);
            left -= take;
            if state == 0 {
                extents.extend(volume.resolve(target, take)?);
            } else {
                extents.push(Extent {
                    offset: None,
                    len: take,
                });
            }
            if extents.len() > MAX_EXTENTS {
                return Err(ArchiveError::TooLarge(
                    "a file on the disc is too fragmented".to_string(),
                ));
            }
        }
        // A tail with no extent reads as zeros only if the list says so; a list
        // that ends early is damage.
        if left > 0 {
            return Err(corrupt("allocation list"));
        }
    }
    walk.budget.extents(extents.len())?;
    Ok(Icb {
        file_type,
        size,
        mode: Some(posix_mode(le32(&block, 44))),
        modified: timestamp(&block[modified_at..modified_at + 12]),
        extents,
    })
}

/// A name in OSTA compressed Unicode: a width byte, then 8- or 16-bit units.
fn compressed_unicode(bytes: &[u8]) -> String {
    match bytes.split_first() {
        Some((8, rest)) => rest.iter().map(|&byte| char::from(byte)).collect(),
        Some((16, rest)) => {
            let units = rest.chunks_exact(2).map(|pair| u16::from_be_bytes([pair[0], pair[1]]));
            char::decode_utf16(units)
                .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
                .collect()
        }
        _ => String::new(),
    }
}

/// A symlink's target from its path components.
fn link_target(mut data: &[u8]) -> LinkTarget {
    let mut target = String::new();
    while data.len() >= 4 {
        let (kind, len) = (data[0], usize::from(data[1]));
        let Some(name) = data.get(4..4 + len) else { break };
        if !target.is_empty() && !target.ends_with('/') {
            target.push('/');
        }
        match kind {
            1 | 2 => target.push('/'),
            3 => target.push_str(".."),
            4 => target.push('.'),
            5 => target.push_str(&compressed_unicode(name)),
            _ => return LinkTarget::Unreadable,
        }
        data = &data[4 + len..];
    }
    LinkTarget::of_text(&target)
}

/// Finds the anchor and reads the volume: its partitions and its file set's place.
fn open(window: &mut ReadWindow<'_>, size: u64, walk: &mut Walk) -> Result<(Volume, Address), ArchiveError> {
    let last = (size / SECTOR).saturating_sub(1);
    let mut anchor = None;
    for sector in [256, last.saturating_sub(256), last] {
        let bytes = window.view(sector.saturating_mul(SECTOR), 32)?;
        if tagged(bytes, TAG_ANCHOR) {
            anchor = Some((u64::from(le32(bytes, 20)), u64::from(le32(bytes, 16)) / SECTOR));
            break;
        }
    }
    let (start, count) = anchor.ok_or_else(|| corrupt("UDF anchor"))?;

    let mut physical: Vec<(u16, u64)> = Vec::new();
    let mut logical: Option<Vec<u8>> = None;
    for index in 0..count.min(MAX_SEQUENCE) {
        let sector = exactly(window, (start + index).saturating_mul(SECTOR), SECTOR)?;
        if tagged(sector, TAG_PARTITION) {
            physical.push((le16(sector, 22), u64::from(le32(sector, 188))));
        } else if tagged(sector, TAG_LOGICAL_VOLUME) {
            logical = Some(sector.to_vec());
        } else if tagged(sector, TAG_TERMINATOR) {
            break;
        }
    }
    let logical = logical.ok_or_else(|| corrupt("logical volume"))?;
    if u64::from(le32(&logical, 212)) != SECTOR {
        return Err(ArchiveError::Unsupported(
            "a UDF block size other than 2048".to_string(),
        ));
    }

    let start_of = |number: u16| {
        physical
            .iter()
            .find(|(n, _)| *n == number)
            .map(|(_, start)| *start)
            .ok_or_else(|| corrupt("partition"))
    };
    let mut volume = Volume { partitions: Vec::new() };
    let mut metadata: Vec<(usize, u16, u32)> = Vec::new();
    let mut at = 440;
    for _ in 0..le32(&logical, 268).min(16) {
        let map = logical.get(at..).ok_or_else(|| corrupt("partition map"))?;
        match (map.first(), map.get(1)) {
            (Some(1), Some(6)) if map.len() >= 6 => {
                volume.partitions.push(Partition::Physical {
                    start: start_of(le16(map, 4))?,
                });
                at += 6;
            }
            (Some(2), Some(64)) if map.len() >= 64 && map[5..].starts_with(b"*UDF Metadata Partition") => {
                metadata.push((volume.partitions.len(), le16(map, 38), le32(map, 40)));
                volume.partitions.push(Partition::Metadata { extents: Vec::new() });
                at += 64;
            }
            _ => return Err(ArchiveError::Unsupported("a UDF partition type".to_string())),
        }
    }
    // A metadata partition's blocks are its metadata file's, which lies in the
    // physical partition of the same number.
    for (slot, number, location) in metadata {
        let start = start_of(number)?;
        let reference = volume
            .partitions
            .iter()
            .position(|partition| matches!(partition, Partition::Physical { start: s } if *s == start))
            .ok_or_else(|| corrupt("metadata partition"))?;
        let address = Address {
            block: location,
            partition: u16::try_from(reference).map_err(|_| corrupt("metadata partition"))?,
        };
        let file = icb(window, &volume, address, walk)?;
        volume.partitions[slot] = Partition::Metadata { extents: file.extents };
    }

    // The logical volume's "contents use" is a long descriptor naming the file set.
    let file_set = Address {
        block: le32(&logical, 252),
        partition: le16(&logical, 256),
    };
    Ok((volume, file_set))
}

/// Walks the tree breadth first, adding every entry.
pub(super) fn walk(window: &mut ReadWindow<'_>, size: u64, walk: &mut Walk) -> Result<(), ArchiveError> {
    let (volume, file_set) = open(window, size, walk)?;
    let set = volume.block(window, file_set)?;
    if !tagged(&set, TAG_FILE_SET) {
        return Err(corrupt("file set"));
    }
    // The root directory's ICB, a long descriptor at 400.
    let root = Address {
        block: le32(&set, 404),
        partition: le16(&set, 408),
    };

    let mut queue: VecDeque<(Address, String)> = VecDeque::from([(root, String::new())]);
    let mut walked: HashSet<Address> = HashSet::from([root]);
    while let Some((address, parent)) = queue.pop_front() {
        let directory = icb(window, &volume, address, walk)?;
        if directory.file_type != FILE_TYPE_DIRECTORY {
            return Err(corrupt("folder"));
        }
        walk.budget.directory(directory.size)?;
        let data = read_runs(window, &directory.extents)?;
        let mut at = 0;
        while at + 38 <= data.len() {
            let entry = &data[at..];
            if !tagged(entry, TAG_FILE_IDENTIFIER) {
                return Err(corrupt("folder entry"));
            }
            let characteristics = entry[18];
            let name_len = usize::from(entry[19]);
            let use_len = usize::from(le16(entry, 36));
            let name_at = 38 + use_len;
            let name = entry
                .get(name_at..name_at + name_len)
                .ok_or_else(|| corrupt("folder entry"))?;
            // Padded to four bytes.
            at += (name_at + name_len + 3) & !3;
            // Deleted entries and the parent's own stay out.
            if characteristics & (0x04 | 0x08) != 0 {
                continue;
            }
            let child = Address {
                block: le32(entry, 24),
                partition: le16(entry, 28),
            };
            let path = join(&parent, &compressed_unicode(name));
            let file = icb(window, &volume, child, walk)?;
            let is_dir = file.file_type == FILE_TYPE_DIRECTORY;
            let link = if file.file_type == FILE_TYPE_SYMLINK {
                if file.size > 16 * 1024 {
                    return Err(corrupt("link"));
                }
                walk.budget.directory(file.size)?;
                Some(link_target(&read_runs(window, &file.extents)?))
            } else {
                None
            };
            if is_dir && walked.insert(child) {
                queue.push_back((child, path.clone()));
            }
            let keeps_extents = !is_dir && link.is_none();
            walk.add(Found {
                path,
                is_dir,
                size: if keeps_extents { file.size } else { 0 },
                modified: file.modified,
                mode: file.mode,
                extents: if keeps_extents { file.extents } else { Vec::new() },
                link,
            })?;
        }
    }
    Ok(())
}
