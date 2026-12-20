//! A Datovka message database browsed through `ArchiveVolume`: one folder per
//! message, each entry readable, nothing writable, from a local parent and from a
//! parent that is not a local disk (the NAS case: read through `read_range`).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::*;
use cmdr_datovka_db::test_fixtures::{FakeMessage, Version, build_db};
use cmdr_fs::testing::TestDir;
use cmdr_fs::volume::InMemoryVolume;

const FOLDER: &str = "1001 - Test Sender - Test subject 1001 (2026-01-02)";

fn db_file() -> (TestDir, PathBuf, Vec<u8>) {
    let dir = TestDir::new("archive-datovka");
    let path = dir.join("test_user_2026___0.db");
    build_db(
        &path,
        Version::New,
        &[FakeMessage::simple(1001), FakeMessage::simple(1002)],
    );
    let bytes = std::fs::read(&path).expect("read the fixture back");
    (dir, path, bytes)
}

async fn read_all(volume: &ArchiveVolume, inner: &str) -> Vec<u8> {
    let mut stream = volume.open_read_stream(Path::new(inner)).await.expect("opens");
    let mut out = Vec::new();
    while let Some(chunk) = stream.next_chunk().await {
        out.extend_from_slice(&chunk.expect("chunk"));
    }
    out
}

async fn assert_browses(volume: &ArchiveVolume) {
    let root = volume.list_directory(Path::new(""), None).await.expect("lists");
    let names: Vec<(&str, bool)> = root.iter().map(|e| (e.name.as_str(), e.is_directory)).collect();
    assert_eq!(names.len(), 3, "{names:?}");
    assert!(names.contains(&(FOLDER, true)));
    assert!(names.contains(&("00 About this database.txt", false)));
    let inside = volume
        .list_directory(Path::new(FOLDER), None)
        .await
        .expect("folder lists");
    assert!(inside.iter().any(|e| e.name == "letter.pdf" && e.size == Some(14)));
    assert_eq!(
        read_all(volume, &format!("{FOLDER}/letter.pdf")).await,
        b"fake pdf bytes"
    );
    let meta = volume
        .get_metadata(Path::new(&format!("{FOLDER}/letter.pdf")))
        .await
        .expect("metadata");
    assert_eq!(meta.size, Some(14));
    assert!(volume.is_directory(Path::new(FOLDER)).await.expect("is_directory"));
}

#[tokio::test]
async fn a_database_on_a_local_parent_browses_and_every_entry_reads_back() {
    let (_dir, path, _) = db_file();
    let parent = Arc::new(InMemoryVolume::new("parent").with_local_fs_access());
    let volume = ArchiveVolume::new(parent, path, ArchiveFormat::DatovkaDb, VolumeHost::detached());
    assert_browses(&volume).await;
    assert!(!volume.extraction_is_sequential(Path::new(FOLDER)));
    let err = volume.create_directory(Path::new("new")).await.unwrap_err();
    assert!(matches!(err, VolumeError::NotSupported), "{err:?}");
}

#[tokio::test]
async fn a_database_on_a_parent_that_is_not_local_browses_through_a_private_copy() {
    let (_dir, _path, bytes) = db_file();
    let parent = Arc::new(InMemoryVolume::new("nas"));
    let archive_path = PathBuf::from("/nas/test_user_2026___0.db");
    parent
        .create_file(&archive_path, &bytes)
        .await
        .expect("load into the parent");
    let volume = ArchiveVolume::new(
        Arc::clone(&parent) as Arc<dyn Volume>,
        archive_path,
        ArchiveFormat::DatovkaDb,
        VolumeHost::detached(),
    );
    assert_browses(&volume).await;
    assert!(
        !parent.read_range_log().is_empty(),
        "the bytes came through the parent's read_range"
    );
}

#[tokio::test]
async fn a_damaged_database_is_a_typed_volume_error() {
    let dir = TestDir::new("archive-datovka-bad");
    let path = dir.join("broken___0.db");
    std::fs::write(&path, b"SQLite format 3\0 and then nonsense").expect("write");
    let parent = Arc::new(InMemoryVolume::new("parent").with_local_fs_access());
    let volume = ArchiveVolume::new(parent, path, ArchiveFormat::DatovkaDb, VolumeHost::detached());
    assert!(volume.list_directory(Path::new(""), None).await.is_err());
}
