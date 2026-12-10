//! Czech text that was written as Windows-1250 bytes under a Latin-1 label and read back as Latin-1
//! (`čert` shows as `èert`): what the fix recognizes, what it leaves alone, and a synthetic MP3 whose
//! ID3v2.3 Latin-1 frame holds such bytes, through read, fix, write, read and undo.

use std::collections::BTreeMap;

use lofty::TextEncoding;
use lofty::id3::v2::{Frame, FrameId, Id3v2Tag, TextInformationFrame};

use crate::model::{FileTags, TagField};
use crate::mojibake::{fix_czech_mojibake, mojibake_report};
use crate::read::read_tags;
use crate::test_files::write_mp3;
use crate::tools::fix_mojibake;
use crate::write::write_tags;
use crate::write_test::{MUSIC, strings};

fn tags(pairs: &[(TagField, &str)]) -> FileTags {
    let mut fields = BTreeMap::new();
    for (field, value) in pairs {
        fields.insert(*field, vec![(*value).to_string()]);
    }
    FileTags {
        fields,
        ..FileTags::default()
    }
}

#[test]
fn the_user_examples_are_repaired() {
    assert_eq!(fix_czech_mojibake("Tasmánský èert").as_deref(), Some("Tasmánský čert"));
    assert_eq!(
        fix_czech_mojibake("Kapitola 2. - èást 1.").as_deref(),
        Some("Kapitola 2. - část 1.")
    );
    assert_eq!(fix_czech_mojibake("pøezdívaný").as_deref(), Some("přezdívaný"));
    // `ž` is 0x9E: a C1 control read as Latin-1 (invisible), `ž` read as Windows-1252 (what a screen shows).
    assert_eq!(fix_czech_mojibake("Skokanská vìž").as_deref(), Some("Skokanská věž"));
    assert_eq!(
        fix_czech_mojibake("Skokanská vì\u{9e}").as_deref(),
        Some("Skokanská věž")
    );
}

#[test]
fn a_windows_1252_reading_is_repaired_too() {
    // 0x8A, 0x9A, 0x8E, 0x9E read as Windows-1252 are Š š Ž ž, the same letters in Windows-1250.
    assert_eq!(
        fix_czech_mojibake("Švédka, èert, Žába, vìž").as_deref(),
        Some("Švédka, čert, Žába, věž")
    );
    // …but a Windows-1252 letter that 1250 reads differently (Œ is 1250's Ś) is no Czech text.
    assert_eq!(fix_czech_mojibake("Œuvres èert"), None);
}

#[test]
fn every_czech_letter_survives_the_round_trip() {
    let czech = "příliš žluťoučký kůň úpěl ďábelské ódy PŘÍLIŠ ŽLUŤOUČKÝ KŮŇ ÚPĚL ĎÁBELSKÉ ÓDY";
    // The Latin-1 reading of the Windows-1250 bytes.
    let broken: String = czech
        .chars()
        .map(|c| match c {
            'č' => 'è',
            'ď' => 'ï',
            'ě' => 'ì',
            'ň' => 'ò',
            'ř' => 'ø',
            'š' => '\u{9a}',
            'ť' => '\u{9d}',
            'ů' => 'ù',
            'ž' => '\u{9e}',
            'Č' => 'È',
            'Ď' => 'Ï',
            'Ě' => 'Ì',
            'Ň' => 'Ò',
            'Ř' => 'Ø',
            'Š' => '\u{8a}',
            'Ť' => '\u{8d}',
            'Ů' => 'Ù',
            'Ž' => '\u{8e}',
            other => other,
        })
        .collect();
    assert_eq!(fix_czech_mojibake(&broken).as_deref(), Some(czech));
}

#[test]
fn text_that_is_already_right_is_never_touched() {
    for text in [
        "Tasmánský čert",
        "příliš žluťoučký kůň",
        "Plain ASCII title",
        "",
        "Café Müller – Straße",
        "Zoë Kravitz",
        "Åsa Larsson",
        "Città di Così",
        "日本語のタイトル",
    ] {
        assert_eq!(fix_czech_mojibake(text), None, "{text}");
    }
}

#[test]
fn it_is_idempotent() {
    let once = fix_czech_mojibake("Tasmánský èert").unwrap();
    assert_eq!(fix_czech_mojibake(&once), None);
}

#[test]
fn a_nordic_name_is_not_turned_into_czech() {
    for text in ["Jo Nesbø", "Ørsted", "Bjørn Ulvaeus", "Jørgen"] {
        assert_eq!(fix_czech_mojibake(text), None, "{text}");
    }
}

#[test]
fn a_czech_word_with_only_an_o_stroke_is_repaired() {
    assert_eq!(fix_czech_mojibake("pøíklad").as_deref(), Some("příklad"));
}

#[test]
fn a_result_outside_the_czech_alphabet_means_it_was_not_mojibake() {
    // 0xA3 is `Ł` in Windows-1250, a letter Czech text doesn't use.
    assert_eq!(fix_czech_mojibake("£èert"), None);
    // 0x81 is undefined in Windows-1250.
    assert_eq!(fix_czech_mojibake("\u{81}èert"), None);
}

#[test]
fn text_with_characters_beyond_latin_1_is_left_alone() {
    assert_eq!(fix_czech_mojibake("èert – Δ"), None);
}

#[test]
fn the_tool_fixes_the_chosen_fields_only_and_never_mutates_its_input() {
    let files = [tags(&[
        (TagField::Title, "Tasmánský èert"),
        (TagField::Comment, "èert"),
    ])];
    let before = files.clone();
    let out = fix_mojibake(&files, &[TagField::Title]);
    assert_eq!(out[0].fields[&TagField::Title], strings(&["Tasmánský čert"]));
    assert_eq!(out[0].fields[&TagField::Comment], strings(&["èert"]));
    assert_eq!(files, before);
}

#[test]
fn the_report_lists_fields_samples_and_whether_the_evidence_is_strong() {
    let files = [
        tags(&[(TagField::Title, "Tasmánský èert"), (TagField::Artist, "Jo Nesbø")]),
        tags(&[(TagField::Title, "Skokanská vì\u{9e}")]),
    ];
    let report = mojibake_report(&files, &[TagField::Title, TagField::Artist]);
    assert_eq!(report.fields, vec![TagField::Title]);
    assert_eq!(report.count, 2);
    assert!(report.strong, "a C1 control is conclusive");
    assert_eq!(report.samples[0].before, "Tasmánský èert");
    assert_eq!(report.samples[0].after, "Tasmánský čert");
}

#[test]
fn one_french_word_is_not_strong_evidence() {
    let files = [tags(&[(TagField::Title, "très bien")])];
    let report = mojibake_report(&files, &[TagField::Title]);
    assert_eq!(report.count, 1);
    assert!(!report.strong);
}

#[test]
fn clean_files_report_nothing() {
    let files = [tags(&[(TagField::Title, "Tasmánský čert")])];
    let report = mojibake_report(&files, &[TagField::Title]);
    assert_eq!(report.count, 0);
    assert!(report.fields.is_empty() && report.samples.is_empty() && !report.strong);
}

/// A Latin-1 frame holding what a Windows tagger wrote: cp1250 bytes under the Latin-1 flag.
fn latin1_mp3(dir: &std::path::Path) -> std::path::PathBuf {
    let mut tag = Id3v2Tag::new();
    let frame = TextInformationFrame::new(
        FrameId::Valid(std::borrow::Cow::Borrowed("TIT2")),
        TextEncoding::Latin1,
        "Tasmánský èert, vì\u{9e}".to_owned(),
    );
    tag.insert(Frame::Text(frame));
    write_mp3(dir, "a.mp3", &tag)
}

#[test]
fn a_latin1_frame_with_windows_1250_bytes_reads_as_mojibake_and_the_fix_writes_proper_czech() {
    let dir = tempfile::tempdir().unwrap();
    let path = latin1_mp3(dir.path());
    let read = read_tags(&path).unwrap();
    assert_eq!(
        read.fields[&TagField::Title],
        strings(&["Tasmánský èert, vì\u{9e}"]),
        "the reader shows the bytes as Latin-1"
    );
    let fixed = fix_mojibake(std::slice::from_ref(&read), &[TagField::Title]).remove(0);
    assert_eq!(fixed.fields[&TagField::Title], strings(&["Tasmánský čert, věž"]));
    write_tags(&path, &fixed, &MUSIC).unwrap();
    let again = read_tags(&path).unwrap();
    assert_eq!(again.fields[&TagField::Title], strings(&["Tasmánský čert, věž"]));
    // A second run finds nothing to do.
    assert_eq!(fix_mojibake(std::slice::from_ref(&again), &[TagField::Title])[0], again);
}

#[test]
fn french_and_italian_accents_are_right_text() {
    for text in [
        "Così",
        "caffè",
        "più",
        "très",
        "è",
        "où",
        "Il caffè è buono",
        "Cosi è così",
    ] {
        assert_eq!(fix_czech_mojibake(text), None, "{text}");
    }
}

#[test]
fn three_values_of_one_letter_are_not_strong() {
    let files = [
        tags(&[(TagField::Title, "Tasmánský èert")]),
        tags(&[(TagField::Title, "Velký èert")]),
        tags(&[(TagField::Title, "Malý èert")]),
    ];
    assert!(!mojibake_report(&files, &[TagField::Title]).strong);
    let two_kinds = [
        files[0].clone(),
        files[1].clone(),
        tags(&[(TagField::Title, "Skokanská vìže")]),
    ];
    assert!(mojibake_report(&two_kinds, &[TagField::Title]).strong);
}
