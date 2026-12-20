//! The typed failures of reading a `.zfo`. Callers classify by variant, never by
//! the text: the `&'static str` and `String` payloads are for display and logs.

/// Why a `.zfo` couldn't be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ZfoError {
    /// The file is larger than [`Limits::max_input_bytes`](crate::Limits).
    InputTooLarge {
        /// The file's size in bytes.
        size: u64,
        /// The cap it exceeded.
        limit: u64,
    },
    /// The bytes are BER, but not a CMS `SignedData` container (wrong top-level
    /// type, or the expected fields aren't where a `SignedData` keeps them).
    NotSignedData,
    /// The file ends inside an element, or an element claims more bytes than the
    /// file holds.
    Truncated,
    /// The BER is structurally invalid. The text is for display only.
    Malformed(&'static str),
    /// The BER nests deeper than the reader follows (a depth bomb).
    TooDeep,
    /// The container has no encapsulated content (a detached signature).
    NoContent,
    /// The content isn't well-formed XML. The text is for display only.
    XmlMalformed(String),
    /// The XML nests deeper than [`Limits::max_xml_depth`](crate::Limits).
    XmlTooDeep,
    /// The XML carries a `DOCTYPE`, which an ISDS document never does; refused
    /// outright so no entity machinery is ever in play.
    DoctypeNotAllowed,
    /// Well-formed XML that is neither an ISDS message nor a delivery receipt.
    UnknownDocument,
    /// The document has no `dmID`, the message's identity.
    MissingMessageId,
    /// An attachment's `dmEncodedContent` isn't valid base64.
    InvalidBase64,
    /// More attachments than [`Limits::max_attachments`](crate::Limits).
    TooManyAttachments {
        /// The cap it exceeded.
        limit: usize,
    },
}

impl std::fmt::Display for ZfoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InputTooLarge { size, limit } => {
                write!(
                    f,
                    "data-box file is over the size limit (size in bytes: {size}, limit: {limit})"
                )
            }
            Self::NotSignedData => f.write_str("not a CMS signed-data container"),
            Self::Truncated => f.write_str("data-box file is truncated"),
            Self::Malformed(why) => write!(f, "malformed BER: {why}"),
            Self::TooDeep => f.write_str("BER nesting is too deep"),
            Self::NoContent => f.write_str("the container has no embedded content"),
            Self::XmlMalformed(why) => write!(f, "malformed XML: {why}"),
            Self::XmlTooDeep => f.write_str("XML nesting is too deep"),
            Self::DoctypeNotAllowed => f.write_str("XML with a DOCTYPE is refused"),
            Self::UnknownDocument => f.write_str("neither a data-box message nor a delivery receipt"),
            Self::MissingMessageId => f.write_str("the document has no message ID (dmID)"),
            Self::InvalidBase64 => f.write_str("an attachment's content is not valid base64"),
            Self::TooManyAttachments { limit } => write!(f, "attachment limit of {limit} exceeded"),
        }
    }
}

impl std::error::Error for ZfoError {}
