//! What identifies a file's state on disk, so a writer can tell "the file I read or wrote" from
//! "something else at that path now". The app checks it before each write; the undo store keeps
//! the one each apply left, and a restore leaves a file whose fingerprint moved alone.

use std::path::Path;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

/// A file's size, modification time, and (on unix) inode and status-change time. A rewrite, a
/// replace, and a rename-over each move at least one of size, mtime and inode. The ctime is
/// kept in the record (old records still load) but not compared, see [`Fingerprint::same_file`].
/// Serialized into undo records, so it survives an app restart.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fingerprint {
    size: u64,
    modified: Option<SystemTime>,
    inode: Option<u64>,
    changed: Option<(i64, i64)>,
}

impl Fingerprint {
    /// The file's fingerprint now; `None` when it can't be stat'ed. Follows a symlink, as a
    /// tag write does. Blocking: ❌ not under a lock.
    pub fn of(path: &Path) -> Option<Self> {
        let meta = std::fs::metadata(path).ok()?;
        let (inode, changed) = unix_ids(&meta);
        Some(Self {
            size: meta.len(),
            modified: meta.modified().ok(),
            inode,
            changed,
        })
    }

    /// The file's size in bytes.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// Whether `other` has the same size and modification time: what a move or a remount keeps (the inode may not).
    pub fn same_size_and_time(&self, other: &Self) -> bool {
        self.size == other.size && self.modified == other.modified
    }

    /// The fingerprint of a file on a volume `std::fs` doesn't reach (a share over the app's own
    /// session): its size and modification time as the volume reports them. No inode or status
    /// change time exists there, so the pair is all that can tell a rewrite apart. It never equals
    /// a local file's fingerprint, so the two kinds are never mixed up.
    pub fn remote(size: u64, modified: Option<SystemTime>) -> Self {
        Self {
            size,
            modified,
            inode: None,
            changed: None,
        }
    }

    /// Whether the file at `path` still has `recorded`, a fingerprint taken earlier. No
    /// recorded fingerprint counts as changed. Blocking: ❌ not under a lock.
    pub fn holds(recorded: Option<&Self>, path: &Path) -> bool {
        recorded.is_some_and(|recorded| Self::of(path).is_some_and(|now| now.same_file(recorded)))
    }

    /// Whether `other` describes the same file state: size, modification time and inode all
    /// equal. The status-change time is recorded but not compared: macOS bumps it on any xattr
    /// change (Spotlight, Finder, `com.apple.lastuseddate`, copying), which says nothing about
    /// the file's content, and comparing it refused whole batches of untouched files. A rewrite
    /// that keeps size and mtime and the inode (`touch -r` after an in-place write) is the one
    /// case this no longer catches; the safe overwrite replaces the inode, so the app's own
    /// writes and other tools' atomic saves are still seen.
    pub fn same_file(&self, other: &Self) -> bool {
        self.size == other.size && self.modified == other.modified && self.inode == other.inode
    }
}

/// The inode and the status-change time (seconds, nanoseconds).
#[cfg(unix)]
fn unix_ids(meta: &std::fs::Metadata) -> (Option<u64>, Option<(i64, i64)>) {
    use std::os::unix::fs::MetadataExt;
    (Some(meta.ino()), Some((meta.ctime(), meta.ctime_nsec())))
}

#[cfg(any(target_os = "windows", target_family = "wasm"))]
fn unix_ids(_meta: &std::fs::Metadata) -> (Option<u64>, Option<(i64, i64)>) {
    (None, None)
}
