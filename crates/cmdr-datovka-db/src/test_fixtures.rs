//! Builders for SYNTHETIC Datovka message databases. Everything here is obviously
//! fake data (box IDs like `aaaaaaa`, names like `Test Sender`), and the only
//! writer is a plain private SQLite connection on a temp path: no real database or
//! `.zfo` is ever read, copied, or imitated. The table and column names follow the
//! layout notes in `DETAILS.md` (schema only, from the user's own files); a green
//! test proves the reader agrees with that layout, not that it matches any file.

use std::path::Path;

use cmdr_zfo::test_fixtures::{FakeFile, Lengths, cms_wrapping_chunked, message_xml, receipt_xml, sent_message_xml};
use rusqlite::params;

/// Which generation of the layout to build.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Version {
    /// Older: no `attNum`, `dmVODZ`, or `attsNum`; `dmEncodedContent` is a BLOB.
    Old,
    /// Newer: has them; `dmEncodedContent` is TEXT.
    New,
}

/// The stored signed message of a fake row.
#[derive(Debug, Clone)]
pub enum Raw {
    /// No `raw_message_data` row.
    Absent,
    /// A synthetic received message, with these attachments, base64 text in a BLOB
    /// column as Datovka stores it.
    Message(Vec<(String, Vec<u8>)>),
    /// A synthetic sent message in the newer shape.
    Sent(Vec<(String, Vec<u8>)>),
    /// Arbitrary stored bytes (garbage, truncated, ...), as a BLOB.
    Bytes(Vec<u8>),
    /// Arbitrary stored bytes as TEXT (multi-byte characters, embedded NULs).
    Text(Vec<u8>),
}

/// One fake message.
#[derive(Debug, Clone)]
pub struct FakeMessage {
    /// `messages.dmID`.
    pub dm_id: i64,
    /// `messages.dmSender`.
    pub sender: String,
    /// `messages.dmAnnotation`.
    pub annotation: String,
    /// `messages.dmDeliveryTime`.
    pub delivered: Option<String>,
    /// The stored signed message.
    pub raw: Raw,
    /// Whether a synthetic delivery receipt is stored.
    pub receipt: bool,
    /// Rows for the `files` table (name, bytes), for the fallback.
    pub file_rows: Vec<(String, Vec<u8>)>,
}

impl FakeMessage {
    /// A received message with one attachment and a receipt.
    pub fn simple(dm_id: i64) -> Self {
        Self {
            dm_id,
            sender: "Test Sender".to_string(),
            annotation: format!("Test subject {dm_id}"),
            delivered: Some("2026-01-02T10:11:12.000+01:00".to_string()),
            raw: Raw::Message(vec![("letter.pdf".to_string(), b"fake pdf bytes".to_vec())]),
            receipt: false,
            file_rows: Vec::new(),
        }
    }
}

/// The synthetic `.zfo` bytes of a received message whose `dmID` is `dm_id`, as
/// BER-chunked CMS (the shape newer ISDS files use).
pub fn zfo_for(dm_id: i64, files: &[(String, Vec<u8>)], sent: bool) -> Vec<u8> {
    let fakes: Vec<FakeFile<'_>> = files
        .iter()
        .map(|(name, bytes)| FakeFile {
            name: name.as_str(),
            bytes: bytes.as_slice(),
        })
        .collect();
    let xml = if sent {
        sent_message_xml(&fakes)
    } else {
        message_xml(&fakes)
    };
    let xml = xml.replace("12345678", &dm_id.to_string());
    cms_wrapping_chunked(xml.as_bytes(), Lengths::ChunkedIndefinite, 700)
}

fn receipt_for(dm_id: i64) -> Vec<u8> {
    let xml = receipt_xml().replace("12345678", &dm_id.to_string());
    cms_wrapping_chunked(xml.as_bytes(), Lengths::Definite, 700)
}

/// Creates a synthetic database at `path` (which must not exist).
pub fn build_db(path: &Path, version: Version, messages: &[FakeMessage]) {
    let conn = cmdr_fs::sqlite_util::open(path).expect("create the synthetic database");
    let new = version == Version::New;
    conn.execute_batch(&format!(
        "CREATE TABLE messages (dmID INTEGER PRIMARY KEY, is_verified INTEGER, _origin INTEGER, \
           dbIDSender TEXT, dmSender TEXT, dmSenderAddress TEXT, dmSenderType INTEGER, dmRecipient TEXT, \
           dmRecipientAddress TEXT, dbIDRecipient TEXT, dmToHands TEXT, dmAnnotation TEXT, \
           dmSenderRefNumber TEXT, dmRecipientRefNumber TEXT, dmQTimestamp TEXT, dmDeliveryTime TEXT, \
           dmAcceptanceTime TEXT, dmMessageStatus INTEGER, dmAttachmentSize INTEGER, _dmType TEXT);
         CREATE TABLE files (id INTEGER PRIMARY KEY AUTOINCREMENT, message_id INTEGER NOT NULL, {att_num} \
           _dmFileDescr TEXT, _dmFileGuid TEXT, _dmMimeType TEXT, _dmFormat TEXT, _dmFileMetaType TEXT, \
           dmEncodedContent {content});
         CREATE TABLE hashes (id INTEGER PRIMARY KEY, message_id INTEGER, value TEXT, _algorithm TEXT);
         CREATE TABLE events (id INTEGER PRIMARY KEY, message_id INTEGER, dmEventTime TEXT, dmEventDescr TEXT);
         CREATE TABLE raw_message_data (message_id INTEGER PRIMARY KEY, message_type INTEGER NOT NULL, data BLOB NOT NULL);
         CREATE TABLE raw_delivery_info_data (message_id INTEGER PRIMARY KEY, data BLOB NOT NULL);
         CREATE TABLE supplementary_message_data (id INTEGER PRIMARY KEY, message_id INTEGER, message_type INTEGER, {supp} \
           read_locally INTEGER, download_date TEXT, custom_data TEXT);
         CREATE TABLE process_state (id INTEGER PRIMARY KEY, message_id INTEGER, state INTEGER);",
        att_num = if new { "attNum INTEGER," } else { "" },
        content = if new { "TEXT" } else { "BLOB" },
        supp = if new { "dmVODZ INTEGER, attsNum INTEGER," } else { "" },
    ))
    .expect("create the synthetic schema");
    conn.execute_batch("BEGIN").expect("begin");
    for m in messages {
        conn.execute(
            "INSERT INTO messages (dmID, is_verified, dbIDSender, dmSender, dmAnnotation, dmDeliveryTime, _dmType) \
             VALUES (?1, 1, 'aaaaaaa', ?2, ?3, ?4, 'V')",
            params![m.dm_id, m.sender, m.annotation, m.delivered],
        )
        .expect("insert a message");
        let stored: Option<Vec<u8>> = match &m.raw {
            Raw::Absent => None,
            Raw::Message(files) => Some(zfo_for(m.dm_id, files, false)),
            Raw::Sent(files) => Some(zfo_for(m.dm_id, files, true)),
            Raw::Bytes(bytes) | Raw::Text(bytes) => Some(bytes.clone()),
        };
        if let Some(bytes) = stored {
            let text = match &m.raw {
                Raw::Bytes(_) | Raw::Text(_) => bytes,
                _ => cmdr_zfo::test_fixtures::base64_encode(&bytes).into_bytes(),
            };
            // `CAST(.. AS TEXT)` keeps the bytes (NULs too) but stores them as TEXT.
            let value_sql = if matches!(m.raw, Raw::Text(_)) {
                "CAST(?2 AS TEXT)"
            } else {
                "?2"
            };
            conn.execute(
                &format!("INSERT INTO raw_message_data (message_id, message_type, data) VALUES (?1, 1, {value_sql})"),
                params![m.dm_id, text],
            )
            .expect("insert a raw message");
        }
        if m.receipt {
            let text = cmdr_zfo::test_fixtures::base64_encode(&receipt_for(m.dm_id)).into_bytes();
            conn.execute(
                "INSERT INTO raw_delivery_info_data (message_id, data) VALUES (?1, ?2)",
                params![m.dm_id, text],
            )
            .expect("insert a raw receipt");
        }
        for (name, bytes) in &m.file_rows {
            let text = cmdr_zfo::test_fixtures::base64_encode(bytes).into_bytes();
            conn.execute(
                "INSERT INTO files (message_id, _dmFileDescr, _dmMimeType, _dmFileMetaType, dmEncodedContent) \
                 VALUES (?1, ?2, 'application/octet-stream', 'main', ?3)",
                params![m.dm_id, name, text],
            )
            .expect("insert a file row");
        }
    }
    conn.execute_batch("COMMIT").expect("commit");
}

/// A database with the SQLite magic and unrelated tables, like `tag.db`.
pub fn build_unrelated_db(path: &Path) {
    let conn = cmdr_fs::sqlite_util::open(path).expect("create the synthetic database");
    conn.execute_batch("CREATE TABLE tags (id INTEGER PRIMARY KEY, name TEXT); INSERT INTO tags (name) VALUES ('x');")
        .expect("create the synthetic schema");
}

/// Adds a row to `files` of an existing synthetic database, with raw content text
/// (for the fallback tests that need invalid base64).
pub fn add_raw_file_row(path: &Path, dm_id: i64, name: &str, content: &[u8]) {
    let conn = cmdr_fs::sqlite_util::open(path).expect("open the synthetic database");
    conn.execute(
        "INSERT INTO files (message_id, _dmFileDescr, _dmFileMetaType, dmEncodedContent) VALUES (?1, ?2, 'encl', ?3)",
        params![dm_id, name, content],
    )
    .expect("insert a file row");
}
