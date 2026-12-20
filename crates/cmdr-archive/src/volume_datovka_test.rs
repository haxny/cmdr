//! A Datovka message database browsed through `ArchiveVolume`: one folder per
//! message, each entry readable, nothing writable, from a local parent and from a
//! parent that is not a local disk (the NAS case: read through `read_range`).

use std::sync::Arc;

use super::*;
use crate::testing::at;
use cmdr_datovka_db::test_fixtures::{FakeMessage, Version, build_db};
use cmdr_fs::app_path;
use cmdr_fs::testing::AppTestDir;
use cmdr_fs::volume::InMemoryVolume;

const FOLDER: &str = "1001 - Test Sender - Test subject 1001 (2026-01-02)";

fn db_file() -> (AppTestDir, AppPathBuf, Vec<u8>) {
    let dir = AppTestDir::new("archive-datovka");
    let native = dir.native().join("test_user_2026___0.db");
    build_db(
        &native,
        Version::New,
        &[FakeMessage::simple(1001), FakeMessage::simple(1002)],
    );
    let bytes = std::fs::read(&native).expect("read the fixture back");
    let path = at(dir.app_path(), "test_user_2026___0.db");
    (dir, path, bytes)
}

async fn read_all(volume: &ArchiveVolume, inner: &str) -> Vec<u8> {
    let mut stream = volume.open_read_stream(&at(volume.root(), inner)).await.expect("opens");
    let mut out = Vec::new();
    while let Some(chunk) = stream.next_chunk().await {
        out.extend_from_slice(&chunk.expect("chunk"));
    }
    out
}

async fn assert_browses(volume: &ArchiveVolume) {
    let root = volume
        .list_directory(&at(volume.root(), ""), None)
        .await
        .expect("lists");
    let names: Vec<(&str, bool)> = root.iter().map(|e| (e.name.as_str(), e.is_directory)).collect();
    assert_eq!(names.len(), 3, "{names:?}");
    assert!(names.contains(&(FOLDER, true)));
    assert!(names.contains(&("00 About this database.txt", false)));
    let inside = volume
        .list_directory(&at(volume.root(), FOLDER), None)
        .await
        .expect("folder lists");
    assert!(inside.iter().any(|e| e.name == "letter.pdf" && e.size == Some(14)));
    assert_eq!(
        read_all(volume, &format!("{FOLDER}/letter.pdf")).await,
        b"fake pdf bytes"
    );
    let meta = volume
        .get_metadata(&at(volume.root(), &format!("{FOLDER}/letter.pdf")))
        .await
        .expect("metadata");
    assert_eq!(meta.size, Some(14));
    assert!(
        volume
            .is_directory(&at(volume.root(), FOLDER))
            .await
            .expect("is_directory")
    );
}

#[tokio::test]
async fn a_database_on_a_local_parent_browses_and_every_entry_reads_back() {
    let (_dir, path, _) = db_file();
    let parent = Arc::new(InMemoryVolume::new("parent").with_local_fs_access());
    let volume = ArchiveVolume::new_at(parent, path, ArchiveFormat::DatovkaDb, VolumeHost::detached());
    assert_browses(&volume).await;
    assert!(!volume.extraction_is_sequential(&at(volume.root(), FOLDER)));
    let err = volume.create_directory(&at(volume.root(), "new")).await.unwrap_err();
    assert!(matches!(err, VolumeError::NotSupported), "{err:?}");
}

#[tokio::test]
async fn a_database_on_a_parent_that_is_not_local_browses_through_a_private_copy() {
    let (_dir, _path, bytes) = db_file();
    let parent = Arc::new(InMemoryVolume::new("nas"));
    let archive_path = app_path!("/nas/test_user_2026___0.db");
    parent
        .create_file(archive_path, &bytes)
        .await
        .expect("load into the parent");
    let volume = ArchiveVolume::new_at(
        Arc::clone(&parent) as Arc<dyn Volume>,
        archive_path.to_owned(),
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
    let dir = AppTestDir::new("archive-datovka-bad");
    std::fs::write(
        dir.native().join("broken___0.db"),
        b"SQLite format 3\0 and then nonsense",
    )
    .expect("write");
    let parent = Arc::new(InMemoryVolume::new("parent").with_local_fs_access());
    let volume = ArchiveVolume::new_at(
        parent,
        at(dir.app_path(), "broken___0.db"),
        ArchiveFormat::DatovkaDb,
        VolumeHost::detached(),
    );
    assert!(volume.list_directory(&at(volume.root(), ""), None).await.is_err());
}
