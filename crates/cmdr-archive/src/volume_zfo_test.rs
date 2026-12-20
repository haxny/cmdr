//! A `.zfo` (ISDS data-box message) browsed through `ArchiveVolume`: listed as a
//! flat read-only folder, each file readable, nothing writable.

use std::path::Path;
use std::sync::Arc;

use super::*;
use cmdr_fs::testing::TestDir;
use cmdr_fs::volume::InMemoryVolume;
use cmdr_zfo::test_fixtures::{FakeFile, Lengths, cms_wrapping, message_xml};

fn zfo_volume() -> (TestDir, ArchiveVolume) {
    let xml = message_xml(&[
        FakeFile {
            name: "Žádost o přezkoumání.pdf",
            bytes: b"%PDF fake",
        },
        FakeFile {
            name: "a.txt",
            bytes: b"first",
        },
    ]);
    let dir = TestDir::new("archive-zfo");
    let path = dir.join("DZ_12345678.zfo");
    std::fs::write(&path, cms_wrapping(xml.as_bytes(), Lengths::Indefinite)).expect("write the fixture");
    let parent = Arc::new(InMemoryVolume::new("parent").with_local_fs_access());
    let volume = ArchiveVolume::new(parent, path, ArchiveFormat::Zfo, VolumeHost::detached());
    (dir, volume)
}

async fn read_all(volume: &ArchiveVolume, inner: &str) -> Vec<u8> {
    let mut stream = volume.open_read_stream(Path::new(inner)).await.expect("opens");
    let mut out = Vec::new();
    while let Some(chunk) = stream.next_chunk().await {
        out.extend_from_slice(&chunk.expect("chunk"));
    }
    out
}

#[tokio::test]
async fn a_zfo_lists_as_a_flat_folder_and_every_file_reads_back() {
    let (_dir, volume) = zfo_volume();
    let root = volume.list_directory(Path::new(""), None).await.expect("lists");
    let names: Vec<&str> = root.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "00 Message from Test Sender 1 & Co. - Test annotation (2026-01-02).txt",
            "a.txt",
            "envelope.txt",
            "message.xml",
            "Žádost o přezkoumání.pdf"
        ]
    );
    assert!(root.iter().all(|e| !e.is_directory));
    assert_eq!(read_all(&volume, "a.txt").await, b"first");
    assert_eq!(read_all(&volume, "Žádost o přezkoumání.pdf").await, b"%PDF fake");
    let envelope = String::from_utf8(read_all(&volume, "envelope.txt").await).unwrap();
    assert!(envelope.contains("have not been verified"), "{envelope}");
}

#[tokio::test]
async fn a_zfo_is_read_only_and_random_access() {
    let (_dir, volume) = zfo_volume();
    assert!(!volume.extraction_is_sequential(Path::new("envelope.txt")));
    let err = volume.create_directory(Path::new("new")).await.unwrap_err();
    assert!(matches!(err, VolumeError::NotSupported), "{err:?}");
}

#[tokio::test]
async fn a_damaged_zfo_is_a_typed_volume_error() {
    let dir = TestDir::new("archive-zfo-bad");
    let path = dir.join("broken.zfo");
    std::fs::write(&path, [0x30, 0x84, 0xff, 0xff, 0xff, 0xff]).expect("write");
    let parent = Arc::new(InMemoryVolume::new("parent").with_local_fs_access());
    let volume = ArchiveVolume::new(parent, path, ArchiveFormat::Zfo, VolumeHost::detached());
    assert!(volume.list_directory(Path::new(""), None).await.is_err());
}
