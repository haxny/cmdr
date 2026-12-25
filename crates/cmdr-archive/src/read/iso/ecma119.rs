//! The ISO 9660 (ECMA-119) side of a disc, with its two extensions for real names:
//! Rock Ridge (POSIX names, modes, and links, in each record's system use area) and
//! Joliet (a second tree with UCS-2 names). Rock Ridge wins where both are there,
//! as the fuller of the two.

use std::collections::{HashSet, VecDeque};

use super::super::error::ArchiveError;
use super::super::link_target::LinkTarget;
use super::super::name_encoding::ByteEncoding;
use super::super::source::ReadWindow;
use super::{Extent, Found, MAX_EXTENTS, SECTOR, Walk, exactly, join, le32, unix_time};

/// How many continuation areas one record's system use entries may chain through.
const MAX_CONTINUATIONS: usize = 32;

const FLAG_DIRECTORY: u8 = 0x02;
const FLAG_ASSOCIATED: u8 = 0x04;
const FLAG_MORE_EXTENTS: u8 = 0x80;

/// One directory record, its fields still raw.
struct Record<'a> {
    extent: u64,
    len: u64,
    flags: u8,
    time: &'a [u8],
    identifier: &'a [u8],
    system_use: &'a [u8],
}

/// The record that starts `bytes`, and its length. `None` when it doesn't fit.
fn record(bytes: &[u8]) -> Option<(Record<'_>, usize)> {
    let total = usize::from(*bytes.first()?);
    if total < 34 || total > bytes.len() {
        return None;
    }
    let record = &bytes[..total];
    let name_len = usize::from(record[32]);
    let name_end = 33 + name_len;
    if name_len == 0 || name_end > total {
        return None;
    }
    // A pad byte keeps the system use area on an even offset.
    let system_at = name_end + usize::from(name_len % 2 == 0);
    Some((
        Record {
            // The extended attribute record, when there is one, precedes the data.
            extent: u64::from(le32(record, 2)) + u64::from(record[1]),
            len: u64::from(le32(record, 10)),
            flags: record[25],
            time: &record[18..25],
            identifier: &record[33..name_end],
            system_use: record.get(system_at..).unwrap_or_default(),
        },
        total,
    ))
}

fn record_time(time: &[u8]) -> Option<i64> {
    unix_time(
        (1900 + i64::from(time[0]), time[1], time[2]),
        (time[3], time[4], time[5]),
        i64::from(time[6] as i8) * 15,
    )
}

/// What a record's Rock Ridge entries say.
#[derive(Default)]
struct RockRidge {
    name: Vec<u8>,
    link: Vec<u8>,
    is_link: bool,
    mode: Option<u32>,
    /// `CL`: this file stands for a directory moved elsewhere for depth.
    child: Option<u64>,
    /// `RE`: this directory is the moved one, listed where `CL` points instead.
    relocated: bool,
}

/// Reads `system_use` and every continuation it chains to.
fn rock_ridge(window: &mut ReadWindow<'_>, system_use: &[u8], skip: usize) -> Result<RockRidge, ArchiveError> {
    let mut out = RockRidge::default();
    let mut area = system_use.get(skip..).unwrap_or_default().to_vec();
    let mut link_part_open = false;
    for _ in 0..=MAX_CONTINUATIONS {
        let mut next: Option<(u64, u64)> = None;
        let mut at = 0;
        while at + 4 <= area.len() {
            let len = usize::from(area[at + 2]);
            if len < 4 || at + len > area.len() {
                break;
            }
            let data = &area[at + 4..at + len];
            match &area[at..at + 2] {
                b"NM" if !data.is_empty() && data[0] & 0x06 == 0 => out.name.extend_from_slice(&data[1..]),
                b"PX" if data.len() >= 8 => out.mode = Some(le32(data, 0)),
                b"SL" if !data.is_empty() => {
                    out.is_link = true;
                    link_components(&data[1..], &mut out.link, &mut link_part_open);
                }
                b"CL" if data.len() >= 8 => out.child = Some(u64::from(le32(data, 0))),
                b"RE" => out.relocated = true,
                b"CE" if data.len() >= 24 => {
                    let offset = u64::from(le32(data, 0))
                        .saturating_mul(SECTOR)
                        .saturating_add(u64::from(le32(data, 8)));
                    next = Some((offset, u64::from(le32(data, 16))));
                }
                b"ST" => break,
                _ => {}
            }
            at += len;
        }
        match next {
            // One sector at most: a longer continuation isn't something a writer makes.
            Some((offset, len)) if len <= SECTOR => area = exactly(window, offset, len)?.to_vec(),
            _ => break,
        }
        if out.name.len() + out.link.len() > 64 * 1024 {
            return Err(ArchiveError::Corrupt("a Rock Ridge name is too long".to_string()));
        }
    }
    Ok(out)
}

/// Appends an `SL` entry's component records to `target`.
fn link_components(mut data: &[u8], target: &mut Vec<u8>, part_open: &mut bool) {
    while data.len() >= 2 {
        let (flags, len) = (data[0], usize::from(data[1]));
        let Some(text) = data.get(2..2 + len) else { break };
        if !*part_open && !target.is_empty() && !target.ends_with(b"/") {
            target.push(b'/');
        }
        match flags & 0x0e {
            0x02 => target.push(b'.'),
            0x04 => target.extend_from_slice(b".."),
            0x08 => target.push(b'/'),
            _ => target.extend_from_slice(text),
        }
        *part_open = flags & 0x01 != 0;
        data = &data[2 + len..];
    }
}

/// An identifier without its `;1` version, and without the dot an extensionless
/// plain ISO 9660 name ends in.
fn without_version(mut name: String, plain: bool) -> String {
    if let Some(at) = name.rfind(';')
        && name[at + 1..].bytes().all(|byte| byte.is_ascii_digit())
    {
        name.truncate(at);
    }
    if plain && name.len() > 1 && name.ends_with('.') {
        name.pop();
    }
    name
}

fn ucs2(bytes: &[u8]) -> String {
    let units = bytes.as_chunks::<2>().0.iter().map(|pair| u16::from_be_bytes(*pair));
    char::decode_utf16(units)
        .map(|unit| unit.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

#[derive(Clone, Copy)]
enum Names {
    Plain,
    Joliet,
    /// With the byte count each system use area starts past (`SP`'s).
    RockRidge(usize),
}

/// The `SP` entry in the root's own record says Rock Ridge (SUSP) is in use.
fn susp_skip(window: &mut ReadWindow<'_>, root: u64, len: u64) -> Result<Option<usize>, ArchiveError> {
    let first = exactly(window, root.saturating_mul(SECTOR), len.min(SECTOR))?;
    let Some((dot, _)) = record(first) else {
        return Ok(None);
    };
    let su = dot.system_use;
    // Some writers put a `XA` record first.
    for at in [0, 14] {
        if su.len() >= at + 7 && &su[at..at + 2] == b"SP" && su[at + 4] == 0xbe && su[at + 5] == 0xef {
            return Ok(Some(usize::from(su[at + 6])));
        }
    }
    Ok(None)
}

/// Whether any record of the root's first sector carries a Rock Ridge name.
fn has_rock_ridge_names(window: &mut ReadWindow<'_>, root: u64, len: u64, skip: usize) -> Result<bool, ArchiveError> {
    let sector = exactly(window, root.saturating_mul(SECTOR), len.min(SECTOR))?.to_vec();
    let mut at = 0;
    while at < sector.len() && sector[at] != 0 {
        let Some((entry, used)) = record(&sector[at..]) else {
            break;
        };
        at += used;
        if !matches!(entry.identifier, [0] | [1]) && !rock_ridge(window, entry.system_use, skip)?.name.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Where a volume descriptor's root directory is: its extent and length.
fn root_of(descriptor: &[u8]) -> Result<(u64, u64), ArchiveError> {
    let (root, _) = record(&descriptor[156..190])
        .ok_or_else(|| ArchiveError::Corrupt("the disc has no root folder".to_string()))?;
    Ok((root.extent, root.len))
}

/// Walks the tree breadth first, adding every entry.
pub(super) fn walk(
    window: &mut ReadWindow<'_>,
    primary: &[u8],
    joliet: Option<&[u8]>,
    walk: &mut Walk,
) -> Result<(), ArchiveError> {
    let block = u16::from_le_bytes([primary[128], primary[129]]);
    if u64::from(block) != SECTOR {
        return Err(ArchiveError::Unsupported(format!("a disc with {block}-byte blocks")));
    }
    let (mut root, mut root_len) = root_of(primary)?;
    let susp = susp_skip(window, root, root_len)?;
    // Some writers (macOS's `hdiutil` among them) announce Rock Ridge for modes alone
    // and keep the real names in the Joliet tree, so names decide, not the announcement.
    let rock_ridge_names = match susp {
        Some(skip) => joliet.is_none() || has_rock_ridge_names(window, root, root_len, skip)?,
        None => false,
    };
    let names = match (susp, joliet) {
        (Some(skip), _) if rock_ridge_names => Names::RockRidge(skip),
        (_, Some(descriptor)) => {
            (root, root_len) = root_of(descriptor)?;
            Names::Joliet
        }
        _ => Names::Plain,
    };

    // Plain names carry no encoding: they're decided per folder, from its names.
    let mut queue: VecDeque<(u64, u64, String)> = VecDeque::from([(root, root_len, String::new())]);
    let mut walked: HashSet<u64> = HashSet::from([root]);
    while let Some((extent, len, parent)) = queue.pop_front() {
        walk.budget.directory(len)?;
        let data = exactly(window, extent.saturating_mul(SECTOR), len)?.to_vec();
        // A file's records after its first one, while `FLAG_MORE_EXTENTS` holds.
        let mut pending: Vec<Extent> = Vec::new();
        for chunk in data.chunks(SECTOR as usize) {
            let mut at = 0;
            // Records don't cross sectors; a zero length pads to the next one.
            while at < chunk.len() && chunk[at] != 0 {
                let Some((entry, used)) = record(&chunk[at..]) else {
                    return Err(ArchiveError::Corrupt(
                        "a folder record on the disc is damaged".to_string(),
                    ));
                };
                at += used;
                if matches!(entry.identifier, [0] | [1]) || entry.flags & FLAG_ASSOCIATED != 0 {
                    continue;
                }
                pending.push(Extent {
                    offset: Some(entry.extent.saturating_mul(SECTOR)),
                    len: entry.len,
                });
                if pending.len() > MAX_EXTENTS {
                    return Err(ArchiveError::TooLarge(
                        "a file on the disc is too fragmented".to_string(),
                    ));
                }
                if entry.flags & FLAG_MORE_EXTENTS != 0 {
                    continue;
                }
                let extents = std::mem::take(&mut pending);

                let extra = match names {
                    Names::RockRidge(skip) => rock_ridge(window, entry.system_use, skip)?,
                    Names::Plain | Names::Joliet => RockRidge::default(),
                };
                if extra.relocated {
                    continue;
                }
                let name = match names {
                    Names::Joliet => without_version(ucs2(entry.identifier), false),
                    Names::RockRidge(_) if !extra.name.is_empty() => decode(&extra.name),
                    Names::RockRidge(_) | Names::Plain => without_version(decode(entry.identifier), true),
                };
                let path = join(&parent, &name);

                // A moved directory: its real extent is `CL`'s, its length in its
                // own first record.
                let moved = match extra.child {
                    Some(child) => {
                        let first = exactly(window, child.saturating_mul(SECTOR), SECTOR)?;
                        let (dot, _) = record(first)
                            .ok_or_else(|| ArchiveError::Corrupt("a moved folder is damaged".to_string()))?;
                        Some((child, dot.len))
                    }
                    None => None,
                };
                let directory =
                    moved.or_else(|| (entry.flags & FLAG_DIRECTORY != 0).then_some((entry.extent, entry.len)));
                if let Some((extent, len)) = directory
                    && walked.insert(extent)
                {
                    queue.push_back((extent, len, path.clone()));
                }

                let is_dir = directory.is_some();
                let link = (extra.is_link && !is_dir).then(|| LinkTarget::of_bytes(&extra.link));
                walk.budget.extents(extents.len())?;
                let size = extents.iter().fold(0u64, |sum, extent| sum.saturating_add(extent.len));
                walk.add(Found {
                    path,
                    is_dir,
                    size: if link.is_some() { 0 } else { size },
                    modified: record_time(entry.time),
                    mode: extra.mode,
                    extents: if is_dir || link.is_some() { Vec::new() } else { extents },
                    link,
                })?;
            }
        }
    }
    Ok(())
}

/// A name's bytes as text: UTF-8 where it is, else the reading the name itself allows.
fn decode(bytes: &[u8]) -> String {
    ByteEncoding::shared_by(std::iter::once(bytes))
        .unwrap_or(ByteEncoding::Windows1252)
        .decode(bytes)
}
