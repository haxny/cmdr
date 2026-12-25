//! Unwritten edits kept on disk, offered again when the files are opened again.

use cmdr_tags::TagField;

use super::drafts;
use super::history::undo_edit;
use super::session::{TagEdit, close, edit, mark_written, open};
use super::session_test::{album, path_of, set_title};
use super::view::TagEditorView;
use crate::test_support::TestDir;

fn title_of(view: &TagEditorView, dir: &std::path::Path) -> Option<String> {
    view.tracks
        .iter()
        .find(|row| row.path == path_of(dir, "a.mp3"))
        .and_then(|row| row.title.clone())
}

fn store() -> TestDir {
    let dir = TestDir::new("tag-drafts-store");
    drafts::set_dir(dir.to_path_buf());
    dir
}

fn saved(store: &TestDir) -> usize {
    std::fs::read_dir(&**store).expect("lists").count()
}

#[test]
fn an_edit_survives_closing_the_window_and_comes_back_on_restore() {
    let store = store();
    let (dir, _listing, id) = album("tag-drafts-restore");
    open(&id, false).expect("opens");
    edit(&id, vec![set_title(&dir, "a.mp3", "Typed by hand")]).expect("edits");
    assert_eq!(saved(&store), 1, "one file was edited");

    close(&id);
    let reopened = open(&id, false).expect("opens again");
    assert_eq!(reopened.drafts, 1);
    assert!(!reopened.dirty, "nothing is applied until asked");

    let restored = drafts::restore(&id).expect("restores");
    assert_eq!(restored.drafts, 0);
    assert!(restored.dirty);
    assert_eq!(title_of(&restored, &dir).as_deref(), Some("Typed by hand"));
    assert_eq!(saved(&store), 1, "still unwritten, so still kept");

    let undone = undo_edit(&id).expect("undoes");
    assert!(!undone.dirty);
    assert_eq!(saved(&store), 0, "nothing unwritten, nothing kept");
    close(&id);
}

#[test]
fn a_write_drops_the_draft() {
    let store = store();
    let (dir, _listing, id) = album("tag-drafts-written");
    open(&id, false).expect("opens");
    edit(&id, vec![set_title(&dir, "a.mp3", "Written")]).expect("edits");
    let (_, pending) = super::session::pending(&id, &|_| false).expect("lists");
    let written: Vec<_> = pending.into_iter().map(|p| (p.path, p.tags)).collect();
    for (path, tags) in &written {
        cmdr_tags::write_tags(path, tags, &cmdr_tags::WriteOptions::default()).expect("writes");
    }
    mark_written(&id, written);
    assert_eq!(saved(&store), 0);
    close(&id);
}

#[test]
fn discard_forgets_the_drafts() {
    let store = store();
    let (dir, _listing, id) = album("tag-drafts-discard");
    open(&id, false).expect("opens");
    edit(&id, vec![set_title(&dir, "a.mp3", "Unwanted")]).expect("edits");
    close(&id);
    open(&id, false).expect("opens again");
    assert_eq!(drafts::discard(&id).expect("discards").drafts, 0);
    assert_eq!(saved(&store), 0);
    close(&id);
}

#[test]
fn a_new_edit_keeps_the_offered_one() {
    let _store = store();
    let (dir, _listing, id) = album("tag-drafts-merge");
    open(&id, false).expect("opens");
    edit(&id, vec![set_title(&dir, "a.mp3", "Old work")]).expect("edits");
    close(&id);
    open(&id, false).expect("opens again");
    edit(
        &id,
        vec![TagEdit::SetAll {
            field: TagField::Album,
            values: vec!["New album".into()],
        }],
    )
    .expect("edits before answering the offer");
    close(&id);

    open(&id, false).expect("opens a third time");
    let restored = drafts::restore(&id).expect("restores");
    assert_eq!(title_of(&restored, &dir).as_deref(), Some("Old work"));
    close(&id);
}

#[test]
fn a_moved_folder_still_finds_its_drafts() {
    let _store = store();
    let (dir, _listing, id) = album("tag-drafts-moved-from");
    open(&id, false).expect("opens");
    edit(&id, vec![set_title(&dir, "a.mp3", "Moved with me")]).expect("edits");
    close(&id);

    let (moved, _moved_listing, moved_id) = album("tag-drafts-moved-to");
    // The same file under another folder: a move keeps its size and modification time.
    let from = dir.join("a.mp3");
    let to = moved.join("a.mp3");
    std::fs::copy(&from, &to).expect("copies");
    let stamp = std::fs::metadata(&from).expect("stats").modified().expect("has a time");
    std::fs::File::options()
        .write(true)
        .open(&to)
        .expect("opens")
        .set_modified(stamp)
        .expect("keeps the time");

    assert_eq!(open(&moved_id, false).expect("opens").drafts, 1);
    close(&moved_id);
}
