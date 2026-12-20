//! The Czech encoding repair: the rule over plain strings, the preview and the tool over a real tag session.

use cmdr_listing::testing::TestListingGuard;
use cmdr_tags::TagField;

use super::czech_encoding::{EncodingFixPick, changed_letters, fix_czech, preview};
use super::session::{TagEdit, close, edit, open};
use super::session_test::{album, path_of, set_title};
use super::text_tools::{TagTextTool, run};
use crate::multi_rename::session::close as close_rename;
use crate::test_support::TestDir;

#[test]
fn repairs_cp1250_read_as_cp1252() {
    assert_eq!(fix_czech("Uèeò").as_deref(), Some("Učeň"));
    assert_eq!(fix_czech("Koneènì").as_deref(), Some("Konečně"));
    assert_eq!(fix_czech("Bouøe").as_deref(), Some("Bouře"));
    assert_eq!(fix_czech("Støíbrny").as_deref(), Some("Stříbrny"));
    assert_eq!(fix_czech("Èas").as_deref(), Some("Čas"));
    assert_eq!(fix_czech("Šárka Uèeò").as_deref(), Some("Šárka Učeň"));
}

#[test]
fn leaves_french_and_german_text_alone() {
    for value in [
        "Harry Potter à L'école des Sorciers",
        "Prince de Sang-Mêlé",
        "Phénix",
        "Müller",
        "Øresund",
        "Učeň",
        "plain ascii",
    ] {
        assert_eq!(fix_czech(value), None, "{value}");
    }
}

#[test]
fn leaves_text_cp1252_cannot_hold_alone() {
    assert_eq!(fix_czech("Učeň Uèeò"), None);
}

#[test]
fn a_single_changed_letter_is_proposed_but_counts_as_one() {
    // "Hélène", "Crème", "où", "naïve" and "Così" read as Czech after the repair too, so they are listed, but a lone
    // changed character is too weak to tick: `preview` starts such a row unticked.
    for (value, fixed) in [("Hélène", "Hélčne"), ("où", "oů"), ("Così", "Cosě")] {
        assert_eq!(fix_czech(value).as_deref(), Some(fixed), "{value}");
        assert_eq!(changed_letters(value, fixed), 1, "{value}");
    }
    assert_eq!(changed_letters("Uèeò", "Učeň"), 2);
    // The same letter twice is still one different character.
    assert_eq!(changed_letters("èè", "čč"), 1);
}

fn session_with_titles(tag: &str) -> (TestDir, TestListingGuard, String) {
    let (dir, listing, id) = album(tag);
    open(&id, false).expect("opens");
    edit(
        &id,
        vec![
            set_title(&dir, "a.mp3", "Uèeò"),
            TagEdit::SetOne {
                path: path_of(&dir, "b.mp3"),
                field: TagField::Album,
                values: vec!["Kniha".to_string()],
            },
            TagEdit::SetOne {
                path: path_of(&dir, "c.mp3"),
                field: TagField::Comment,
                values: vec!["Phénix".to_string()],
            },
        ],
    )
    .expect("edits");
    (dir, listing, id)
}

#[test]
fn preview_lists_only_values_that_change() {
    let (_dir, _listing, id) = session_with_titles("tag-czech-preview");
    let rows = preview(&id, &[TagField::Title, TagField::Album, TagField::Comment], None).expect("previews");
    assert_eq!(rows.len(), 1);
    let row = rows.first().expect("one row");
    assert_eq!((row.before.as_str(), row.after.as_str()), ("Uèeò", "Učeň"));
    assert_eq!(row.field, TagField::Title);
    assert_eq!(row.file_name, "a.mp3");
    assert!(row.ticked, "two different characters change, so the row starts ticked");
    close(&id);
    close_rename(&id);
}

#[test]
fn the_tool_changes_exactly_what_the_preview_listed_as_one_undo_step() {
    let (_dir, _listing, id) = session_with_titles("tag-czech-tool");
    let rows = preview(&id, &[TagField::Title], None).expect("previews");
    let view = run(
        &id,
        TagTextTool::FixCzechEncoding {
            fields: vec![TagField::Title],
            only: None,
        },
        None,
    )
    .expect("runs");
    let titles: Vec<_> = view.tracks.iter().map(|row| row.title.as_deref()).collect();
    assert_eq!(rows.len(), 1);
    assert_eq!(titles[0], Some("Učeň"));
    let undone = super::history::undo_edit(&id).expect("undoes");
    assert_eq!(undone.tracks[0].title.as_deref(), Some("Uèeò"), "one undo restores it");
    close(&id);
    close_rename(&id);
}

#[test]
fn only_the_ticked_rows_are_applied() {
    let (dir, _listing, id) = session_with_titles("tag-czech-only");
    let none = run(
        &id,
        TagTextTool::FixCzechEncoding {
            fields: vec![TagField::Title],
            only: Some(Vec::new()),
        },
        None,
    )
    .expect("runs");
    assert_eq!(none.tracks[0].title.as_deref(), Some("Uèeò"));
    let picked = run(
        &id,
        TagTextTool::FixCzechEncoding {
            fields: vec![TagField::Title],
            only: Some(vec![EncodingFixPick {
                path: path_of(&dir, "a.mp3"),
                field: TagField::Title,
                before: "Uèeò".to_string(),
            }]),
        },
        None,
    )
    .expect("runs");
    assert_eq!(picked.tracks[0].title.as_deref(), Some("Učeň"));
    close(&id);
    close_rename(&id);
}
