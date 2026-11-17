//! A write that a damaged MP4 cover marker refuses says so (`damagedCoverMarker`, with the file untouched), and
//! "Repair cover marker" fixes it: the pending edits stay, the picture shows, and the write then goes through.
//! The files are synthetic.

use cmdr_media_meta::test_fixtures::{atom, concat, ftyp, full, mvhd_v0};
use cmdr_tags::{TagError, TagField};

use super::apply::apply_with;
use super::apply_test::{done, names, request, store};
use super::repair::repair_cover_markers;
use super::session::{TagEditorError, open};
use super::session_test::{folder, on_disk, path_of, set_title};
use crate::multi_rename::session::open as open_rename;

/// An M4A with a title and a cover picture (a JPEG's first bytes) whose `data` box's type indicator is
/// `ff fd 00 0d`.
fn damaged_m4a(title: &str) -> Vec<u8> {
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

#[test]
fn a_write_refused_for_the_cover_marker_says_so_and_repairing_it_lets_the_write_through() {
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
    let before = std::fs::read(dir.join("a.m4a")).expect("a reads");

    let report = apply_with(&store, &id, request()).expect("applies");

    assert!(report.written.is_empty());
    assert_eq!(report.failed.len(), 1);
    assert_eq!(names(&[report.failed[0].path.clone()]), vec!["a.m4a"]);
    assert_eq!(
        report.failed[0].error,
        TagError::DamagedCoverMarker {
            pictures: 1,
            repairable: true
        }
    );
    assert_eq!(
        std::fs::read(dir.join("a.m4a")).expect("a reads"),
        before,
        "nothing was written"
    );

    let repaired = repair_cover_markers(&id, &[path_of(&dir, "a.m4a"), path_of(&dir, "b.m4a")]).expect("repairs");

    assert_eq!(names(&repaired.repaired), vec!["a.m4a", "b.m4a"]);
    assert!(repaired.failed.is_empty());
    assert!(open(&id, false).expect("open").dirty, "the title edit is still pending");
    assert!(on_disk(&dir, "a.m4a").cover.is_some(), "the picture shows now");

    let again = apply_with(&store, &id, request()).expect("applies");

    assert_eq!(names(&again.written), vec!["a.m4a"]);
    assert!(again.failed.is_empty(), "{:?}", again.failed);
    assert_eq!(
        on_disk(&dir, "a.m4a").fields[&TagField::Title],
        vec!["Alpha edited".to_owned()]
    );
    assert!(on_disk(&dir, "a.m4a").cover.is_some());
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
