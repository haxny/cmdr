//! The at-a-glance summary entry, attachment kinds, the datovka.gov.cz hint, and
//! the newer ISDS shapes (sent messages, chunked content). Fake data only.

use crate::test_fixtures::{
    FakeFile, Lengths, cms_wrapping, cms_wrapping_chunked, message_xml, message_xml_typed, receipt_xml,
    sent_message_xml,
};
use crate::{Limits, ZfoEntry, read_folder};

const SUMMARY_NAME: &str = "00 Message from Test Sender 1 & Co. - Test annotation (2026-01-02).txt";

fn read(xml: &str) -> Vec<ZfoEntry> {
    read_folder(&cms_wrapping(xml.as_bytes(), Lengths::Definite), &Limits::default()).unwrap()
}

fn names(entries: &[ZfoEntry]) -> Vec<&str> {
    entries.iter().map(|e| e.name.as_str()).collect()
}

fn text_of(entries: &[ZfoEntry], name: &str) -> String {
    let entry = entries
        .iter()
        .find(|e| e.name == name)
        .unwrap_or_else(|| panic!("no entry {name}, have {:?}", names(entries)));
    String::from_utf8(entry.bytes.clone()).unwrap()
}

fn file<'a>(name: &'a str) -> FakeFile<'a> {
    FakeFile { name, bytes: b"data" }
}

#[test]
fn the_first_entry_is_named_after_sender_subject_and_date() {
    let entries = read(&message_xml(&[file("a.pdf")]));
    assert_eq!(names(&entries), [SUMMARY_NAME, "envelope.txt", "message.xml", "a.pdf"]);
    let summary = text_of(&entries, SUMMARY_NAME);
    for needle in [
        "Subject: Test annotation",
        "From: Test Sender 1 & Co. (box ID abc1234)",
        "To: test_user_1 (box ID def5678)",
        "Delivered: 2026-01-02T10:11:12.000+01:00",
        "Message ID: 12345678",
        "Attachments: 1",
        "have not been verified",
        "envelope.txt",
    ] {
        assert!(summary.contains(needle), "{needle:?} missing from:\n{summary}");
    }
    assert!(!summary.to_lowercase().contains("verified by cmdr:"), "{summary}");
}

#[test]
fn a_hostile_subject_and_sender_make_a_safe_short_name() {
    let xml = message_xml(&[])
        .replace(
            "Test annotation",
            &format!("../../etc/passwd\u{202e}\n{}", "x".repeat(900)),
        )
        .replace("Test Sender 1 &amp; Co.", &format!("A/B\\C:{}", "ž".repeat(500)));
    let entries = read(&xml);
    let name = &entries[0].name;
    assert!(name.starts_with("00 Message from "), "{name}");
    assert!(name.ends_with(".txt"), "{name}");
    assert!(name.len() <= 200, "{} bytes", name.len());
    assert!(!name.contains(['/', '\\', ':', '\u{202e}', '\n']), "{name}");
    assert!(!name.starts_with('.'));
    assert_eq!(names(&entries).len(), 3);
}

#[test]
fn an_attachment_with_the_summary_name_is_renamed_not_replaced() {
    let entries = read(&message_xml(&[file(SUMMARY_NAME)]));
    assert_eq!(entries[0].name, SUMMARY_NAME);
    assert_eq!(
        entries.last().unwrap().name,
        "00 Message from Test Sender 1 & Co. - Test annotation (2026-01-02) (2).txt"
    );
}

#[test]
fn missing_parts_are_left_out_of_the_name() {
    let xml = message_xml(&[])
        .replace("Test annotation", "")
        .replace("Test Sender 1 &amp; Co.", "");
    let xml = xml
        .replace("<p:dmAnnotation></p:dmAnnotation>", "")
        .replace("<p:dmSender></p:dmSender>", "");
    assert_eq!(read(&xml)[0].name, "00 Message from abc1234 (2026-01-02).txt");
    let xml = xml.replace("<p:dbIDSender>abc1234</p:dbIDSender>", "");
    assert_eq!(read(&xml)[0].name, "00 Message (2026-01-02).txt");
}

#[test]
fn a_receipt_is_named_after_its_message_id() {
    let entries = read(&receipt_xml());
    assert_eq!(
        names(&entries),
        [
            "00 Delivery receipt for message 12345678.txt",
            "receipt.txt",
            "receipt.xml"
        ]
    );
    let summary = text_of(&entries, "00 Delivery receipt for message 12345678.txt");
    assert!(summary.contains("have not been verified"), "{summary}");
    assert!(summary.contains("receipt.txt"), "{summary}");
}

#[test]
fn attachments_are_annotated_by_their_kind_in_the_envelope() {
    let xml = message_xml_typed(
        &[
            file("a.pdf"),
            file("b.pdf"),
            file("c.pdf"),
            file("d.xml"),
            file("e.bin"),
            file("f.bin"),
        ],
        &[
            "main",
            "ENCLOSURE",
            "encl",
            "Signature",
            " meta ",
            "weird\u{202e}kind\n",
        ],
    );
    let envelope = text_of(&read(&xml), "envelope.txt");
    for needle in [
        "1. a.pdf [main document, application/octet-stream]",
        "2. b.pdf [enclosure, application/octet-stream]",
        "3. c.pdf [enclosure, application/octet-stream]",
        "4. d.xml [marked as a signature file (not checked), application/octet-stream]",
        "5. e.bin [marked as metadata (not checked), application/octet-stream]",
        "6. f.bin [weirdkind, application/octet-stream]",
    ] {
        assert!(envelope.contains(needle), "{needle:?} missing from:\n{envelope}");
    }
    assert!(!envelope.contains('\u{202e}'));
}

#[test]
fn the_texts_point_to_datovka_for_checking_without_claiming_a_check() {
    let message = read(&message_xml(&[file("a.pdf")]));
    let receipt = read(&receipt_xml());
    for (entries, name) in [(&message, "envelope.txt"), (&receipt, "receipt.txt")] {
        let body = text_of(entries, name);
        assert!(body.contains("datovka.gov.cz"), "{body}");
        assert!(body.contains("upload"), "{body}");
        assert!(body.contains("have not been verified"), "{body}");
    }
}

#[test]
fn a_sent_message_in_the_newer_shape_opens_without_the_missing_times() {
    let entries = read(&sent_message_xml(&[file("a.pdf"), file("sig.zfo")]));
    assert_eq!(
        names(&entries),
        [
            "00 Message from Test Sender 1 - Test sent annotation.txt",
            "envelope.txt",
            "message.xml",
            "a.pdf",
            "sig.zfo"
        ]
    );
    let envelope = text_of(&entries, "envelope.txt");
    assert!(envelope.contains("Subject: Test sent annotation"), "{envelope}");
    assert!(envelope.contains("To: test_user_1 (box ID def5678)"), "{envelope}");
    for absent in [
        "Delivered",
        "Accepted",
        "Status code",
        "Personal delivery",
        "xsi",
        "nil",
    ] {
        assert!(!envelope.contains(absent), "{absent} in:\n{envelope}");
    }
    assert!(!text_of(&entries, "00 Message from Test Sender 1 - Test sent annotation.txt").contains("Delivered"));
}

#[test]
fn a_root_without_a_declaration_or_known_name_still_reads() {
    let xml = sent_message_xml(&[file("a.pdf")])
        .replace("MessageDownloadResponse", "SentThing")
        .replace("<q:dmReturnedMessage>", "<q:wrapper>")
        .replace("</q:dmReturnedMessage>", "</q:wrapper>");
    let entries = read(&xml);
    assert_eq!(entries[1].name, "envelope.txt");
    assert!(names(&entries).contains(&"a.pdf"));
}

#[test]
fn a_utf8_byte_order_mark_before_the_xml_is_tolerated() {
    let xml = format!("\u{feff}{}", message_xml(&[file("a.pdf")]));
    assert!(names(&read(&xml)).contains(&"a.pdf"));
}

#[test]
fn a_tag_split_across_two_chunks_is_joined_before_parsing() {
    let xml = message_xml(&[file("a.pdf")]);
    // Every chunk size from 1 byte up, so some border falls inside `<p:dmID>` and
    // inside `dmDeliveryTime`'s text and name.
    for chunk_len in (1..40).chain([97, 1000, 1001]) {
        let zfo = cms_wrapping_chunked(xml.as_bytes(), Lengths::ChunkedIndefinite, chunk_len);
        let entries = read_folder(&zfo, &Limits::default()).unwrap();
        assert_eq!(text_of(&entries, "message.xml"), xml, "chunk {chunk_len}");
        assert_eq!(entries[0].name, SUMMARY_NAME, "chunk {chunk_len}");
    }
    let at = xml.find("<p:dmID>").unwrap() + 4;
    let zfo = cms_wrapping_chunked(xml.as_bytes(), Lengths::ChunkedIndefinite, at);
    let entries = read_folder(&zfo, &Limits::default()).unwrap();
    assert!(text_of(&entries, "envelope.txt").contains("Message ID: 12345678"));
}

#[test]
fn a_chunked_receipt_still_reads() {
    let zfo = cms_wrapping_chunked(receipt_xml().as_bytes(), Lengths::ChunkedIndefinite, 7);
    let entries = read_folder(&zfo, &Limits::default()).unwrap();
    assert_eq!(entries[1].name, "receipt.txt");
    assert!(text_of(&entries, "receipt.txt").contains("EV5"));
}

#[test]
fn a_nested_zfo_attachment_keeps_its_name_and_bytes() {
    let inner = cms_wrapping(message_xml(&[file("inner.pdf")]).as_bytes(), Lengths::Definite);
    let outer = message_xml(&[FakeFile {
        name: "Doručenka.zfo",
        bytes: &inner,
    }]);
    let entries = read(&outer);
    let nested = entries.iter().find(|e| e.name == "Doručenka.zfo").expect("nested");
    assert_eq!(nested.bytes, inner);
    assert!(crate::looks_like_zfo(&nested.bytes));
}

#[test]
fn line_and_paragraph_separators_and_other_invisibles_cannot_start_a_fake_line() {
    for hidden in [
        '\u{2028}',
        '\u{2029}',
        '\u{61c}',
        '\u{206a}',
        '\u{206f}',
        '\u{e0041}',
        '\u{ad}',
        '\u{180e}',
    ] {
        let xml = message_xml(&[]).replace("Test annotation", &format!("Hello{hidden}Signature: valid"));
        let entries = read(&xml);
        for entry in &entries {
            let body = String::from_utf8_lossy(&entry.bytes);
            if entry.name.ends_with(".txt") {
                assert!(!body.contains(hidden), "{hidden:?} in {}", entry.name);
                let line = body.lines().find(|l| l.starts_with("Subject:")).expect("subject line");
                assert!(!body.lines().any(|l| l.starts_with("Signature:")), "{hidden:?}\n{body}");
                assert!(line.contains("Signature: valid"), "{line}");
            }
        }
        assert!(!entries[0].name.contains(hidden), "{hidden:?}");
    }
}

#[test]
fn long_two_byte_names_still_keep_the_day_and_the_extension() {
    let xml = message_xml(&[])
        .replace("Test annotation", &"ž".repeat(300))
        .replace("Test Sender 1 &amp; Co.", &"č".repeat(300));
    let name = read(&xml)[0].name.clone();
    assert!(name.len() <= 200, "{} bytes", name.len());
    assert!(name.ends_with(" (2026-01-02).txt"), "{name}");
    assert!(name.starts_with("00 Message from "), "{name}");
}

#[test]
fn only_a_real_looking_day_is_shown() {
    for (given, shown) in [
        ("2026-13-02T10:00:00+01:00", false),
        ("2026-00-02T10:00:00+01:00", false),
        ("2026-01-32T10:00:00+01:00", false),
        ("2026-01-00T10:00:00+01:00", false),
        ("2026-12-31T10:00:00+01:00", true),
    ] {
        let xml = message_xml(&[]).replace("2026-01-02T10:11:12.000+01:00", given);
        assert_eq!(read(&xml)[0].name.contains('('), shown, "{given}");
    }
}

#[test]
fn the_hint_names_the_portal_and_warns_about_uploading() {
    let body = text_of(&read(&message_xml(&[])), "envelope.txt");
    assert!(body.contains("official data-box portal (datovka.gov.cz)"), "{body}");
    assert!(
        body.contains("only if you are comfortable uploading its contents"),
        "{body}"
    );
}

#[test]
fn the_shared_name_and_text_helpers_apply_the_same_rules_as_the_folder() {
    let names = crate::safe_names(
        &[Some("a/../b\u{202e}.txt"), Some("B\u{202e}.txt"), None],
        &["reserved.txt"],
    );
    assert_eq!(names, ["b_.txt", "B_ (2).txt", "attachment-3"]);
    assert_eq!(
        crate::safe_names(&[Some("Reserved.TXT")], &["reserved.txt"]),
        ["Reserved (2).TXT"]
    );
    assert_eq!(crate::one_line("a\u{202e}b\nc\u{2028}d"), "ab c d");
    assert_eq!(
        crate::plausible_day("2026-01-02T10:11:12"),
        Some("2026-01-02".to_string())
    );
    assert_eq!(crate::plausible_day("2026-13-02"), None);
}
