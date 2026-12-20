//! The Datovka database reading arm: the tree it builds from SYNTHETIC databases,
//! lazy per-folder decoding, the local-versus-copy decision, and the typed errors.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use cmdr_datovka_db::test_fixtures::{FakeMessage, Raw, Version, build_db, build_unrelated_db};
use cmdr_fs::rt::Runtime;

use super::*;
use crate::read::{ArchiveFormat, ArchiveIndex, BytesSource, LocalFileSource};

fn db_in(dir: &tempfile::TempDir, messages: &[FakeMessage]) -> PathBuf {
    let path = dir.path().join("test_user_2026___0.db");
    build_db(&path, Version::New, messages);
    path
}

fn local(path: &Path) -> Arc<dyn ArchiveByteSource> {
    Arc::new(LocalFileSource::open(path).expect("opens"))
}

async fn read(index: &ArchiveIndex, path: &str, src: &Arc<dyn ArchiveByteSource>) -> Vec<u8> {
    let mut reader = index
        .open_read(path, Arc::clone(src), None, &Runtime::current())
        .expect("opens");
    let mut out = Vec::new();
    while let Some(chunk) = reader.next_chunk().await {
        out.extend_from_slice(&chunk.expect("chunk"));
    }
    out
}

fn two_messages() -> Vec<FakeMessage> {
    let mut a = FakeMessage::simple(1001);
    a.receipt = true;
    vec![a, FakeMessage::simple(1002)]
}

#[tokio::test]
async fn a_database_lists_the_about_text_and_a_folder_per_message_and_reads_entries_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = db_in(&dir, &two_messages());
    let src = local(&path);
    let index = ArchiveIndex::parse(Arc::clone(&src), ArchiveFormat::DatovkaDb, None).expect("parses");

    let root = index.list("").expect("root lists");
    let names: Vec<(&str, bool)> = root.iter().map(|n| (n.name.as_str(), n.is_dir)).collect();
    assert_eq!(
        names,
        [
            ("1001 - Test Sender - Test subject 1001 (2026-01-02)", true),
            ("1002 - Test Sender - Test subject 1002 (2026-01-02)", true),
            ("00 About this database.txt", false),
        ]
    );
    assert_eq!(
        root[0].modified,
        Some(1_767_345_072),
        "the delivery time shows as the date"
    );

    let folder = "1001 - Test Sender - Test subject 1001 (2026-01-02)";
    let inside = index.list(folder).expect("folder lists");
    let inner: Vec<&str> = inside.iter().map(|n| n.name.as_str()).collect();
    assert!(
        inner.contains(&"envelope.txt") && inner.contains(&"letter.pdf"),
        "{inner:?}"
    );
    assert!(
        inner.contains(&"Delivery receipt - receipt.txt"),
        "the receipt is namespaced: {inner:?}"
    );
    let letter = format!("{folder}/letter.pdf");
    assert_eq!(index.get(&letter).and_then(|n| n.size), Some(14));
    assert!(index.exists(&letter));
    assert_eq!(index.is_directory(&letter), Some(false));
    assert_eq!(index.is_directory(folder), Some(true));
    assert!(!index.exists(&format!("{folder}/nope.txt")));
    assert_eq!(read(&index, &letter, &src).await, b"fake pdf bytes");
    let envelope = String::from_utf8(read(&index, &format!("{folder}/envelope.txt"), &src).await).unwrap();
    assert!(envelope.contains("have not been verified"), "{envelope}");
    let about = String::from_utf8(read(&index, "00 About this database.txt", &src).await).unwrap();
    assert!(about.contains("Messages in the database: 2"), "{about}");
}

#[tokio::test]
async fn opening_a_folder_that_is_not_there_or_a_missing_entry_is_typed() {
    let dir = tempfile::tempdir().unwrap();
    let path = db_in(&dir, &two_messages());
    let src = local(&path);
    let index = ArchiveIndex::parse(Arc::clone(&src), ArchiveFormat::DatovkaDb, None).expect("parses");
    assert!(index.list("no such message").is_none());
    assert!(matches!(
        index.open_read("no such message/x.txt", Arc::clone(&src), None, &Runtime::current()),
        Err(ArchiveError::NotFound(_))
    ));
    assert!(matches!(
        index.open_read(
            "1001 - Test Sender - Test subject 1001 (2026-01-02)",
            Arc::clone(&src),
            None,
            &Runtime::current()
        ),
        Err(ArchiveError::IsADirectory(_))
    ));
}

#[test]
fn listing_the_root_decodes_no_message_and_a_folder_decodes_only_itself() {
    let dir = tempfile::tempdir().unwrap();
    let messages: Vec<FakeMessage> = (1..=2_000).map(FakeMessage::simple).collect();
    let path = db_in(&dir, &messages);
    let src = local(&path);
    let (entries, store) = parse(src.as_ref()).expect("parses");
    assert_eq!(entries.len(), 2_001, "2,000 folders plus the About text");
    assert!(
        store.meta.lock().unwrap().is_empty(),
        "nothing is decoded by the root listing"
    );
    let store = Arc::new(store);
    let one = entries
        .iter()
        .find(|(e, ())| e.name.starts_with("1500 "))
        .unwrap()
        .0
        .name
        .clone();
    assert!(!store.list_folder(&one).is_empty());
    assert_eq!(store.meta.lock().unwrap().len(), 1);
    // Memory stays bounded: only names and sizes of the last few folders are kept.
    for (entry, ()) in entries.iter().take(20) {
        let _ = store.list_folder(&entry.name);
    }
    assert!(store.meta.lock().unwrap().len() <= META_SLOTS);
}

#[test]
fn a_local_database_is_opened_in_place_and_leaves_its_folder_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let path = db_in(&dir, &two_messages());
    let before = std::fs::read(&path).unwrap();
    let names_before: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    let src = local(&path);
    let (_, store) = parse(src.as_ref()).expect("parses");
    assert!(
        store.inner.lock().unwrap().copy.is_none(),
        "a local file is read where it is"
    );
    let folder = store.folders.keys().next().unwrap().clone();
    assert!(!store.list_folder(&folder).is_empty());
    drop(store);
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let names_after: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(
        names_before, names_after,
        "no journal, wal, or shm appears next to the database"
    );
}

#[test]
fn a_database_that_is_not_on_a_local_disk_is_read_from_a_private_copy_that_is_deleted_after() {
    let dir = tempfile::tempdir().unwrap();
    let path = db_in(&dir, &two_messages());
    let bytes = std::fs::read(&path).unwrap();
    // A byte source with no local path models a NAS or any non-local volume layer.
    let src: Arc<dyn ArchiveByteSource> = Arc::new(BytesSource::new(bytes));
    let (entries, store) = parse(src.as_ref()).expect("parses");
    assert_eq!(entries.len(), 3);
    let copy = store
        .inner
        .lock()
        .unwrap()
        .copy
        .as_ref()
        .map(|c| c.path.clone())
        .expect("copied");
    assert!(copy.exists());
    assert_ne!(copy, path, "the copy is not the original");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(std::fs::metadata(&copy).unwrap().permissions().mode() & 0o777, 0o600);
    }
    let folder = store.folders.keys().next().unwrap().clone();
    assert!(!store.list_folder(&folder).is_empty());
    drop(store);
    assert!(!copy.exists(), "the copy goes away with the index");
}

#[test]
fn a_database_over_the_copy_cap_is_refused_with_an_explicit_way_out() {
    struct Big;
    impl ArchiveByteSource for Big {
        fn size(&self) -> u64 {
            MAX_COPY_BYTES + 1
        }
        fn read_at(&self, _: u64, _: &mut [u8]) -> std::io::Result<usize> {
            panic!("a database over the cap must be refused before any byte is read");
        }
    }
    let err = parse(&Big).err().expect("refused");
    let ArchiveError::TooLarge(why) = err else {
        panic!("{err:?}")
    };
    assert!(why.contains("not on this computer's own disk"), "{why}");
    assert!(why.contains("Copy the file to a local folder"), "{why}");
}

/// A host whose copies go to a directory only this test uses, so a count of its files is exact.
fn host_in(dir: &Path) -> Host {
    Host {
        temp_dir: dir.to_path_buf(),
        is_local: crate::host_fs::is_local_filesystem,
    }
}

fn not_local(_: &Path) -> bool {
    false
}

fn files_in(dir: &Path) -> usize {
    std::fs::read_dir(dir).unwrap().count()
}

#[test]
fn a_failing_copy_leaves_no_temp_file_behind() {
    struct Dying(std::sync::atomic::AtomicBool);
    impl ArchiveByteSource for Dying {
        fn size(&self) -> u64 {
            4096
        }
        fn read_at(&self, offset: u64, buf: &mut [u8]) -> std::io::Result<usize> {
            if offset == 0 && !self.0.swap(true, std::sync::atomic::Ordering::SeqCst) {
                buf[..1024].fill(1);
                return Ok(1024);
            }
            Err(std::io::Error::other("share went away"))
        }
    }
    let copies = tempfile::tempdir().unwrap();
    assert!(parse_with(&Dying(false.into()), &host_in(copies.path())).is_err());
    assert_eq!(files_in(copies.path()), 0, "the half-written copy is deleted");
}

#[test]
fn a_database_that_fails_to_open_after_the_copy_leaves_nothing_behind_either() {
    let copies = tempfile::tempdir().unwrap();
    let src: Arc<dyn ArchiveByteSource> = Arc::new(BytesSource::new(b"SQLite format 3\0 then nonsense".to_vec()));
    assert!(parse_with(src.as_ref(), &host_in(copies.path())).is_err());
    assert_eq!(files_in(copies.path()), 0);
}

#[test]
fn a_file_with_a_path_that_is_not_on_a_local_disk_is_copied_and_the_original_is_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let path = db_in(&dir, &two_messages());
    let before = std::fs::read(&path).unwrap();
    let names_before: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    let copies = tempfile::tempdir().unwrap();
    let host = Host {
        temp_dir: copies.path().to_path_buf(),
        is_local: not_local,
    };
    let src = local(&path);
    assert!(
        src.local_path().is_some(),
        "the source knows its path, yet is told it is not local"
    );
    let (_, store) = parse_with(src.as_ref(), &host).expect("parses");
    assert!(
        store.inner.lock().unwrap().copy.is_some(),
        "copied, not opened in place"
    );
    assert_eq!(files_in(copies.path()), 1);
    let folder = store.folders.keys().next().unwrap().clone();
    assert!(!store.list_folder(&folder).is_empty());
    drop(store);
    assert_eq!(files_in(copies.path()), 0);
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let names_after: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names_before, names_after, "SQLite never touched the original's folder");
}

#[test]
fn a_journal_beside_the_original_is_refused_before_any_copy_is_made() {
    let dir = tempfile::tempdir().unwrap();
    let path = db_in(&dir, &two_messages());
    let mut wal = path.clone().into_os_string();
    wal.push("-wal");
    std::fs::write(&wal, b"pending").unwrap();
    let copies = tempfile::tempdir().unwrap();
    let host = Host {
        temp_dir: copies.path().to_path_buf(),
        is_local: not_local,
    };
    let err = parse_with(local(&path).as_ref(), &host).err().expect("refused");
    assert!(matches!(err, ArchiveError::Unsupported(_)), "{err:?}");
    assert_eq!(files_in(copies.path()), 0, "nothing was copied");
}

#[test]
fn a_source_without_a_path_is_copied_and_its_about_text_says_it_is_a_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = std::fs::read(db_in(&dir, &two_messages())).unwrap();
    let src: Arc<dyn ArchiveByteSource> = Arc::new(BytesSource::new(bytes));
    let (_, store) = parse(src.as_ref()).expect("parses");
    let about = String::from_utf8(store.root_files.values().next().unwrap().clone()).unwrap();
    assert!(about.contains("snapshot"), "{about}");
}

#[test]
fn a_database_changed_on_disk_after_it_was_opened_in_place_is_not_read_through() {
    let dir = tempfile::tempdir().unwrap();
    let path = db_in(&dir, &two_messages());
    let (_, store) = parse(local(&path).as_ref()).expect("parses");
    let folder = store.folders.keys().next().unwrap().clone();
    assert!(store.list_folder(&folder).iter().any(|n| n.name == "envelope.txt"));
    // Datovka writes to its file: the size changes.
    let mut grown = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
    std::io::Write::write_all(&mut grown, &[0u8; 4096]).unwrap();
    drop(grown);
    let after = store.list_folder(&folder);
    assert_eq!(after.len(), 1, "{after:?}");
    assert_eq!(after[0].name, "00 Could not read this message.txt");
}

#[test]
fn a_copy_is_a_snapshot_and_a_change_to_the_original_does_not_matter() {
    let dir = tempfile::tempdir().unwrap();
    let path = db_in(&dir, &two_messages());
    let copies = tempfile::tempdir().unwrap();
    let host = Host {
        temp_dir: copies.path().to_path_buf(),
        is_local: not_local,
    };
    let (_, store) = parse_with(local(&path).as_ref(), &host).expect("parses");
    std::fs::write(&path, b"overwritten").unwrap();
    let folder = store.folders.keys().next().unwrap().clone();
    assert!(store.list_folder(&folder).iter().any(|n| n.name == "envelope.txt"));
}

#[tokio::test]
async fn a_path_with_url_special_characters_opens_through_the_reading_arm() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a b%41?x=1#frag___0.db");
    build_db(&path, Version::New, &two_messages());
    let src = local(&path);
    let index = ArchiveIndex::parse(Arc::clone(&src), ArchiveFormat::DatovkaDb, None).expect("parses");
    assert_eq!(index.list("").unwrap().len(), 3);
}

#[test]
fn another_database_or_a_non_database_is_not_an_archive() {
    let dir = tempfile::tempdir().unwrap();
    let tag = dir.path().join("tag.db");
    build_unrelated_db(&tag);
    assert_eq!(parse(local(&tag).as_ref()).err(), Some(ArchiveError::NotAnArchive));
    let text = dir.path().join("x___0.db");
    std::fs::write(&text, b"plain text, not sqlite").unwrap();
    assert_eq!(parse(local(&text).as_ref()).err(), Some(ArchiveError::NotAnArchive));
}

#[test]
fn a_database_a_message_of_which_is_broken_still_lists_and_the_folder_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let broken = FakeMessage {
        raw: Raw::Bytes(b"garbage".to_vec()),
        file_rows: vec![("kept.txt".to_string(), b"from rows".to_vec())],
        ..FakeMessage::simple(7)
    };
    let path = db_in(&dir, &[broken]);
    let src = local(&path);
    let index = ArchiveIndex::parse(Arc::clone(&src), ArchiveFormat::DatovkaDb, None).expect("parses");
    let folder = index.list("").unwrap().into_iter().find(|n| n.is_dir).unwrap().name;
    let inside = index.list(&folder).unwrap();
    assert_eq!(inside[0].name, "00 Not the signed original.txt");
    assert!(inside.iter().any(|n| n.name == "kept.txt"));
}
