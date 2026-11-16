//! The ISDS quirks real files show (reported by a reader that parsed a 2011
//! archive of 33 messages): local-name matching across namespaces, nil and empty
//! values, whitespace in base64, event codes, and the two variants' detection.
//! Fake data only.

use crate::test_fixtures::{FakeFile, Lengths, cms_wrapping, message_xml, receipt_xml};
use crate::{Limits, ZfoEntry, ZfoError, read_folder};

fn read(xml: &str) -> Result<Vec<ZfoEntry>, ZfoError> {
    read_folder(&cms_wrapping(xml.as_bytes(), Lengths::Definite), &Limits::default())
}

fn text_of(entries: &[ZfoEntry], name: &str) -> String {
    let entry = entries.iter().find(|e| e.name == name).expect("entry");
    String::from_utf8(entry.bytes.clone()).unwrap()
}

fn envelope(xml: &str) -> String {
    text_of(&read(xml).unwrap(), "envelope.txt")
}

fn one_file(name: &str) -> String {
    message_xml(&[FakeFile { name, bytes: b"data" }])
}

#[test]
fn both_message_root_names_are_a_message_and_both_receipt_roots_a_receipt() {
    for root in ["MessageDownloadResponse", "SignedMessageDownloadResponse"] {
        let xml = message_xml(&[]).replace("MessageDownloadResponse", root);
        assert!(read(&xml).unwrap().iter().any(|e| e.name == "envelope.txt"), "{root}");
    }
    for root in ["GetDeliveryInfoResponse", "GetSignedDeliveryInfoResponse"] {
        let xml = receipt_xml().replace("GetDeliveryInfoResponse", root);
        assert!(read(&xml).unwrap().iter().any(|e| e.name == "receipt.txt"), "{root}");
    }
}

#[test]
fn an_unknown_root_falls_back_to_the_first_marker_element() {
    let message = message_xml(&[]).replace("MessageDownloadResponse", "SomethingElse");
    assert!(read(&message).unwrap().iter().any(|e| e.name == "envelope.txt"));
    let receipt = receipt_xml().replace("GetDeliveryInfoResponse", "SomethingElse");
    assert!(read(&receipt).unwrap().iter().any(|e| e.name == "receipt.txt"));
    let neither = "<a><dmID>1</dmID><dmDm/></a>";
    assert_eq!(read(neither).unwrap_err(), ZfoError::UnknownDocument);
}

#[test]
fn namespaces_never_matter_prefixes_or_uris() {
    let xml = message_xml(&[])
        .replace("p:", "")
        .replace("q:", "zz:")
        .replace("http://example.invalid/ns-p", "urn:other")
        .replace("xmlns:p=", "xmlns:unused=");
    let text = envelope(&xml);
    assert!(text.contains("Message ID: 12345678"), "{text}");
    assert!(text.contains("abc1234"), "{text}");
}

#[test]
fn a_missing_message_id_is_an_error_and_the_first_dmid_wins() {
    let none = message_xml(&[]).replace("<p:dmID>12345678</p:dmID>", "");
    assert_eq!(read(&none).unwrap_err(), ZfoError::MissingMessageId);
    let blank = message_xml(&[]).replace("<p:dmID>12345678</p:dmID>", "<p:dmID>  </p:dmID>");
    assert_eq!(read(&blank).unwrap_err(), ZfoError::MissingMessageId);
    let two = message_xml(&[]).replace("<p:dmHash", "<p:dmID>99999999</p:dmID><p:dmHash");
    assert!(envelope(&two).contains("Message ID: 12345678"));
    let receipt = receipt_xml().replace("<p:dmID>12345678</p:dmID>", "");
    assert_eq!(read(&receipt).unwrap_err(), ZfoError::MissingMessageId);
}

#[test]
fn a_nil_or_empty_value_is_missing_not_an_empty_string() {
    let xml = message_xml(&[])
        .replace(
            "<p:dmAnnotation>Test annotation</p:dmAnnotation>",
            "<p:dmAnnotation xsi:nil=\"true\"/>",
        )
        .replace(
            "<p:dmToHands>test_user_2</p:dmToHands>",
            "<p:dmToHands xsi:nil=\"true\"></p:dmToHands>",
        )
        .replace(
            "<p:dmSenderIdent>IDENT-S</p:dmSenderIdent>",
            "<p:dmSenderIdent></p:dmSenderIdent>",
        )
        .replace(
            "<p:dmRecipientIdent>IDENT-R</p:dmRecipientIdent>",
            "<p:dmRecipientIdent>   </p:dmRecipientIdent>",
        );
    let text = envelope(&xml);
    for label in [
        "Subject:",
        "To the attention of:",
        "Sender's ident:",
        "Recipient's ident:",
    ] {
        assert!(!text.contains(label), "{label} should be absent:\n{text}");
    }
    assert!(text.contains("Message ID: 12345678"));
}

#[test]
fn an_empty_attribute_is_missing_so_the_name_falls_back_and_the_mime_type_is_omitted() {
    let xml = one_file("x.txt").replace("dmMimeType=\"application/octet-stream\"", "dmMimeType=\"\"");
    let entries = read(&xml).unwrap();
    assert!(!text_of(&entries, "envelope.txt").contains("application/octet-stream"));
    let unnamed = one_file("x.txt").replace("dmFileDescr=\"x.txt\"", "dmFileDescr=\"\"");
    assert_eq!(read(&unnamed).unwrap()[2].name, "attachment-1");
}

#[test]
fn all_whitespace_in_base64_is_stripped() {
    let encoded = crate::test_fixtures::base64_encode(b"spaced and wrapped payload, long enough to need a few lines");
    let messy: String = encoded
        .chars()
        .enumerate()
        .flat_map(|(i, c)| match i % 7 {
            0 => vec![' ', c],
            3 => vec![c, '\t'],
            5 => vec![c, '\r', '\n'],
            _ => vec![c],
        })
        .collect();
    let xml = one_file("w.txt").replace(&crate::test_fixtures::base64_encode(b"data"), &messy);
    let entries = read(&xml).unwrap();
    assert_eq!(
        entries[2].bytes,
        b"spaced and wrapped payload, long enough to need a few lines"
    );
}

#[test]
fn an_empty_dm_encoded_content_is_an_empty_attachment() {
    let xml = one_file("empty.txt").replace(&crate::test_fixtures::base64_encode(b"data"), "");
    let entries = read(&xml).unwrap();
    assert_eq!(entries[2].name, "empty.txt");
    assert!(entries[2].bytes.is_empty());
    let selfclosed = xml.replace("<p:dmEncodedContent></p:dmEncodedContent>", "<p:dmEncodedContent/>");
    assert!(read(&selfclosed).unwrap()[2].bytes.is_empty());
}

#[test]
fn entities_and_cdata_are_unescaped_in_text_and_attributes() {
    let xml = message_xml(&[]).replace(
        "<p:dmAnnotation>Test annotation</p:dmAnnotation>",
        "<p:dmAnnotation>a &lt;b&gt; &#269; <![CDATA[<raw & text>]]></p:dmAnnotation>",
    );
    let text = envelope(&xml);
    assert!(text.contains("Subject: a <b> \u{10d} <raw & text>"), "{text}");
    let named = one_file("Tom & Jerry \u{10d}.txt");
    assert_eq!(read(&named).unwrap()[2].name, "Tom & Jerry \u{10d}.txt");
}

#[test]
fn booleans_tolerate_zero_and_one_and_unknown_words_are_missing() {
    let xml = message_xml(&[])
        .replace("<p:dmPersonalDelivery>true<", "<p:dmPersonalDelivery>1<")
        .replace("<p:dmAllowSubstDelivery>false<", "<p:dmAllowSubstDelivery>0<");
    let text = envelope(&xml);
    assert!(text.contains("Personal delivery: yes"), "{text}");
    assert!(text.contains("Substitute delivery allowed: no"), "{text}");
    let odd = message_xml(&[]).replace("<p:dmPersonalDelivery>true<", "<p:dmPersonalDelivery>maybe<");
    assert!(!envelope(&odd).contains("Personal delivery"));
}

const EVENTS: &str = "<p:dmEvents>\
    <p:dmEvent><p:dmEventTime>T1</p:dmEventTime><p:dmEventDescr>EV11: with code</p:dmEventDescr></p:dmEvent>\
    <p:dmEvent><p:dmEventTime>T2</p:dmEventTime><p:dmEventDescr>XYZ: not a code</p:dmEventDescr></p:dmEvent>\
    <p:dmEvent><p:dmEventTime>T3</p:dmEventTime><p:dmEventDescr>EV: no digits</p:dmEventDescr></p:dmEvent>\
    <p:dmEvent><p:dmEventTime>T4</p:dmEventTime><p:dmEventDescr>EV5 no colon at all</p:dmEventDescr></p:dmEvent>\
    <p:dmEvent><p:dmEventTime>T5</p:dmEventTime><p:dmEventDescr>EV7x: letters after digits</p:dmEventDescr></p:dmEvent>\
    </p:dmEvents>";

#[test]
fn an_event_code_is_the_ev_digits_prefix_before_the_first_colon_only() {
    let xml = message_xml(&[]).replace("</q:dmReturnedMessage>", &format!("{EVENTS}</q:dmReturnedMessage>"));
    let text = envelope(&xml);
    assert!(text.contains("T1  EV11  with code"), "{text}");
    assert!(text.contains("T2  XYZ: not a code"), "{text}");
    assert!(text.contains("T3  EV: no digits"), "{text}");
    assert!(text.contains("T4  EV5 no colon at all"), "{text}");
    assert!(text.contains("T5  EV7x: letters after digits"), "{text}");
}

#[test]
fn events_are_found_anywhere_even_without_a_dmevent_wrapper() {
    let bare = "<p:dmEventTime>T9</p:dmEventTime><p:dmEventDescr>EV1: stray event</p:dmEventDescr>";
    let xml = message_xml(&[]).replace("</q:dmReturnedMessage>", &format!("{bare}</q:dmReturnedMessage>"));
    assert!(envelope(&xml).contains("T9  EV1  stray event"));
    let receipt = receipt_xml().replace("</q:dmDelivery>", &format!("{bare}</q:dmDelivery>"));
    let text = text_of(&read(&receipt).unwrap(), "receipt.txt");
    assert!(text.contains("T9  EV1  stray event"), "{text}");
    assert!(text.contains("EV5") && text.contains("EV0"), "{text}");
}

#[test]
fn the_receipt_with_only_ids_in_its_dm_shows_those_and_the_status() {
    let text = text_of(&read(&receipt_xml()).unwrap(), "receipt.txt");
    for needle in ["Message ID: 12345678", "abc1234", "def5678", "Status code: 6"] {
        assert!(text.contains(needle), "{needle}\n{text}");
    }
}
