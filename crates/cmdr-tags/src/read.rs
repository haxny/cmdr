//! Read every managed field, the front cover, and the unmanaged text items from
//! an audio file. One private function per tag container.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek};
use std::path::Path;
use std::sync::Arc;

use lofty::config::ParseOptions;
use lofty::file::AudioFile;
use lofty::flac::FlacFile;
use lofty::id3::v2::{Frame, FrameId, Id3v2Tag};
use lofty::mp4::{AtomData, AtomIdent, Ilst, Mp4File};
use lofty::mpeg::MpegFile;
use lofty::ogg::tag::VorbisComments;
use lofty::ogg::{OggPictureStorage, OpusFile, VorbisFile};
use lofty::picture::{Picture, PictureType};
use lofty::properties::FileProperties;
use serde::{Deserialize, Serialize};

use crate::damaged_cover::WithoutDamaged;
use crate::format::{AudioFormat, format_of};
use crate::model::{ContentKind, Cover, FileTags, KindRemoval, TagError, TagField};
use crate::totals::{add_totals, id3_total_items, ilst_total_items, vorbis_total_items};

/// The separator the editor joins multiple values with where a format stores one string.
pub(crate) const JOIN: &str = "; ";
/// The `mean` of every freeform MP4 atom the editor manages.
pub(crate) const ITUNES_MEAN: &str = "com.apple.iTunes";
/// What a picture without a MIME type is reported as.
pub(crate) const UNKNOWN_MIME: &str = "application/octet-stream";

pub(crate) fn parse_error(e: impl std::fmt::Display) -> TagError {
    TagError::Parse(e.to_string())
}

/// Reads the tags of the audio file at `path`. A file with no tag reads as empty tags.
/// Formats the editor doesn't handle (WAV, ...) are [`TagError::NotSupported`].
pub fn read_tags(path: &Path) -> Result<FileTags, TagError> {
    let format = format_of_path(path)?;
    read_from(&mut File::open(path)?, format, parse_options(format))
}

/// What lofty's audio properties say about a file: how long it plays and how it was encoded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioInfo {
    /// How long it plays.
    pub duration: std::time::Duration,
    /// The audio bitrate, in kilobits a second.
    pub bitrate_kbps: Option<u32>,
    /// Samples a second.
    pub sample_rate_hz: Option<u32>,
    /// One for mono, two for stereo.
    pub channels: Option<u8>,
}

/// The [`AudioInfo`] of the audio file at `path`, or `None` when the file can't be opened or
/// parsed (or isn't a supported format). Lofty errors become `None`; lofty panics are not
/// caught here, so the app wraps the call in `contain_panics`.
pub fn read_audio_info(path: &Path) -> Option<AudioInfo> {
    let format = format_of_path(path).ok()?;
    audio_info(&mut File::open(path).ok()?, format)
}

/// The playing time of the audio file at `path`, as [`read_audio_info`] reads it.
pub fn read_duration(path: &Path) -> Option<std::time::Duration> {
    read_audio_info(path).map(|info| info.duration)
}

fn audio_info<R: Read + Seek>(source: &mut R, format: AudioFormat) -> Option<AudioInfo> {
    let options = ParseOptions::new().read_properties(true).read_tags(false);
    let properties: FileProperties = match format {
        AudioFormat::Mp3 => (*MpegFile::read_from(source, options).ok()?.properties()).into(),
        AudioFormat::Mp4 => Mp4File::read_from(source, options).ok()?.properties().clone().into(),
        AudioFormat::Flac => (*FlacFile::read_from(source, options).ok()?.properties()).into(),
        AudioFormat::OggVorbis => (*VorbisFile::read_from(source, options).ok()?.properties()).into(),
        AudioFormat::Opus => (*OpusFile::read_from(source, options).ok()?.properties()).into(),
    };
    Some(AudioInfo {
        duration: properties.duration(),
        bitrate_kbps: properties.audio_bitrate().filter(|rate| *rate > 0),
        sample_rate_hz: properties.sample_rate().filter(|rate| *rate > 0),
        channels: properties.channels().filter(|count| *count > 0),
    })
}

/// Reads the tags of the audio file called `name` from `source`, a reader over its bytes (a
/// remote file's, fetched on demand), the way [`read_tags`] reads a path. The format comes from
/// `name`'s extension. Seeks around the file, so a reader that fetches blocks lazily reads
/// little of a big one.
pub fn read_tags_from<R: Read + Seek>(source: &mut R, name: &str) -> Result<FileTags, TagError> {
    let format = format_of(name).ok_or(TagError::NotSupported)?;
    read_from(source, format, parse_options(format))
}

/// The [`AudioInfo`] of the audio file called `name` from `source`, as [`read_audio_info`]
/// reads it from a path. Like lofty, it may panic on hostile input.
pub fn read_audio_info_from<R: Read + Seek>(source: &mut R, name: &str) -> Option<AudioInfo> {
    audio_info(source, format_of(name)?)
}

/// Reads the tags of `format` from `source` with `options`.
pub(crate) fn read_from<R: Read + Seek>(
    source: &mut R,
    format: AudioFormat,
    options: ParseOptions,
) -> Result<FileTags, TagError> {
    if format == AudioFormat::Mp4 {
        let mut source = WithoutDamaged::new(source)?;
        return read_both_from(&mut source, format, options).map(|(tags, _)| tags);
    }
    read_both_from(source, format, options).map(|(tags, _)| tags)
}

/// What a file holds beyond [`FileTags`] that a write can change and an undo must put back:
/// on MP3, the conductor (`TPE3`, which an audiobook write removes).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RawTags {
    /// Track and disc totals an undo record may carry here (records whose fields hold no
    /// `TrackTotal` / `DiscTotal`): a restore writes each as the total of an absent field. The
    /// reader never fills them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) track_total: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) disc_total: Option<u32>,
    pub(crate) conductor: Option<String>,
}

/// What writing the audio file at `path` as `kind` removes beyond the fields it shows: an
/// MP3's conductor (`TPE3`) under [`ContentKind::Audiobook`], as `write_tags` does. Parses the
/// file, writes nothing. A music write removes nothing.
pub fn removed_by_kind(path: &Path, kind: ContentKind) -> Result<Vec<KindRemoval>, TagError> {
    match kind {
        ContentKind::Music => Ok(Vec::new()),
        ContentKind::Audiobook => {
            let (_, raw) = read_snapshot(path)?;
            Ok(raw.conductor.map(|_| KindRemoval::Conductor).into_iter().collect())
        }
    }
}

/// Reads the [`RawTags`] of the audio file at `path`, parsing as [`read_tags`] does.
#[cfg(test)]
pub(crate) fn read_raw(path: &Path) -> Result<RawTags, TagError> {
    read_snapshot(path).map(|(_, raw)| raw)
}

/// The [`FileTags`] and [`RawTags`] of the audio file at `path` from one parse, so both
/// describe the same state of the file (the undo store's snapshot).
pub(crate) fn read_snapshot(path: &Path) -> Result<(FileTags, RawTags), TagError> {
    let format = format_of_path(path)?;
    let file = File::open(path)?;
    let (mut tags, raw) = if format == AudioFormat::Mp4 {
        read_both_from(&mut WithoutDamaged::new(file)?, format, parse_options(format))?
    } else {
        read_both_from(&mut { file }, format, parse_options(format))?
    };
    // An MP4 whose only cover has a damaged type marker reads without one; the snapshot keeps the
    // picture so an undo never removes it.
    if format == AudioFormat::Mp4 && tags.cover.is_none() {
        tags.cover = crate::damaged_cover::hidden_cover(path);
    }
    Ok((tags, raw))
}

/// The [`FileTags`] and [`RawTags`] of `format` from `source` with `options`, from one parse.
/// The writer reads the file it just saved through here too, with its own strict options.
pub(crate) fn read_both_from<R: Read + Seek>(
    source: &mut R,
    format: AudioFormat,
    options: ParseOptions,
) -> Result<(FileTags, RawTags), TagError> {
    let empty = VorbisComments::new();
    Ok(match format {
        AudioFormat::Mp3 => {
            let file = MpegFile::read_from(source, options).map_err(parse_error)?;
            file.id3v2().map(|t| (read_id3(t), raw_id3(t))).unwrap_or_default()
        }
        AudioFormat::Mp4 => {
            let file = Mp4File::read_from(source, options).map_err(parse_error)?;
            (file.ilst().map(read_ilst).unwrap_or_default(), RawTags::default())
        }
        AudioFormat::Flac => {
            let file = FlacFile::read_from(source, options).map_err(parse_error)?;
            let comments = file.vorbis_comments().unwrap_or(&empty);
            (read_vorbis(comments, flac_pictures(&file)), RawTags::default())
        }
        AudioFormat::OggVorbis => {
            let file = VorbisFile::read_from(source, options).map_err(parse_error)?;
            let comments = file.vorbis_comments();
            (
                read_vorbis(comments, comments.pictures().iter().map(|(p, _)| p)),
                RawTags::default(),
            )
        }
        AudioFormat::Opus => {
            let file = OpusFile::read_from(source, options).map_err(parse_error)?;
            let comments = file.vorbis_comments();
            (
                read_vorbis(comments, comments.pictures().iter().map(|(p, _)| p)),
                RawTags::default(),
            )
        }
    })
}

pub(crate) fn raw_id3(id3: &Id3v2Tag) -> RawTags {
    let text = |id: &'static str| id3.get_text(&FrameId::Valid(id.into()));
    RawTags {
        conductor: text("TPE3").map(str::trim).filter(|c| !c.is_empty()).map(str::to_owned),
        ..RawTags::default()
    }
}

/// A FLAC's pictures in the order the cover is picked from: the picture blocks, then the
/// pictures in the comments (`METADATA_BLOCK_PICTURE`). The writer merges them in this order.
fn flac_pictures(file: &FlacFile) -> impl Iterator<Item = &Picture> + Clone {
    let in_comments = file.vorbis_comments().map(|c| c.pictures()).unwrap_or_default();
    file.pictures().iter().chain(in_comments).map(|(picture, _)| picture)
}

/// Only tags are wanted; skipping the audio properties also spares a read of the stream.
/// Saving a tag never needs them: lofty's tag writers re-read the container themselves.
/// Vorbis comments without implicit conversions: lofty would otherwise re-parse
/// `TRACKNUMBER=03` as `3` (the padding the writer kept would never show) and split a `3/12`
/// into a `TRACKTOTAL` key of its own; the reader handles `N/T` itself.
pub(crate) fn parse_options(format: AudioFormat) -> ParseOptions {
    let mut options = ParseOptions::new().read_properties(false);
    match format {
        AudioFormat::Flac | AudioFormat::OggVorbis | AudioFormat::Opus => options.implicit_conversions(false),
        AudioFormat::Mp3 | AudioFormat::Mp4 => options,
    }
}

/// The format of `path`, by its file name.
pub(crate) fn format_of_path(path: &Path) -> Result<AudioFormat, TagError> {
    path.file_name()
        .and_then(|name| name.to_str())
        .and_then(format_of)
        .ok_or(TagError::NotSupported)
}

// ── Shared helpers ────────────────────────────────────────────────────────────

/// `values` trimmed, with empties dropped.
fn clean<I, S>(values: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    values
        .into_iter()
        .map(|v| v.as_ref().trim().to_owned())
        .filter(|v| !v.is_empty())
        .collect()
}

/// Splits each value on [`JOIN`], then cleans.
fn split_joined(values: Vec<String>) -> Vec<String> {
    clean(values.iter().flat_map(|v| v.split(JOIN)))
}

/// Splits each value on ID3v2.4's null separator, then cleans.
fn split_nulls(value: &str) -> Vec<String> {
    clean(value.split('\0'))
}

/// A number field's value: only the part before a `/`.
fn number_part(values: Vec<String>) -> Vec<String> {
    clean(values.iter().map(|v| v.split('/').next().unwrap_or_default()))
}

/// `values` as `field` holds them: a number field keeps only the number, a multi-value field
/// splits values joined with [`JOIN`], every value is trimmed, and empties go.
fn field_values(field: TagField, values: Vec<String>) -> Vec<String> {
    match field {
        TagField::Track | TagField::Disc => number_part(values),
        _ if field.is_multi() => split_joined(values),
        _ => clean(values),
    }
}

/// One item of a tag that the reader maps to a managed field, and that a write therefore
/// removes: a frame, an atom, or one Vorbis comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Mapped {
    /// How [`TagError::WouldDrop`] names the item: `TIT2`, `COMM:ces`, `TXXX:Comment`, `©nam`,
    /// a freeform name, or a Vorbis key.
    pub(crate) id: String,
    pub(crate) field: TagField,
    /// Its values as the field holds them ([`field_values`]).
    pub(crate) values: Vec<String>,
    /// Only fills the field when no other item does: the legacy `TXXX:Comment` and
    /// `TXXX:DiscNumber`, and MP4's `©gen` beside the freeform `GENRE`.
    pub(crate) fallback: bool,
}

impl Mapped {
    fn new(id: impl Into<String>, field: TagField, values: Vec<String>) -> Self {
        Self {
            id: id.into(),
            field,
            values: field_values(field, values),
            fallback: false,
        }
    }

    fn fallback(self) -> Self {
        Self { fallback: true, ..self }
    }
}

/// `values` without exact repeats, in first-seen order.
pub(crate) fn unique(values: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for value in values {
        if !out.contains(&value) {
            out.push(value);
        }
    }
    out
}

/// The managed fields `items` show, in order: a multi-value field gathers every item's values,
/// each value once (an alias beside its key, a repeated key); any other field shows only the
/// first value found. A fallback item fills a field only when no other item did.
fn shown_fields(items: &[Mapped]) -> BTreeMap<TagField, Vec<String>> {
    let mut fields: BTreeMap<TagField, Vec<String>> = BTreeMap::new();
    for pass_fallback in [false, true] {
        let filled: Vec<TagField> = fields.keys().copied().collect();
        for item in items
            .iter()
            .filter(|i| i.fallback == pass_fallback && !i.values.is_empty())
        {
            if pass_fallback && filled.contains(&item.field) {
                continue;
            }
            match fields.get_mut(&item.field) {
                Some(values) if item.field.is_multi() => {
                    *values = unique(values.drain(..).chain(item.values.iter().cloned()));
                }
                Some(_) => {}
                None => {
                    let values = if item.field.is_multi() {
                        unique(item.values.iter().cloned())
                    } else {
                        item.values.iter().take(1).cloned().collect()
                    };
                    fields.insert(item.field, values);
                }
            }
        }
    }
    fields
}

/// The items among `items` holding a value that `shown` (what the reader made of them) doesn't
/// show, by [`Mapped::id`]; a repeated id gets `#2`, `#3`, ... from its second occurrence on. A
/// write removes every mapped item and writes only the shown values, so these would be lost.
pub(crate) fn hidden_items(items: &[Mapped], shown: &FileTags) -> Vec<String> {
    let mut seen: BTreeMap<&str, usize> = BTreeMap::new();
    let mut hidden = Vec::new();
    for item in items {
        let n = seen.entry(&item.id).and_modify(|n| *n += 1).or_insert(1);
        let field = shown.fields.get(&item.field);
        if !item.values.iter().all(|v| field.is_some_and(|shown| shown.contains(v))) {
            hidden.push(if *n == 1 {
                item.id.clone()
            } else {
                format!("{}#{n}", item.id)
            });
        }
    }
    hidden
}

/// Adds an unmanaged item, merging repeated keys.
fn put_extra(tags: &mut FileTags, key: String, values: Vec<String>) {
    let values = clean(values);
    if !key.is_empty() && !values.is_empty() {
        tags.extras.entry(key).or_default().extend(values);
    }
}

/// Which of `pictures` is the cover: the first of type `CoverFront`, else the first untyped
/// one (`Other`, which is also every MP4 `covr` picture). A typed picture such as a back
/// cover or a booklet page is never the cover, so removing the cover leaves it alone and
/// setting one beside it adds a front cover. The writer replaces or removes exactly this one.
pub(crate) fn cover_position<'a>(pictures: impl Iterator<Item = &'a Picture>) -> Option<usize> {
    let types: Vec<PictureType> = pictures.map(Picture::pic_type).collect();
    let first = |kind: PictureType| types.iter().position(|t| *t == kind);
    first(PictureType::CoverFront).or_else(|| first(PictureType::Other))
}

/// The cover among `pictures` (see [`cover_position`]).
fn pick_cover<'a>(pictures: impl Iterator<Item = &'a Picture> + Clone) -> Option<Cover> {
    let chosen = pictures.clone().nth(cover_position(pictures)?)?;
    Some(Cover {
        mime: chosen.mime_type().map_or(UNKNOWN_MIME, |m| m.as_str()).to_owned(),
        data: Arc::from(chosen.data()),
    })
}

// ── ID3v2 ─────────────────────────────────────────────────────────────────────

/// What a managed TXXX description maps to; `None` for descriptions that are extras.
pub(crate) fn txxx_field(description: &str) -> Option<TagField> {
    TXXX_FIELDS
        .iter()
        .chain(&TXXX_LEGACY_FIELDS)
        .find(|(name, _)| name.eq_ignore_ascii_case(description))
        .map(|(_, field)| *field)
}

/// The TXXX descriptions the writer writes.
pub(crate) const TXXX_FIELDS: [(&str, TagField); 4] = [
    ("Performer", TagField::Performer),
    ("Translator", TagField::Translator),
    ("Description", TagField::Description),
    ("www", TagField::Www),
];

/// TXXX descriptions only read (COMM and TPOS are written instead) and removed on write.
const TXXX_LEGACY_FIELDS: [(&str, TagField); 2] = [("Comment", TagField::Comment), ("DiscNumber", TagField::Disc)];

/// The field a text frame ID maps to.
pub(crate) fn frame_field(id: &str) -> Option<TagField> {
    Some(match id {
        "TIT2" => TagField::Title,
        "TPE1" => TagField::Artist,
        "TPE2" => TagField::AlbumArtist,
        "TALB" => TagField::Album,
        "TCOM" => TagField::Composer,
        "TDRC" | "TYER" => TagField::Date,
        "TCON" => TagField::Genre,
        "TPUB" => TagField::Publisher,
        "TRCK" => TagField::Track,
        "TPOS" => TagField::Disc,
        _ => return None,
    })
}

/// Every frame of `id3` the reader maps to a managed field. ID3 values are null-separated.
pub(crate) fn id3_items(id3: &Id3v2Tag) -> Vec<Mapped> {
    id3.into_iter()
        .filter_map(|frame| match frame {
            Frame::Text(f) => {
                frame_field(f.id().as_str()).map(|field| Mapped::new(f.id().as_str(), field, split_nulls(&f.value)))
            }
            Frame::Timestamp(f) => frame_field(f.id().as_str())
                .map(|field| Mapped::new(f.id().as_str(), field, split_nulls(&f.timestamp.to_string()))),
            Frame::Comment(f) if f.description.is_empty() => {
                let id = format!("COMM:{}", String::from_utf8_lossy(&f.language));
                Some(Mapped::new(id, TagField::Comment, split_nulls(&f.content)))
            }
            Frame::UserText(f) => txxx_field(&f.description).map(|field| {
                let item = Mapped::new(format!("TXXX:{}", f.description), field, split_nulls(&f.content));
                // The legacy Comment and DiscNumber frames only fill a field COMM / TPOS left empty.
                if TXXX_LEGACY_FIELDS
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case(&f.description))
                {
                    item.fallback()
                } else {
                    item
                }
            }),
            _ => None,
        })
        .collect()
}

pub(crate) fn read_id3(id3: &Id3v2Tag) -> FileTags {
    let mut tags = FileTags {
        fields: shown_fields(&id3_items(id3)),
        ..FileTags::default()
    };
    add_totals(&mut tags.fields, &id3_total_items(id3));
    for frame in id3 {
        if let Frame::UserText(f) = frame
            && txxx_field(&f.description).is_none()
        {
            put_extra(&mut tags, f.description.to_string(), split_nulls(&f.content));
        }
    }
    tags.cover = pick_cover(id3_pictures(id3));
    tags
}

/// Every attached picture of `id3`.
pub(crate) fn id3_pictures(id3: &Id3v2Tag) -> impl Iterator<Item = &Picture> + Clone {
    id3.into_iter().filter_map(|frame| match frame {
        Frame::Picture(f) => Some(f.picture.as_ref()),
        _ => None,
    })
}

// ── MP4 ilst ──────────────────────────────────────────────────────────────────

/// The text of every UTF-8 / UTF-16 data entry of an atom.
fn atom_texts<'a>(data: impl Iterator<Item = &'a AtomData>) -> Vec<String> {
    data.filter_map(|d| match d {
        AtomData::UTF8(s) | AtomData::UTF16(s) => Some(s.clone()),
        _ => None,
    })
    .collect()
}

/// The number in a `trkn` / `disk` atom: bytes 2-3 of its reserved-type data, 0 meaning none.
fn atom_number<'a>(mut data: impl Iterator<Item = &'a AtomData>) -> Vec<String> {
    match data.next() {
        Some(AtomData::Unknown { data, .. }) if data.len() >= 4 => {
            let number = u16::from_be_bytes([data[2], data[3]]);
            if number == 0 {
                Vec::new()
            } else {
                vec![number.to_string()]
            }
        }
        _ => Vec::new(),
    }
}

/// The field a four-character atom maps to.
pub(crate) fn fourcc_field(fourcc: &[u8; 4]) -> Option<TagField> {
    Some(match fourcc {
        b"\xA9alb" => TagField::Album,
        b"\xA9ART" => TagField::Artist,
        b"aART" => TagField::AlbumArtist,
        b"\xA9nam" => TagField::Title,
        b"\xA9day" => TagField::Date,
        b"\xA9cmt" => TagField::Comment,
        b"\xA9wrt" => TagField::Composer,
        b"trkn" => TagField::Track,
        b"disk" => TagField::Disc,
        _ => return None,
    })
}

/// The managed freeform atom names (under the iTunes mean), as the writer writes them.
pub(crate) const FREEFORM_FIELDS: [(&str, TagField); 6] = [
    ("PERFORMER", TagField::Performer),
    ("publisher", TagField::Publisher),
    ("www", TagField::Www),
    ("translator", TagField::Translator),
    ("description", TagField::Description),
    ("GENRE", TagField::Genre),
];

/// The field a freeform atom name (under the iTunes mean) maps to.
pub(crate) fn freeform_field(name: &str) -> Option<TagField> {
    FREEFORM_FIELDS
        .iter()
        .find(|(managed, _)| managed.eq_ignore_ascii_case(name))
        .map(|(_, field)| *field)
}

/// A four-character code as text, each byte one Latin-1 character (`©nam`).
pub(crate) fn fourcc_name(fourcc: &[u8; 4]) -> String {
    fourcc.iter().map(|b| char::from(*b)).collect()
}

/// Every atom of `ilst` the reader maps to a managed field. `©gen` only fills the genre when
/// no freeform `GENRE` does, so values never double.
pub(crate) fn ilst_items(ilst: &Ilst) -> Vec<Mapped> {
    ilst.into_iter()
        .filter_map(|atom| match atom.ident() {
            AtomIdent::Fourcc(fourcc @ [0xA9, b'g', b'e', b'n']) => {
                Some(Mapped::new(fourcc_name(fourcc), TagField::Genre, atom_texts(atom.data())).fallback())
            }
            AtomIdent::Fourcc(fourcc) => fourcc_field(fourcc).map(|field| {
                let values = match field {
                    TagField::Track | TagField::Disc => atom_number(atom.data()),
                    _ => atom_texts(atom.data()),
                };
                Mapped::new(fourcc_name(fourcc), field, values)
            }),
            AtomIdent::Freeform { mean, name } => (mean == ITUNES_MEAN)
                .then(|| freeform_field(name))
                .flatten()
                .map(|field| Mapped::new(name.as_ref(), field, atom_texts(atom.data()))),
        })
        .collect()
}

pub(crate) fn read_ilst(ilst: &Ilst) -> FileTags {
    let mut tags = FileTags {
        fields: shown_fields(&ilst_items(ilst)),
        ..FileTags::default()
    };
    add_totals(&mut tags.fields, &ilst_total_items(ilst));
    for atom in ilst {
        if let AtomIdent::Freeform { mean, name } = atom.ident()
            && !(mean == ITUNES_MEAN && freeform_field(name).is_some())
        {
            put_extra(&mut tags, name.to_string(), atom_texts(atom.data()));
        }
    }
    tags.cover = ilst
        .pictures()
        .and_then(|p| pick_cover(p.collect::<Vec<_>>().into_iter()));
    tags
}

// ── Vorbis comments (FLAC, Ogg Vorbis, Opus) ──────────────────────────────────

/// Every managed Vorbis key, as the writer writes it.
pub(crate) const VORBIS_FIELDS: [(&str, TagField); 15] = [
    ("ALBUM", TagField::Album),
    ("ALBUMARTIST", TagField::AlbumArtist),
    ("ARTIST", TagField::Artist),
    ("TITLE", TagField::Title),
    ("TRACKNUMBER", TagField::Track),
    ("DATE", TagField::Date),
    ("GENRE", TagField::Genre),
    ("PUBLISHER", TagField::Publisher),
    ("PERFORMER", TagField::Performer),
    ("TRANSLATOR", TagField::Translator),
    ("DISCNUMBER", TagField::Disc),
    ("COMMENT", TagField::Comment),
    ("DESCRIPTION", TagField::Description),
    ("WWW", TagField::Www),
    ("COMPOSER", TagField::Composer),
];

/// Keys only read (as their field) and removed on write: `ALBUM ARTIST`, which some taggers
/// write instead of `ALBUMARTIST`.
const VORBIS_ALIASES: [(&str, TagField); 1] = [("ALBUM ARTIST", TagField::AlbumArtist)];

/// Track and disc totals, which the reader shows as [`TagField::TrackTotal`] /
/// [`TagField::DiscTotal`]: the writer writes `TRACKTOTAL` / `DISCTOTAL` beside the number and
/// removes every other spelling. Never an extra.
pub(crate) const VORBIS_TOTALS: [&str; 4] = ["TRACKTOTAL", "TOTALTRACKS", "DISCTOTAL", "TOTALDISCS"];

/// The field a Vorbis key (uppercase) maps to, aliases included.
pub(crate) fn vorbis_field(key: &str) -> Option<TagField> {
    VORBIS_FIELDS
        .iter()
        .chain(&VORBIS_ALIASES)
        .find(|(name, _)| *name == key)
        .map(|(_, field)| *field)
}

/// Every comment the reader maps to a managed field, by its uppercase key.
pub(crate) fn vorbis_items(comments: &VorbisComments) -> Vec<Mapped> {
    comments
        .items()
        .filter_map(|(key, value)| {
            let key = key.to_ascii_uppercase();
            vorbis_field(&key).map(|field| Mapped::new(key, field, vec![value.to_owned()]))
        })
        .collect()
}

pub(crate) fn read_vorbis<'a>(
    comments: &VorbisComments,
    pictures: impl Iterator<Item = &'a Picture> + Clone,
) -> FileTags {
    let mut tags = FileTags {
        fields: shown_fields(&vorbis_items(comments)),
        ..FileTags::default()
    };
    add_totals(&mut tags.fields, &vorbis_total_items(comments));
    for (key, value) in comments.items() {
        let key = key.to_ascii_uppercase();
        if vorbis_field(&key).is_none() && !VORBIS_TOTALS.contains(&key.as_str()) {
            put_extra(&mut tags, key, vec![value.to_owned()]);
        }
    }
    tags.cover = pick_cover(pictures);
    tags
}
