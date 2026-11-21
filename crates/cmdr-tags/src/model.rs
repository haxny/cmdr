//! The tag editor's vocabulary: the fields it manages, what a file's tags look
//! like in memory, and how a read or write fails.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

/// A text field the editor manages. The order is the editor's display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum TagField {
    /// Track or book title.
    Title,
    /// Artist; for audiobooks, the author.
    Artist,
    /// Album artist; for audiobooks, the author as well.
    AlbumArtist,
    /// Album; for audiobooks, the book.
    Album,
    /// Performer; for audiobooks, the narrator.
    Performer,
    /// Composer; for audiobooks, the author of the music.
    Composer,
    /// Release date or year.
    Date,
    /// Genre.
    Genre,
    /// Publisher.
    Publisher,
    /// Translator.
    Translator,
    /// Track number, as written (`03` stays padded where the format holds text).
    Track,
    /// The number of tracks, written beside the track (`3/12`, `trkn`'s total, `TRACKTOTAL`)
    /// and only when the track is set.
    TrackTotal,
    /// Disc number.
    Disc,
    /// The number of discs, written beside the disc and only when the disc is set.
    DiscTotal,
    /// Free-form comment.
    Comment,
    /// Longer description.
    Description,
    /// A web address.
    Www,
}

impl TagField {
    /// Every managed field, in display order.
    pub const ALL: [TagField; 17] = [
        TagField::Title,
        TagField::Artist,
        TagField::AlbumArtist,
        TagField::Album,
        TagField::Performer,
        TagField::Composer,
        TagField::Date,
        TagField::Genre,
        TagField::Publisher,
        TagField::Translator,
        TagField::Track,
        TagField::TrackTotal,
        TagField::Disc,
        TagField::DiscTotal,
        TagField::Comment,
        TagField::Description,
        TagField::Www,
    ];

    /// Whether the field may keep diacritics (the user's rule: no diacritics in any written
    /// field but these). Comments and descriptions are prose, and web addresses are not
    /// words. `write_tags` writes every value as given; `tools::strip_diacritics` and the app
    /// apply the rule, skipping these fields.
    pub fn keeps_diacritics(self) -> bool {
        matches!(self, TagField::Comment | TagField::Description | TagField::Www)
    }

    /// Whether the field holds a track or disc number or total, which formats such as MP4
    /// store as an integer.
    pub fn is_number(self) -> bool {
        matches!(
            self,
            TagField::Track | TagField::TrackTotal | TagField::Disc | TagField::DiscTotal
        )
    }

    /// Whether the field holds several values (repeated Vorbis keys, one
    /// freeform data entry each) instead of exactly one.
    pub fn is_multi(self) -> bool {
        matches!(
            self,
            TagField::Artist
                | TagField::AlbumArtist
                | TagField::Performer
                | TagField::Composer
                | TagField::Genre
                | TagField::Translator
                | TagField::Www
        )
    }
}

/// A front cover: its MIME type and the encoded image bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
pub struct Cover {
    /// MIME type, like `image/jpeg`.
    pub mime: String,
    /// The encoded image. Shared: a clone of the cover (the on-disk and the edited tags of a file,
    /// every file given the same cover) is a pointer copy. Serialized as a byte array.
    #[serde(with = "cover_bytes")]
    #[cfg_attr(feature = "specta", specta(type = Vec<u8>))]
    pub data: Arc<[u8]>,
}

/// `Arc<[u8]>` as a plain byte array, the wire shape the cover always had.
mod cover_bytes {
    use std::sync::Arc;

    use serde::{Deserialize, Deserializer, Serializer};

    pub(super) fn serialize<S: Serializer>(data: &Arc<[u8]>, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq(data.iter())
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Arc<[u8]>, D::Error> {
        Vec::<u8>::deserialize(deserializer).map(Arc::from)
    }
}

/// One file's tags as the editor sees them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileTags {
    /// Managed fields. An absent key is an empty field; a value list is never
    /// empty and never holds an empty string.
    pub fields: BTreeMap<TagField, Vec<String>>,
    /// The front cover, if any.
    pub cover: Option<Cover>,
    /// Text items the editor doesn't manage, by format-native key. A write keeps the
    /// file's own values for a key both have, removes a key missing here, and adds a key
    /// the file lacks (how an undo brings one back).
    pub extras: BTreeMap<String, Vec<String>>,
}

/// What kind of content a batch of files is, which decides how fields map
/// (audiobooks drop ID3's `TPE3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum ContentKind {
    /// Spoken-word books.
    Audiobook,
    /// Music.
    Music,
}

/// What a write as a [`ContentKind`] removes that [`FileTags`] doesn't show, named so the app
/// can list it before writing ([`crate::removed_by_kind`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(rename_all = "camelCase")]
pub enum KindRemoval {
    /// An MP3's conductor (`TPE3`), which an audiobook write removes.
    Conductor,
}

/// Why a tag read or write didn't happen. Serialized as `{"type": "<variant>", "data": ...}`
/// (camelCase variant names), an `Io` kind as its `std::io::ErrorKind` name (`"NotFound"`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "specta", derive(specta::Type))]
#[serde(tag = "type", content = "data", rename_all = "camelCase")]
pub enum TagError {
    /// The file's format isn't one the editor handles.
    NotSupported,
    /// A filesystem failure, with its kind and the OS message.
    Io(
        #[serde(with = "io_kind")]
        #[cfg_attr(feature = "specta", specta(type = String))]
        std::io::ErrorKind,
        String,
    ),
    /// The file's tags couldn't be parsed.
    Parse(String),
    /// The tags couldn't be written.
    Write(String),
    /// The Date to write (this value) isn't a date the format can hold: not a date at all, or
    /// out of range (month 20). The user corrects it in the Date row. Nothing was written.
    BadDate(String),
    /// The write would lose these items (sorted IDs such as `TSOP`, `TXXX:Comment`, `COMM:ces`,
    /// `TITLE#2`): values the reader doesn't show that differ from what it shows (a second value
    /// of a single-value field, a legacy or duplicate frame), or on MP3 frames ID3v2.3 has no
    /// place for. Nothing was written; `WriteOptions::allow_frame_loss` writes anyway.
    WouldDrop(Vec<String>),
    /// `FileTags::extras` asks for an extra (this key) that the file lacks and the write
    /// can't add: an empty key, no values, or a key the format's reader would take for a
    /// managed field. Nothing was written.
    UnwritableExtra(String),
    /// An MP4's cover picture has a broken type marker (its `covr` `data` box), so a safe write
    /// refuses the file, and this write doesn't set or remove the cover, which would replace the
    /// picture. `repairable`: every such picture is clearly a JPEG or PNG, so
    /// [`crate::repair_cover_marker`] can fix the marker. Nothing was written.
    #[serde(rename_all = "camelCase")]
    DamagedCoverMarker {
        /// How many pictures have the broken marker.
        pictures: u32,
        /// Whether a repair can fix them all.
        repairable: bool,
    },
    /// The cover to write is of a type the file's format can't hold (an MP4's `covr` takes JPEG, PNG, BMP and GIF
    /// only, so `image/webp` lands here). Nothing was written. The editor converts WebP itself, so this is the
    /// writer's safety net.
    #[serde(rename_all = "camelCase")]
    UnsupportedCoverType {
        /// The cover's MIME type, such as `image/webp`.
        mime: String,
    },
}

impl fmt::Display for TagError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TagError::NotSupported => write!(f, "format not supported"),
            TagError::Io(kind, msg) => write!(f, "I/O error ({kind}): {msg}"),
            TagError::Parse(msg) => write!(f, "couldn't parse tags: {msg}"),
            TagError::Write(msg) => write!(f, "couldn't write tags: {msg}"),
            TagError::BadDate(date) => write!(f, "{date:?} isn't a date the tag can hold"),
            TagError::WouldDrop(ids) => write!(f, "the write would drop {}", ids.join(", ")),
            TagError::UnwritableExtra(key) => write!(f, "can't add the extra {key:?}"),
            TagError::UnsupportedCoverType { mime } => write!(f, "couldn't write tags: an MP4 cover can't be {mime}"),
            TagError::DamagedCoverMarker { pictures, repairable } => write!(
                f,
                "{pictures} cover picture(s) have a damaged type marker ({})",
                if *repairable {
                    "repairable"
                } else {
                    "not clearly a JPEG or PNG"
                }
            ),
        }
    }
}

impl std::error::Error for TagError {}

impl From<std::io::Error> for TagError {
    fn from(err: std::io::Error) -> Self {
        TagError::Io(err.kind(), err.to_string())
    }
}

/// `std::io::ErrorKind` as its name (`"NotFound"`); a name this build doesn't know reads back
/// as `Other`.
mod io_kind {
    use std::io::ErrorKind;

    use serde::{Deserialize, Deserializer, Serializer};

    /// The kinds that read back as themselves.
    const KINDS: [ErrorKind; 39] = [
        ErrorKind::NotFound,
        ErrorKind::PermissionDenied,
        ErrorKind::ConnectionRefused,
        ErrorKind::ConnectionReset,
        ErrorKind::HostUnreachable,
        ErrorKind::NetworkUnreachable,
        ErrorKind::ConnectionAborted,
        ErrorKind::NotConnected,
        ErrorKind::AddrInUse,
        ErrorKind::AddrNotAvailable,
        ErrorKind::NetworkDown,
        ErrorKind::BrokenPipe,
        ErrorKind::AlreadyExists,
        ErrorKind::WouldBlock,
        ErrorKind::NotADirectory,
        ErrorKind::IsADirectory,
        ErrorKind::DirectoryNotEmpty,
        ErrorKind::ReadOnlyFilesystem,
        ErrorKind::StaleNetworkFileHandle,
        ErrorKind::InvalidInput,
        ErrorKind::InvalidData,
        ErrorKind::TimedOut,
        ErrorKind::WriteZero,
        ErrorKind::StorageFull,
        ErrorKind::NotSeekable,
        ErrorKind::QuotaExceeded,
        ErrorKind::FileTooLarge,
        ErrorKind::ResourceBusy,
        ErrorKind::ExecutableFileBusy,
        ErrorKind::Deadlock,
        ErrorKind::CrossesDevices,
        ErrorKind::TooManyLinks,
        ErrorKind::InvalidFilename,
        ErrorKind::ArgumentListTooLong,
        ErrorKind::Interrupted,
        ErrorKind::Unsupported,
        ErrorKind::UnexpectedEof,
        ErrorKind::OutOfMemory,
        ErrorKind::Other,
    ];

    pub(super) fn serialize<S: Serializer>(kind: &ErrorKind, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&format_args!("{kind:?}"))
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<ErrorKind, D::Error> {
        let name = String::deserialize(deserializer)?;
        Ok(KINDS
            .into_iter()
            .find(|kind| format!("{kind:?}") == name)
            .unwrap_or(ErrorKind::Other))
    }
}
