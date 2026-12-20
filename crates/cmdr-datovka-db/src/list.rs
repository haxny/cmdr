//! The cheap half: the list of messages, from the `messages` rows alone. No raw
//! message is read and no attachment decoded, so a database of tens of thousands of
//! messages lists in one pass over one table with bounded memory.

use crate::error::DbError;
use crate::open::DatovkaDb;
use crate::text::name_part;
use crate::time::parse_iso_epoch;

/// The most messages listed. A person's data box holds at most a few tens of
/// thousands of messages in practice; past this the newest are shown and the About
/// text says so, so a hostile file can't cost unbounded memory in the tree.
const MAX_MESSAGES: usize = 200_000;

/// One message as the folder list shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageHead {
    /// The message's `dmID`, the database's key for it.
    pub dm_id: i64,
    /// A safe, unique, flat folder name (never a path), made from the ID, the
    /// sender, the subject, and the delivery day as the row states them.
    pub folder_name: String,
    /// The delivery time as Unix seconds, when the row's text reads as a time.
    pub delivered: Option<i64>,
}

/// The listing: the messages shown, and how many the database holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MessageList {
    /// The messages shown, newest ID first.
    pub heads: Vec<MessageHead>,
    /// How many listable rows (an integer `dmID`) `messages` holds, shown or not.
    pub total: u64,
}

impl MessageList {
    /// Whether the database holds more messages than are shown.
    pub fn is_truncated(&self) -> bool {
        self.total > self.heads.len() as u64
    }
}

impl DatovkaDb {
    /// Lists the messages from the `messages` table only, newest `dmID` first, at
    /// most 200,000. Each text column is cut inside SQLite (`substr`), so a row
    /// with a gigabyte annotation costs nothing.
    pub fn list_messages(&self) -> Result<MessageList, DbError> {
        let s = &self.schema;
        let sql = format!(
            "SELECT dmID, {sender}, {annotation}, {delivered} FROM messages \
             WHERE typeof(dmID) = 'integer' ORDER BY dmID DESC LIMIT {limit}",
            sender = s.text_or_null("messages", "dmSender", 200),
            annotation = s.text_or_null("messages", "dmAnnotation", 300),
            delivered = s.text_or_null("messages", "dmDeliveryTime", 40),
            limit = MAX_MESSAGES,
        );
        let mut statement = self.conn.prepare(&sql)?;
        let mut rows = statement.query([])?;
        let mut raw: Vec<(i64, String, Option<i64>)> = Vec::new();
        while let Some(row) = rows.next()? {
            let dm_id: i64 = row.get(0)?;
            let sender = text_at(row, 1);
            let annotation = text_at(row, 2);
            let delivery = text_at(row, 3);
            let mut name = dm_id.to_string();
            if let Some(sender) = name_part(sender.as_deref(), 40) {
                name.push_str(" - ");
                name.push_str(&sender);
            }
            if let Some(subject) = name_part(annotation.as_deref(), 60) {
                name.push_str(" - ");
                name.push_str(&subject);
            }
            if let Some(day) = delivery.as_deref().and_then(cmdr_zfo::plausible_day) {
                name.push_str(&format!(" ({day})"));
            }
            raw.push((dm_id, name, delivery.as_deref().and_then(parse_iso_epoch)));
        }
        let total: i64 = self.conn.query_row(
            "SELECT count(*) FROM messages WHERE typeof(dmID) = 'integer'",
            [],
            |row| row.get(0),
        )?;
        let names = cmdr_zfo::safe_names(&raw.iter().map(|(_, n, _)| Some(n.as_str())).collect::<Vec<_>>(), &[]);
        let heads = raw
            .into_iter()
            .zip(names)
            .map(|((dm_id, _, delivered), folder_name)| MessageHead {
                dm_id,
                folder_name,
                delivered,
            })
            .collect();
        Ok(MessageList {
            heads,
            total: u64::try_from(total).unwrap_or(0),
        })
    }
}

/// A column's value as text, whatever type SQLite stored (an older file keeps text
/// in a BLOB column); `None` for `NULL`.
pub(crate) fn text_at(row: &rusqlite::Row<'_>, index: usize) -> Option<String> {
    use rusqlite::types::ValueRef;
    match row.get_ref(index).ok()? {
        ValueRef::Text(bytes) | ValueRef::Blob(bytes) => Some(String::from_utf8_lossy(bytes).into_owned()),
        ValueRef::Integer(n) => Some(n.to_string()),
        ValueRef::Real(x) => Some(x.to_string()),
        ValueRef::Null => None,
    }
}
