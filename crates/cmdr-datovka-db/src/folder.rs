//! The costly half, run when a folder is opened: one message's entries. The
//! signed original goes through `cmdr_zfo::read_folder` (never re-implemented), the
//! delivery receipt the same way; a missing or unreadable original falls back to
//! `fallback.rs`.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use rusqlite::{OptionalExtension, types::ValueRef};

use crate::error::DbError;
use crate::list::MessageList;
use crate::open::DatovkaDb;
use cmdr_zfo::{Limits, ZfoEntry};

/// What a capped read of one stored blob found.
pub(crate) enum Stored {
    /// No such row, or the value is `NULL`.
    Missing,
    /// The value is over the cap (and was not read).
    TooLarge,
    /// The value's bytes.
    Bytes(Vec<u8>),
}

/// The prefix that namespaces the delivery receipt's entries, so they can never
/// take the place of the message's own.
const RECEIPT_PREFIX: &str = "Delivery receipt - ";

/// The largest stored value read: the base64 of the largest `.zfo` the reader takes.
fn stored_cap(limits: &Limits) -> u64 {
    limits.max_input_bytes / 3 * 4 + 64
}

/// Decodes a stored message: the bytes already are a CMS container (an old or
/// foreign writer), or they are base64 text of one (what Datovka writes).
fn decode_stored(bytes: Vec<u8>, limits: &Limits) -> Result<Vec<u8>, String> {
    if cmdr_zfo::looks_like_zfo(&bytes) {
        return Ok(bytes);
    }
    let cleaned: Vec<u8> = bytes.into_iter().filter(|b| !b.is_ascii_whitespace()).collect();
    let claimed = cleaned.len() as u64 / 4 * 3;
    if claimed > limits.max_input_bytes {
        return Err("the stored message is over the size limit".to_string());
    }
    STANDARD
        .decode(&cleaned)
        .map_err(|_| "the stored message is not base64 text".to_string())
}

impl DatovkaDb {
    /// One value of `table.column` for the row whose `key_column` is `key`, read
    /// only when its length is within `cap`. `table`, `column`, and `key_column`
    /// are fixed names from this crate.
    pub(crate) fn stored_blob(
        &self,
        table: &str,
        column: &str,
        key_column: &str,
        key: i64,
        cap: u64,
    ) -> Result<Stored, DbError> {
        let length: Option<i64> = self
            .conn
            .query_row(
                // BYTES, not characters: `length()` of TEXT counts characters and stops at
                // the first NUL, so a multi-byte or NUL-laden value would pass the cap. A
                // BLOB's `length()` is its byte count without loading it; a TEXT is cast
                // (loaded, bounded by SQLITE_LIMIT_LENGTH) to measure it.
                &format!(
                    "SELECT CASE typeof(\"{column}\") WHEN 'blob' THEN length(\"{column}\") \
                     ELSE length(CAST(\"{column}\" AS BLOB)) END \
                     FROM \"{table}\" WHERE \"{key_column}\" = ?1 LIMIT 1"
                ),
                [key],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        let Some(length) = length else {
            return Ok(Stored::Missing);
        };
        let length = u64::try_from(length).unwrap_or(0);
        if length > cap {
            return Ok(Stored::TooLarge);
        }
        let bytes = self
            .conn
            .query_row(
                &format!("SELECT \"{column}\" FROM \"{table}\" WHERE \"{key_column}\" = ?1 LIMIT 1"),
                [key],
                |row| {
                    Ok(match row.get_ref(0)? {
                        ValueRef::Text(b) | ValueRef::Blob(b) => Some(b.to_vec()),
                        _ => None,
                    })
                },
            )
            .optional()?
            .flatten();
        Ok(bytes.map_or(Stored::Missing, Stored::Bytes))
    }

    /// One stored `.zfo` (the message, or its receipt) read into entries, or the
    /// reason it could not be, in words for a person.
    fn zfo_entries(
        &self,
        table: &str,
        key_column: &str,
        dm_id: i64,
        limits: &Limits,
    ) -> Result<Option<Vec<ZfoEntry>>, DbError> {
        let bytes = match self.stored_blob(table, "data", key_column, dm_id, stored_cap(limits))? {
            Stored::Missing => return Ok(None),
            Stored::TooLarge => {
                return Err(DbError::TooLarge {
                    limit: limits.max_input_bytes,
                });
            }
            Stored::Bytes(bytes) if bytes.is_empty() => return Ok(None),
            Stored::Bytes(bytes) => bytes,
        };
        let zfo = decode_stored(bytes, limits).map_err(DbError::Unreadable)?;
        cmdr_zfo::read_folder(&zfo, limits)
            .map(Some)
            .map_err(|e| DbError::Unreadable(e.to_string()))
    }

    /// The entries of message `dm_id`'s folder: exactly what the `.zfo` reader
    /// makes of the stored signed message, then the delivery receipt's entries
    /// (prefixed `Delivery receipt - `) when the database has one. When the signed
    /// message is missing or doesn't read, the folder is rebuilt from the message
    /// and file rows, with a note entry saying so (see `fallback.rs`).
    ///
    /// Decodes one message, so call it when a folder is opened, not for every
    /// listed message. [`DbError::NoSuchMessage`] when no `messages` row has `dm_id`.
    pub fn folder_entries(&self, dm_id: i64, limits: &Limits) -> Result<Vec<ZfoEntry>, DbError> {
        let exists: bool = self
            .conn
            .query_row("SELECT 1 FROM messages WHERE dmID = ?1 LIMIT 1", [dm_id], |_| Ok(true))
            .optional()?
            .unwrap_or(false);
        if !exists {
            return Err(DbError::NoSuchMessage(dm_id));
        }
        let mut entries = match self.zfo_entries("raw_message_data", "message_id", dm_id, limits) {
            Ok(Some(entries)) => entries,
            Ok(None) => return self.fallback_entries(dm_id, limits, "the database holds no signed message for it"),
            Err(err) => return self.fallback_entries(dm_id, limits, &err.to_string()),
        };
        if self.schema.has_table("raw_delivery_info_data") {
            match self.zfo_entries("raw_delivery_info_data", "message_id", dm_id, limits) {
                Ok(Some(receipt)) => self.add_receipt(&mut entries, receipt),
                Ok(None) => {}
                Err(err) => {
                    let note = format!(
                        "The delivery receipt stored for this message could not be read: {err}.\n\
                         Cmdr has verified nothing in it.\n"
                    );
                    self.add_receipt(
                        &mut entries,
                        vec![ZfoEntry {
                            name: "not readable.txt".to_string(),
                            bytes: note.into_bytes(),
                        }],
                    );
                }
            }
        }
        Ok(entries)
    }

    /// Adds `receipt` entries under the receipt prefix; a name the message's own
    /// entries (or an earlier receipt entry) already took gets ` (2)` and so on.
    fn add_receipt(&self, entries: &mut Vec<ZfoEntry>, receipt: Vec<ZfoEntry>) {
        let reserved: Vec<String> = entries.iter().map(|e| e.name.clone()).collect();
        let reserved_refs: Vec<&str> = reserved.iter().map(String::as_str).collect();
        let raw: Vec<String> = receipt.iter().map(|e| format!("{RECEIPT_PREFIX}{}", e.name)).collect();
        let raw_refs: Vec<Option<&str>> = raw.iter().map(|n| Some(n.as_str())).collect();
        let names = cmdr_zfo::safe_names(&raw_refs, &reserved_refs);
        for (entry, name) in receipt.into_iter().zip(names) {
            entries.push(ZfoEntry {
                name,
                bytes: entry.bytes,
            });
        }
    }

    /// The about text for the folder tree's root. `copied` says the database was
    /// read from a private copy made when it was opened (a snapshot, not the live file).
    pub fn about_text(&self, list: &MessageList, copied: bool) -> String {
        let mut out = String::new();
        out.push_str(
            "This is a read-only view of a Datovka message database.\n\
             Cmdr has not verified any signature or time stamp in it, and nothing in this view is \
             Cmdr's statement that a message is valid or authentic. Each folder holds what the \
             signed message stored in the database says; the signature can be checked at the \
             official data-box portal (datovka.gov.cz), only if you are comfortable uploading the \
             contents.\n\n",
        );
        out.push_str(
            "The database is opened read-only and without changing it: no journal or other file is \
             written next to it.\n\n",
        );
        if copied {
            out.push_str(
                "This view was read from a copy made when you opened the file, so it is a snapshot: \
                 the original may be newer. Cmdr could check for an unfinished journal beside the \
                 original only where it could see the file's own path, not for a file it only read \
                 through a network or other volume. If Datovka is open or writing to the original, \
                 close it and open the file again.\n\n",
            );
        }
        out.push_str(&format!(
            "Messages in the database: {}\nMessages shown: {}\n",
            group_digits(list.total),
            group_digits(list.heads.len() as u64)
        ));
        if list.is_truncated() {
            out.push_str(
                "The database holds more messages than are shown; the ones with the highest IDs \
                 (the newest) are listed.\n",
            );
        }
        out.push_str(
            "\nA folder whose signed original is missing from the database, or can't be read, is \
             rebuilt from the database's message and file rows and says so in its first entry; \
             that is not the signed message.\n",
        );
        out
    }
}

fn group_digits(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}
