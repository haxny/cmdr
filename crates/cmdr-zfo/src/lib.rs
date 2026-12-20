// The lint set this crate is held to lives in the workspace root's
// `[workspace.lints]`, opted into by `Cargo.toml`'s `lints.workspace = true`.
// `unused_crate_dependencies` can't go with them: it's judged per compilation
// unit, so it belongs on the lib alone. `missing_docs` and `unreachable_pub` are
// this crate's own contract, as in every crate whose surface is capped.
#![warn(unused_crate_dependencies)]
#![warn(unreachable_pub)]
#![deny(missing_docs)]

//! Reads a Czech ISDS data-box message file (`.zfo`) into the entries of a
//! read-only folder. Volume-free: bytes in, `(name, bytes)` entries out; the
//! archive backend (`cmdr-archive`) turns them into a browsable tree.
//!
//! A `.zfo` is a CMS (PKCS#7) `SignedData` container, BER encoded, whose embedded
//! content is ISDS XML: a message with attachments, or a delivery receipt. This
//! crate extracts that content and reads the XML. It does NOT verify the
//! signature or the time stamp, and everything it produces says so.
//!
//! Why the shape, the element names it could not verify, and the limits:
//! `DETAILS.md`.

// We dev-depend on ourselves so the `testing` feature is on for dev targets and
// off for the lib (see `Cargo.toml`); that makes `cmdr_zfo` an extern crate of its
// own test target, which `unused_crate_dependencies` reports.
#[cfg(test)]
use cmdr_zfo as _;

mod ber;
mod error;
mod model;
mod names;
mod render;
mod xml;

/// Builders for synthetic `.zfo` bytes, for this crate's tests and the archive
/// backend's.
#[cfg(any(test, feature = "testing"))]
pub mod test_fixtures;

#[cfg(test)]
#[path = "folder_test.rs"]
mod folder_test;

#[cfg(test)]
#[path = "quirks_test.rs"]
mod quirks_test;

#[cfg(test)]
#[path = "summary_test.rs"]
mod summary_test;

pub use error::ZfoError;

use model::{DocKind, FileData};

/// Caps that keep a hostile file from costing unbounded memory.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// The largest `.zfo` file read at all.
    pub max_input_bytes: u64,
    /// The largest single decoded attachment. A bigger one is left out of the
    /// folder, and `envelope.txt` says so.
    pub max_attachment_bytes: u64,
    /// The most decoded attachment bytes in one folder. An attachment that would
    /// pass it is left out, and `envelope.txt` says so.
    pub max_total_bytes: u64,
    /// The most attachments; more is [`ZfoError::TooManyAttachments`].
    pub max_attachments: usize,
    /// The deepest XML nesting followed.
    pub max_xml_depth: usize,
}

impl Default for Limits {
    fn default() -> Self {
        const MIB: u64 = 1024 * 1024;
        Self {
            // ISDS caps a message at 20 MB of attachments, so these leave generous room.
            max_input_bytes: 160 * MIB,
            max_attachment_bytes: 50 * MIB,
            max_total_bytes: 100 * MIB,
            max_attachments: 1_000,
            max_xml_depth: 64,
        }
    }
}

/// One file of the folder a `.zfo` presents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZfoEntry {
    /// A safe, unique, flat file name (never a path).
    pub name: String,
    /// The file's content.
    pub bytes: Vec<u8>,
}

/// Fixed file names this crate generates, which no attachment may take. The
/// summary entry's name depends on the message, so it is reserved separately.
const RESERVED_NAMES: [&str; 4] = ["envelope.txt", "message.xml", "receipt.txt", "receipt.xml"];

/// Safe, unique, flat names for hostile `raw` names (one per input, `None` where
/// the source gave none), none of which collides case-insensitively with
/// `reserved` or each other. The same rules as the attachment names inside a
/// `.zfo`; the Datovka database reader names its message folders with it so a
/// folder name is as safe as an entry name.
pub fn safe_names(raw: &[Option<&str>], reserved: &[&str]) -> Vec<String> {
    names::assign_names(raw, reserved)
}

/// A field's text on one line, hostile characters dropped or replaced (the
/// shared invisible-character list). For callers that render file-controlled
/// text next to this crate's own.
pub fn one_line(text: &str) -> String {
    render::one_line(text)
}

/// The day (`yyyy-mm-dd`) AS WRITTEN at the start of an ISDS time text, when it
/// is plausible (month 01-12, day 01-31); never checked against a calendar.
pub fn plausible_day(time: &str) -> Option<String> {
    render::day_of(&Some(time.to_string()))
}

/// Whether `header` (a file's first bytes) opens like a CMS `SignedData`
/// container, which is what every `.zfo` is. The routing layer's magic check.
pub fn looks_like_zfo(header: &[u8]) -> bool {
    ber::looks_like_cms(header)
}

/// Reads `input` (a whole `.zfo`) into the folder's entries, in order: first a
/// short summary text named after the message (sender, subject, day), then for a
/// message `envelope.txt`, `message.xml`, and each attachment; for a delivery
/// receipt `receipt.txt` and `receipt.xml`. Never panics on hostile input: every
/// failure is a typed [`ZfoError`].
pub fn read_folder(input: &[u8], limits: &Limits) -> Result<Vec<ZfoEntry>, ZfoError> {
    if input.len() as u64 > limits.max_input_bytes {
        return Err(ZfoError::InputTooLarge {
            size: input.len() as u64,
            limit: limits.max_input_bytes,
        });
    }
    let xml = ber::extract_econtent(input)?;
    let doc = xml::parse_document(&xml, limits)?;
    // The summary name comes from the file's own text, so it takes the same road
    // as an attachment name (made safe, unique against the fixed names).
    let summary_raw = render::summary_name(&doc);
    let summary_name = names::assign_names(&[Some(summary_raw.as_str())], &RESERVED_NAMES).remove(0);
    let reserved: Vec<&str> = RESERVED_NAMES.iter().copied().chain([summary_name.as_str()]).collect();
    let raw_names: Vec<Option<&str>> = doc.files.iter().map(|f| f.name.as_deref()).collect();
    let names = names::assign_names(&raw_names, &reserved);
    let mut entries = Vec::with_capacity(3 + doc.files.len());
    let full_record = match doc.kind {
        DocKind::Message => "envelope.txt",
        DocKind::Receipt => "receipt.txt",
    };
    entries.push(ZfoEntry {
        bytes: render::summary_text(&doc, full_record).into_bytes(),
        name: summary_name,
    });
    match doc.kind {
        DocKind::Message => {
            entries.push(ZfoEntry {
                name: "envelope.txt".to_string(),
                bytes: render::envelope_text(&doc, &names).into_bytes(),
            });
            entries.push(ZfoEntry {
                name: "message.xml".to_string(),
                bytes: xml,
            });
        }
        DocKind::Receipt => {
            entries.push(ZfoEntry {
                name: "receipt.txt".to_string(),
                bytes: render::receipt_text(&doc).into_bytes(),
            });
            entries.push(ZfoEntry {
                name: "receipt.xml".to_string(),
                bytes: xml,
            });
        }
    }
    for (file, name) in doc.files.into_iter().zip(names) {
        if let FileData::Bytes(bytes) = file.data {
            entries.push(ZfoEntry { name, bytes });
        }
    }
    Ok(entries)
}
