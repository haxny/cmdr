//! A folder rebuilt from the `messages`, `files`, and `events` rows, for a message
//! whose signed original is missing from the database or doesn't read. It is NOT
//! the signed message, and its first entry says so; nothing in it is verified.

use std::fmt::Write as _;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;

use crate::error::DbError;
use crate::list::text_at;
use crate::open::DatovkaDb;
use cmdr_zfo::{Limits, ZfoEntry};

const NOTE_NAME: &str = "00 Not the signed original.txt";
const ENVELOPE_NAME: &str = "envelope from database.txt";

/// The envelope columns shown, with the label each gets. A column this database
/// version doesn't have is skipped.
const ENVELOPE_COLUMNS: [(&str, &str); 14] = [
    ("dmAnnotation", "Subject"),
    ("dmSender", "From"),
    ("dbIDSender", "From box ID"),
    ("dmSenderAddress", "From address"),
    ("dmRecipient", "To"),
    ("dbIDRecipient", "To box ID"),
    ("dmRecipientAddress", "To address"),
    ("dmToHands", "To the hands of"),
    ("dmDeliveryTime", "Delivered"),
    ("dmAcceptanceTime", "Accepted"),
    ("dmMessageStatus", "Message status"),
    ("dmSenderRefNumber", "Sender reference"),
    ("dmRecipientRefNumber", "Recipient reference"),
    ("dmAttachmentSize", "Attachment size (kB)"),
];

impl DatovkaDb {
    /// Builds the fallback folder. `reason` is the plain-words cause (no signed
    /// message stored, or why the stored one didn't read).
    pub(crate) fn fallback_entries(&self, dm_id: i64, limits: &Limits, reason: &str) -> Result<Vec<ZfoEntry>, DbError> {
        let mut envelope = String::new();
        let _ = writeln!(envelope, "Message ID: {dm_id}");
        let columns: Vec<String> = ENVELOPE_COLUMNS
            .iter()
            .map(|(column, _)| self.schema.text_or_null("messages", column, 2_000))
            .collect();
        let sql = format!("SELECT {} FROM messages WHERE dmID = ?1 LIMIT 1", columns.join(", "));
        self.conn.query_row(&sql, [dm_id], |row| {
            for (index, (_, label)) in ENVELOPE_COLUMNS.iter().enumerate() {
                crate::text::field(&mut envelope, label, text_at(row, index).as_deref());
            }
            Ok(())
        })?;
        let events = self.event_lines(dm_id)?;
        if !events.is_empty() {
            envelope.push_str("\nEvents (as the database's events rows say):\n");
            envelope.push_str(&events);
        }

        let (attachments, attachment_notes) = self.attachments(dm_id, limits)?;
        let names = cmdr_zfo::safe_names(
            &attachments.iter().map(|(n, _)| n.as_deref()).collect::<Vec<_>>(),
            &[NOTE_NAME, ENVELOPE_NAME],
        );
        envelope.push_str("\nAttachments (rebuilt from the database's files rows):\n");
        if attachments.is_empty() {
            envelope.push_str("  none\n");
        }
        for (name, note) in names.iter().zip(&attachment_notes) {
            match note {
                Some(note) => {
                    let _ = writeln!(envelope, "  {name} - not shown: {note}");
                }
                None => {
                    let _ = writeln!(envelope, "  {name}");
                }
            }
        }

        let mut note = String::new();
        let _ = writeln!(note, "This folder is NOT the signed message.");
        let _ = writeln!(
            note,
            "The database has no signed original for it that Cmdr could read ({reason}), so the \
             folder was rebuilt from the message, file, and event rows of the database."
        );
        note.push_str(
            "Those rows are plain database fields that anyone with the file can edit. Cmdr has not \
             verified any signature or time stamp, and nothing here is Cmdr's statement that the \
             message is valid or authentic.\n",
        );

        let mut entries = vec![
            ZfoEntry {
                name: NOTE_NAME.to_string(),
                bytes: note.into_bytes(),
            },
            ZfoEntry {
                name: ENVELOPE_NAME.to_string(),
                bytes: envelope.into_bytes(),
            },
        ];
        for ((_, bytes), name) in attachments.into_iter().zip(names) {
            if let Some(bytes) = bytes {
                entries.push(ZfoEntry { name, bytes });
            }
        }
        Ok(entries)
    }

    /// The message's event rows as indented lines, newest cap 200 rows.
    fn event_lines(&self, dm_id: i64) -> Result<String, DbError> {
        if !self.schema.has_table("events") {
            return Ok(String::new());
        }
        let time = self.schema.text_or_null("events", "dmEventTime", 40);
        let descr = self.schema.text_or_null("events", "dmEventDescr", 500);
        let mut statement = self.conn.prepare(&format!(
            "SELECT {time}, {descr} FROM events WHERE message_id = ?1 LIMIT 200"
        ))?;
        let mut rows = statement.query([dm_id])?;
        let mut out = String::new();
        while let Some(row) = rows.next()? {
            let time = text_at(row, 0).map(|t| cmdr_zfo::one_line(&t)).unwrap_or_default();
            let descr = text_at(row, 1).map(|t| cmdr_zfo::one_line(&t)).unwrap_or_default();
            let _ = writeln!(out, "  {time}  {descr}");
        }
        Ok(out)
    }

    /// The message's attachments from the `files` rows: each raw name with its
    /// decoded bytes (`None` when a cap or bad base64 leaves it out), and the
    /// reason for each left out. Caps as in `cmdr-zfo`: count, per attachment,
    /// total. The content is measured BEFORE it is read.
    #[allow(
        clippy::type_complexity,
        reason = "a private pair of parallel lists; a struct would add nothing"
    )]
    fn attachments(
        &self,
        dm_id: i64,
        limits: &Limits,
    ) -> Result<(Vec<(Option<String>, Option<Vec<u8>>)>, Vec<Option<String>>), DbError> {
        if !self.schema.has_column("files", "dmEncodedContent") {
            return Ok((Vec::new(), Vec::new()));
        }
        let descr = self.schema.text_or_null("files", "_dmFileDescr", 500);
        let mut statement = self.conn.prepare(&format!(
            "SELECT rowid, {descr} FROM files WHERE message_id = ?1 ORDER BY rowid LIMIT {}",
            limits.max_attachments + 1
        ))?;
        let rows: Vec<(i64, Option<String>)> = {
            let mut rows = statement.query([dm_id])?;
            let mut out = Vec::new();
            while let Some(row) = rows.next()? {
                out.push((row.get(0)?, text_at(row, 1)));
            }
            out
        };
        if rows.len() > limits.max_attachments {
            return Err(DbError::Unreadable(format!(
                "more than {} attachment rows",
                limits.max_attachments
            )));
        }
        let mut attachments = Vec::new();
        let mut notes = Vec::new();
        let mut used = 0u64;
        for (rowid, name) in rows {
            let cap = limits.max_attachment_bytes / 3 * 4 + 64;
            let (bytes, note) = match self.stored_blob("files", "dmEncodedContent", "rowid", rowid, cap)? {
                crate::folder::Stored::Missing => (Some(Vec::new()), None),
                crate::folder::Stored::TooLarge => (
                    None,
                    Some(format!(
                        "over the {} byte attachment limit",
                        limits.max_attachment_bytes
                    )),
                ),
                crate::folder::Stored::Bytes(raw) => {
                    let cleaned: Vec<u8> = raw.into_iter().filter(|b| !b.is_ascii_whitespace()).collect();
                    match STANDARD.decode(&cleaned) {
                        Err(_) => (None, Some("the stored content is not valid base64".to_string())),
                        Ok(decoded) if used + decoded.len() as u64 > limits.max_total_bytes => (
                            None,
                            Some(format!("over the {} byte total limit", limits.max_total_bytes)),
                        ),
                        Ok(decoded) => {
                            used += decoded.len() as u64;
                            (Some(decoded), None)
                        }
                    }
                }
            };
            attachments.push((name, bytes));
            notes.push(note);
        }
        Ok((attachments, notes))
    }
}
