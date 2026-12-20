//! Reads the ISDS XML that sits inside the container.
//!
//! Elements are matched by LOCAL name only, wherever they appear: prefixes and
//! namespace URIs are never compared (`dmDm` lives in a different namespace than
//! its parent in real files). A `DOCTYPE` is refused, so no entity machinery is
//! ever involved, and nesting is capped. Attachment bytes are size-checked from
//! the base64 text BEFORE they are decoded, so a base64 bomb costs one text scan,
//! not memory. An `xsi:nil="true"` element, an empty or blank text, and an empty
//! attribute all mean "missing", never an empty string.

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
    Flag(fn(&mut Envelope) -> &mut Option<bool>),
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
        "dmSenderType" => |e| &mut e.sender_type,
        "dbIDRecipient" => |e| &mut e.recipient_box_id,
        "dmRecipient" => |e| &mut e.recipient_name,
        "dmRecipientAddress" => |e| &mut e.recipient_address,
        "dmToHands" => |e| &mut e.to_hands,
        "dmAnnotation" => |e| &mut e.annotation,
        "dmSenderRefNumber" => |e| &mut e.sender_ref,
        "dmSenderIdent" => |e| &mut e.sender_ident,
        "dmRecipientRefNumber" => |e| &mut e.recipient_ref,
        "dmRecipientIdent" => |e| &mut e.recipient_ident,
        "dmLegalTitleLaw" => |e| &mut e.legal_title_law,
        "dmLegalTitleYear" => |e| &mut e.legal_title_year,
        "dmLegalTitleSect" => |e| &mut e.legal_title_sect,
        "dmLegalTitlePar" => |e| &mut e.legal_title_par,
        "dmLegalTitlePoint" => |e| &mut e.legal_title_point,
        "dmType" => |e| &mut e.message_type,
        "dmDeliveryTime" => |e| &mut e.delivery_time,
        "dmAcceptanceTime" => |e| &mut e.acceptance_time,
        "dmMessageStatus" => |e| &mut e.status,
        "dmAttachmentSize" => |e| &mut e.attachment_size,
        "dmPersonalDelivery" => return Some(Slot::Flag(|e| &mut e.personal_delivery)),
        "dmAllowSubstDelivery" => return Some(Slot::Flag(|e| &mut e.allow_subst_delivery)),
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

/// A non-empty attribute value, or `None` (an empty attribute is missing).
fn non_empty(value: String) -> Option<String> {
    (!value.trim().is_empty()).then_some(value)
}

/// Whether `start` carries `xsi:nil="true"` (any prefix; `1` is tolerated).
fn is_nil(start: &BytesStart<'_>) -> bool {
    start.attributes().flatten().any(|a| {
        a.key.local_name().as_ref() == "nil"
            && a.normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .is_ok_and(|v| matches!(v.trim(), "true" | "1"))
    })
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
        let value = non_empty(value.into_owned());
        match attribute.key.local_name().as_ref() {
            "dmFileDescr" => file.name = value,
            "dmMimeType" => file.mime_type = value,
            "dmFileMetaType" => file.meta_type = value,
            _ => {}
        }
    }
    file
}

/// Checks the base64 `text` against the caps and decodes it. A cap leaves the
/// attachment out ([`Omission`]); text that isn't base64 is an error. Empty text is
/// an empty attachment.
fn decode_content(text: &str, limits: &Limits, used_total: &mut u64) -> Result<FileData, ZfoError> {
    let cleaned: Vec<u8> = text.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    // Exact for well-formed padded base64; padding is subtracted so a payload sitting on
    // the cap isn't refused by two phantom bytes.
    let padding = cleaned.iter().rev().take(2).take_while(|b| **b == b'=').count() as u64;
    let claimed = (cleaned.len() as u64 / 4 * 3).saturating_sub(padding);
    if claimed > limits.max_attachment_bytes {
        return Ok(FileData::Omitted(Omission::TooLarge {
            limit: limits.max_attachment_bytes,
        }));
    }
    if used_total.saturating_add(claimed) > limits.max_total_bytes {
        return Ok(FileData::Omitted(Omission::TotalLimit {
            limit: limits.max_total_bytes,
        }));
    }
    let bytes = STANDARD.decode(&cleaned).map_err(|_| ZfoError::InvalidBase64)?;
    let size = bytes.len() as u64;
    if size > limits.max_attachment_bytes {
        return Ok(FileData::Omitted(Omission::TooLarge {
            limit: limits.max_attachment_bytes,
        }));
    }
    if used_total.saturating_add(size) > limits.max_total_bytes {
        return Ok(FileData::Omitted(Omission::TotalLimit {
            limit: limits.max_total_bytes,
        }));
    }
    *used_total += size;
    Ok(FileData::Bytes(bytes))
}

/// `true`/`1` and `false`/`0`; anything else is missing.
fn parse_flag(text: &str) -> Option<bool> {
    match text.trim() {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

/// The `EV<digits>` code before the first colon of an event text, if it has one.
fn event_code(description: &str) -> Option<String> {
    let (prefix, _) = description.split_once(':')?;
    let prefix = prefix.trim();
    let digits = prefix.strip_prefix("EV")?;
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then(|| prefix.to_string())
}

/// Parses `xml` into a [`ParsedDoc`], or says why it isn't one.
pub(crate) fn parse_document(xml: &[u8], limits: &Limits) -> Result<ParsedDoc, ZfoError> {
    let mut reader = Reader::from_reader(xml);
    let malformed = |e: quick_xml::Error| ZfoError::XmlMalformed(e.to_string());

    let mut envelope = Envelope::default();
    let mut events: Vec<Event> = Vec::new();
    let mut files: Vec<ParsedFile> = Vec::new();
    let mut root: Option<String> = None;
    let mut first_marker: Option<DocKind> = None;
    let mut used_total = 0u64;

    let mut depth = 0usize;
    // The element being captured: its depth, what it feeds, and whether it is nil.
    let mut capture: Option<(usize, Slot, bool)> = None;
    let mut text = String::new();
    let mut current_file: Option<ParsedFile> = None;
    let mut pending_time: Option<String> = None;

    let push_file = |files: &mut Vec<ParsedFile>, file: ParsedFile| -> Result<(), ZfoError> {
        if files.len() >= limits.max_attachments {
            return Err(ZfoError::TooManyAttachments {
                limit: limits.max_attachments,
            });
        }
        files.push(file);
        Ok(())
    };
    let note_marker = |marker: &mut Option<DocKind>, name: &str| {
        if marker.is_none() {
            *marker = match name {
                // `dmFiles` only ever sits in a message, so a message whose
                // wrapper element has another name is still found.
                "dmReturnedMessage" | "dmFiles" => Some(DocKind::Message),
                "dmDelivery" => Some(DocKind::Receipt),
                _ => None,
            };
        }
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
                note_marker(&mut first_marker, &name);
                if name == "dmFile" {
                    current_file = Some(file_from_attributes(&start));
                }
                if capture.is_none()
                    && let Some(slot) = slot_for(&name)
                {
                    capture = Some((depth, slot, is_nil(&start)));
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
                note_marker(&mut first_marker, &name);
                // An empty content element is an empty attachment (the file's default), so
                // there is nothing else to record for it.
                if name == "dmFile" {
                    push_file(&mut files, file_from_attributes(&start))?;
                }
            }
            XmlEvent::End(end) => {
                if let Some((at, slot, nil)) = capture
                    && at == depth
                {
                    capture = None;
                    let value = std::mem::take(&mut text);
                    match slot {
                        Slot::FileContent => {
                            if let Some(file) = current_file.as_mut() {
                                file.data = decode_content(&value, limits, &mut used_total)?;
                            }
                        }
                        _ if nil || value.trim().is_empty() => {}
                        Slot::Envelope(field) => {
                            let target = field(&mut envelope);
                            if target.is_none() {
                                *target = Some(value.trim().to_string());
                            }
                        }
                        Slot::Flag(field) => {
                            let target = field(&mut envelope);
                            if target.is_none() {
                                *target = parse_flag(&value);
                            }
                        }
                        Slot::EventTime => pending_time = Some(value.trim().to_string()),
                        Slot::EventDescription => {
                            let description = value.trim().to_string();
                            events.push(Event {
                                time: pending_time.take().unwrap_or_default(),
                                code: event_code(&description),
                                description,
                            });
                        }
                    }
                }
                if end.local_name().as_ref() == "dmFile"
                    && let Some(file) = current_file.take()
                {
                    push_file(&mut files, file)?;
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
    // By the root's local name first; the first marker element is the fallback.
    let kind = match root.as_str() {
        "MessageDownloadResponse" | "SignedMessageDownloadResponse" => DocKind::Message,
        "GetDeliveryInfoResponse" | "GetSignedDeliveryInfoResponse" => DocKind::Receipt,
        _ => first_marker.ok_or(ZfoError::UnknownDocument)?,
    };
    if envelope.id.is_none() {
        return Err(ZfoError::MissingMessageId);
    }
    Ok(ParsedDoc {
        kind,
        envelope,
        events,
        files,
    })
}
