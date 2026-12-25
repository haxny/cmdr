//! Whether a path lives on a LOCAL file system, and a private file to copy into.
//! SQLite must never be opened on a network share (its locking over SMB and NFS
//! corrupts databases), so the Datovka database reader asks this before it hands
//! SQLite a path; a file on anything else is copied to a private local temp file
//! and read from there.
//!
//! Positive test, not a deny list: only a file system the OS itself calls local
//! passes, so an unknown FUSE mount, WebDAV, or a future network type fails safe
//! (copied). Any doubt answers `false`.

mod platform;

use std::path::Path;
use std::time::{Duration, SystemTime};

pub(crate) use platform::{create_private_file, is_local_filesystem, is_owned_by_current_user};

/// Deletes the leftovers of crashed runs in `dir`: regular files (never a symlink, never
/// a directory) named `<prefix>...<suffix>`, owned by this user, last modified more than
/// `min_age` ago. Looks at no more than `max_entries` directory entries, so a temp dir with
/// a million files costs a bounded scan. Returns how many were removed; every failure
/// (an unreadable entry, a file that vanished) just skips that entry.
pub(crate) fn sweep_stale_files(
    dir: &Path,
    prefix: &str,
    suffix: &str,
    min_age: Duration,
    max_entries: usize,
) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    let now = SystemTime::now();
    let mut removed = 0;
    for entry in entries.take(max_entries).flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if !(name.starts_with(prefix) && name.ends_with(suffix)) {
            continue;
        }
        // `symlink_metadata` does not follow a link, so a planted symlink is never deleted through.
        let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
            continue;
        };
        let old = meta
            .modified()
            .ok()
            .and_then(|m| now.duration_since(m).ok())
            .is_some_and(|age| age > min_age);
        if meta.file_type().is_file()
            && is_owned_by_current_user(&meta)
            && old
            && std::fs::remove_file(entry.path()).is_ok()
        {
            removed += 1;
        }
    }
    removed
}

/// Removes a temporary copy this crate made in the system temp dir.
pub(crate) fn remove_file(path: &Path) -> std::io::Result<()> {
    std::fs::remove_file(path)
}

/// The size and times of a database file opened in place on this disk.
pub(crate) fn metadata(path: &Path) -> std::io::Result<std::fs::Metadata> {
    std::fs::metadata(path)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{is_local_filesystem, sweep_stale_files};

    #[test]
    fn a_temp_dir_is_local_and_a_missing_path_is_not() {
        let dir = tempfile::tempdir().expect("temp dir");
        let file = dir.path().join("f.db");
        std::fs::write(&file, b"x").expect("write");
        // The temp dir of a developer machine or CI runner is a local disk.
        assert!(is_local_filesystem(&file));
        assert!(!is_local_filesystem(&dir.path().join("missing")));
    }

    fn age(path: &std::path::Path, days: u64) {
        let when = std::time::SystemTime::now() - Duration::from_secs(days * 86_400);
        std::fs::OpenOptions::new()
            .write(true)
            .open(path)
            .and_then(|file| file.set_modified(when))
            .expect("set mtime");
    }

    #[test]
    fn the_sweep_removes_only_our_old_regular_files() {
        let dir = tempfile::tempdir().expect("temp dir");
        let p = |n: &str| dir.path().join(n);
        for name in [
            "cmdr-datovka-old.db",
            "cmdr-datovka-fresh.db",
            "other-old.db",
            "cmdr-datovka-old.txt",
        ] {
            std::fs::write(p(name), b"x").expect("write");
        }
        for name in ["cmdr-datovka-old.db", "other-old.db", "cmdr-datovka-old.txt"] {
            age(&p(name), 3);
        }
        // A symlink and a directory with our prefix, both old, and a precious target.
        std::fs::write(p("precious"), b"keep").expect("write");
        age(&p("precious"), 3);
        std::os::unix::fs::symlink(p("precious"), p("cmdr-datovka-link.db")).expect("symlink");
        std::fs::create_dir(p("cmdr-datovka-dir.db")).expect("dir");

        let removed = sweep_stale_files(dir.path(), "cmdr-datovka-", ".db", Duration::from_secs(86_400), 1_000);
        assert_eq!(removed, 1);
        assert!(!p("cmdr-datovka-old.db").exists());
        for kept in [
            "cmdr-datovka-fresh.db",
            "other-old.db",
            "cmdr-datovka-old.txt",
            "precious",
        ] {
            assert!(p(kept).exists(), "{kept}");
        }
        assert!(
            p("cmdr-datovka-link.db").symlink_metadata().is_ok(),
            "a symlink is left alone"
        );
        assert!(p("cmdr-datovka-dir.db").is_dir());
    }

    #[test]
    fn the_sweep_looks_at_a_bounded_number_of_entries() {
        let dir = tempfile::tempdir().expect("temp dir");
        for i in 0..10 {
            let path = dir.path().join(format!("cmdr-datovka-{i}.db"));
            std::fs::write(&path, b"x").expect("write");
            age(&path, 3);
        }
        let removed = sweep_stale_files(dir.path(), "cmdr-datovka-", ".db", Duration::from_secs(86_400), 4);
        assert!(removed <= 4, "{removed}");
    }
}
