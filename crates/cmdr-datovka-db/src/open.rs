//! Opening the database: read-only, immutable, and only when it really is a
//! Datovka message database (never by the file name alone).

use std::io::Read;
use std::path::Path;

use rusqlite::Connection;
use rusqlite::limits::Limit;

use crate::error::DbError;
use crate::schema::Schema;

/// The first 16 bytes of every SQLite database.
const SQLITE_MAGIC: &[u8; 16] = b"SQLite format 3\0";

/// The largest single value (a row's whole signed message, an attachment) SQLite
/// will hand back; a hostile file claiming more fails the query instead of
/// allocating it. Above the biggest message the readers accept (the zfo input cap
/// is 160 MiB, base64 4/3 of that is about 213 MiB), below SQLite's own 1 GB default, so even
/// the one read that has to load a whole value (a TEXT cast to measure it) is bounded.
const MAX_VALUE_BYTES: i32 = 224 * 1024 * 1024;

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

fn has_content(path: &Path, suffix: &str) -> bool {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    // allowed-native-text: the native path of the database plus a sidecar suffix, never app text
    std::fs::metadata(std::path::PathBuf::from(name)).is_ok_and(|m| m.len() > 0)
}

/// Whether a non-empty `-journal` or `-wal` sits next to the database at `path`.
/// An immutable open ignores both, so reading the main file alone could show a
/// state Datovka never had. The path is resolved first (`canonicalize`), so a
/// symlink to the database is checked beside the REAL file, where SQLite and
/// Datovka keep the sidecars. A path that can't be resolved is checked as given.
/// Callers that copy the file (the archive layer, for a network share) ask this of
/// the ORIGINAL before copying, because the copy has no sidecars.
pub fn has_unfinished_journal(path: &Path) -> bool {
    let real = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    has_content(&real, "-wal") || has_content(&real, "-journal")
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
        let conn = cmdr_fs::sqlite_util::open_read_only_immutable(path)?;
        conn.set_limit(Limit::SQLITE_LIMIT_LENGTH, MAX_VALUE_BYTES)?;
        // Belt and braces on a file we don't trust: no writes through this handle,
        // no schema-defined functions or views running code, page-level sanity checks.
        conn.execute_batch("PRAGMA query_only = ON; PRAGMA trusted_schema = OFF; PRAGMA cell_size_check = ON;")?;
        let schema = Schema::read(&conn)?;
        // Checked AFTER the schema, so a Datovka database that Datovka is writing is
        // still recognized as one (and the person is told to close Datovka) rather than
        // treated as some other file.
        if has_unfinished_journal(path) {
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
///
/// Called by the routing layer on every boundary check, so the answer is cached by
/// `(path, size, modified)` in a small bounded cache (64 files, oldest dropped): a
/// repeat costs one `stat`, an edited file asks again. Blocking (a `stat`, and on a
/// miss one read-only open), so not for a UI thread that can't wait on a disk.
pub fn is_message_database(path: &Path) -> bool {
    let key = std::fs::metadata(path)
        .ok()
        .map(|m| (path.to_path_buf(), m.len(), m.modified().ok()));
    if let Some(key) = &key
        && let Some(hit) = probe_cache()
            .lock()
            .ok()
            .and_then(|c| c.iter().find(|(k, _)| k == key).map(|(_, answer)| *answer))
    {
        return hit;
    }
    let answer = matches!(DatovkaDb::open(path), Ok(_) | Err(DbError::InUse));
    if let Some(key) = key
        && let Ok(mut cache) = probe_cache().lock()
    {
        if cache.len() >= PROBE_CACHE_SLOTS {
            cache.remove(0);
        }
        cache.push((key, answer));
    }
    answer
}

/// How many files' answers [`is_message_database`] remembers.
const PROBE_CACHE_SLOTS: usize = 64;

type ProbeKey = (std::path::PathBuf, u64, Option<std::time::SystemTime>);

fn probe_cache() -> &'static std::sync::Mutex<Vec<(ProbeKey, bool)>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Vec<(ProbeKey, bool)>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}
