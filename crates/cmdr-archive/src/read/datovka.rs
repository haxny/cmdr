//! The Datovka message database (read-only): a SQLite file presented as one folder
//! per message, each folder holding what `cmdr-zfo` makes of the signed message the
//! row stores (`cmdr-datovka-db` does the SQLite side).
//!
//! Unlike every other format the tree is NOT built whole: [`parse`] lists only the
//! `messages` rows (a folder node per message, plus one About text), so a database
//! of tens of thousands of messages opens without decoding a single attachment. A
//! folder's entries are decoded when the folder is listed or an entry is read
//! ([`DatovkaStore`]), and the index asks the store for the nodes under a message
//! folder (`ArchiveIndex::list` / `get`). What is kept between calls is bounded:
//! entry NAMES and SIZES of the last few folders, never their bytes.
//!
//! The database is opened in place only from a local file system; from a network
//! share or any other volume layer it is first COPIED (bounded, private, deleted
//! with the index) because SQLite's locking over SMB or NFS corrupts databases. See
//! `crates/cmdr-archive/src/read/DETAILS.md` § "Datovka database".

use std::collections::HashMap;
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use cmdr_datovka_db::{DatovkaDb, DbError, Limits, MessageList, ZfoEntry};
use cmdr_fs::ignore_poison::IgnorePoison;

use super::error::ArchiveError;
use super::index::ArchiveNode;
use super::raw::RawEntry;
use super::reader::{ArchiveEntryReader, CHUNK_SIZE};
use super::source::ArchiveByteSource;

/// The largest database copied to a private temp file when it can't be opened in
/// place. A Datovka database of a busy data box is tens to a few hundred MB.
pub(super) const MAX_COPY_BYTES: u64 = 1024 * 1024 * 1024;

/// The first entry of the root: what this view is, and what it is not.
const ABOUT_NAME: &str = "00 About this database.txt";

/// How many folders' entry lists are remembered (names and sizes only).
const META_SLOTS: usize = 4;

/// Types a database failure for the archive layer. A file that is not (or no
/// longer) a Datovka database is `NotAnArchive`; one SQLite can't read is `Corrupt`.
impl From<DbError> for ArchiveError {
    fn from(err: DbError) -> Self {
        match err {
            DbError::NotSqlite | DbError::NotDatovka(_) => Self::NotAnArchive,
            DbError::InUse => Self::Unsupported(err.to_string()),
            DbError::TooLarge { .. } => Self::TooLarge(err.to_string()),
            DbError::NoSuchMessage(id) => Self::NotFound(id.to_string()),
            DbError::Sqlite(_) | DbError::Unreadable(_) => Self::Corrupt(err.to_string()),
        }
    }
}

/// A private temp copy of a database that couldn't be opened in place. The file is
/// created exclusively (`0600`) in the system temp dir and deleted on drop; the
/// original is only ever READ, byte by byte, through the byte source.
struct TempCopy {
    path: PathBuf,
}

impl TempCopy {
    fn from_source(source: &dyn ArchiveByteSource) -> Result<Self, ArchiveError> {
        let size = source.size();
        if size > MAX_COPY_BYTES {
            return Err(ArchiveError::TooLarge(format!(
                "the database is {size} bytes and is not on this Mac's own disk, so Cmdr would have to copy it to read it, \
                 and it is over the {MAX_COPY_BYTES}-byte copy limit. Copy the file to a local folder yourself, then open the copy"
            )));
        }
        let path = std::env::temp_dir().join(format!("cmdr-datovka-{}.db", uuid::Uuid::new_v4()));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        let file = options.open(&path)?;
        // From here the guard owns the file: any early return deletes it.
        let copy = Self { path };
        let mut out = std::io::BufWriter::new(file);
        let mut buf = vec![0u8; 1024 * 1024];
        let mut offset = 0u64;
        while offset < size {
            let want = buf.len().min((size - offset) as usize);
            match source.read_at(offset, &mut buf[..want])? {
                0 => {
                    return Err(ArchiveError::Corrupt(
                        "the database ended early while copying it".into(),
                    ));
                }
                n => {
                    out.write_all(&buf[..n])?;
                    offset += n as u64;
                }
            }
        }
        out.flush()?;
        Ok(copy)
    }
}

impl Drop for TempCopy {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_file(&self.path) {
            log::debug!(target: "archive", "Couldn't remove the temporary database copy: {e}");
        }
    }
}

/// One listed folder entry: a name and a size.
type Meta = Arc<Vec<(String, u64)>>;

/// The shared, lazily-read side of a Datovka database index.
pub(super) struct DatovkaStore {
    /// Declared first, so the connection closes before the temp copy is deleted.
    db: Mutex<DatovkaDb>,
    _copy: Option<TempCopy>,
    /// Folder name to message ID and the delivery time (Unix seconds), exactly as
    /// the tree names them.
    folders: HashMap<String, (i64, Option<i64>)>,
    /// The root's text entries (the About text), by name.
    root_files: HashMap<String, Vec<u8>>,
    /// The last few folders' entry names and sizes, newest last.
    meta: Mutex<Vec<(i64, Meta)>>,
}

/// Reads the folder tree's top level from `source`: opens (or copies, then opens)
/// the database and lists the messages. Returns the root's raw entries and the store.
pub(super) fn parse(source: &dyn ArchiveByteSource) -> Result<(Vec<(RawEntry, ())>, DatovkaStore), ArchiveError> {
    let (db, copy) = open_db(source)?;
    let list = db.list_messages()?;
    let about = db.about_text(&list).into_bytes();
    let entries = root_entries(&list, about.len() as u64);
    let folders = list
        .heads
        .iter()
        .map(|h| (h.folder_name.clone(), (h.dm_id, h.delivered)))
        .collect();
    let store = DatovkaStore {
        db: Mutex::new(db),
        _copy: copy,
        folders,
        root_files: HashMap::from([(ABOUT_NAME.to_string(), about)]),
        meta: Mutex::new(Vec::new()),
    };
    Ok((entries, store))
}

fn open_db(source: &dyn ArchiveByteSource) -> Result<(DatovkaDb, Option<TempCopy>), ArchiveError> {
    if let Some(path) = source.local_path()
        && crate::local_fs::is_local_filesystem(path)
    {
        return Ok((DatovkaDb::open(path)?, None));
    }
    let copy = TempCopy::from_source(source)?;
    let db = DatovkaDb::open(&copy.path)?;
    Ok((db, Some(copy)))
}

fn root_entries(list: &MessageList, about_len: u64) -> Vec<(RawEntry, ())> {
    let mut entries = Vec::with_capacity(list.heads.len() + 1);
    entries.push((raw(ABOUT_NAME, false, about_len, None), ()));
    for head in &list.heads {
        entries.push((raw(&head.folder_name, true, 0, head.delivered), ()));
    }
    entries
}

fn raw(name: &str, is_dir: bool, size: u64, modified: Option<i64>) -> RawEntry {
    RawEntry {
        name: name.to_string(),
        is_dir,
        is_symlink: false,
        size,
        compressed_size: size,
        modified,
        encrypted: false,
        mode: None,
        xattrs: Vec::new(),
        sidecar_bytes: None,
    }
}

impl DatovkaStore {
    /// Whether `path` (an inner path with no slashes) is a message folder.
    pub(super) fn is_folder(&self, path: &str) -> bool {
        self.folders.contains_key(path)
    }

    /// The decoded entries of message `dm_id`. A failure is not hidden: the folder
    /// holds one text entry saying what went wrong, so the tree, a listing, and a
    /// read all agree.
    fn entries(&self, dm_id: i64) -> Vec<ZfoEntry> {
        let db = self.db.lock_ignore_poison();
        match db.folder_entries(dm_id, &Limits::default()) {
            Ok(entries) => entries,
            Err(err) => {
                log::debug!(target: "archive", "Couldn't read message {dm_id} from the database: {err}");
                vec![ZfoEntry {
                    name: "00 Could not read this message.txt".to_string(),
                    bytes: format!(
                        "Cmdr could not read this message from the database: {err}.\nNothing here is verified.\n"
                    )
                    .into_bytes(),
                }]
            }
        }
    }

    fn folder_meta(&self, dm_id: i64) -> Meta {
        if let Some((_, meta)) = self.meta.lock_ignore_poison().iter().find(|(id, _)| *id == dm_id) {
            return Arc::clone(meta);
        }
        let meta: Meta = Arc::new(
            self.entries(dm_id)
                .iter()
                .map(|e| (e.name.clone(), e.bytes.len() as u64))
                .collect(),
        );
        let mut slots = self.meta.lock_ignore_poison();
        if slots.len() >= META_SLOTS {
            slots.remove(0);
        }
        slots.push((dm_id, Arc::clone(&meta)));
        meta
    }

    fn child_node(folder: &str, delivered: Option<i64>, name: &str, size: u64) -> ArchiveNode {
        ArchiveNode {
            name: name.to_string(),
            path: format!("{folder}/{name}"),
            is_dir: false,
            is_symlink: false,
            size: Some(size),
            compressed_size: Some(size),
            modified: delivered,
            encrypted: false,
            mode: None,
        }
    }

    /// The children of the message folder at `path`, directories-first order does
    /// not apply (all are files); sorted by name, case-insensitively, like the tree.
    pub(super) fn list_folder(&self, path: &str) -> Vec<ArchiveNode> {
        let Some(&(dm_id, delivered)) = self.folders.get(path) else {
            return Vec::new();
        };
        let mut nodes: Vec<ArchiveNode> = self
            .folder_meta(dm_id)
            .iter()
            .map(|(name, size)| Self::child_node(path, delivered, name, *size))
            .collect();
        nodes.sort_by_key(|n| n.name.to_lowercase());
        nodes
    }

    /// The node for `folder/entry`, when it exists.
    pub(super) fn child(&self, path: &str) -> Option<ArchiveNode> {
        let (folder, name) = path.split_once('/')?;
        let &(dm_id, delivered) = self.folders.get(folder)?;
        self.folder_meta(dm_id)
            .iter()
            .find(|(entry, _)| entry == name)
            .map(|(entry, size)| Self::child_node(folder, delivered, entry, *size))
    }

    /// Streams the entry at `inner` (`About text` at the root, or `folder/entry`) in
    /// chunks, decoding the one message on the blocking pool.
    pub(super) fn open_read(self: &Arc<Self>, inner: &str, total: u64) -> Result<ArchiveEntryReader, ArchiveError> {
        let target = inner.to_string();
        let store = Arc::clone(self);
        Ok(ArchiveEntryReader::spawn_with(total, move |tx| {
            let bytes = if let Some(bytes) = store.root_files.get(&target) {
                bytes.clone()
            } else if let Some((folder, name)) = target.split_once('/')
                && let Some(&(dm_id, _)) = store.folders.get(folder)
            {
                match store.entries(dm_id).into_iter().find(|e| e.name == name) {
                    Some(entry) => entry.bytes,
                    None => return tx.send_err(ArchiveError::NotFound(target)),
                }
            } else {
                return tx.send_err(ArchiveError::NotFound(target));
            };
            for chunk in bytes.chunks(CHUNK_SIZE) {
                if !tx.send(chunk.to_vec()) {
                    return; // consumer gone: the cancel path
                }
            }
        }))
    }
}

#[cfg(test)]
#[path = "datovka_test.rs"]
mod tests;
