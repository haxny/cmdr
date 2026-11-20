//! The typed failures of reading a Datovka message database. Callers classify by
//! variant, never by the text: the `String` payloads are for display and logs.

/// Why a Datovka message database couldn't be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DbError {
    /// The file doesn't start with the SQLite magic.
    NotSqlite,
    /// SQLite, but not a Datovka message database. The payload names what is
    /// missing (a table, or a column), for display.
    NotDatovka(String),
    /// A journal or write-ahead log sits next to the file with unmerged content, so
    /// reading the main file alone (which is all an immutable open does) could show
    /// a state Datovka never had. Close Datovka, or copy the file once it has.
    InUse,
    /// The file is over the size Cmdr copies or reads (the payload is the cap).
    TooLarge {
        /// The cap in bytes.
        limit: u64,
    },
    /// A stored message or receipt doesn't read (not base64, not a CMS container,
    /// not ISDS XML). The text is for display only.
    Unreadable(String),
    /// The message isn't in the database.
    NoSuchMessage(i64),
    /// SQLite refused: a corrupt or hostile file, or an I/O failure under it. The
    /// text is for display only.
    Sqlite(String),
}

impl std::fmt::Display for DbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotSqlite => f.write_str("not a SQLite database"),
            Self::NotDatovka(what) => write!(f, "not a Datovka message database ({what})"),
            Self::InUse => f.write_str(
                "the database has an unfinished journal or write-ahead log next to it; close Datovka, or copy the file after it is closed",
            ),
            Self::TooLarge { limit } => write!(f, "the database is over the size limit (limit in bytes: {limit})"),
            Self::Unreadable(why) => write!(f, "the stored message could not be read: {why}"),
            Self::NoSuchMessage(id) => write!(f, "message {id} is not in the database"),
            Self::Sqlite(why) => write!(f, "SQLite could not read the database: {why}"),
        }
    }
}

impl std::error::Error for DbError {}

impl From<rusqlite::Error> for DbError {
    fn from(err: rusqlite::Error) -> Self {
        Self::Sqlite(err.to_string())
    }
}
