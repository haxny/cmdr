//! The parsed shape of an ISDS document: the envelope fields, the events, and the
//! attachments. Internal: the host only ever sees the finished folder entries.

/// Which of the two document kinds a `.zfo` holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DocKind {
    /// A message, with its envelope and attachments.
    Message,
    /// A delivery receipt (dodejka): who got the message when, and the events.
    Receipt,
}

/// The envelope fields, each `None` when the document doesn't carry it.
#[derive(Debug, Default, Clone)]
pub(crate) struct Envelope {
    pub id: Option<String>,
    pub sender_box_id: Option<String>,
    pub sender_name: Option<String>,
    pub sender_address: Option<String>,
    pub recipient_box_id: Option<String>,
    pub recipient_name: Option<String>,
    pub recipient_address: Option<String>,
    pub annotation: Option<String>,
    pub sender_ref: Option<String>,
    pub recipient_ref: Option<String>,
    pub to_hands: Option<String>,
    pub delivery_time: Option<String>,
    pub acceptance_time: Option<String>,
    pub status: Option<String>,
    pub sender_type: Option<String>,
    pub sender_ident: Option<String>,
    pub recipient_ident: Option<String>,
    pub legal_title_law: Option<String>,
    pub legal_title_year: Option<String>,
    pub legal_title_sect: Option<String>,
    pub legal_title_par: Option<String>,
    pub legal_title_point: Option<String>,
    pub personal_delivery: Option<bool>,
    pub allow_subst_delivery: Option<bool>,
    pub message_type: Option<String>,
    /// `dmAttachmentSize`, in kB, as the document gives it.
    pub attachment_size: Option<String>,
}

/// One entry of the document's event log. Both fields stay the document's own text.
#[derive(Debug, Clone)]
pub(crate) struct Event {
    pub time: String,
    /// The `EV<digits>` code before the first colon of the text, when it has one.
    pub code: Option<String>,
    /// The whole `dmEventDescr` text, code included.
    pub description: String,
}

/// Why an attachment's bytes aren't in the folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Omission {
    /// Its decoded size passes the per-attachment cap.
    TooLarge { limit: u64 },
    /// Adding it would pass the folder's total cap.
    TotalLimit { limit: u64 },
}

/// An attachment's content, or the reason it's left out.
#[derive(Debug, Clone)]
pub(crate) enum FileData {
    Bytes(Vec<u8>),
    Omitted(Omission),
}

/// One `dmFile`.
#[derive(Debug, Clone)]
pub(crate) struct ParsedFile {
    /// The `dmFileDescr` attribute, raw (never trusted as a file name).
    pub name: Option<String>,
    pub mime_type: Option<String>,
    pub meta_type: Option<String>,
    pub data: FileData,
}

/// A whole parsed document. `envelope.id` is always present (a missing `dmID` is an error).
#[derive(Debug, Clone)]
pub(crate) struct ParsedDoc {
    pub kind: DocKind,
    pub envelope: Envelope,
    pub events: Vec<Event>,
    pub files: Vec<ParsedFile>,
}
