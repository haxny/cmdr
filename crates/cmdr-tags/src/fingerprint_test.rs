//! A fingerprint holds through a status-change-time bump alone (macOS bumps it on any xattr
//! change: Spotlight, Finder, `com.apple.lastuseddate`), and fails on a real change.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::time::{Duration, SystemTime};

use crate::fingerprint::Fingerprint;

fn bump_ctime(path: &Path) {
    let before = Fingerprint::of(path).unwrap();
    let mode = fs::metadata(path).unwrap().permissions().mode();
    // A chmod moves the ctime and nothing else, like an xattr write does (APFS keeps it to the nanosecond).
    fs::set_permissions(path, fs::Permissions::from_mode(mode ^ 0o001)).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    let after = Fingerprint::of(path).unwrap();
    assert_ne!(
        before, after,
        "the ctime must have moved for this test to mean anything"
    );
}

fn file() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.mp3");
    fs::write(&path, b"some bytes").unwrap();
    (dir, path)
}

#[test]
fn a_ctime_only_change_still_holds() {
    let (_dir, path) = file();
    let recorded = Fingerprint::of(&path).unwrap();
    bump_ctime(&path);
    assert!(Fingerprint::holds(Some(&recorded), &path));
}

#[test]
fn a_size_change_is_refused() {
    let (_dir, path) = file();
    let recorded = Fingerprint::of(&path).unwrap();
    let mtime = fs::metadata(&path).unwrap().modified().unwrap();
    fs::write(&path, b"some more bytes").unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    assert!(!Fingerprint::holds(Some(&recorded), &path));
}

#[test]
fn an_mtime_change_is_refused() {
    let (_dir, path) = file();
    let recorded = Fingerprint::of(&path).unwrap();
    let later = SystemTime::now() + Duration::from_secs(120);
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(later)
        .unwrap();
    assert!(!Fingerprint::holds(Some(&recorded), &path));
}

#[test]
fn an_inode_change_is_refused() {
    let (dir, path) = file();
    let recorded = Fingerprint::of(&path).unwrap();
    let mtime = fs::metadata(&path).unwrap().modified().unwrap();
    // Same size and mtime, different file at the path (a rename-over).
    let other = dir.path().join("b.mp3");
    fs::write(&other, b"other byte").unwrap();
    fs::File::options()
        .write(true)
        .open(&other)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    fs::rename(&other, &path).unwrap();
    assert!(!Fingerprint::holds(Some(&recorded), &path));
}

#[test]
fn no_recorded_fingerprint_counts_as_changed() {
    let (_dir, path) = file();
    assert!(!Fingerprint::holds(None, &path));
}

/// A record written before this change (ctime in the record, compared then): a hard-coded literal, so a
/// later rename of a field fails here and not silently in a user's undo store.
#[test]
fn a_legacy_serialized_fingerprint_loads_and_holds_after_a_ctime_bump() {
    let (_dir, path) = file();
    let now = Fingerprint::of(&path).unwrap();
    let meta = fs::metadata(&path).unwrap();
    let modified = meta.modified().unwrap().duration_since(SystemTime::UNIX_EPOCH).unwrap();
    let legacy = format!(
        r#"{{"size":{},"modified":{{"secs_since_epoch":{},"nanos_since_epoch":{}}},"inode":{},"changed":[1700000000,5]}}"#,
        meta.len(),
        modified.as_secs(),
        modified.subsec_nanos(),
        std::os::unix::fs::MetadataExt::ino(&meta),
    );
    let recorded: Fingerprint = serde_json::from_str(&legacy).expect("legacy record loads");
    assert!(recorded.same_file(&now));
    bump_ctime(&path);
    assert!(Fingerprint::holds(Some(&recorded), &path));
}

#[test]
fn remote_and_local_fingerprints_never_match() {
    let (_dir, path) = file();
    let local = Fingerprint::of(&path).unwrap();
    let meta = fs::metadata(&path).unwrap();
    let remote = Fingerprint::remote(meta.len(), meta.modified().ok());
    assert!(!local.same_file(&remote));
    assert!(remote.same_file(&Fingerprint::remote(meta.len(), meta.modified().ok())));
}
