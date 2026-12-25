//! An MP3 whose ID3v1 tag has no year (four NUL bytes), which the strict parse of a write refuses.

use std::fs;

use crate::test_files::write_untagged_mp3;
use crate::{TagField, WriteOptions, read_tags, write_tags};
use tempfile::tempdir;

#[test]
fn an_mp3_with_a_yearless_id3v1_tag_is_written_and_keeps_it() {
    let dir = tempdir().expect("a scratch folder");
    let path = write_untagged_mp3(dir.path(), "rip.mp3");
    let mut id3v1 = [0u8; 128];
    id3v1[..3].copy_from_slice(b"TAG");
    id3v1[3..6].copy_from_slice(b"Old");
    id3v1[127] = 0xff;
    let mut bytes = fs::read(&path).expect("reads");
    bytes.extend_from_slice(&id3v1);
    fs::write(&path, bytes).expect("writes");
    let mut tags = read_tags(&path).expect("reads leniently");
    tags.fields.insert(TagField::Title, vec!["New".to_owned()]);

    write_tags(&path, &tags, &WriteOptions::default()).expect("writes");

    assert_eq!(read_tags(&path).expect("reads").fields[&TagField::Title], ["New"]);
    assert!(fs::read(&path).expect("reads").ends_with(&id3v1));
}
