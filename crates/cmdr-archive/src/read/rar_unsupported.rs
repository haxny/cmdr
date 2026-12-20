//! The RAR format off macOS: the reader is the system libarchive, which only
//! macOS ships, so every entry point answers [`ArchiveError::Unsupported`]. Same
//! surface as `rar.rs`, so `index.rs` dispatches without a `cfg` of its own.

use std::collections::HashMap;
use std::sync::Arc;

use cmdr_fs::rt::Runtime;

use super::error::ArchiveError;
use super::extract::{SubtreeMember, SubtreeTx};
use super::raw::RawEntry;
use super::reader::ArchiveEntryReader;
use super::source::ArchiveByteSource;

fn unsupported() -> ArchiveError {
    ArchiveError::Unsupported("RAR is only readable on macOS".into())
}

/// Never built off macOS ([`parse`] always fails); exists so `index.rs` compiles
/// unchanged.
pub(super) struct RarStore;

impl RarStore {
    pub(super) fn new(_members: HashMap<String, ()>) -> Self {
        Self
    }

    pub(super) fn open_read(
        &self,
        _inner: &str,
        _total: u64,
        _source: Arc<dyn ArchiveByteSource>,
        _runtime: &Runtime,
    ) -> Result<ArchiveEntryReader, ArchiveError> {
        Err(unsupported())
    }
}

pub(super) fn parse(_source: Arc<dyn ArchiveByteSource>) -> Result<Vec<(RawEntry, ())>, ArchiveError> {
    Err(unsupported())
}

pub(super) fn stream_subtree(
    _source: Arc<dyn ArchiveByteSource>,
    _wanted: HashMap<String, SubtreeMember>,
    tx: &SubtreeTx,
) {
    tx.send_err(unsupported());
}
