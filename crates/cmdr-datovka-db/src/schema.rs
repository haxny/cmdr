//! What the database's tables and columns are, read once with `PRAGMA table_info`.
//! The layout differs by Datovka version (`attNum`, `dmVODZ`, `attsNum` came
//! later, `PRAGMA user_version` is 0 in every version seen), so no query assumes a
//! column: it asks this.

use std::collections::{HashMap, HashSet};

use rusqlite::Connection;

use crate::error::DbError;

/// The tables and columns of a database, lowercase table name to its column set.
#[derive(Debug, Default)]
pub(crate) struct Schema {
    tables: HashMap<String, HashSet<String>>,
}

/// Tables a database must have to count as a Datovka message database.
const REQUIRED: [(&str, &[&str]); 3] = [
    ("messages", &["dmID"]),
    ("raw_message_data", &["message_id", "data"]),
    ("files", &["message_id"]),
];

impl Schema {
    pub(crate) fn read(conn: &Connection) -> Result<Self, DbError> {
        let mut names = conn.prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?;
        let table_names: Vec<String> = names
            .query_map([], |row| row.get::<_, String>(0))?
            .collect::<Result<_, _>>()?;
        let mut tables = HashMap::new();
        for table in table_names {
            // Only tables this crate ever asks about are described, so a hostile
            // file with a million tables costs one row each, not a pragma each.
            let lower = table.to_ascii_lowercase();
            if !matches!(
                lower.as_str(),
                "messages" | "raw_message_data" | "files" | "raw_delivery_info_data" | "events"
            ) {
                continue;
            }
            let mut columns = HashSet::new();
            // `table` is one of the five fixed names above, so quoting it is enough.
            let mut info = conn.prepare(&format!("PRAGMA table_info(\"{lower}\")"))?;
            for column in info.query_map([], |row| row.get::<_, String>(1))? {
                columns.insert(column?.to_ascii_lowercase());
            }
            tables.insert(lower, columns);
        }
        let schema = Self { tables };
        for (table, columns) in REQUIRED {
            for column in columns {
                if !schema.has_column(table, column) {
                    return Err(DbError::NotDatovka(format!("no column {table}.{column}")));
                }
            }
        }
        Ok(schema)
    }

    pub(crate) fn has_table(&self, table: &str) -> bool {
        self.tables.contains_key(table)
    }

    pub(crate) fn has_column(&self, table: &str, column: &str) -> bool {
        self.tables
            .get(table)
            .is_some_and(|columns| columns.contains(&column.to_ascii_lowercase()))
    }

    /// `column` as a select expression for `table`, capped to `max_chars` when it is
    /// text, or `NULL` when this version of the database has no such column.
    pub(crate) fn text_or_null(&self, table: &str, column: &str, max_chars: usize) -> String {
        if self.has_column(table, column) {
            format!("substr(\"{column}\", 1, {max_chars})")
        } else {
            "NULL".to_string()
        }
    }
}
