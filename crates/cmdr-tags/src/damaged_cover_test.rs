//! An MP4 cover whose `data` box has a broken type indicator (`ff fd 00 0d` for `00 00 00 0d`,
//! as in a real audiobook folder): the strict write refuses it, a write that sets the cover goes
//! past it, one that doesn't is refused as repairable, and the repair rewrites only the four
//! indicator bytes. Fixtures are synthetic.

use std::fs;
use std::path::{Path, PathBuf};

use lofty::mp4::{Atom, AtomData, AtomIdent, Ilst};
use lofty::picture::{MimeType, Picture, PictureType};

use crate::damaged_cover::repair_cover_marker;
use crate::model::{TagError, TagField};
use crate::test_files::{fourcc_text, write_m4a};
use crate::undo::{ApplyId, UndoLimits, UndoStore};
use crate::write_tags;
use crate::write_test::{MUSIC, jpeg, read, strings, write};

const JPEG_HEAD: [u8; 8] = [0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3, 4];
const PNG_HEAD: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
const BROKEN: [u8; 4] = [0xFF, 0xFD, 0x00, 0x0D];

/// An M4A with a title, an artist, and a cover whose picture starts with `head`, its `data`
/// box's type indicator then overwritten with `BROKEN`.
fn damaged(dir: &Path, head: [u8; 8]) -> PathBuf {
    let mut ilst = Ilst::new();
    fourcc_text(&mut ilst, *b"\xA9nam", "Kapitola 1");
    fourcc_text(&mut ilst, *b"\xA9ART", "Jan Novotny");
    let mut data = head.to_vec();
    data.extend([0xAB; 60]);
    let picture = Picture::unchecked(data)
        .pic_type(PictureType::Other)
        .mime_type(MimeType::Jpeg)
        .build();
    ilst.insert(Atom::new(AtomIdent::Fourcc(*b"covr"), AtomData::Picture(picture)));
    let path = write_m4a(dir, "kniha.m4a", &ilst);
    patch(&path, b"covr", BROKEN);
    path
}

/// Overwrites the type indicator of the first `data` box inside the `item` atom.
fn patch(path: &Path, item: &[u8; 4], indicator: [u8; 4]) {
    let mut bytes = fs::read(path).unwrap();
    let item_at = bytes.windows(4).position(|w| w == item).expect("the item is there");
    let data_at = item_at + bytes[item_at..].windows(4).position(|w| w == b"data").unwrap() + 4;
    bytes[data_at..data_at + 4].copy_from_slice(&indicator);
    fs::write(path, bytes).unwrap();
}

fn differing_bytes(a: &[u8], b: &[u8]) -> usize {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).filter(|(x, y)| x != y).count()
}

#[test]
fn the_reader_shows_the_file_without_the_cover_and_the_strict_write_would_refuse_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = damaged(dir.path(), JPEG_HEAD);
    let tags = read(&path);
    assert_eq!(tags.cover, None, "the lenient reader drops the picture");
    assert_eq!(tags.fields[&TagField::Title], strings(&["Kapitola 1"]));
}

#[test]
fn a_write_that_leaves_the_cover_alone_is_refused_as_repairable_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = damaged(dir.path(), JPEG_HEAD);
    let before = fs::read(&path).unwrap();
    let mut tags = read(&path);
    tags.fields.insert(TagField::Title, strings(&["Nový název"]));

    let error = write_tags(&path, &tags, &MUSIC).unwrap_err();

    assert_eq!(
        error,
        TagError::DamagedCoverMarker {
            pictures: 1,
            repairable: true
        }
    );
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn a_write_that_sets_the_cover_goes_past_the_damaged_one_and_loses_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let path = damaged(dir.path(), JPEG_HEAD);
    let mut tags = read(&path);
    tags.fields.insert(TagField::Title, strings(&["Nový název"]));
    tags.cover = Some(jpeg(80, 0x42));

    write(&path, &tags, &MUSIC);

    let after = read(&path);
    assert_eq!(after, tags);
    assert_eq!(after.fields[&TagField::Artist], strings(&["Jan Novotny"]));
    // The file now parses strictly: a write with no cover change goes through.
    let mut again = after.clone();
    // (A different length from the last title: lofty 0.25.5 panics in a tiny synthetic file when the
    // padding it leaves comes out at exactly eight bytes; `save_safely` contains it.)
    again
        .fields
        .insert(TagField::Title, strings(&["Další, mnohem delší název kapitoly"]));
    write(&path, &again, &MUSIC);
    assert_eq!(read(&path), again);
}

#[test]
fn such_a_write_keeps_its_undo_record() {
    let dir = tempfile::tempdir().unwrap();
    let path = damaged(dir.path(), JPEG_HEAD);
    let store_dir = tempfile::tempdir().unwrap();
    let store = UndoStore::open(store_dir.path().to_path_buf(), UndoLimits::default()).unwrap();
    let id = ApplyId("op-1".to_owned());
    let before = read(&path);
    store.record(&id, std::slice::from_ref(&path)).unwrap();
    let mut tags = before.clone();
    tags.fields.insert(TagField::Title, strings(&["Nový název"]));
    tags.cover = Some(jpeg(80, 0x42));
    write(&path, &tags, &MUSIC);

    let report = store.restore(&id, &MUSIC).unwrap();

    assert_eq!(report.restored, vec![path.clone()]);
    assert_eq!(
        read(&path),
        before,
        "the old tags are back (the damaged picture was never held)"
    );
}

#[test]
fn a_write_that_removes_nothing_but_sets_the_same_cover_twice_is_not_a_cover_edit() {
    // `tags.cover == current.cover` (both none) is "the edit doesn't touch the cover".
    let dir = tempfile::tempdir().unwrap();
    let path = damaged(dir.path(), JPEG_HEAD);
    let tags = read(&path);
    assert!(matches!(
        write_tags(&path, &tags, &MUSIC),
        Err(TagError::DamagedCoverMarker { .. })
    ));
}

#[test]
fn the_repair_rewrites_only_the_four_indicator_bytes() {
    for (head, indicator) in [(JPEG_HEAD, [0, 0, 0, 13]), (PNG_HEAD, [0, 0, 0, 14])] {
        let dir = tempfile::tempdir().unwrap();
        let path = damaged(dir.path(), head);
        let before = fs::read(&path).unwrap();
        let tags_before = read(&path);

        repair_cover_marker(&path).unwrap();

        let after = fs::read(&path).unwrap();
        assert!(differing_bytes(&before, &after) <= 4);
        let at = before.windows(4).position(|w| w == BROKEN).unwrap();
        assert_eq!(after[at..at + 4], indicator);
        let tags = read(&path);
        assert_eq!(tags.fields, tags_before.fields);
        let cover = tags.cover.as_ref().expect("the picture shows now");
        assert_eq!(cover.data[..8], head, "the picture bytes are untouched");
        assert_eq!(cover.data.len(), 68);
        // And a repaired file takes an ordinary write.
        let mut edited = tags.clone();
        edited
            .fields
            .insert(TagField::Title, strings(&["Další, mnohem delší název kapitoly"]));
        write(&path, &edited, &MUSIC);
        assert_eq!(read(&path), edited);
    }
}

#[test]
fn the_repair_refuses_a_picture_that_is_not_clearly_a_jpeg_or_png() {
    let dir = tempfile::tempdir().unwrap();
    let path = damaged(dir.path(), [0x47, 0x49, 0x46, 0x38, 0, 0, 0, 0]);
    let before = fs::read(&path).unwrap();
    let write_error = write_tags(&path, &read(&path), &MUSIC).unwrap_err();
    assert_eq!(
        write_error,
        TagError::DamagedCoverMarker {
            pictures: 1,
            repairable: false
        }
    );

    let error = repair_cover_marker(&path).unwrap_err();

    assert!(
        matches!(error, TagError::DamagedCoverMarker { repairable: false, .. }),
        "{error:?}"
    );
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn damage_beyond_the_cover_keeps_the_strict_refusal() {
    let dir = tempfile::tempdir().unwrap();
    let path = damaged(dir.path(), JPEG_HEAD);
    // The title's data box has an unknown type set too: the lenient parse loses more than a picture.
    patch(&path, b"\xA9nam", [1, 0, 0, 1]);
    let before = fs::read(&path).unwrap();
    let mut tags = read(&path);
    tags.cover = Some(jpeg(80, 0x42));

    assert!(matches!(write_tags(&path, &tags, &MUSIC), Err(TagError::Parse(_))));
    assert!(matches!(repair_cover_marker(&path), Err(TagError::Parse(_))));
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn an_intact_file_has_nothing_to_repair() {
    let dir = tempfile::tempdir().unwrap();
    let path = damaged(dir.path(), JPEG_HEAD);
    repair_cover_marker(&path).unwrap();
    let before = fs::read(&path).unwrap();
    assert!(matches!(repair_cover_marker(&path), Err(TagError::Parse(_))));
    assert_eq!(fs::read(&path).unwrap(), before);
}
