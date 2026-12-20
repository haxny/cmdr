use crate::test_fixtures::{FakeFile, Lengths, base64_encode, cms_wrapping, message_xml, receipt_xml};
use crate::{Limits, ZfoEntry, ZfoError, looks_like_zfo, read_folder};

const SUMMARY: &str = "00 Message from Test Sender 1 & Co. - Test annotation (2026-01-02).txt";
const STYLES: [Lengths; 3] = [Lengths::Definite, Lengths::Indefinite, Lengths::ChunkedIndefinite];

fn file<'a>(name: &'a str, bytes: &'a [u8]) -> FakeFile<'a> {
    FakeFile { name, bytes }
}

fn zfo(files: &[FakeFile<'_>]) -> Vec<u8> {
    cms_wrapping(message_xml(files).as_bytes(), Lengths::Definite)
}

fn names(entries: &[ZfoEntry]) -> Vec<&str> {
    entries.iter().map(|e| e.name.as_str()).collect()
}

fn entry<'a>(entries: &'a [ZfoEntry], name: &str) -> &'a ZfoEntry {
    entries
        .iter()
        .find(|e| e.name == name)
        .unwrap_or_else(|| panic!("no entry {name}, have {:?}", names(entries)))
}

fn text(entries: &[ZfoEntry], name: &str) -> String {
    String::from_utf8(entry(entries, name).bytes.clone()).unwrap()
}

#[test]
fn a_message_with_two_czech_named_attachments_becomes_a_folder() {
    let czech_one = "Žádost o přezkoumání.pdf";
    let czech_two = "příloha č. 1 – ěščřžýáíé.txt";
    let files = [
        file(czech_one, b"%PDF fake one"),
        file(czech_two, "obsah přílohy".as_bytes()),
    ];
    for style in STYLES {
        let xml = message_xml(&files);
        let entries = read_folder(&cms_wrapping(xml.as_bytes(), style), &Limits::default()).unwrap();
        assert_eq!(
            names(&entries),
            [SUMMARY, "envelope.txt", "message.xml", czech_one, czech_two],
            "{style:?}"
        );
        assert_eq!(entry(&entries, "message.xml").bytes, xml.as_bytes());
        assert_eq!(entry(&entries, czech_one).bytes, b"%PDF fake one");
        assert_eq!(entry(&entries, czech_two).bytes, "obsah přílohy".as_bytes());
    }
}

#[test]
fn the_envelope_text_lists_the_envelope_and_the_attachments() {
    let entries = read_folder(&zfo(&[file("a.pdf", &[1; 1234])]), &Limits::default()).unwrap();
    let envelope = text(&entries, "envelope.txt");
    for needle in [
        "12345678",
        "abc1234",
        "def5678",
        "Test Sender 1 & Co.",
        "test_user_1",
        "Test annotation",
        "2026-01-02T10:11:12.000+01:00",
        "2026-01-03T09:00:00.000+01:00",
        "test_user_2",
        "Testova 1, 11000 Praha 1",
        "Testova 2, 60200 Brno",
        "Sender type: 10",
        "IDENT-S",
        "IDENT-R",
        "REF-2",
        "99/2001",
        "Delivered: 2026-01-02T10:11:12.000+01:00",
        "Status code: 6",
        "Attachment size: 12 kB",
        "Personal delivery: yes",
        "Substitute delivery allowed: no",
        "a.pdf",
        "1,234 bytes",
        "application/octet-stream",
    ] {
        assert!(envelope.contains(needle), "missing {needle:?} in:\n{envelope}");
    }
}

#[test]
fn the_envelope_says_the_signature_and_timestamp_are_not_verified_and_never_claims_otherwise() {
    let entries = read_folder(&zfo(&[]), &Limits::default()).unwrap();
    let envelope = text(&entries, "envelope.txt");
    assert!(
        envelope.contains("signature and time stamp have not been verified"),
        "{envelope}"
    );
    let lower = envelope.to_lowercase();
    for (at, _) in lower.match_indices("verified") {
        assert!(
            lower[..at].ends_with("not been "),
            "an unnegated claim at {at}: {envelope}"
        );
    }
    assert!(!lower.contains("valid"), "{envelope}");
    assert!(!lower.contains("authentic"), "{envelope}");
}

#[test]
fn no_marker_file_is_added_for_the_unverified_signature() {
    let entries = read_folder(&zfo(&[]), &Limits::default()).unwrap();
    assert_eq!(names(&entries), [SUMMARY, "envelope.txt", "message.xml"]);
}

#[test]
fn a_delivery_receipt_becomes_receipt_text_and_xml() {
    let xml = receipt_xml();
    let entries = read_folder(&cms_wrapping(xml.as_bytes(), Lengths::Indefinite), &Limits::default()).unwrap();
    assert_eq!(
        names(&entries),
        [
            "00 Delivery receipt for message 12345678.txt",
            "receipt.txt",
            "receipt.xml"
        ]
    );
    assert_eq!(entry(&entries, "receipt.xml").bytes, xml.as_bytes());
    let receipt = text(&entries, "receipt.txt");
    for needle in [
        "Delivery receipt",
        "12345678",
        "EV0",
        "delivered to the data box",
        "EV5",
        "accepted by login",
        "2026-01-03T09:00:00.000+01:00",
        "abc1234",
        "Status code: 6",
        "have not been verified",
    ] {
        assert!(receipt.contains(needle), "missing {needle:?} in:\n{receipt}");
    }
}

#[test]
fn duplicate_attachment_names_get_a_suffix_case_insensitively() {
    let files = [
        file("a.pdf", b"1"),
        file("a.pdf", b"2"),
        file("A.PDF", b"3"),
        file("noext", b"4"),
        file("noext", b"5"),
    ];
    let entries = read_folder(&zfo(&files), &Limits::default()).unwrap();
    assert_eq!(
        &names(&entries)[3..],
        ["a.pdf", "a (2).pdf", "A (3).PDF", "noext", "noext (2)"]
    );
    assert_eq!(entry(&entries, "a (2).pdf").bytes, b"2");
}

#[test]
fn hostile_names_never_escape_or_collide_with_the_generated_files() {
    let hostile = [
        "../../etc/passwd",
        "..\\..\\windows\\evil.exe",
        "/absolute/path.txt",
        "C:\\evil.txt",
        "..",
        ".",
        "",
        "nul\0byte.txt",
        "dir/",
        "envelope.txt",
        "message.xml",
        "Receipt.TXT",
        "a\u{202e}fdp.exe",
        "line\nbreak.txt",
    ];
    let files: Vec<FakeFile<'_>> = hostile.iter().map(|n| file(n, b"x")).collect();
    let entries = read_folder(&zfo(&files), &Limits::default()).unwrap();
    assert_eq!(entries.len(), 3 + hostile.len());
    let mut seen = std::collections::HashSet::new();
    for e in &entries {
        assert!(!e.name.is_empty());
        assert!(
            !e.name.contains(['/', '\\', ':', '\0', '\n', '\u{202e}']),
            "{:?}",
            e.name
        );
        assert!(!e.name.starts_with('.'), "{:?}", e.name);
        assert!(e.name.len() <= 255, "{:?}", e.name);
        assert!(seen.insert(e.name.to_lowercase()), "duplicate {:?}", e.name);
    }
    assert!(entry(&entries, "envelope.txt").bytes.starts_with(b"Data-box message"));
    assert!(entry(&entries, "message.xml").bytes.starts_with(b"<?xml"));
    assert!(names(&entries).contains(&"passwd"));
    assert!(names(&entries).contains(&"evil.exe"));
}

#[test]
fn a_very_long_name_is_cut_but_keeps_its_extension() {
    let long = format!("{}.pdf", "ž".repeat(500));
    let entries = read_folder(&zfo(&[file(&long, b"x")]), &Limits::default()).unwrap();
    let name = &entries[3].name;
    assert!(name.len() <= 255, "{}", name.len());
    assert!(name.ends_with(".pdf"));
}

#[test]
fn a_missing_name_gets_a_numbered_stand_in() {
    let xml = message_xml(&[file("x", b"data")]).replace(" dmFileDescr=\"x\"", "");
    let entries = read_folder(&cms_wrapping(xml.as_bytes(), Lengths::Definite), &Limits::default()).unwrap();
    assert_eq!(entries[3].name, "attachment-1");
}

#[test]
fn an_over_cap_attachment_is_left_out_with_a_stated_reason() {
    let limits = Limits {
        max_attachment_bytes: 100,
        ..Limits::default()
    };
    let big = vec![7u8; 5000];
    let entries = read_folder(&zfo(&[file("small.txt", b"ok"), file("big.bin", &big)]), &limits).unwrap();
    assert_eq!(names(&entries), [SUMMARY, "envelope.txt", "message.xml", "small.txt"]);
    let envelope = text(&entries, "envelope.txt");
    assert!(envelope.contains("big.bin"), "{envelope}");
    assert!(
        envelope.contains("not shown: larger than the 100-byte limit for one attachment"),
        "{envelope}"
    );
}

#[test]
fn the_total_cap_leaves_out_what_would_pass_it() {
    let limits = Limits {
        max_attachment_bytes: 1000,
        max_total_bytes: 1500,
        ..Limits::default()
    };
    let a = vec![1u8; 1000];
    let b = vec![2u8; 1000];
    let entries = read_folder(
        &zfo(&[file("a.bin", &a), file("b.bin", &b), file("c.txt", b"tiny")]),
        &limits,
    )
    .unwrap();
    assert_eq!(
        names(&entries),
        [SUMMARY, "envelope.txt", "message.xml", "a.bin", "c.txt"]
    );
    assert!(text(&entries, "envelope.txt").contains("not shown: the total size limit of 1,500 bytes"));
}

#[test]
fn a_base64_bomb_is_left_out_without_being_decoded() {
    let claim = "A".repeat(4 * 1024 * 1024);
    let xml = message_xml(&[file("bomb.bin", b"")]).replace(
        "<p:dmEncodedContent></p:dmEncodedContent>",
        &format!("<p:dmEncodedContent>{claim}</p:dmEncodedContent>"),
    );
    let limits = Limits {
        max_attachment_bytes: 100,
        ..Limits::default()
    };
    let entries = read_folder(&cms_wrapping(xml.as_bytes(), Lengths::Definite), &limits).unwrap();
    assert_eq!(names(&entries), [SUMMARY, "envelope.txt", "message.xml"]);
    assert!(text(&entries, "envelope.txt").contains("bomb.bin"));
}

#[test]
fn invalid_base64_is_a_typed_error_not_a_silent_drop() {
    let xml = message_xml(&[file("good.txt", b"fine"), file("bad.txt", b"zzz")])
        .replace(&base64_encode(b"zzz"), "!!!not base64!!!");
    assert_eq!(
        read_folder(&cms_wrapping(xml.as_bytes(), Lengths::Definite), &Limits::default()).unwrap_err(),
        ZfoError::InvalidBase64
    );
}

#[test]
fn base64_with_line_breaks_decodes() {
    let payload = b"line wrapped payload that is long enough to wrap";
    let wrapped: String = base64_encode(payload)
        .as_bytes()
        .chunks(16)
        .map(|c| std::str::from_utf8(c).unwrap())
        .collect::<Vec<_>>()
        .join("\r\n");
    let xml = message_xml(&[file("w.txt", b"zz")]).replace(&base64_encode(b"zz"), &wrapped);
    let entries = read_folder(&cms_wrapping(xml.as_bytes(), Lengths::Definite), &Limits::default()).unwrap();
    assert_eq!(entry(&entries, "w.txt").bytes, payload);
}

#[test]
fn too_many_attachments_is_a_typed_error() {
    let limits = Limits {
        max_attachments: 2,
        ..Limits::default()
    };
    let files = [file("a", b"x"), file("b", b"x"), file("c", b"x")];
    assert_eq!(
        read_folder(&zfo(&files), &limits).unwrap_err(),
        ZfoError::TooManyAttachments { limit: 2 }
    );
}

#[test]
fn an_input_over_the_cap_is_refused_up_front() {
    let limits = Limits {
        max_input_bytes: 50,
        ..Limits::default()
    };
    let err = read_folder(&zfo(&[]), &limits).unwrap_err();
    assert!(matches!(err, ZfoError::InputTooLarge { limit: 50, .. }), "{err:?}");
}

#[test]
fn a_doctype_is_refused() {
    let body = message_xml(&[]);
    let xml = format!(
        "<?xml version=\"1.0\"?><!DOCTYPE a [<!ENTITY x \"boom\">]>{}",
        body.split_once("?>").unwrap().1
    );
    assert_eq!(
        read_folder(&cms_wrapping(xml.as_bytes(), Lengths::Definite), &Limits::default()).unwrap_err(),
        ZfoError::DoctypeNotAllowed
    );
}

#[test]
fn an_xml_nesting_bomb_is_too_deep() {
    let xml = format!("<a>{}", "<b>".repeat(100_000));
    assert_eq!(
        read_folder(&cms_wrapping(xml.as_bytes(), Lengths::Definite), &Limits::default()).unwrap_err(),
        ZfoError::XmlTooDeep
    );
}

#[test]
fn other_xml_is_an_unknown_document_and_broken_xml_is_malformed() {
    let unknown = cms_wrapping(b"<?xml version=\"1.0\"?><something/>", Lengths::Definite);
    assert_eq!(
        read_folder(&unknown, &Limits::default()).unwrap_err(),
        ZfoError::UnknownDocument
    );
    let broken = cms_wrapping(b"<a><b></a>", Lengths::Definite);
    assert!(matches!(
        read_folder(&broken, &Limits::default()).unwrap_err(),
        ZfoError::XmlMalformed(_)
    ));
    assert!(read_folder(&cms_wrapping(b"just text", Lengths::Definite), &Limits::default()).is_err());
}

#[test]
fn every_truncation_of_a_whole_file_is_an_error_never_a_panic() {
    let xml = message_xml(&[file("a.txt", b"hello")]);
    for style in STYLES {
        let whole = cms_wrapping(xml.as_bytes(), style);
        for cut in 0..whole.len() {
            assert!(
                read_folder(&whole[..cut], &Limits::default()).is_err(),
                "{style:?} cut {cut}"
            );
        }
        assert!(read_folder(&whole, &Limits::default()).is_ok());
    }
}

#[test]
fn single_byte_corruption_never_panics() {
    let whole = zfo(&[file("a.txt", b"hello")]);
    for at in (0..whole.len()).step_by(7) {
        let mut broken = whole.clone();
        broken[at] ^= 0xff;
        let _ = read_folder(&broken, &Limits::default());
    }
}

#[test]
fn the_sniffer_recognizes_a_zfo_by_its_first_bytes() {
    let whole = zfo(&[]);
    assert!(looks_like_zfo(&whole[..whole.len().min(512)]));
    assert!(!looks_like_zfo(b"PK\x03\x04"));
    assert!(!looks_like_zfo(&[]));
}
