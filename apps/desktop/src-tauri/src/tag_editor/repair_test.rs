//! A write over a damaged MP4 cover marker repairs it and writes in the same pass (one that can't be repaired is
//! refused as `damagedCoverMarker`, the file untouched), and "Repair cover marker" still fixes files on its own.
//! The files are synthetic.

use cmdr_media_meta::test_fixtures::{atom, concat, ftyp, full, mvhd_v0};
use cmdr_tags::shared::CoverEdit;
use cmdr_tags::{Cover, TagError, TagField};

use super::apply::apply_with;
use super::apply_test::{done, names, request, store};
use super::repair::repair_cover_markers;
use super::session::{TagEdit, TagEditorError, open};
use super::session_test::{folder, on_disk, path_of, set_title};
use crate::multi_rename::session::open as open_rename;

/// An M4A with a title and a cover picture (a JPEG's first bytes) whose `data` box's type indicator is
/// `ff fd 00 0d`.
pub(super) fn damaged_m4a(title: &str) -> Vec<u8> {
    let text = atom(b"data", &concat(&[&[0, 0, 0, 1, 0, 0, 0, 0], title.as_bytes()]));
    let mut picture = vec![0xFF, 0xFD, 0x00, 0x0D, 0, 0, 0, 0, 0xFF, 0xD8, 0xFF, 0xE0];
    picture.extend([7u8; 40]);
    let ilst = atom(
        b"ilst",
        &concat(&[&atom(b"\xA9nam", &text), &atom(b"covr", &atom(b"data", &picture))]),
    );
    let hdlr = atom(b"hdlr", &full(0, &concat(&[&[0; 4], b"mdir", b"appl", &[0; 9]])));
    let meta = atom(b"meta", &full(0, &concat(&[&hdlr, &ilst])));
    let moov = atom(b"moov", &concat(&[&mvhd_v0(0), &atom(b"udta", &meta)]));
    concat(&[&ftyp(b"M4A "), &moov, &atom(b"mdat", &[])])
}

/// The same file with its marker intact.
fn intact_m4a(title: &str) -> Vec<u8> {
    let mut bytes = damaged_m4a(title);
    let at = bytes
        .windows(4)
        .position(|w| w == [0xFF, 0xFD, 0x00, 0x0D])
        .expect("the broken marker");
    bytes[at..at + 4].copy_from_slice(&[0, 0, 0, 13]);
    bytes
}

#[test]
fn a_write_over_a_damaged_cover_marker_repairs_it_and_writes_in_the_same_pass() {
    let (dir, listing) = folder(
        "tag-repair-cover-marker",
        "root",
        &[("a.m4a", damaged_m4a("Alpha")), ("b.m4a", damaged_m4a("Beta"))],
    );
    let id = open_rename(listing.id(), true, None, 0)
        .expect("the rename session opens")
        .session_id;
    let (_store_dir, store) = store("tag-repair-cover-marker-store");
    open(&id, false).expect("opens");
    super::session::edit(&id, vec![set_title(&dir, "a.m4a", "Alpha edited")]).expect("edits");
    let picture_before = cmdr_tags::read_tags(&dir.join("b.m4a")).expect("b reads").cover;
    assert!(
        picture_before.is_none(),
        "the damaged picture doesn't show before the write"
    );

    let report = apply_with(&store, &id, request()).expect("applies");

    assert_eq!(names(&report.written), vec!["a.m4a"]);
    assert!(report.failed.is_empty(), "{:?}", report.failed);
    assert_eq!(
        open(&id, false).expect("open").damaged_covers,
        1,
        "b.m4a still has its damaged marker, a.m4a no longer"
    );
    assert_eq!(names(&report.repaired_covers), vec!["a.m4a"]);
    assert!(report.apply_id.is_some(), "the write keeps its undo");
    let after = on_disk(&dir, "a.m4a");
    assert_eq!(after.fields[&TagField::Title], vec!["Alpha edited".to_owned()]);
    let cover = after.cover.expect("the picture shows now");
    assert_eq!(cover.data.len(), 44, "the picture is whole");
    assert_eq!(cover.data[..4], [0xFF, 0xD8, 0xFF, 0xE0]);
    assert!(
        on_disk(&dir, "b.m4a").cover.is_none(),
        "an unedited file is not touched"
    );
    done(&id);
}

#[test]
fn undoing_such_a_write_puts_the_old_tags_back_and_keeps_the_picture() {
    let (dir, listing) = folder("tag-repair-cover-undo", "root", &[("a.m4a", damaged_m4a("Alpha"))]);
    let id = open_rename(listing.id(), true, None, 0)
        .expect("the rename session opens")
        .session_id;
    let (_store_dir, store) = store("tag-repair-cover-undo-store");
    open(&id, false).expect("opens");
    super::session::edit(&id, vec![set_title(&dir, "a.m4a", "Alpha edited")]).expect("edits");
    let report = apply_with(&store, &id, request()).expect("applies");
    let apply_id = report.apply_id.expect("undoable");

    let undone = super::undo::undo_with(&store, &apply_id, None).expect("undoes");

    assert_eq!(undone.restored, vec![dir.join("a.m4a")]);
    let after = on_disk(&dir, "a.m4a");
    assert_eq!(after.fields[&TagField::Title], vec!["Alpha".to_owned()]);
    assert_eq!(after.cover.expect("the picture stays").data.len(), 44);
    done(&id);
}

#[test]
fn a_picture_that_is_not_clearly_a_jpeg_or_png_still_refuses_the_write_with_its_reason() {
    let mut gif = damaged_m4a("Alpha");
    let at = gif
        .windows(4)
        .position(|w| w == [0xFF, 0xD8, 0xFF, 0xE0])
        .expect("the picture head");
    gif[at..at + 4].copy_from_slice(b"GIF8");
    let (dir, listing) = folder("tag-repair-cover-gif", "root", &[("a.m4a", gif)]);
    let id = open_rename(listing.id(), true, None, 0)
        .expect("the rename session opens")
        .session_id;
    let (_store_dir, store) = store("tag-repair-cover-gif-store");
    open(&id, false).expect("opens");
    super::session::edit(&id, vec![set_title(&dir, "a.m4a", "Alpha edited")]).expect("edits");
    let before = std::fs::read(dir.join("a.m4a")).expect("a reads");

    let report = apply_with(&store, &id, request()).expect("applies");

    assert!(report.written.is_empty());
    assert!(report.repaired_covers.is_empty());
    assert_eq!(
        report.failed[0].error,
        TagError::DamagedCoverMarker {
            pictures: 1,
            repairable: false
        }
    );
    assert_eq!(std::fs::read(dir.join("a.m4a")).expect("a reads"), before);
    done(&id);
}

#[test]
fn the_repair_button_still_fixes_files_with_nothing_else_changed() {
    let (dir, listing) = folder(
        "tag-repair-button",
        "root",
        &[("a.m4a", damaged_m4a("Alpha")), ("b.m4a", damaged_m4a("Beta"))],
    );
    let id = open_rename(listing.id(), true, None, 0)
        .expect("the rename session opens")
        .session_id;
    open(&id, false).expect("opens");
    super::session::edit(&id, vec![set_title(&dir, "a.m4a", "Alpha edited")]).expect("edits");

    let repaired = repair_cover_markers(&id, &[path_of(&dir, "a.m4a"), path_of(&dir, "b.m4a")]).expect("repairs");

    assert_eq!(names(&repaired.repaired), vec!["a.m4a", "b.m4a"]);
    assert!(repaired.failed.is_empty());
    assert!(open(&id, false).expect("open").dirty, "the title edit is still pending");
    assert!(on_disk(&dir, "a.m4a").cover.is_some(), "the picture shows now");
    done(&id);
}

#[test]
fn repairing_a_path_the_session_doesnt_hold_is_refused() {
    let (dir, listing) = folder("tag-repair-unknown", "root", &[("a.m4a", damaged_m4a("Alpha"))]);
    let id = open_rename(listing.id(), true, None, 0)
        .expect("the rename session opens")
        .session_id;
    open(&id, false).expect("opens");
    let before = std::fs::read(dir.join("a.m4a")).expect("a reads");

    let outcome = repair_cover_markers(&id, &[path_of(&dir, "a.m4a"), path_of(&dir, "elsewhere.m4a")]);

    assert_eq!(outcome, Err(TagEditorError::UnknownTrack));
    assert_eq!(
        std::fs::read(dir.join("a.m4a")).expect("a reads"),
        before,
        "nothing was touched"
    );
    done(&id);
}

#[test]
fn a_folder_without_damage_has_no_damaged_covers_in_its_view() {
    let (_dir, listing) = folder("tag-repair-none", "root", &[("a.m4a", intact_m4a("Alpha"))]);
    let id = open_rename(listing.id(), true, None, 0)
        .expect("the rename session opens")
        .session_id;
    let view = open(&id, false).expect("opens");
    assert_eq!(view.damaged_covers, 0);
    done(&id);
}

#[test]
fn setting_a_new_cover_takes_the_file_out_of_the_damaged_cover_notice() {
    let (dir, listing) = folder(
        "tag-repair-notice-cover",
        "root",
        &[("a.m4a", damaged_m4a("Alpha")), ("b.m4a", damaged_m4a("Beta"))],
    );
    let id = open_rename(listing.id(), true, None, 0)
        .expect("the rename session opens")
        .session_id;
    assert_eq!(open(&id, false).expect("opens").damaged_covers, 2);
    let _ = &dir;

    super::session::edit(
        &id,
        vec![TagEdit::Cover {
            edit: CoverEdit::Set(Cover {
                mime: "image/jpeg".to_owned(),
                data: vec![0xFF, 0xD8, 0xFF, 0xE0, 1, 2, 3].into(),
            }),
        }],
    )
    .expect("edits");

    assert_eq!(
        open(&id, false).expect("open").damaged_covers,
        0,
        "the new cover replaces the damaged picture, so nothing is left to repair"
    );
    done(&id);
}

/// Two `covr` items, each with a damaged picture.
fn two_covr_items_m4a() -> Vec<u8> {
    let mut picture = vec![0xFF, 0xFD, 0x00, 0x0D, 0, 0, 0, 0, 0xFF, 0xD8, 0xFF, 0xE0];
    picture.extend([7u8; 40]);
    let covr = atom(b"covr", &atom(b"data", &picture));
    let ilst = atom(b"ilst", &concat(&[&covr, &covr]));
    let hdlr = atom(b"hdlr", &full(0, &concat(&[&[0; 4], b"mdir", b"appl", &[0; 9]])));
    let meta = atom(b"meta", &full(0, &concat(&[&hdlr, &ilst])));
    let moov = atom(b"moov", &concat(&[&mvhd_v0(0), &atom(b"udta", &meta)]));
    concat(&[&ftyp(b"M4A "), &moov, &atom(b"mdat", &[])])
}

#[test]
fn a_file_with_two_damaged_covers_is_still_refused_with_its_reason() {
    let (dir, listing) = folder("tag-repair-two-covr", "root", &[("a.m4a", two_covr_items_m4a())]);
    let id = open_rename(listing.id(), true, None, 0)
        .expect("the rename session opens")
        .session_id;
    let (_store_dir, store) = store("tag-repair-two-covr-store");
    open(&id, false).expect("opens");
    super::session::edit(&id, vec![set_title(&dir, "a.m4a", "Alpha edited")]).expect("edits");
    let before = std::fs::read(dir.join("a.m4a")).expect("a reads");

    let report = apply_with(&store, &id, request()).expect("applies");

    assert!(report.written.is_empty());
    assert!(report.repaired_covers.is_empty());
    assert!(matches!(
        report.failed[0].error,
        TagError::DamagedCoverMarker { pictures: 2, .. }
    ));
    assert_eq!(std::fs::read(dir.join("a.m4a")).expect("a reads"), before);
    done(&id);
}
