//! The human-readable text of a parsed document: `envelope.txt` for a message,
//! `receipt.txt` for a delivery receipt. Plain English, written into the file the
//! folder shows. Both open by saying the signature and time stamp have NOT been
//! verified; nothing here ever says otherwise.

use std::fmt::Write as _;

use crate::model::{Envelope, FileData, Omission, ParsedDoc};

/// Said at the top of both texts. Cmdr reads the signed container but doesn't
/// check the signature or the qualified time stamp, so it must not look checked.
const NOT_VERIFIED: &str = "The signature and time stamp have not been verified by Cmdr. \
This listing shows what the file says; it is not proof of who sent it or when.";

/// `1234567` as `1,234,567`.
pub(crate) fn group_digits(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A field's text on one line: controls (including newlines) become spaces.
fn one_line(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string()
}

fn field(out: &mut String, label: &str, value: &Option<String>) {
    if let Some(value) = value.as_deref().map(one_line).filter(|v| !v.is_empty()) {
        let _ = writeln!(out, "{label}: {value}");
    }
}

/// `Name (box ID abc1234)`, whichever parts exist.
fn party(name: &Option<String>, box_id: &Option<String>, address: &Option<String>) -> Option<String> {
    let name = name.as_deref().map(one_line).filter(|v| !v.is_empty());
    let id = box_id.as_deref().map(one_line).filter(|v| !v.is_empty());
    let address = address.as_deref().map(one_line).filter(|v| !v.is_empty());
    let mut text = match (name, id) {
        (Some(name), Some(id)) => format!("{name} (box ID {id})"),
        (Some(name), None) => name,
        (None, Some(id)) => format!("box ID {id}"),
        (None, None) => return address,
    };
    if let Some(address) = address {
        let _ = write!(text, ", {address}");
    }
    Some(text)
}

/// A yes/no field, absent when the document gave none.
fn flag(out: &mut String, label: &str, value: Option<bool>) {
    if let Some(value) = value {
        let _ = writeln!(out, "{label}: {}", if value { "yes" } else { "no" });
    }
}

/// `99/2001, section 7, paragraph 3, point b`, from whichever parts exist.
fn legal_title(e: &Envelope) -> Option<String> {
    let clean = |v: &Option<String>| v.as_deref().map(one_line).filter(|v| !v.is_empty());
    let number = match (clean(&e.legal_title_law), clean(&e.legal_title_year)) {
        (Some(law), Some(year)) => Some(format!("{law}/{year}")),
        (Some(law), None) => Some(law),
        (None, Some(year)) => Some(format!("year {year}")),
        (None, None) => None,
    };
    let parts: Vec<String> = [
        number,
        clean(&e.legal_title_sect).map(|v| format!("section {v}")),
        clean(&e.legal_title_par).map(|v| format!("paragraph {v}")),
        clean(&e.legal_title_point).map(|v| format!("point {v}")),
    ]
    .into_iter()
    .flatten()
    .collect();
    (!parts.is_empty()).then(|| parts.join(", "))
}

fn envelope_lines(out: &mut String, e: &Envelope) {
    field(out, "Message ID", &e.id);
    field(out, "Subject", &e.annotation);
    if let Some(from) = party(&e.sender_name, &e.sender_box_id, &e.sender_address) {
        let _ = writeln!(out, "From: {from}");
    }
    field(out, "Sender type", &e.sender_type);
    if let Some(to) = party(&e.recipient_name, &e.recipient_box_id, &e.recipient_address) {
        let _ = writeln!(out, "To: {to}");
    }
    field(out, "To the attention of", &e.to_hands);
    field(out, "Sender's reference", &e.sender_ref);
    field(out, "Sender's ident", &e.sender_ident);
    field(out, "Recipient's reference", &e.recipient_ref);
    field(out, "Recipient's ident", &e.recipient_ident);
    if let Some(title) = legal_title(e) {
        let _ = writeln!(out, "Legal title: {title}");
    }
    flag(out, "Personal delivery", e.personal_delivery);
    flag(out, "Substitute delivery allowed", e.allow_subst_delivery);
    field(out, "Message type", &e.message_type);
    field(out, "Delivered", &e.delivery_time);
    field(out, "Accepted", &e.acceptance_time);
    field(out, "Status code", &e.status);
    if let Some(size) = e.attachment_size.as_deref().map(one_line).filter(|v| !v.is_empty()) {
        let shown = size.parse::<u64>().map_or(size, group_digits);
        let _ = writeln!(out, "Attachment size: {shown} kB");
    }
}

fn event_lines(out: &mut String, doc: &ParsedDoc) {
    if doc.events.is_empty() {
        return;
    }
    out.push_str("\nEvents:\n");
    for event in &doc.events {
        let description = one_line(&event.description);
        // With a code, show it once: the text after its colon is the description.
        let (code, text) = match &event.code {
            Some(code) => (
                format!("{code}  "),
                description
                    .split_once(':')
                    .map_or(description.as_str(), |(_, rest)| rest.trim()),
            ),
            None => (String::new(), description.as_str()),
        };
        let _ = writeln!(out, "  {}  {code}{text}", one_line(&event.time));
    }
}

fn omission_text(omission: Omission) -> String {
    match omission {
        Omission::TooLarge { limit } => {
            format!(
                "not shown: larger than the {}-byte limit for one attachment",
                group_digits(limit)
            )
        }
        Omission::TotalLimit { limit } => {
            format!(
                "not shown: the total size limit of {} bytes for one message would be passed",
                group_digits(limit)
            )
        }
    }
}

/// The text for a message. `names` is the folder name each attachment got, in
/// document order.
pub(crate) fn envelope_text(doc: &ParsedDoc, names: &[String]) -> String {
    let mut out = String::from("Data-box message (ISDS)\n\n");
    let _ = writeln!(out, "{NOT_VERIFIED}\n");
    envelope_lines(&mut out, &doc.envelope);
    let _ = writeln!(out, "\nAttachments: {}", group_digits(doc.files.len() as u64));
    for (i, file) in doc.files.iter().enumerate() {
        let kind = [file.meta_type.as_deref(), file.mime_type.as_deref()]
            .into_iter()
            .flatten()
            .map(one_line)
            .collect::<Vec<_>>()
            .join(", ");
        let kind = if kind.is_empty() {
            String::new()
        } else {
            format!(" [{kind}]")
        };
        let detail = match &file.data {
            FileData::Bytes(bytes) => format!("{} bytes", group_digits(bytes.len() as u64)),
            FileData::Omitted(why) => omission_text(*why),
        };
        let _ = writeln!(
            out,
            "  {}. {}{kind}, {detail}",
            i + 1,
            names.get(i).map_or("", String::as_str)
        );
    }
    event_lines(&mut out, doc);
    out.push_str("\nmessage.xml is the document as the file holds it.\n");
    out
}

/// The text for a delivery receipt.
pub(crate) fn receipt_text(doc: &ParsedDoc) -> String {
    let mut out = String::from("Delivery receipt (ISDS)\n\n");
    let _ = writeln!(out, "{NOT_VERIFIED}\n");
    envelope_lines(&mut out, &doc.envelope);
    event_lines(&mut out, doc);
    out.push_str("\nreceipt.xml is the document as the file holds it.\n");
    out
}
