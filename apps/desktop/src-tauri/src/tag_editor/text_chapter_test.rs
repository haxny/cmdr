//! The chapter list (built-in "Kapitola N. - část M. - X → Kapitola NN X - MM"), the closing-dot strip and the number
//! padding in Replace and in Clean up's Text group, on the audiobook titles they were made for.

use cmdr_tags::tools::{PadNumbers, PadScope};
use cmdr_tags::{FileTags, TagField};

use super::replace_presets::{PresetList, seed_in};
use super::session::{close, edit, open};
use super::session_test::{album, set_title};
use super::text_tools::{ReplaceStep, TagTextTool, apply_steps, run};
use super::view::TagEditorView;
use crate::multi_rename::session::close as close_rename;

const TITLES: [&str; 4] = [
    "Kapitola 1. - Sydney, Andrew Kensington a tři hvězdičky",
    "Kapitola 2. - část 1. - Tasmánský čert, klaun a Švédka",
    "Kapitola 10. - část 1. - Velký moosky pozírák, Mr. Bean a další pacient",
    "Kapitola 11. - Poprava a Birgitta se svléká",
];

fn title_files(titles: &[&str]) -> Vec<FileTags> {
    titles
        .iter()
        .map(|title| {
            let mut tags = FileTags::default();
            tags.fields.insert(TagField::Title, vec![(*title).to_string()]);
            tags
        })
        .collect()
}

fn titles_of(files: &[FileTags]) -> Vec<&str> {
    files.iter().map(|f| f.fields[&TagField::Title][0].as_str()).collect()
}

fn chapter_steps() -> Vec<ReplaceStep> {
    let mut list = PresetList::default();
    seed_in(&mut list, 200);
    list.entries
        .into_iter()
        .find(|p| p.name.starts_with("Kapitola N."))
        .expect("the chapter list is a built-in")
        .steps
}

fn run_titles(titles: &[&str]) -> Vec<String> {
    let out = apply_steps(&title_files(titles), &chapter_steps()).expect("the list compiles");
    titles_of(&out).into_iter().map(str::to_string).collect()
}

#[test]
fn the_chapter_list_turns_the_four_audiobook_titles_into_order_dash_part() {
    assert_eq!(
        run_titles(&TITLES),
        [
            "Kapitola 01 Sydney, Andrew Kensington a tři hvězdičky",
            "Kapitola 02 Tasmánský čert, klaun a Švédka - 01",
            "Kapitola 10 Velký moosky pozírák, Mr. Bean a další pacient - 01",
            "Kapitola 11 Poprava a Birgitta se svléká",
        ]
    );
}

#[test]
fn the_chapter_list_then_remove_diacritics_gives_the_plain_form() {
    let out = apply_steps(&title_files(&TITLES[1..2]), &chapter_steps()).expect("compiles");
    let plain = cmdr_tags::text::remove_diacritics(titles_of(&out)[0]);
    assert_eq!(plain, "Kapitola 02 Tasmansky cert, klaun a Svedka - 01");
}

#[test]
fn the_chapter_list_copes_with_a_closing_dot_ascii_cast_capitals_and_extra_blanks() {
    assert_eq!(
        run_titles(&[
            "Kapitola 3. - Poprava.",
            "KAPITOLA 4. - CAST 2. - Konec  ",
            "  Kapitola 5 - cast 3 - A tak dále...",
            "Kapitola 6. – část 2. – Pomlčka",
        ]),
        [
            "Kapitola 03 Poprava",
            "Kapitola 04 Konec - 02",
            "Kapitola 05 A tak dále... - 03",
            "Kapitola 06 Pomlčka - 02",
        ]
    );
}

#[test]
fn the_chapter_list_leaves_other_titles_alone_and_is_idempotent() {
    let other = ["Úvod", "Kapitola bez čísla", "Rok 1984. Poznámky"];
    let once = run_titles(&other);
    assert_eq!(once, ["Úvod", "Kapitola bez čísla", "Rok 1984. Poznámky"]);
    let done = run_titles(&["Kapitola 02 Tasmánský čert, klaun a Švédka - 01"]);
    assert_eq!(done, ["Kapitola 02 Tasmánský čert, klaun a Švédka - 01"]);
}

#[test]
fn a_step_may_only_strip_or_pad_with_no_search() {
    let step = |dot: bool, pad: Option<PadNumbers>| ReplaceStep {
        fields: Some(vec![TagField::Title]),
        search: String::new(),
        replace: String::new(),
        case_sensitive: false,
        first_only: false,
        regex: false,
        strip_trailing_dot: dot,
        pad_numbers: pad,
    };
    let two = Some(PadNumbers {
        digits: 2,
        scope: PadScope::Field,
    });
    let files = title_files(&["Kapitola 1. Hotovo.", "Cast 10"]);
    let out = apply_steps(&files, &[step(true, None)]).unwrap();
    assert_eq!(titles_of(&out), ["Kapitola 1. Hotovo", "Cast 10"]);
    let out = apply_steps(&files, &[step(false, two)]).unwrap();
    assert_eq!(titles_of(&out), ["Kapitola 01. Hotovo.", "Cast 10"]);
    let out = apply_steps(&files, &[step(false, None)]).unwrap();
    assert_eq!(
        titles_of(&out),
        ["Kapitola 1. Hotovo.", "Cast 10"],
        "nothing to do is no change"
    );
}

fn titles(view: &TagEditorView) -> Vec<Option<&str>> {
    view.tracks.iter().map(|row| row.title.as_deref()).collect()
}

#[test]
fn replace_can_pad_and_strip_in_one_undoable_run() {
    let (dir, _listing, id) = album("tag-chapter-replace");
    open(&id, false).expect("opens");
    edit(
        &id,
        vec![
            set_title(&dir, "a.mp3", "Kapitola 2. Konec."),
            set_title(&dir, "b.mp3", "Kapitola 10. Zacatek"),
        ],
    )
    .expect("edits");
    let tool = TagTextTool::Replace {
        fields: vec![TagField::Title],
        search: "Kapitola".to_string(),
        replace: "Kap".to_string(),
        case_sensitive: false,
        first_only: false,
        regex: false,
        strip_trailing_dot: true,
        pad_numbers: Some(PadNumbers {
            digits: 2,
            scope: PadScope::First,
        }),
    };
    let view = run(&id, tool, None).expect("runs");
    assert_eq!(
        titles(&view),
        vec![Some("Kap 02. Konec"), Some("Kap 10. Zacatek"), Some("Gamma")]
    );
    let undone = super::history::undo_edit(&id).expect("undoes");
    assert_eq!(titles(&undone)[0], Some("Kapitola 2. Konec."));
    close(&id);
    close_rename(&id);
}

#[test]
fn clean_ups_text_group_strips_pads_and_then_removes_diacritics_in_that_order() {
    let (dir, _listing, id) = album("tag-chapter-text");
    open(&id, false).expect("opens");
    edit(
        &id,
        vec![
            set_title(&dir, "a.mp3", "Kapitola 2 Tasmánský čert - 1."),
            set_title(&dir, "b.mp3", "Kapitola 11 Švédka"),
        ],
    )
    .expect("edits");
    let tool = TagTextTool::Text {
        fields: vec![TagField::Title],
        mojibake_fields: vec![],
        strip_trailing_dot: true,
        pad_numbers: Some(PadNumbers {
            digits: 2,
            scope: PadScope::Field,
        }),
        greek_to_latin: false,
        remove_diacritics: true,
        normalize_unicode: false,
    };
    let view = run(&id, tool, None).expect("runs");
    assert_eq!(
        titles(&view),
        vec![
            Some("Kapitola 02 Tasmansky cert - 01"),
            Some("Kapitola 11 Svedka"),
            Some("Gamma")
        ]
    );
    close(&id);
    close_rename(&id);
}

#[test]
fn a_list_saved_before_padding_existed_still_loads() {
    let old =
        r#"{"fields":["title"],"search":"a","replace":"b","caseSensitive":false,"firstOnly":false,"regex":false}"#;
    let step: ReplaceStep = serde_json::from_str(old).expect("an old saved step loads");
    assert!(!step.strip_trailing_dot && step.pad_numbers.is_none());
}

#[test]
fn a_title_that_is_only_a_dot_is_never_emptied_by_the_chapter_list() {
    assert_eq!(run_titles(&["."]), ["."]);
}
