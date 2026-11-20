//! Tests against SYNTHETIC databases only (`test_fixtures`), in a temp dir.

use std::path::PathBuf;

use crate::test_fixtures::{FakeMessage, Raw, Version, add_raw_file_row, build_db, build_unrelated_db, zfo_for};
use crate::{DatovkaDb, DbError, Limits, has_unfinished_journal, is_message_database, looks_like_sqlite};

fn temp_db(version: Version, messages: &[FakeMessage]) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("test_user___0.db");
    build_db(&path, version, messages);
    (dir, path)
}

fn names(entries: &[crate::ZfoEntry]) -> Vec<&str> {
    entries.iter().map(|e| e.name.as_str()).collect()
}

fn text(entries: &[crate::ZfoEntry], name: &str) -> String {
    let entry = entries
        .iter()
        .find(|e| e.name == name)
        .unwrap_or_else(|| panic!("no entry {name}"));
    String::from_utf8_lossy(&entry.bytes).into_owned()
}

#[test]
fn the_sqlite_magic_is_recognized_and_nothing_else() {
    assert!(looks_like_sqlite(b"SQLite format 3\0more"));
    assert!(!looks_like_sqlite(b"SQLite format 3"));
    assert!(!looks_like_sqlite(b"PK\x03\x04"));
    assert!(!looks_like_sqlite(&[]));
}

#[test]
fn both_schema_generations_are_message_databases() {
    for version in [Version::Old, Version::New] {
        let (_dir, path) = temp_db(version, &[FakeMessage::simple(1001)]);
        assert!(is_message_database(&path), "{version:?}");
    }
}

#[test]
fn another_sqlite_database_or_a_non_database_is_never_claimed() {
    let dir = tempfile::tempdir().unwrap();
    let tag = dir.path().join("tag.db");
    build_unrelated_db(&tag);
    assert!(!is_message_database(&tag));
    assert!(matches!(DatovkaDb::open(&tag), Err(DbError::NotDatovka(_))));
    let text_file = dir.path().join("x___0.db");
    std::fs::write(&text_file, b"this is not sqlite at all").unwrap();
    assert!(!is_message_database(&text_file));
    assert_eq!(DatovkaDb::open(&text_file).unwrap_err(), DbError::NotSqlite);
    assert!(!is_message_database(&dir.path().join("missing.db")));
    let empty = dir.path().join("empty___0.db");
    std::fs::write(&empty, b"").unwrap();
    assert!(!is_message_database(&empty));
}

#[test]
fn listing_names_each_message_from_its_id_and_the_gist_newest_first() {
    let mut a = FakeMessage::simple(1001);
    a.sender = "Test Sender: A/B".to_string();
    let b = FakeMessage::simple(1002);
    let (_dir, path) = temp_db(Version::New, &[a, b]);
    let list = DatovkaDb::open(&path).unwrap().list_messages().unwrap();
    assert_eq!(list.total, 2);
    assert!(!list.is_truncated());
    let heads: Vec<_> = list.heads.iter().map(|h| (h.dm_id, h.folder_name.as_str())).collect();
    assert_eq!(heads[0], (1002, "1002 - Test Sender - Test subject 1002 (2026-01-02)"));
    assert_eq!(
        heads[1],
        (1001, "1001 - Test Sender_ A_B - Test subject 1001 (2026-01-02)")
    );
    assert_eq!(list.heads[0].delivered, Some(1_767_345_072));
}

#[test]
fn listing_reads_only_message_rows_so_broken_originals_do_not_matter() {
    let messages: Vec<FakeMessage> = (1..=3_000)
        .map(|id| FakeMessage {
            raw: Raw::Bytes(vec![0xff; 64]),
            ..FakeMessage::simple(id)
        })
        .collect();
    let (_dir, path) = temp_db(Version::New, &messages);
    let list = DatovkaDb::open(&path).unwrap().list_messages().unwrap();
    assert_eq!(list.heads.len(), 3_000);
    let unique: std::collections::HashSet<_> = list.heads.iter().map(|h| h.folder_name.to_lowercase()).collect();
    assert_eq!(unique.len(), 3_000);
}

#[test]
fn a_hostile_row_gives_a_safe_bounded_unique_folder_name() {
    let mut a = FakeMessage::simple(7);
    a.sender = "evil\u{202e}cod.exe/../..\\x\nline".to_string();
    a.annotation = "Ž".repeat(1_000_000);
    a.delivered = Some("not a date".to_string());
    let mut b = FakeMessage::simple(8);
    b.sender = String::new();
    b.annotation = String::new();
    b.delivered = None;
    let (_dir, path) = temp_db(Version::New, &[a, b]);
    let list = DatovkaDb::open(&path).unwrap().list_messages().unwrap();
    for head in &list.heads {
        let name = &head.folder_name;
        assert!(name.len() <= 200, "{name}");
        assert!(!name.contains(['/', '\\', ':', '\n', '\u{202e}']), "{name:?}");
        assert!(!name.starts_with('.'));
    }
    let seven = list.heads.iter().find(|h| h.dm_id == 7).unwrap();
    assert!(seven.folder_name.starts_with("7 - evil"));
    assert_eq!(seven.delivered, None);
    assert_eq!(list.heads.iter().find(|h| h.dm_id == 8).unwrap().folder_name, "8");
}

#[test]
fn opening_and_reading_leaves_the_database_and_its_folder_exactly_as_they_were() {
    let mut m = FakeMessage::simple(1001);
    m.receipt = true;
    let (dir, path) = temp_db(Version::New, &[m]);
    let before = std::fs::read(&path).unwrap();
    let listing_before: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    {
        let db = DatovkaDb::open(&path).unwrap();
        let list = db.list_messages().unwrap();
        db.folder_entries(list.heads[0].dm_id, &Limits::default()).unwrap();
        assert!(!db.about_text(&list, false).is_empty());
    }
    assert_eq!(std::fs::read(&path).unwrap(), before);
    let listing_after: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(listing_before, listing_after, "no -journal, -wal, or -shm may appear");
}

#[test]
fn a_read_only_file_opens_too() {
    let (_dir, path) = temp_db(Version::New, &[FakeMessage::simple(1)]);
    let mut perms = std::fs::metadata(&path).unwrap().permissions();
    perms.set_readonly(true);
    std::fs::set_permissions(&path, perms).unwrap();
    assert!(DatovkaDb::open(&path).unwrap().list_messages().is_ok());
}

#[test]
fn a_path_with_url_special_characters_opens() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a b%41?x=1#frag___0.db");
    build_db(&path, Version::New, &[FakeMessage::simple(5)]);
    assert_eq!(DatovkaDb::open(&path).unwrap().list_messages().unwrap().heads.len(), 1);
}

#[test]
fn an_unfinished_journal_or_wal_refuses_the_open() {
    let (_dir, path) = temp_db(Version::New, &[FakeMessage::simple(1)]);
    let mut wal = path.clone().into_os_string();
    wal.push("-wal");
    std::fs::write(&wal, b"pending").unwrap();
    assert_eq!(DatovkaDb::open(&path).unwrap_err(), DbError::InUse);
    assert!(is_message_database(&path), "still recognized as a Datovka database");
    let dir = tempfile::tempdir().unwrap();
    let tag = dir.path().join("tag.db");
    build_unrelated_db(&tag);
    let mut tag_wal = tag.clone().into_os_string();
    tag_wal.push("-wal");
    std::fs::write(&tag_wal, b"pending").unwrap();
    assert!(!is_message_database(&tag));
}

#[test]
fn a_folder_has_exactly_the_entries_the_zfo_reader_makes() {
    let files = vec![
        ("letter.pdf".to_string(), b"fake pdf bytes".to_vec()),
        ("annex.txt".to_string(), b"fake annex".to_vec()),
    ];
    let m = FakeMessage {
        raw: Raw::Message(files.clone()),
        ..FakeMessage::simple(1001)
    };
    let (_dir, path) = temp_db(Version::New, &[m]);
    let db = DatovkaDb::open(&path).unwrap();
    let got = db.folder_entries(1001, &Limits::default()).unwrap();
    let want = cmdr_zfo::read_folder(&zfo_for(1001, &files, false), &Limits::default()).unwrap();
    assert_eq!(got, want);
    assert!(names(&got).contains(&"envelope.txt"));
    assert!(names(&got).contains(&"letter.pdf"));
}

#[test]
fn a_sent_message_in_the_newer_shape_opens_the_same_way() {
    let m = FakeMessage {
        raw: Raw::Sent(vec![("sent.txt".to_string(), b"x".to_vec())]),
        ..FakeMessage::simple(2002)
    };
    let (_dir, path) = temp_db(Version::New, &[m]);
    let got = DatovkaDb::open(&path)
        .unwrap()
        .folder_entries(2002, &Limits::default())
        .unwrap();
    assert!(names(&got).contains(&"sent.txt"));
    assert!(names(&got).iter().any(|n| n.starts_with("00 Message")));
}

#[test]
fn the_delivery_receipt_is_namespaced_and_cannot_collide_with_an_attachment() {
    let m = FakeMessage {
        receipt: true,
        raw: Raw::Message(vec![
            ("Delivery receipt - receipt.txt".to_string(), b"mine".to_vec()),
            ("receipt.txt".to_string(), b"mine too".to_vec()),
        ]),
        ..FakeMessage::simple(1001)
    };
    let (_dir, path) = temp_db(Version::New, &[m]);
    let got = DatovkaDb::open(&path)
        .unwrap()
        .folder_entries(1001, &Limits::default())
        .unwrap();
    let all = names(&got);
    let lower: std::collections::HashSet<_> = all.iter().map(|n| n.to_lowercase()).collect();
    assert_eq!(lower.len(), all.len(), "names must be unique: {all:?}");
    assert_eq!(
        got.iter()
            .find(|e| e.name == "Delivery receipt - receipt.txt")
            .unwrap()
            .bytes,
        b"mine"
    );
    assert!(all.contains(&"Delivery receipt - receipt (2).txt"));
    assert!(all.contains(&"Delivery receipt - receipt.xml"));
    assert!(all.contains(&"Delivery receipt - 00 Delivery receipt for message 1001.txt"));
}

#[test]
fn a_missing_original_falls_back_to_the_rows_with_a_clear_first_note() {
    let m = FakeMessage {
        raw: Raw::Absent,
        file_rows: vec![("fallback.txt".to_string(), b"from the files row".to_vec())],
        ..FakeMessage::simple(1001)
    };
    let (_dir, path) = temp_db(Version::New, &[m]);
    let got = DatovkaDb::open(&path)
        .unwrap()
        .folder_entries(1001, &Limits::default())
        .unwrap();
    assert_eq!(got[0].name, "00 Not the signed original.txt");
    let note = text(&got, "00 Not the signed original.txt");
    assert!(note.contains("NOT the signed message"), "{note}");
    assert!(note.contains("no signed original"), "{note}");
    let envelope = text(&got, "envelope from database.txt");
    assert!(envelope.contains("Message ID: 1001"));
    assert!(envelope.contains("From: Test Sender"));
    assert!(envelope.contains("fallback.txt"));
    assert_eq!(
        got.iter().find(|e| e.name == "fallback.txt").unwrap().bytes,
        b"from the files row"
    );
    for e in &got {
        let t = String::from_utf8_lossy(&e.bytes).to_lowercase();
        assert!(!t.contains("is_verified"), "{}", e.name);
    }
}

#[test]
fn an_unreadable_original_falls_back_and_says_why() {
    for garbage in [b"%%% not base64 %%%".to_vec(), b"MIAGCS".to_vec(), vec![0u8; 10]] {
        let m = FakeMessage {
            raw: Raw::Bytes(garbage),
            ..FakeMessage::simple(1001)
        };
        let (_dir, path) = temp_db(Version::Old, &[m]);
        let got = DatovkaDb::open(&path)
            .unwrap()
            .folder_entries(1001, &Limits::default())
            .unwrap();
        assert_eq!(got[0].name, "00 Not the signed original.txt");
        assert!(text(&got, "00 Not the signed original.txt").contains("could not be read"));
    }
}

#[test]
fn fallback_attachments_obey_the_caps_and_bad_base64_is_left_out_with_a_reason() {
    let m = FakeMessage {
        raw: Raw::Absent,
        file_rows: vec![
            ("small.txt".to_string(), b"ok".to_vec()),
            ("big.bin".to_string(), vec![7u8; 5_000]),
        ],
        ..FakeMessage::simple(1001)
    };
    let (_dir, path) = temp_db(Version::Old, &[m]);
    add_raw_file_row(&path, 1001, "broken.txt", b"@@@@");
    let limits = Limits {
        max_attachment_bytes: 1_000,
        ..Limits::default()
    };
    let got = DatovkaDb::open(&path).unwrap().folder_entries(1001, &limits).unwrap();
    assert!(names(&got).contains(&"small.txt"));
    assert!(!names(&got).contains(&"big.bin"));
    assert!(!names(&got).contains(&"broken.txt"));
    let envelope = text(&got, "envelope from database.txt");
    assert!(
        envelope.contains("big.bin - not shown: over the 1000 byte attachment limit"),
        "{envelope}"
    );
    assert!(
        envelope.contains("broken.txt - not shown: the stored content is not valid base64"),
        "{envelope}"
    );
}

#[test]
fn an_original_over_the_size_cap_falls_back_instead_of_being_read() {
    let m = FakeMessage {
        raw: Raw::Message(vec![("big.bin".to_string(), vec![1u8; 40_000])]),
        ..FakeMessage::simple(1001)
    };
    let (_dir, path) = temp_db(Version::New, &[m]);
    let limits = Limits {
        max_input_bytes: 3_000,
        ..Limits::default()
    };
    let got = DatovkaDb::open(&path).unwrap().folder_entries(1001, &limits).unwrap();
    assert_eq!(got[0].name, "00 Not the signed original.txt");
}

#[test]
fn an_unreadable_receipt_leaves_the_message_and_adds_a_note() {
    let m = FakeMessage::simple(1001);
    let (_dir, path) = temp_db(Version::New, &[m]);
    let conn = cmdr_fs::sqlite_util::open(&path).unwrap();
    conn.execute(
        "INSERT INTO raw_delivery_info_data (message_id, data) VALUES (1001, ?1)",
        [b"@@@@".to_vec()],
    )
    .unwrap();
    drop(conn);
    let got = DatovkaDb::open(&path)
        .unwrap()
        .folder_entries(1001, &Limits::default())
        .unwrap();
    assert!(names(&got).contains(&"letter.pdf"));
    assert!(text(&got, "Delivery receipt - not readable.txt").contains("could not be read"));
}

#[test]
fn an_unknown_message_is_a_typed_error() {
    let (_dir, path) = temp_db(Version::New, &[FakeMessage::simple(1)]);
    assert_eq!(
        DatovkaDb::open(&path)
            .unwrap()
            .folder_entries(99, &Limits::default())
            .unwrap_err(),
        DbError::NoSuchMessage(99)
    );
}

#[test]
fn a_truncated_or_scrambled_database_fails_typed_and_never_panics() {
    let messages: Vec<FakeMessage> = (1..=200).map(FakeMessage::simple).collect();
    let (_dir, path) = temp_db(Version::New, &messages);
    let bytes = std::fs::read(&path).unwrap();
    let dir = tempfile::tempdir().unwrap();
    for (i, cut) in [100usize, 4096, 4096 + 10, bytes.len() / 2, bytes.len() - 1]
        .into_iter()
        .enumerate()
    {
        let broken = dir.path().join(format!("cut{i}___0.db"));
        std::fs::write(&broken, &bytes[..cut]).unwrap();
        let _ = DatovkaDb::open(&broken).and_then(|db| {
            let list = db.list_messages()?;
            for head in list.heads.iter().take(20) {
                let _ = db.folder_entries(head.dm_id, &Limits::default());
            }
            Ok(())
        });
    }
    // Scramble pages after the header at several offsets.
    for (i, at) in [100usize, 4100, 8200, 12_300].into_iter().enumerate() {
        let mut scrambled = bytes.clone();
        for b in scrambled.iter_mut().skip(at).take(300) {
            *b = b.wrapping_add(97) ^ 0x5a;
        }
        let broken = dir.path().join(format!("scr{i}___0.db"));
        std::fs::write(&broken, &scrambled).unwrap();
        let _ = DatovkaDb::open(&broken).and_then(|db| {
            let list = db.list_messages()?;
            for head in list.heads.iter().take(20) {
                let _ = db.folder_entries(head.dm_id, &Limits::default());
            }
            Ok(())
        });
    }
}

#[test]
fn a_header_only_file_with_the_sqlite_magic_is_a_typed_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("x___0.db");
    let mut bytes = b"SQLite format 3\0".to_vec();
    bytes.extend(std::iter::repeat_n(0xAB, 4000));
    std::fs::write(&path, bytes).unwrap();
    assert!(DatovkaDb::open(&path).is_err());
}

#[test]
fn the_about_text_states_the_stance_and_the_counts_and_never_claims_verification() {
    let (_dir, path) = temp_db(Version::New, &[FakeMessage::simple(1), FakeMessage::simple(2)]);
    let db = DatovkaDb::open(&path).unwrap();
    let list = db.list_messages().unwrap();
    let about = db.about_text(&list, false);
    assert!(about.contains("has not verified any signature"));
    assert!(about.contains("Messages in the database: 2"));
    assert!(about.contains("datovka.gov.cz"));
    assert!(!about.contains("is_verified"));
    assert!(!about.contains("snapshot"));
    assert!(db.about_text(&list, true).contains("snapshot"));
}

#[test]
fn the_count_ignores_rows_that_cannot_be_listed_so_nothing_is_called_cut_when_it_is_not() {
    // A hostile schema: `dmID` is a plain column here, so a row can hold text in it.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("x___0.db");
    let conn = cmdr_fs::sqlite_util::open(&path).unwrap();
    conn.execute_batch(
        "CREATE TABLE messages (dmID, dmSender); CREATE TABLE files (message_id); \
         CREATE TABLE raw_message_data (message_id, data); \
         INSERT INTO messages VALUES (1, 'a'), ('not a number', 'x'), (NULL, 'y');",
    )
    .unwrap();
    drop(conn);
    let db = DatovkaDb::open(&path).unwrap();
    let list = db.list_messages().unwrap();
    assert_eq!((list.heads.len(), list.total), (1, 1));
    assert!(!list.is_truncated());
    assert!(!db.about_text(&list, false).contains("more messages than are shown"));
}

#[test]
fn a_symlink_to_the_database_is_checked_for_a_journal_beside_the_real_file() {
    let (dir, path) = temp_db(Version::New, &[FakeMessage::simple(1)]);
    let link_dir = tempfile::tempdir().unwrap();
    let link = link_dir.path().join("link___0.db");
    std::os::unix::fs::symlink(&path, &link).unwrap();
    assert!(!has_unfinished_journal(&link));
    let mut wal = path.clone().into_os_string();
    wal.push("-wal");
    std::fs::write(&wal, b"pending").unwrap();
    assert!(has_unfinished_journal(&link), "the sidecar beside the real file counts");
    assert_eq!(DatovkaDb::open(&link).unwrap_err(), DbError::InUse);
    drop(dir);
}

#[test]
fn the_size_cap_counts_bytes_not_characters_and_does_not_stop_at_a_nul() {
    let limits = Limits {
        max_input_bytes: 3_000, // a stored-value cap of 4,064 bytes
        ..Limits::default()
    };
    // 2,000 three-byte characters: 2,000 chars but 6,000 bytes.
    let euro = "\u{20ac}".repeat(2_000).into_bytes();
    // A NUL after four bytes, then 10,000 more: `length()` of TEXT would say 4.
    let mut nul = b"AAAA\0".to_vec();
    nul.extend(std::iter::repeat_n(b'B', 10_000));
    for (dm_id, stored) in [(1, euro), (2, nul)] {
        let m = FakeMessage {
            raw: Raw::Text(stored),
            ..FakeMessage::simple(dm_id)
        };
        let (_dir, path) = temp_db(Version::New, &[m]);
        let got = DatovkaDb::open(&path).unwrap().folder_entries(dm_id, &limits).unwrap();
        assert_eq!(got[0].name, "00 Not the signed original.txt", "{dm_id}");
        assert!(
            text(&got, "00 Not the signed original.txt").contains("size limit"),
            "{dm_id}"
        );
    }
}
