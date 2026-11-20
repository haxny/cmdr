use std::fs::File;
use std::io;
use std::path::Path;

#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "windows", path = "windows.rs")]
mod imp;

const _: fn(&Path) -> bool = is_local_filesystem;
const _: fn(&Path) -> io::Result<File> = create_private_file;

/// Whether `path` is on a file system the OS reports as local. `false` when it
/// can't be answered (the file is missing, the call fails), which makes the
/// caller copy instead of opening in place.
pub(crate) use imp::is_local_filesystem;

/// Creates `path` exclusively (it must not exist) for writing, readable by its
/// owner only where the OS has such a mode.
pub(crate) use imp::create_private_file;
