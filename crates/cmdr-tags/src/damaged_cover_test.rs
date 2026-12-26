//! An MP4 cover whose `data` box has a broken type indicator (`ff fd 00 0d` for `00 00 00 0d`,
//! as in a real audiobook folder): the strict write refuses it, a write that sets the cover goes
//! past it, one that doesn't is refused as repairable, and the repair rewrites only the four
//! indicator bytes. Fixtures are synthetic.

use std::fs;
use std::path::{Path, PathBuf};

use lofty::mp4::{Atom, AtomData, AtomIdent, Ilst};
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::tag::Accessor;

use crate::damaged_cover::repair_cover_marker;
use crate::model::{TagError, TagField};
use crate::test_files::{fourcc_text, freeform, write_m4a};
use crate::undo::{ApplyId, UndoLimits, UndoStore};
use crate::write_tags;
use crate::write_test::{MUSIC, jpeg, read, strings, write};
use crate::{has_damaged_cover_marker, write_tags_repairing};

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
    let after = read(&path);
    assert_eq!(after.fields, before.fields, "the old tags are back");
    assert_eq!(
        after.cover.expect("the replaced damaged picture is back").data.len(),
        68,
        "the snapshot held the damaged picture, so the undo puts it back"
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

// ── Repair as part of the write ───────────────────────────────────────────────

fn edited_title(path: &Path) -> crate::model::FileTags {
    let mut tags = read(path);
    tags.fields.insert(
        TagField::Title,
        strings(&["Nový, mnohem delší název kapitoly číslo jedna"]),
    );
    tags
}

#[test]
fn a_repairing_write_fixes_the_marker_and_writes_the_tags_in_one_pass() {
    for (head, mime) in [(JPEG_HEAD, "image/jpeg"), (PNG_HEAD, "image/png")] {
        let dir = tempfile::tempdir().unwrap();
        let path = damaged(dir.path(), head);
        let tags = edited_title(&path);

        let outcome = write_tags_repairing(&path, &tags, &MUSIC).unwrap();

        assert_eq!(outcome.repaired_covers, 1);
        let after = read(&path);
        assert_eq!(after.fields, tags.fields);
        assert_eq!(after.fields[&TagField::Artist], strings(&["Jan Novotny"]));
        let cover = after.cover.as_ref().expect("the picture shows now");
        assert_eq!(cover.mime, mime);
        assert_eq!(cover.data.len(), 68, "the picture is whole");
        assert_eq!(cover.data[..8], head, "the picture bytes are untouched");
        assert!(cover.data[8..].iter().all(|b| *b == 0xAB));
        // The file parses strictly now: an ordinary write goes through.
        let mut again = after.clone();
        again.fields.insert(
            TagField::Title,
            strings(&["Ještě jiný, ale zase dlouhý název kapitoly"]),
        );
        write(&path, &again, &MUSIC);
        assert_eq!(read(&path), again);
    }
}

#[test]
fn a_repairing_write_of_an_intact_file_repairs_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = damaged(dir.path(), JPEG_HEAD);
    repair_cover_marker(&path).unwrap();
    let tags = edited_title(&path);

    let outcome = write_tags_repairing(&path, &tags, &MUSIC).unwrap();

    assert_eq!(outcome.repaired_covers, 0);
    assert_eq!(read(&path), tags);
}

#[test]
fn a_repairing_write_that_sets_the_cover_replaces_the_damaged_one_and_counts_no_repair() {
    let dir = tempfile::tempdir().unwrap();
    let path = damaged(dir.path(), JPEG_HEAD);
    let mut tags = edited_title(&path);
    tags.cover = Some(jpeg(80, 0x42));

    let outcome = write_tags_repairing(&path, &tags, &MUSIC).unwrap();

    assert_eq!(outcome.repaired_covers, 0);
    assert_eq!(read(&path), tags);
}

#[test]
fn a_repairing_write_still_refuses_what_is_not_clearly_a_jpeg_or_png() {
    let dir = tempfile::tempdir().unwrap();
    let path = damaged(dir.path(), [0x47, 0x49, 0x46, 0x38, 0, 0, 0, 0]);
    let before = fs::read(&path).unwrap();

    let error = write_tags_repairing(&path, &edited_title(&path), &MUSIC).unwrap_err();

    assert_eq!(
        error,
        TagError::DamagedCoverMarker {
            pictures: 1,
            repairable: false
        }
    );
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn a_repairing_write_still_refuses_damage_beyond_the_cover() {
    let dir = tempfile::tempdir().unwrap();
    let path = damaged(dir.path(), JPEG_HEAD);
    patch(&path, b"\xA9nam", [1, 0, 0, 1]);
    let before = fs::read(&path).unwrap();

    let result = write_tags_repairing(&path, &read(&path), &MUSIC);

    assert!(matches!(result, Err(TagError::Parse(_))), "{result:?}");
    assert_eq!(fs::read(&path).unwrap(), before);
}

#[test]
fn the_plain_write_still_refuses_a_damaged_marker() {
    let dir = tempfile::tempdir().unwrap();
    let path = damaged(dir.path(), JPEG_HEAD);
    assert!(matches!(
        write_tags(&path, &edited_title(&path), &MUSIC),
        Err(TagError::DamagedCoverMarker { repairable: true, .. })
    ));
}

#[test]
fn undoing_a_repairing_write_keeps_the_picture() {
    let dir = tempfile::tempdir().unwrap();
    let path = damaged(dir.path(), JPEG_HEAD);
    let store_dir = tempfile::tempdir().unwrap();
    let store = UndoStore::open(store_dir.path().to_path_buf(), UndoLimits::default()).unwrap();
    let id = ApplyId("op-1".to_owned());
    let before = read(&path);
    store.record(&id, std::slice::from_ref(&path)).unwrap();
    write_tags_repairing(&path, &edited_title(&path), &MUSIC).unwrap();

    let report = store.restore(&id, &MUSIC).unwrap();

    assert_eq!(report.restored, vec![path.clone()]);
    let after = read(&path);
    assert_eq!(after.fields, before.fields, "the old tags are back");
    let cover = after.cover.expect("the picture was in the file and stays there");
    assert_eq!(cover.data.len(), 68);
    assert_eq!(cover.data[..8], JPEG_HEAD);
}

#[test]
fn the_cheap_check_tells_a_repairable_damaged_marker_without_parsing_the_picture() {
    let dir = tempfile::tempdir().unwrap();
    let damaged_file = damaged(dir.path(), JPEG_HEAD);
    assert!(has_damaged_cover_marker(&damaged_file));
    repair_cover_marker(&damaged_file).unwrap();
    assert!(!has_damaged_cover_marker(&damaged_file), "a repaired file has none");

    let gif_dir = tempfile::tempdir().unwrap();
    let gif = damaged(gif_dir.path(), [0x47, 0x49, 0x46, 0x38, 0, 0, 0, 0]);
    assert!(
        !has_damaged_cover_marker(&gif),
        "an unclear picture is not auto-repairable"
    );

    let other_dir = tempfile::tempdir().unwrap();
    let other = damaged(other_dir.path(), JPEG_HEAD);
    patch(&other, b"\xA9nam", [1, 0, 0, 1]);
    assert!(!has_damaged_cover_marker(&other), "damage beyond the cover is not");
}

/// A damaged file that also carries a freeform item, a track and a disc with totals.
fn damaged_rich(dir: &Path) -> PathBuf {
    let mut ilst = Ilst::new();
    fourcc_text(&mut ilst, *b"\xA9nam", "Kapitola 1");
    freeform(&mut ilst, "com.apple.iTunes", "MYEXTRA", &["hodnota"]);
    ilst.set_track(3);
    ilst.set_track_total(12);
    ilst.set_disk(2);
    ilst.set_disk_total(4);
    let mut data = JPEG_HEAD.to_vec();
    data.extend([0xAB; 60]);
    let picture = Picture::unchecked(data)
        .pic_type(PictureType::Other)
        .mime_type(MimeType::Jpeg)
        .build();
    ilst.insert(Atom::new(AtomIdent::Fourcc(*b"covr"), AtomData::Picture(picture)));
    let path = write_m4a(dir, "bohata.m4a", &ilst);
    patch(&path, b"covr", BROKEN);
    path
}

#[test]
fn a_repairing_write_keeps_freeform_items_extras_and_the_track_and_disc_numbers() {
    let dir = tempfile::tempdir().unwrap();
    let path = damaged_rich(dir.path());
    let before = read(&path);
    assert!(!before.extras.is_empty(), "the fixture has an extra");
    let tags = edited_title(&path);

    let outcome = write_tags_repairing(&path, &tags, &MUSIC).unwrap();

    assert_eq!(outcome.repaired_covers, 1);
    let after = read(&path);
    assert_eq!(after.extras, before.extras);
    for field in [
        TagField::Track,
        TagField::Disc,
        TagField::TrackTotal,
        TagField::DiscTotal,
    ] {
        assert_eq!(after.fields.get(&field), before.fields.get(&field), "{field:?}");
    }
    assert_eq!(after.fields[&TagField::Title], tags.fields[&TagField::Title]);
    assert!(after.cover.is_some());
}

#[test]
fn a_covr_item_with_two_damaged_pictures_is_refused_by_a_repairing_write() {
    let dir = tempfile::tempdir().unwrap();
    let mut ilst = Ilst::new();
    fourcc_text(&mut ilst, *b"\xA9nam", "Kapitola 1");
    let picture = |byte: u8| {
        let mut data = JPEG_HEAD.to_vec();
        data.extend([byte; 60]);
        Picture::unchecked(data)
            .pic_type(PictureType::Other)
            .mime_type(MimeType::Jpeg)
            .build()
    };
    ilst.insert(
        Atom::from_collection(
            AtomIdent::Fourcc(*b"covr"),
            vec![AtomData::Picture(picture(1)), AtomData::Picture(picture(2))],
        )
        .unwrap(),
    );
    let path = write_m4a(dir.path(), "dva.m4a", &ilst);
    let mut bytes = fs::read(&path).unwrap();
    let covr_at = bytes.windows(4).position(|w| w == b"covr").unwrap();
    let datas: Vec<usize> = bytes[covr_at..]
        .windows(4)
        .enumerate()
        .filter(|(_, w)| *w == b"data")
        .map(|(i, _)| covr_at + i + 4)
        .take(2)
        .collect();
    assert_eq!(datas.len(), 2);
    for at in datas {
        bytes[at..at + 4].copy_from_slice(&BROKEN);
    }
    fs::write(&path, &bytes).unwrap();

    let error = write_tags_repairing(&path, &edited_title(&path), &MUSIC).unwrap_err();

    assert_eq!(
        error,
        TagError::DamagedCoverMarker {
            pictures: 2,
            repairable: true
        }
    );
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert!(
        !has_damaged_cover_marker(&path),
        "no promise of an automatic repair either"
    );
}

#[test]
fn a_hidden_picture_over_the_cap_is_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = damaged(dir.path(), JPEG_HEAD);
    assert!(
        crate::damaged_cover::hidden_cover_within(&path, 67).is_none(),
        "68 bytes is over a 67-byte cap"
    );
    assert!(crate::damaged_cover::hidden_cover_within(&path, 68).is_some());
}

#[test]
fn an_item_right_after_the_damaged_cover_survives_the_repairing_write() {
    // lofty's lenient parse loses the item that follows a skipped picture, so a comment there used
    // to make the file unwritable.
    let dir = tempfile::tempdir().unwrap();
    let mut ilst = Ilst::new();
    fourcc_text(&mut ilst, *b"\xA9nam", "Kapitola 1");
    let picture = Picture::unchecked([JPEG_HEAD.as_slice(), &[0xAB; 60]].concat())
        .pic_type(PictureType::Other)
        .mime_type(MimeType::Jpeg)
        .build();
    ilst.insert(Atom::new(AtomIdent::Fourcc(*b"covr"), AtomData::Picture(picture)));
    fourcc_text(&mut ilst, *b"\xA9cmt", "Anotace knihy");
    let followed = write_m4a(dir.path(), "anotace.m4a", &ilst);
    patch(&followed, b"covr", BROKEN);
    let mut tags = read(&followed);
    tags.fields.insert(TagField::Title, strings(&["Nový název"]));

    write_tags_repairing(&followed, &tags, &MUSIC).expect("the only damage is the cover marker");

    let after = read(&followed);
    assert_eq!(after.fields[&TagField::Title], strings(&["Nový název"]));
    assert_eq!(after.fields[&TagField::Comment], strings(&["Anotace knihy"]));
    assert!(after.cover.is_some(), "the picture is back");
}
