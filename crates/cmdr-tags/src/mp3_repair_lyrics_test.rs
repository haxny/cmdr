//! An MP3 with a Lyrics3 block after the audio whose indications field is short, as some old rippers wrote it.

use std::fs;

use crate::test_files::write_untagged_mp3;
use crate::{TagField, WriteOptions, read_tags, write_tags};
use tempfile::tempdir;

/// `IND` with two characters where the format has three, and an empty lyrics field.
const BLOCK: &[u8] = b"LYRICSBEGININD0000210LYR00000000029LYRICS200";

fn id3v1() -> Vec<u8> {
    let mut tag = [0u8; 128];
    tag[..3].copy_from_slice(b"TAG");
    tag[93..97].copy_from_slice(b"2013");
    tag.to_vec()
}

#[test]
fn a_file_with_a_short_lyrics3_indications_field_is_written_and_keeps_the_block() {
    for trailing_id3v1 in [true, false] {
        let dir = tempdir().expect("a scratch folder");
        let path = write_untagged_mp3(dir.path(), "old.mp3");
        let tail = [BLOCK, &if trailing_id3v1 { id3v1() } else { Vec::new() }].concat();
        let audio = fs::read(&path).expect("reads");
        fs::write(&path, [audio, tail.clone()].concat()).expect("writes");
        let mut tags = read_tags(&path).expect("reads leniently");
        tags.fields.insert(TagField::Title, vec!["New".to_owned()]);

        write_tags(&path, &tags, &WriteOptions::default()).expect("writes");

        assert_eq!(read_tags(&path).expect("reads").fields[&TagField::Title], ["New"]);
        assert!(
            fs::read(&path).expect("reads").ends_with(&tail),
            "the block and what follows it stay as they were"
        );
    }
}
