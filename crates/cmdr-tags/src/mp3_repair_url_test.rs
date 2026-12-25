//! An MP3 whose URL frame carries a stray text-encoding byte (Czech audiobook shops write `WOAS` so).

use std::fs;

use crate::test_files::write_untagged_mp3;
use crate::{TagField, WriteOptions, read_tags, write_tags};
use tempfile::{TempDir, tempdir};

/// An ID3v2.3 frame with no flags.
fn frame(id: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let size = u32::try_from(data.len()).expect("small").to_be_bytes();
    [&id[..], &size, &[0, 0], data].concat()
}

fn mp3_with(dir: &TempDir, frames: &[Vec<u8>]) -> std::path::PathBuf {
    let path = write_untagged_mp3(dir.path(), "shop.mp3");
    let body = frames.concat();
    let len = body.len();
    let size = [(len >> 21) & 127, (len >> 14) & 127, (len >> 7) & 127, len & 127].map(|b| b as u8);
    let audio = fs::read(&path).expect("reads");
    fs::write(&path, [b"ID3\x03\x00\x00".as_slice(), &size, &body, &audio].concat()).expect("writes");
    path
}

#[test]
fn a_url_frame_with_a_stray_encoding_byte_is_written_and_keeps_its_url() {
    let dir = tempdir().expect("a scratch folder");
    let path = mp3_with(
        &dir,
        &[frame(b"TIT2", b"\x00Old"), frame(b"WOAS", b"\x00http://shop.test/book")],
    );
    let mut tags = read_tags(&path).expect("reads leniently");
    tags.fields.insert(TagField::Title, vec!["New".to_owned()]);

    write_tags(&path, &tags, &WriteOptions::default()).expect("writes");

    assert_eq!(read_tags(&path).expect("reads").fields[&TagField::Title], ["New"]);
    let bytes = fs::read(&path).expect("reads");
    let at = bytes.windows(4).position(|w| w == b"WOAS").expect("the frame stays");
    assert_eq!(
        &bytes[at + 10..at + 10 + b"http://shop.test/book".len()],
        b"http://shop.test/book"
    );
}
