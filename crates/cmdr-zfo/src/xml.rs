//! Reads the ISDS XML that sits inside the container.
//!
//! Elements are matched by LOCAL name (namespace prefixes ignored) wherever they
//! appear, because the exact nesting of the envelope fields is one of the things
//! this crate could not verify against a real file (`DETAILS.md` § "Element
//! names"). A `DOCTYPE` is refused, so no entity machinery is ever involved, and
//! nesting is capped. Attachment bytes are size-checked from the base64 text
//! BEFORE they are decoded, so a base64 bomb costs one text scan, not memory.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesStart, Event as XmlEvent};
use quick_xml::reader::Reader;

use crate::Limits;
use crate::error::ZfoError;
use crate::model::{DocKind, Envelope, Event, FileData, Omission, ParsedDoc, ParsedFile};

/// What a captured text element feeds.
#[derive(Clone, Copy)]
enum Slot {
    Envelope(fn(&mut Envelope) -> &mut Option<String>),
    EventTime,
    EventDescription,
    FileContent,
}

fn slot_for(local: &str) -> Option<Slot> {
    let field: fn(&mut Envelope) -> &mut Option<String> = match local {
        "dmID" => |e| &mut e.id,
        "dbIDSender" => |e| &mut e.sender_box_id,
        "dmSender" => |e| &mut e.sender_name,
        "dmSenderAddress" => |e| &mut e.sender_address,
        "dbIDRecipient" => |e| &mut e.recipient_box_id,
        "dmRecipient" => |e| &mut e.recipient_name,
        "dmRecipientAddress" => |e| &mut e.recipient_address,
        "dmAnnotation" => |e| &mut e.annotation,
        "dmSenderRefNumber" => |e| &mut e.sender_ref,
        "dmRecipientRefNumber" => |e| &mut e.recipient_ref,
        "dmToHands" => |e| &mut e.to_hands,
        "dmDeliveryTime" => |e| &mut e.delivery_time,
        "dmAcceptanceTime" => |e| &mut e.acceptance_time,
        "dmMessageStatus" => |e| &mut e.status,
        "dmEventTime" => return Some(Slot::EventTime),
        "dmEventDescr" => return Some(Slot::EventDescription),
        "dmEncodedContent" => return Some(Slot::FileContent),
        _ => return None,
    };
    Some(Slot::Envelope(field))
}

fn local_name(start: &BytesStart<'_>) -> String {
    start.local_name().as_ref().to_string()
}

/// The `dmFile` attributes this reader uses.
fn file_from_attributes(start: &BytesStart<'_>) -> ParsedFile {
    let mut file = ParsedFile {
        name: None,
        mime_type: None,
        meta_type: None,
        data: FileData::Bytes(Vec::new()),
    };
    for attribute in start.attributes().flatten() {
        let Ok(value) = attribute.normalized_value(quick_xml::XmlVersion::Implicit1_0) else {
            continue;
        };
        let value = value.into_owned();
        match attribute.key.local_name().as_ref() {
            "dmFileDescr" => file.name = Some(value),
            "dmMimeType" => file.mime_type = Some(value),
            "dmFileMetaType" => file.meta_type = Some(value),
            _ => {}
        }
    }
    file
}

/// Checks the base64 `text` against the caps and decodes it, or says why not.
fn decode_content(text: &str, limits: &Limits, used_total: &mut u64) -> FileData {
    let cleaned: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    // Exact for well-formed padded base64; padding is subtracted so a payload sitting on
    // the cap isn't refused by two phantom bytes.
    let padding = cleaned.iter().rev().take(2).take_while(|b| **b == b'=').count() as u64;
    let claimed = (cleaned.len() as u64 / 4 * 3).saturating_sub(padding);
    if claimed > limits.max_attachment_bytes {
        return FileData::Omitted(Omission::TooLarge {
            limit: limits.max_attachment_bytes,
        });
    }
    if used_total.saturating_add(claimed) > limits.max_total_bytes {
        return FileData::Omitted(Omission::TotalLimit {
            limit: limits.max_total_bytes,
        });
    }
    let Ok(bytes) = STANDARD.decode(&cleaned) else {
        return FileData::Omitted(Omission::InvalidBase64);
    };
    let size = bytes.len() as u64;
    if size > limits.max_attachment_bytes {
        return FileData::Omitted(Omission::TooLarge {
            limit: limits.max_attachment_bytes,
        });
    }
    if used_total.saturating_add(size) > limits.max_total_bytes {
        return FileData::Omitted(Omission::TotalLimit {
            limit: limits.max_total_bytes,
        });
    }
    *used_total += size;
    FileData::Bytes(bytes)
}

/// Parses `xml` into a [`ParsedDoc`], or says why it isn't one.
pub(crate) fn parse_document(xml: &[u8], limits: &Limits) -> Result<ParsedDoc, ZfoError> {
    let mut reader = Reader::from_reader(xml);
    let malformed = |e: quick_xml::Error| ZfoError::XmlMalformed(e.to_string());

    let mut envelope = Envelope::default();
    let mut events: Vec<Event> = Vec::new();
    let mut files: Vec<ParsedFile> = Vec::new();
    let mut root: Option<String> = None;
    let mut saw_delivery = false;
    let mut saw_message_body = false;
    let mut used_total = 0u64;

    let mut depth = 0usize;
    let mut capture: Option<(usize, Slot)> = None;
    let mut text = String::new();
    let mut current_file: Option<ParsedFile> = None;
    let mut current_event = (String::new(), String::new());

    let push_file = |files: &mut Vec<ParsedFile>, file: ParsedFile| -> Result<(), ZfoError> {
        if files.len() >= limits.max_attachments {
            return Err(ZfoError::TooManyAttachments {
                limit: limits.max_attachments,
            });
        }
        files.push(file);
        Ok(())
    };

    loop {
        match reader.read_event().map_err(malformed)? {
            XmlEvent::DocType(_) => return Err(ZfoError::DoctypeNotAllowed),
            XmlEvent::Start(start) => {
                depth += 1;
                if depth > limits.max_xml_depth {
                    return Err(ZfoError::XmlTooDeep);
                }
                let name = local_name(&start);
                if root.is_none() {
                    root = Some(name.clone());
                }
                match name.as_str() {
                    "dmDelivery" => saw_delivery = true,
                    "dmDm" => saw_message_body = true,
                    "dmFile" => current_file = Some(file_from_attributes(&start)),
                    "dmEvent" => current_event = (String::new(), String::new()),
                    _ => {}
                }
                if capture.is_none()
                    && let Some(slot) = slot_for(&name)
                {
                    capture = Some((depth, slot));
                    text.clear();
                }
            }
            XmlEvent::Empty(start) => {
                if depth + 1 > limits.max_xml_depth {
                    return Err(ZfoError::XmlTooDeep);
                }
                let name = local_name(&start);
                if root.is_none() {
                    root = Some(name.clone());
                }
                match name.as_str() {
                    "dmDelivery" => saw_delivery = true,
                    "dmDm" => saw_message_body = true,
                    "dmFile" => push_file(&mut files, file_from_attributes(&start))?,
                    _ => {}
                }
            }
            XmlEvent::End(end) => {
                if let Some((at, slot)) = capture
                    && at == depth
                {
                    capture = None;
                    match slot {
                        Slot::Envelope(field) => {
                            let target = field(&mut envelope);
                            if target.is_none() {
                                *target = Some(std::mem::take(&mut text));
                            }
                        }
                        Slot::EventTime => current_event.0 = std::mem::take(&mut text),
                        Slot::EventDescription => current_event.1 = std::mem::take(&mut text),
                        Slot::FileContent => {
                            if let Some(file) = current_file.as_mut() {
                                file.data = decode_content(&text, limits, &mut used_total);
                            }
                            text = String::new();
                        }
                    }
                }
                match end.local_name().as_ref() {
                    "dmFile" => {
                        if let Some(file) = current_file.take() {
                            push_file(&mut files, file)?;
                        }
                    }
                    "dmEvent" => events.push(Event {
                        time: std::mem::take(&mut current_event.0),
                        description: std::mem::take(&mut current_event.1),
                    }),
                    _ => {}
                }
                depth = depth.saturating_sub(1);
            }
            // quick-xml 0.42 hands an entity over as its own `GeneralRef` event, so
            // `a&amp;b` arrives as `Text(a)`, `GeneralRef(amp)`, `Text(b)`
            // (`crates/cmdr-s3/src/xml/mod.rs` documents the same).
            XmlEvent::Text(t) => {
                if capture.is_some() {
                    text.push_str(&t);
                }
            }
            XmlEvent::CData(c) => {
                if capture.is_some() {
                    text.push_str(&c);
                }
            }
            XmlEvent::GeneralRef(reference) => {
                if capture.is_some() {
                    if let Ok(Some(c)) = reference.resolve_char_ref() {
                        text.push(c);
                    } else if let Some(resolved) = resolve_predefined_entity(&reference) {
                        text.push_str(resolved);
                    } else {
                        return Err(ZfoError::XmlMalformed("unknown entity reference".to_string()));
                    }
                }
            }
            XmlEvent::Eof => break,
            XmlEvent::Decl(_) | XmlEvent::PI(_) | XmlEvent::Comment(_) => {}
        }
    }

    let Some(root) = root else {
        return Err(ZfoError::XmlMalformed("no root element".to_string()));
    };
    if depth != 0 {
        return Err(ZfoError::XmlMalformed("unexpected end of document".to_string()));
    }
    let kind = if !files.is_empty() {
        DocKind::Message
    } else if root.ends_with("DeliveryInfoResponse") || saw_delivery {
        DocKind::Receipt
    } else if saw_message_body || root == "MessageDownloadResponse" {
        DocKind::Message
    } else {
        return Err(ZfoError::UnknownDocument);
    };
    Ok(ParsedDoc {
        kind,
        envelope,
        events,
        files,
    })
}
