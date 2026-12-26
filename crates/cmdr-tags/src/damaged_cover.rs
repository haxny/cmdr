//! An MP4 `covr` picture whose `data` box has a broken type indicator, and what a write or a
//! repair may do about it.
//!
//! lofty reads the type indicator as one byte (the type set, always 0 for the well-known types)
//! plus three. A file whose first byte is something else (seen in the wild: `ff fd 00 0d`, a
//! mangled `00 00 00 0d`) parses fine leniently, where the picture is skipped, but a strict parse
//! refuses it. The writer parses strictly on purpose, so such a file can't be written, unless
//! the damage is exactly that and nothing else: this module finds it by walking the boxes itself
//! (`moov.udta.meta.ilst.<item>.data`, reading headers and a few bytes, never a picture), and
//! checks that the lenient parse lost only those pictures.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use lofty::mp4::{AtomIdent, Ilst};

use crate::format::AudioFormat;
use crate::model::{Cover, TagError};
use crate::read::{format_of_path, parse_options, read_both_from, read_ilst};
use crate::save::save_safely;

const COVR: [u8; 4] = *b"covr";
/// The type indicator of a JPEG and of a PNG (the well-known type set).
const JPEG: [u8; 4] = [0, 0, 0, 13];
const PNG: [u8; 4] = [0, 0, 0, 14];
/// The biggest hidden picture a repairing write reads into memory.
const MAX_PICTURE: u64 = 64 * 1024 * 1024;
/// Past this a box header is taken for garbage.
const MAX_NAME: u64 = 512;

/// What an item's `data` boxes are, keyed as lofty keys an atom.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    Fourcc([u8; 4]),
    Freeform(String, String),
}

/// One `covr` picture whose type indicator is broken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DamagedPicture {
    /// Where the holding `covr` item's four name bytes start, when the item holds no readable
    /// picture, so a parse may step over all of it.
    item_name_at: Option<u64>,
    /// Where the four indicator bytes start in the file.
    indicator_at: u64,
    /// Where the picture's `data` box ends: the picture runs from `indicator_at + 8` to here.
    end: u64,
    /// The type indicator it should have, from the picture's first bytes; `None` when they are
    /// neither a JPEG's nor a PNG's.
    fix: Option<[u8; 4]>,
    /// The picture's first bytes (up to eight), for the log and for the sniff.
    pub(crate) head: Vec<u8>,
}

/// What the walk found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CoverDamage {
    pub(crate) pictures: Vec<DamagedPicture>,
    /// Some other item has a `data` box lofty skips (or none it can read): not this module's case.
    other_trouble: bool,
    /// The `data` boxes lofty can read, by item. What the lenient parse must hold.
    readable: BTreeMap<Key, usize>,
}

impl CoverDamage {
    /// Whether every damaged picture is clearly a JPEG or a PNG.
    pub(crate) fn repairable(&self) -> bool {
        self.pictures.iter().all(|p| p.fix.is_some())
    }

    /// The error a write that doesn't touch the cover (or a repair that can't) answers with.
    pub(crate) fn error(&self) -> TagError {
        TagError::DamagedCoverMarker {
            pictures: u32::try_from(self.pictures.len()).unwrap_or(u32::MAX),
            repairable: self.repairable(),
        }
    }

    /// Whether the lenient parse `ilst` holds exactly the readable items, so the pictures with a
    /// broken marker are all it lost.
    pub(crate) fn lenient_lost_only_pictures(&self, ilst: &Ilst) -> bool {
        if self.other_trouble {
            return false;
        }
        let mut held: BTreeMap<Key, usize> = BTreeMap::new();
        for atom in ilst {
            let key = match atom.ident() {
                AtomIdent::Fourcc(fourcc) => Key::Fourcc(*fourcc),
                AtomIdent::Freeform { mean, name } => Key::Freeform(mean.to_string(), name.to_string()),
            };
            *held.entry(key).or_default() += atom.data().count();
        }
        held == self.readable
    }
}

/// The cover a file with exactly one damaged, clearly JPEG or PNG picture and nothing else
/// the lenient parse loses has hidden in it: the picture as it stands in the file, which is what
/// the file shows as its cover once the marker is repaired. `None` for anything else (no damage,
/// several pictures, an unclear one, other damage, or a readable picture beside it).
pub(crate) fn hidden_cover(path: &Path) -> Option<Cover> {
    hidden_cover_within(path, MAX_PICTURE)
}

/// [`hidden_cover`] with a picture of at most `cap` bytes (a bigger one is taken for garbage).
pub(crate) fn hidden_cover_within(path: &Path, cap: u64) -> Option<Cover> {
    let damage = find(path)?;
    let file = lenient_parse(path, &damage)?;
    let readable_picture = file
        .ilst()
        .is_some_and(|ilst| ilst.pictures().is_some_and(|mut p| p.next().is_some()));
    if readable_picture {
        return None;
    }
    let [picture] = damage.pictures.as_slice() else {
        return None;
    };
    let mime = if picture.fix? == JPEG {
        "image/jpeg"
    } else {
        "image/png"
    };
    let len = picture.end.checked_sub(picture.indicator_at + 8)?;
    if len > cap {
        return None;
    }
    let len = usize::try_from(len).ok()?;
    let mut file = File::open(path).ok()?;
    file.seek(SeekFrom::Start(picture.indicator_at + 8)).ok()?;
    let mut data = vec![0u8; len];
    file.read_exact(&mut data).ok()?;
    Some(Cover {
        mime: mime.to_owned(),
        data: data.into(),
    })
}

/// Whether the MP4 at `path` has exactly the damage a repairing write fixes: one `covr` picture
/// with a damaged type marker that is clearly a JPEG or PNG, and no other `data` box lofty would
/// skip, and the lenient parse loses only that picture (the check a write makes). A header walk
/// plus one lenient parse (which reads the file's tags, not the damaged picture); `false` for any
/// other file.
#[must_use]
pub fn has_damaged_cover_marker(path: &Path) -> bool {
    find(path).is_some_and(|damage| {
        !damage.other_trouble
            && damage.pictures.len() == 1
            && damage.repairable()
            && damage.pictures[0].end - damage.pictures[0].indicator_at <= MAX_PICTURE + 8
            && lenient_parse(path, &damage).is_some()
    })
}

/// A box header: where its body starts and ends.
struct Header {
    kind: [u8; 4],
    body: u64,
    end: u64,
}

fn header(file: &mut (impl Read + Seek), limit: u64) -> Option<Header> {
    let start = file.stream_position().ok()?;
    if start + 8 > limit {
        return None;
    }
    let mut head = [0u8; 8];
    file.read_exact(&mut head).ok()?;
    let size = u64::from(u32::from_be_bytes([head[0], head[1], head[2], head[3]]));
    let kind = [head[4], head[5], head[6], head[7]];
    let (body, size) = match size {
        0 => (start + 8, limit - start),
        1 => {
            let mut big = [0u8; 8];
            file.read_exact(&mut big).ok()?;
            (start + 16, u64::from_be_bytes(big))
        }
        size => (start + 8, size),
    };
    let end = start.checked_add(size)?;
    (end <= limit && end >= body).then_some(Header { kind, body, end })
}

/// Walks the children of the box body at `from..to` for `kind`; the first match's header.
fn child(file: &mut (impl Read + Seek), from: u64, to: u64, kind: &[u8; 4]) -> Option<Header> {
    file.seek(SeekFrom::Start(from)).ok()?;
    while let Some(h) = header(file, to) {
        if h.kind == *kind {
            return Some(h);
        }
        file.seek(SeekFrom::Start(h.end)).ok()?;
    }
    None
}

/// The `ilst` box's body range, or `None` when the file has none this walk can reach.
fn ilst_range(file: &mut (impl Read + Seek)) -> Option<(u64, u64)> {
    let len = file.seek(SeekFrom::End(0)).ok()?;
    let moov = child(file, 0, len, b"moov")?;
    let udta = child(file, moov.body, moov.end, b"udta")?;
    let meta = child(file, udta.body, udta.end, b"meta")?;
    // `meta` is a full box (four version and flag bytes) except in old QuickTime files.
    file.seek(SeekFrom::Start(meta.body)).ok()?;
    let mut probe = [0u8; 8];
    file.read_exact(&mut probe).ok()?;
    let from = if &probe[4..8] == b"hdlr" {
        meta.body
    } else {
        meta.body + 4
    };
    let ilst = child(file, from, meta.end, b"ilst")?;
    Some((ilst.body, ilst.end))
}

/// The picture bytes' kind as a type indicator.
fn sniff(head: &[u8]) -> Option<[u8; 4]> {
    if head.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(JPEG)
    } else if head.starts_with(&[0x89, b'P', b'N', b'G']) {
        Some(PNG)
    } else {
        None
    }
}

fn read_text(file: &mut (impl Read + Seek), h: &Header, skip: u64) -> Option<String> {
    let len = h.end.checked_sub(h.body + skip)?;
    if len > MAX_NAME {
        return None;
    }
    file.seek(SeekFrom::Start(h.body + skip)).ok()?;
    let mut bytes = vec![0u8; usize::try_from(len).ok()?];
    file.read_exact(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// The cover damage in the MP4 at `path`, `None` when there is none or the boxes can't be
/// walked (then the original parse error stands).
pub(crate) fn find(path: &Path) -> Option<CoverDamage> {
    if format_of_path(path).ok()? != AudioFormat::Mp4 {
        return None;
    }
    find_in(&mut File::open(path).ok()?)
}

/// [`find`] over an MP4's bytes; leaves `file` wherever the walk ended.
fn find_in(file: &mut (impl Read + Seek)) -> Option<CoverDamage> {
    let (from, to) = ilst_range(file)?;
    let mut damage = CoverDamage {
        pictures: Vec::new(),
        other_trouble: false,
        readable: BTreeMap::new(),
    };
    file.seek(SeekFrom::Start(from)).ok()?;
    while let Some(item) = header(file, to) {
        scan_item(file, &item, &mut damage)?;
        file.seek(SeekFrom::Start(item.end)).ok()?;
    }
    (!damage.pictures.is_empty()).then_some(damage)
}

fn scan_item(file: &mut (impl Read + Seek), item: &Header, damage: &mut CoverDamage) -> Option<()> {
    let (mut mean, mut name) = (None, None);
    let mut datas = Vec::new();
    file.seek(SeekFrom::Start(item.body)).ok()?;
    while let Some(h) = header(file, item.end) {
        match &h.kind {
            b"mean" => mean = read_text(file, &h, 4),
            b"name" => name = read_text(file, &h, 4),
            b"data" => datas.push(read_data(file, &h)?),
            _ => {}
        }
        file.seek(SeekFrom::Start(h.end)).ok()?;
    }
    let key = if item.kind == *b"----" {
        Key::Freeform(mean?, name?)
    } else {
        Key::Fourcc(item.kind)
    };
    let hideable = !datas.iter().any(|d| matches!(d, Data::Readable));
    for data in datas {
        match data {
            Data::Readable => *damage.readable.entry(key.clone()).or_default() += 1,
            Data::Skipped => damage.other_trouble = true,
            Data::Damaged(mut picture) if item.kind == COVR => {
                picture.item_name_at = hideable.then_some(item.body - 4);
                damage.pictures.push(picture);
            }
            Data::Damaged(_) => damage.other_trouble = true,
        }
    }
    Some(())
}

enum Data {
    Readable,
    /// lofty skips it for a reason this module doesn't handle (too short).
    Skipped,
    Damaged(DamagedPicture),
}

fn read_data(file: &mut (impl Read + Seek), h: &Header) -> Option<Data> {
    // lofty skips a `data` box under 16 bytes in total, so one without a body.
    if h.end - h.body < 8 {
        return Some(Data::Skipped);
    }
    let mut head = [0u8; 8];
    file.read_exact(&mut head).ok()?;
    if head[0] == 0 {
        // An empty one is skipped too.
        return Some(if h.end - h.body == 8 {
            Data::Skipped
        } else {
            Data::Readable
        });
    }
    let mut picture = vec![0u8; usize::try_from((h.end - h.body - 8).min(8)).ok()?];
    file.read_exact(&mut picture).ok()?;
    Some(Data::Damaged(DamagedPicture {
        item_name_at: None,
        indicator_at: h.body,
        end: h.end,
        fix: sniff(&picture),
        head: picture,
    }))
}

/// An MP4's bytes with each damaged picture's item renamed to `free` as it is read, so a parse
/// steps over the whole item. Nothing is written.
///
/// lofty's lenient mode can't be left to skip such a picture: it then loses the item that follows
/// (a comment, say), which a later write would drop from the file.
pub(crate) struct WithoutDamaged<R> {
    inner: R,
    names_at: Vec<u64>,
}

impl<R: Read + Seek> WithoutDamaged<R> {
    /// `inner` from its start, hiding what [`find`] would report. An MP4 with no such damage
    /// (or boxes that can't be walked) reads unchanged.
    pub(crate) fn new(mut inner: R) -> std::io::Result<Self> {
        let damage = find_in(&mut inner);
        inner.seek(SeekFrom::Start(0))?;
        Ok(Self {
            inner,
            names_at: damage.map_or_else(Vec::new, |d| hidden_names(&d)),
        })
    }
}

fn hidden_names(damage: &CoverDamage) -> Vec<u64> {
    damage.pictures.iter().filter_map(|p| p.item_name_at).collect()
}

impl<R: Read + Seek> Read for WithoutDamaged<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let at = self.inner.stream_position()?;
        let read = self.inner.read(buf)?;
        for name_at in &self.names_at {
            for (target, byte) in (*name_at..).zip(b"free") {
                let offset = target.checked_sub(at).and_then(|o| usize::try_from(o).ok());
                if let Some(slot) = offset.filter(|o| *o < read).and_then(|o| buf.get_mut(o)) {
                    *slot = *byte;
                }
            }
        }
        Ok(read)
    }
}

impl<R: Seek> Seek for WithoutDamaged<R> {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.inner.seek(pos)
    }
}

/// Why a write may go past `damage`: a parse without the damaged pictures holds every other item.
/// The writer then works from that parse, and the picture is replaced by the edit's own cover.
///
pub(crate) fn lenient_parse(path: &Path, damage: &CoverDamage) -> Option<lofty::mp4::Mp4File> {
    use lofty::file::AudioFile;
    let mut source = WithoutDamaged {
        inner: File::open(path).ok()?,
        names_at: hidden_names(damage),
    };
    let file = lofty::mp4::Mp4File::read_from(&mut source, parse_options(AudioFormat::Mp4)).ok()?;
    let empty = Ilst::default();
    damage
        .lenient_lost_only_pictures(file.ilst().unwrap_or(&empty))
        .then_some(file)
}

/// Repairs the type indicator of every damaged `covr` picture in the MP4 at `path`: the four
/// bytes become a JPEG's or a PNG's, as the picture's own first bytes say. The picture bytes and
/// every other byte of the file stay as they are. Refused when a picture is neither, or when the
/// damage is anything else. Goes through [`save_safely`], and the result must parse strictly and
/// read back as the file did, with the picture now in the cover.
///
/// # Errors
///
/// [`TagError::DamagedCoverMarker`] with `repairable: false` for a picture that isn't clearly a
/// JPEG or PNG, [`TagError::Parse`] when the file has no such damage.
pub fn repair_cover_marker(path: &Path) -> Result<(), TagError> {
    let nothing = || TagError::Parse("the file has no damaged cover marker".to_owned());
    let damage = find(path).ok_or_else(nothing)?;
    let file = lenient_parse(path, &damage).ok_or_else(nothing)?;
    if !damage.repairable() {
        return Err(damage.error());
    }
    let ilst = file.ilst().cloned().unwrap_or_default();
    let before = read_ilst(&ilst);
    let size = std::fs::metadata(path)?.len();
    log::debug!(
        target: "cmdr_tags::damaged_cover",
        "Repairing an MP4 (size_bytes={size}, cover_markers={})",
        damage.pictures.len()
    );
    save_safely(path, |out| {
        for picture in &damage.pictures {
            let fix = picture.fix.expect("checked repairable");
            out.seek(SeekFrom::Start(picture.indicator_at))?;
            out.write_all(&fix)?;
        }
        out.flush()?;
        if out.metadata()?.len() != size {
            return Err(TagError::Write("the repaired copy changed size".to_owned()));
        }
        out.rewind()?;
        let strict = parse_options(AudioFormat::Mp4).parsing_mode(lofty::config::ParsingMode::Strict);
        let (after, _) = read_both_from(out, AudioFormat::Mp4, strict)
            .map_err(|e| TagError::Write(format!("the repaired copy doesn't parse: {e}")))?;
        let cover_is_a_picture = after.cover.as_ref().is_some_and(|c| !c.data.is_empty());
        if after.fields != before.fields || after.extras != before.extras || !cover_is_a_picture {
            return Err(TagError::Write("the repaired copy reads back differently".to_owned()));
        }
        Ok(())
    })
}
