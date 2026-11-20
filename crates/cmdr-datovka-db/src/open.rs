//! Opening the database: read-only, immutable, and only when it really is a
//! Datovka message database (never by the file name alone).

use std::io::Read;
use std::path::Path;

use rusqlite::limits::Limit;
use rusqlite::{Connection, OpenFlags};

use crate::error::DbError;
use crate::schema::Schema;

/// The first 16 bytes of every SQLite database.
const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";

/// The largest single value (a row's whole signed message, an attachment) SQLite
/// will hand back; a hostile file claiming more fails the query instead of
/// allocating it. Above the biggest message the readers accept (the zfo input cap
/// is 160 MiB, base64 4/3 of that), below SQLite's own 1 GB default.
const MAX_VALUE_BYTES: i32 = 256 * 1024 * 1024;

/// Whether `header` (a file's first bytes) opens like a SQLite database. Only the
/// routing layer's first, cheap check: it also matches `tag.db` and `prefs.db`,
/// so a file is a Datovka database only after [`is_message_database`].
pub fn looks_like_sqlite(header: &[u8]) -> bool {
    header.starts_with(SQLITE_MAGIC)
}

/// An open, read-only Datovka message database.
pub struct DatovkaDb {
    pub(crate) conn: Connection,
    pub(crate) schema: Schema,
}

impl std::fmt::Debug for DatovkaDb {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DatovkaDb").finish_non_exhaustive()
    }
}

/// Percent-encodes `path` into a `file:` URI SQLite accepts, with the query that
/// makes the open read-only and immutable. `%`, `?`, `#`, and every byte outside
/// the unreserved set (other than `/`) are escaped, so no character of a file name
/// can end the path early or add a parameter.
fn immutable_uri(path: &Path) -> String {
    #[cfg(unix)]
    let raw: Vec<u8> = {
        use std::os::unix::ffi::OsStrExt as _;
        path.as_os_str().as_bytes().to_vec()
    };
    #[cfg(not(unix))]
    let raw: Vec<u8> = path.to_string_lossy().into_owned().into_bytes();
    let mut uri = String::from("file:");
    for byte in raw {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~') {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri.push_str("?mode=ro&immutable=1");
    uri
}

fn has_content(path: &Path, suffix: &str) -> bool {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    std::fs::metadata(std::path::PathBuf::from(name)).is_ok_and(|m| m.len() > 0)
}

impl DatovkaDb {
    /// Opens `path` (an absolute path to a LOCAL file) read-only and immutable, and
    /// checks it is a Datovka message database.
    ///
    /// Never opens a network file: a caller reaches this only with a local path (the
    /// archive backend copies a file from a network volume to a private temporary
    /// file first, see `DETAILS.md`). Fails typed: [`DbError::NotSqlite`],
    /// [`DbError::NotDatovka`], [`DbError::InUse`], or [`DbError::Sqlite`].
    pub fn open(path: &Path) -> Result<Self, DbError> {
        let mut header = [0u8; 16];
        let mut file = std::fs::File::open(path).map_err(|e| DbError::Sqlite(e.to_string()))?;
        file.read_exact(&mut header).map_err(|_| DbError::NotSqlite)?;
        drop(file);
        if !looks_like_sqlite(&header) {
            return Err(DbError::NotSqlite);
        }
        let conn = Connection::open_with_flags(
            immutable_uri(path),
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.set_limit(Limit::SQLITE_LIMIT_LENGTH, MAX_VALUE_BYTES)?;
        // Belt and braces on a file we don't trust: no writes through this handle,
        // no schema-defined functions or views running code, page-level sanity checks.
        conn.execute_batch("PRAGMA query_only = ON; PRAGMA trusted_schema = OFF; PRAGMA cell_size_check = ON;")?;
        let schema = Schema::read(&conn)?;
        // Checked AFTER the schema, so a Datovka database that Datovka is writing is
        // still recognized as one (and the person is told to close Datovka) rather than
        // treated as some other file.
        if has_content(path, "-wal") || has_content(path, "-journal") {
            return Err(DbError::InUse);
        }
        Ok(Self { conn, schema })
    }
}

/// Whether `path` is a Datovka message database: the SQLite magic AND the message
/// tables. Any failure to answer is `false`, so a routing check never claims a file
/// it could not read (`tag.db`, `prefs.db`, `records_management.db`, and
/// `messages.shelf.db` all answer `false`). A database with an unfinished journal
/// IS one (it answers `true`; opening it says to close Datovka first).
pub fn is_message_database(path: &Path) -> bool {
    matches!(DatovkaDb::open(path), Ok(_) | Err(DbError::InUse))
}
