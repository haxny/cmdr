use std::fs::File;
use std::io;
use std::path::Path;

/// Windows: no answer yet, so every database is copied.
pub(crate) fn is_local_filesystem(_path: &Path) -> bool {
    false
}

/// Windows: `create_new`; the temp dir is per-user.
pub(crate) fn create_private_file(path: &Path) -> io::Result<File> {
    std::fs::OpenOptions::new().write(true).create_new(true).open(path)
}
