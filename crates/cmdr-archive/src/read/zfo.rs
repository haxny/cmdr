//! The `.zfo` format (read-only): an ISDS data-box message file, presented as a
//! small flat folder by `cmdr-zfo`.
//!
//! A `.zfo` is one signed container, not a directory of independently stored
//! members, so unlike the other formats there is no per-entry read handle to keep:
//! [`parse`] reads and decodes the whole file once for the tree (names and sizes),
//! and each [`ZfoStore::open_read`] decodes it again to stream ONE entry. That
//! keeps the cached index to metadata (the attachments are never held between
//! reads) at the price of one decode per opened file. The input and attachment
//! sizes are capped by `cmdr_zfo::Limits`, so the decode is bounded.

use std::collections::HashMap;
use std::sync::Arc;

use cmdr_zfo::{Limits, ZfoEntry, ZfoError};

use cmdr_fs::rt::Runtime;

use super::error::ArchiveError;
use super::raw::RawEntry;
use super::reader::{ArchiveEntryReader, CHUNK_SIZE};
use super::source::ArchiveByteSource;

/// Types a `cmdr-zfo` failure for the archive layer. A size or count cap is
/// `TooLarge`; a structure that doesn't parse is `Corrupt`; well-formed XML that
/// isn't an ISDS document is `Unsupported`.
impl From<ZfoError> for ArchiveError {
    fn from(err: ZfoError) -> Self {
        match err {
            ZfoError::InputTooLarge { .. } | ZfoError::TooManyAttachments { .. } => Self::TooLarge(err.to_string()),
            ZfoError::NotSignedData => Self::NotAnArchive,
            ZfoError::UnknownDocument => Self::Unsupported(err.to_string()),
            ZfoError::Truncated
            | ZfoError::Malformed(_)
            | ZfoError::TooDeep
            | ZfoError::NoContent
            | ZfoError::XmlMalformed(_)
            | ZfoError::XmlTooDeep
            | ZfoError::DoctypeNotAllowed
            | ZfoError::MissingMessageId
            | ZfoError::InvalidBase64 => Self::Corrupt(err.to_string()),
        }
    }
}

/// Reads the whole `.zfo` from `source` and turns it into the folder's entries. The
/// size is checked against the cap BEFORE any byte is read or allocated.
fn load(source: &dyn ArchiveByteSource) -> Result<Vec<ZfoEntry>, ArchiveError> {
    let limits = Limits::default();
    let size = source.size();
    if size > limits.max_input_bytes {
        return Err(ZfoError::InputTooLarge {
            size,
            limit: limits.max_input_bytes,
        }
        .into());
    }
    let mut bytes = vec![0u8; size as usize];
    let mut filled = 0usize;
    while filled < bytes.len() {
        match source.read_at(filled as u64, &mut bytes[filled..])? {
            0 => return Err(ArchiveError::Corrupt("data-box file ended early".into())),
            n => filled += n,
        }
    }
    Ok(cmdr_zfo::read_folder(&bytes, &limits)?)
}

/// What the tree needs from the folder's entries: a name and a size, nothing else
/// a `.zfo` records (no times, no modes, never encrypted).
fn raw_entry(entry: &ZfoEntry) -> RawEntry {
    RawEntry {
        name: entry.name.clone(),
        is_dir: false,
        is_symlink: false,
        size: Some(entry.bytes.len() as u64),
        compressed_size: entry.bytes.len() as u64,
        modified: None,
        encrypted: false,
        mode: None,
        xattrs: Vec::new(),
        sidecar_bytes: None,
    }
}

pub(super) fn parse(source: &dyn ArchiveByteSource) -> Result<Vec<(RawEntry, ())>, ArchiveError> {
    Ok(load(source)?.iter().map(|entry| (raw_entry(entry), ())).collect())
}

/// The `.zfo` read side. Holds nothing: see the module docs.
pub(super) struct ZfoStore;

impl ZfoStore {
    pub(super) fn new(_members: HashMap<String, ()>) -> Self {
        Self
    }

    /// Streams the entry `inner` (a sanitized inner path; the folder is flat, so it
    /// is the entry's name) in chunks, decoding the file on the blocking pool.
    pub(super) fn open_read(
        &self,
        inner: &str,
        total: u64,
        source: Arc<dyn ArchiveByteSource>,
        runtime: &Runtime,
    ) -> Result<ArchiveEntryReader, ArchiveError> {
        let target = inner.to_string();
        Ok(ArchiveEntryReader::spawn_with(runtime, Some(total), move |tx| {
            let entries = match load(source.as_ref()) {
                Ok(entries) => entries,
                Err(err) => return tx.send_err(err),
            };
            let Some(entry) = entries.into_iter().find(|entry| entry.name == target) else {
                return tx.send_err(ArchiveError::NotFound(target));
            };
            for chunk in entry.bytes.chunks(CHUNK_SIZE) {
                if !tx.send(chunk.to_vec()) {
                    return; // consumer gone: the cancel path
                }
            }
        }))
    }
}

#[cfg(test)]
#[path = "zfo_test.rs"]
mod tests;
