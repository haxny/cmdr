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

pub(crate) use platform::{create_private_file, is_local_filesystem};

#[cfg(test)]
mod tests {
    use super::is_local_filesystem;

    #[test]
    fn a_temp_dir_is_local_and_a_missing_path_is_not() {
        let dir = tempfile::tempdir().expect("temp dir");
        let file = dir.path().join("f.db");
        std::fs::write(&file, b"x").expect("write");
        // The temp dir of a developer machine or CI runner is a local disk.
        assert!(is_local_filesystem(&file));
        assert!(!is_local_filesystem(&dir.path().join("missing")));
    }
}
