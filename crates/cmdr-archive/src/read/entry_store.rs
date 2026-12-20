//! The per-format read handles of a parsed archive and the one place that
//! dispatches per format: [`EntryStore::open_read`] opens a streaming reader for an
//! entry, [`EntryStore::spawn_subtree_extract`] the format's one-pass producer.
//! Split out of `index.rs`, which keeps the tree.

use std::collections::HashMap;
use std::sync::Arc;

use cmdr_fs::rt::Runtime;

use super::error::ArchiveError;
use super::extract::{SubtreeExtractReader, SubtreeMember};
use super::reader::ArchiveEntryReader;
use super::source::ArchiveByteSource;

/// The per-format read handles, keyed by sanitized inner path. Each variant
/// knows how to open a streaming reader for one entry; [`Self::open_read`]
/// dispatches. The zip store IS the rc-zip entry map; tar and 7z carry their own
/// location/metadata handles plus the format state their reader needs.
pub(super) enum EntryStore {
    Zip(HashMap<String, super::zip::ZipHandle>),
    Tar(super::tar::TarStore),
    SevenZ(super::sevenz::SevenZStore),
    Rar(super::rar::RarStore),
    Zfo(super::zfo::ZfoStore),
    /// A Datovka message database: the folders under each message are read on demand.
    Datovka(Arc<super::datovka::DatovkaStore>),
}

impl EntryStore {
    /// Opens a streaming reader for the file at the already-normalized `inner`
    /// path. The caller ([`ArchiveIndex::open_read`]) has confirmed it's a file,
    /// not a directory, and passes the tree's `size` so every format reports the
    /// same uncompressed total for progress. `password` decrypts an encrypted zip
    /// entry (ZipCrypto or WinZip AES) or a content-encrypted 7z entry; it's
    /// ignored for a plaintext entry and for tar (never encrypted). Maps a missing
    /// handle to `NotFound`. The decode runs on `runtime`'s blocking pool.
    pub(super) fn open_read(
        &self,
        inner: &str,
        size: u64,
        source: Arc<dyn ArchiveByteSource>,
        password: Option<&str>,
        runtime: &Runtime,
    ) -> Result<ArchiveEntryReader, ArchiveError> {
        match self {
            EntryStore::Zip(files) => {
                let handle = files
                    .get(inner)
                    .ok_or_else(|| ArchiveError::NotFound(inner.to_string()))?;
                super::zip::open_read(handle, source, password.map(str::as_bytes), runtime)
            }
            EntryStore::Tar(store) => store.open_read(inner, size, source, runtime),
            EntryStore::SevenZ(store) => store.open_read(inner, size, source, password, runtime),
            // libarchive can't decrypt RAR: an encrypted entry answers `EncryptedUnsupported`.
            EntryStore::Rar(store) => store.open_read(inner, size, source, runtime),
            EntryStore::Zfo(store) => store.open_read(inner, size, source, runtime),
            // The store holds the database itself; the byte source was only for the open.
            EntryStore::Datovka(store) => store.open_read(inner, size, runtime),
        }
    }

    /// Spawns the one-pass subtree producer for this store's format over
    /// `source`, emitting every file in `wanted` (inner path → the member the
    /// tree describes) in archive order (see [`super::extract`]).
    ///
    /// Only sequential formats have a producer; a random-access store (zip, plain
    /// tar) yields nothing — the copy planner never routes those here (it gates on
    /// [`Volume::extraction_is_sequential`](cmdr_fs::volume::Volume::extraction_is_sequential)),
    /// so an empty stream is the correct defensive fallback. The producer runs on
    /// `runtime`'s blocking pool, detached: it ends when the reader drops.
    pub(super) fn spawn_subtree_extract(
        &self,
        source: Arc<dyn ArchiveByteSource>,
        wanted: HashMap<String, SubtreeMember>,
        password: Option<&str>,
        runtime: &Runtime,
    ) -> SubtreeExtractReader {
        let (reader, sink) = SubtreeExtractReader::channel();
        match self {
            EntryStore::Tar(tar_store) => {
                let codec = tar_store.codec();
                drop(runtime.spawn_blocking(move || super::tar::stream_subtree(source, codec, wanted, &sink)));
            }
            EntryStore::SevenZ(_) => {
                let password = password.map(str::to_owned);
                drop(runtime.spawn_blocking(move || {
                    super::sevenz::stream_subtree(source, wanted, password.as_deref(), &sink);
                }));
            }
            EntryStore::Rar(_) => {
                drop(runtime.spawn_blocking(move || super::rar::stream_subtree(source, wanted, &sink)));
            }
            // Random-access: no one-pass producer. Dropping `sink` closes the
            // channel, so the reader yields no members.
            EntryStore::Zip(_) | EntryStore::Zfo(_) | EntryStore::Datovka(_) => drop(sink),
        }
        reader
    }
}
