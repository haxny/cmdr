use std::fs::{File, Metadata};
use std::io;
use std::path::Path;

/// Other targets: no answer, so every database is copied.
pub(crate) fn is_local_filesystem(_path: &Path) -> bool {
    false
}

/// Other targets: `create_new`; the temp dir is per-user.
pub(crate) fn create_private_file(path: &Path) -> io::Result<File> {
    std::fs::OpenOptions::new().write(true).create_new(true).open(path)
}

/// Other targets: ownership isn't checked (the temp dir is per-user there).
pub(crate) fn is_owned_by_current_user(_metadata: &Metadata) -> bool {
    true
}
