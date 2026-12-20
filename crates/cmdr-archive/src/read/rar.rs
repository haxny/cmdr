//! The RAR format (read-only, macOS only): RAR 1.5–4 and RAR5, through the
//! system libarchive ([`super::libarchive`]).
//!
//! Shaped like [`super::sevenz`]: [`parse`] walks every header once, skipping
//! entry data (a seek for a non-solid archive, a decode for a solid one), and
//! hands the shared tree builder format-neutral [`RawEntry`]s, so names pass the
//! same `sanitize_entry_name` choke point. Extraction is SEQUENTIAL: a read
//! re-opens the archive and walks to its target ([`RarStore::open_read`]), and a
//! bulk copy decodes the stream once ([`stream_subtree`]).
//!
//! Encryption: libarchive's RAR reader can't decrypt at all, so an encrypted
//! entry lists (when its header is plaintext) and refuses to read with
//! [`ArchiveError::EncryptedUnsupported`] (rejected, never a password prompt); a
//! header-encrypted archive fails the parse with the same signal.
//!
//! Multi-volume sets: a [`VolumeSetSource`](super::volume_set::VolumeSetSource)
//! hands [`LibArchive`] every part, so an entry spanning parts lists and reads
//! whole; a missing later part fails the read `Corrupt` naming the part.

use std::collections::HashMap;
use std::sync::Arc;

use cmdr_fs::rt::Runtime;

use super::error::ArchiveError;
use super::extract::{SubtreeMember, SubtreeTx};
use super::libarchive::{EntryMeta, LibArchive};
use super::name::{SanitizedName, sanitize_entry_name};
use super::raw::{MAX_TREE_NODES, RawEntry};
use super::reader::{ArchiveEntryReader, CHUNK_SIZE, ChunkTx};
use super::source::ArchiveByteSource;

/// The RAR entry store: the set of readable entry paths. A read re-opens the
/// archive over a fresh byte source and walks to the target entry.
pub(super) struct RarStore {
    members: HashMap<String, ()>,
}

impl RarStore {
    pub(super) fn new(members: HashMap<String, ()>) -> Self {
        Self { members }
    }

    /// Opens a streaming reader for the file at `inner`, walking the archive up
    /// to it (O(solid prefix) for a solid archive). `total` is the tree's size,
    /// for progress.
    pub(super) fn open_read(
        &self,
        inner: &str,
        total: u64,
        source: Arc<dyn ArchiveByteSource>,
        runtime: &Runtime,
    ) -> Result<ArchiveEntryReader, ArchiveError> {
        if !self.members.contains_key(inner) {
            return Err(ArchiveError::NotFound(inner.to_string()));
        }
        let target = inner.to_string();
        Ok(ArchiveEntryReader::spawn_with(runtime, total, move |tx| {
            stream_entry(source, &target, &tx);
        }))
    }
}

/// Walks every RAR header into the format-neutral entry list, skipping all entry
/// data. Blocking: call from `spawn_blocking`.
pub(super) fn parse(source: Arc<dyn ArchiveByteSource>) -> Result<Vec<(RawEntry, ())>, ArchiveError> {
    let mut archive = LibArchive::open(source)?;
    let mut out: Vec<(RawEntry, ())> = Vec::new();
    while let Some(meta) = archive.next_entry()? {
        // A seek past the data for a non-solid archive; a solid one decodes it.
        archive.skip_data()?;
        out.push((raw_entry(meta), ()));
        if out.len() > MAX_TREE_NODES {
            return Err(ArchiveError::TooLarge(format!(
                "RAR exceeds the {MAX_TREE_NODES}-entry limit"
            )));
        }
    }
    Ok(out)
}

fn raw_entry(meta: EntryMeta) -> RawEntry {
    let has_data = !meta.is_dir && !meta.is_symlink;
    RawEntry {
        name: meta.path,
        is_dir: meta.is_dir,
        is_symlink: meta.is_symlink,
        size: if has_data { meta.size } else { 0 },
        // libarchive doesn't expose the packed size; like 7z, report the
        // uncompressed one.
        compressed_size: if has_data { meta.size } else { 0 },
        modified: meta.mtime,
        encrypted: meta.encrypted,
        mode: meta.mode,
        xattrs: Vec::new(),
        sidecar_bytes: None,
    }
}

/// Whether `name`'s sanitized inner path equals `target`.
fn entry_matches(name: &str, target: &str) -> bool {
    matches!(sanitize_entry_name(name), SanitizedName::Accepted(p) if p == target)
}

/// Pumps the current entry's data in ≤ [`CHUNK_SIZE`] chunks into `emit`, which
/// returns `false` once the consumer is gone. `Ok(false)` means "stopped early".
fn pump_entry(archive: &mut LibArchive, mut emit: impl FnMut(Vec<u8>) -> bool) -> Result<bool, ArchiveError> {
    let mut buf = vec![0u8; CHUNK_SIZE];
    loop {
        let n = archive.read_data(&mut buf)?;
        if n == 0 {
            return Ok(true);
        }
        if !emit(buf[..n].to_vec()) {
            return Ok(false);
        }
    }
}

/// Walks to the entry named `target` and streams its bytes. Like 7z, the FIRST
/// header with that name is streamed (a duplicate name is rare in a RAR).
fn stream_entry(source: Arc<dyn ArchiveByteSource>, target: &str, tx: &ChunkTx) {
    let mut archive = match LibArchive::open(source) {
        Ok(archive) => archive,
        Err(err) => return tx.send_err(err),
    };
    loop {
        match archive.next_entry() {
            Ok(Some(meta)) if !meta.is_dir && entry_matches(&meta.path, target) => {
                if let Err(err) = pump_entry(&mut archive, |chunk| tx.send(chunk)) {
                    tx.send_err(err);
                }
                return;
            }
            // Not the target: libarchive skips (or, solid, decodes) its data on
            // the next `next_entry`.
            Ok(Some(_)) => {}
            Ok(None) => return tx.send_err(ArchiveError::NotFound(target.to_string())),
            Err(err) => return tx.send_err(err),
        }
    }
}

/// One-pass subtree extract: walk the archive ONCE and stream every file in
/// `wanted` (sanitized inner path → member) in archive order. Stops once every
/// wanted file is delivered.
pub(super) fn stream_subtree(
    source: Arc<dyn ArchiveByteSource>,
    mut wanted: HashMap<String, SubtreeMember>,
    tx: &SubtreeTx,
) {
    if wanted.is_empty() {
        return;
    }
    let mut archive = match LibArchive::open(source) {
        Ok(archive) => archive,
        Err(err) => return tx.send_err(err),
    };
    while !wanted.is_empty() {
        let meta = match archive.next_entry() {
            Ok(Some(meta)) => meta,
            Ok(None) => return,
            Err(err) => return tx.send_err(err),
        };
        if meta.is_dir {
            continue;
        }
        let SanitizedName::Accepted(path) = sanitize_entry_name(&meta.path) else {
            continue;
        };
        let Some(member) = wanted.remove(&path) else {
            continue;
        };
        if !tx.send_member(member) {
            return; // consumer gone
        }
        match pump_entry(&mut archive, |chunk| tx.send_chunk(chunk)) {
            Ok(true) => {}
            Ok(false) => return,
            Err(err) => return tx.send_err(err),
        }
    }
}

#[cfg(test)]
#[path = "rar_test.rs"]
mod tests;

#[cfg(test)]
#[path = "rar_multivolume_test.rs"]
mod multivolume_tests;
