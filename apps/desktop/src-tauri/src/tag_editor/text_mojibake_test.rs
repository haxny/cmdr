//! "Fix broken Czech characters" over a real tag session: the repair through the Text tool, the view's summary
//! for the notice and the Clean up preview, the order against Remove diacritics, and one undo step.

use cmdr_tags::TagField;

use super::history::undo_edit;
use super::session::{close, edit, open, set_view_scope};
use super::session_test::{album, path_of, set_title};
use super::text_tools::{TagTextTool, run};
use super::view::TagEditorView;
use crate::multi_rename::session::close as close_rename;

fn titles(view: &TagEditorView) -> Vec<Option<&str>> {
    view.tracks.iter().map(|row| row.title.as_deref()).collect()
}

fn fix(fields: &[TagField], diacritics: bool) -> TagTextTool {
    TagTextTool::Text {
        fields: fields.to_vec(),
        mojibake_fields: fields.to_vec(),
        strip_trailing_dot: false,
        pad_numbers: None,
        greek_to_latin: false,
        remove_diacritics: diacritics,
        normalize_unicode: false,
    }
}

#[test]
fn the_repair_rewrites_broken_titles_and_leaves_right_ones() {
    let (dir, _listing, id) = album("tag-mojibake-fix");
    open(&id, false).expect("opens");
    edit(
        &id,
        vec![
            set_title(&dir, "a.mp3", "Tasmánský èert"),
            set_title(&dir, "b.mp3", "Skokanská vìž"),
            set_title(&dir, "c.mp3", "Už správně: čert"),
        ],
    )
    .expect("edits");
    let view = run(&id, fix(&[TagField::Title], false), None).expect("runs");
    assert_eq!(
        titles(&view),
        vec![Some("Tasmánský čert"), Some("Skokanská věž"), Some("Už správně: čert")]
    );
    close(&id);
    close_rename(&id);
}

#[test]
fn the_repair_runs_before_remove_diacritics_so_the_result_is_plain_ascii_czech() {
    let (dir, _listing, id) = album("tag-mojibake-order");
    open(&id, false).expect("opens");
    edit(&id, vec![set_title(&dir, "a.mp3", "Tasmánský èert")]).expect("edits");
    let view = run(&id, fix(&[TagField::Title], true), None).expect("runs");
    assert_eq!(titles(&view)[0], Some("Tasmansky cert"));
    close(&id);
    close_rename(&id);
}

#[test]
fn the_view_summarizes_what_a_repair_would_change_and_is_clean_after_it() {
    let (dir, _listing, id) = album("tag-mojibake-view");
    let view = open(&id, false).expect("opens");
    assert_eq!(view.mojibake.count, 0);
    assert!(!view.mojibake.strong && view.mojibake.fields.is_empty() && view.mojibake.samples.is_empty());
    let view = edit(&id, vec![set_title(&dir, "a.mp3", "Skokanská vì\u{9e}")]).expect("edits");
    assert_eq!(view.mojibake.count, 1);
    assert!(view.mojibake.strong, "a control char is conclusive");
    assert_eq!(view.mojibake.fields, vec![TagField::Title]);
    assert_eq!(view.mojibake.samples[0].before, "Skokanská vì\u{9e}");
    assert_eq!(view.mojibake.samples[0].after, "Skokanská věž");
    let view = run(&id, fix(&[TagField::Title], false), None).expect("runs");
    assert_eq!(view.mojibake.count, 0, "nothing left to offer");
    close(&id);
    close_rename(&id);
}

#[test]
fn the_repair_is_one_undo_step() {
    let (dir, _listing, id) = album("tag-mojibake-undo");
    open(&id, false).expect("opens");
    edit(&id, vec![set_title(&dir, "a.mp3", "Tasmánský èert")]).expect("edits");
    let ran = run(&id, fix(&[TagField::Title], false), None).expect("runs");
    assert_eq!(titles(&ran)[0], Some("Tasmánský čert"));
    let undone = undo_edit(&id).expect("undoes the repair");
    assert_eq!(titles(&undone)[0], Some("Tasmánský èert"), "the broken text comes back");
    close(&id);
    close_rename(&id);
}

#[test]
fn only_the_chosen_fields_are_repaired() {
    let (dir, _listing, id) = album("tag-mojibake-fields");
    open(&id, false).expect("opens");
    edit(&id, vec![set_title(&dir, "a.mp3", "Tasmánský èert")]).expect("edits");
    let view = run(&id, fix(&[TagField::Album], false), None).expect("runs");
    assert_eq!(titles(&view)[0], Some("Tasmánský èert"));
    close(&id);
    close_rename(&id);
}

#[test]
fn the_summary_counts_the_selected_tracks_and_fields_alone() {
    let (dir, _listing, id) = album("tag-mojibake-scope");
    open(&id, false).expect("opens");
    edit(
        &id,
        vec![
            set_title(&dir, "a.mp3", "Tasmánský èert"),
            set_title(&dir, "b.mp3", "Skokanská vì\u{9e}"),
        ],
    )
    .expect("edits");
    let all = set_view_scope(&id, None).expect("all");
    assert_eq!(all.mojibake.count, 2);
    assert_eq!(all.mojibake.by_field.len(), 1);
    let one = set_view_scope(&id, Some(vec![path_of(&dir, "a.mp3")])).expect("one track");
    assert_eq!(one.mojibake.count, 1);
    assert_eq!(one.mojibake.samples[0].before, "Tasmánský èert");
    close(&id);
    close_rename(&id);
}
