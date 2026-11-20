use std::fs::{File, Metadata};
use std::io;
use std::path::Path;

#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
// Every other target gets the conservative arm: nothing is local (so a database is
// copied), a private file is a plain exclusive create. `wasm` compiles this crate
// through `cmdr-listing-wasm` and never runs it; the BSDs and Windows are named so
// a new target fails to compile here instead of silently picking an arm.
#[cfg_attr(
    any(
        target_os = "windows",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd",
        target_os = "dragonfly",
        target_family = "wasm"
    ),
    path = "other.rs"
)]
mod imp;

const _: fn(&Path) -> bool = is_local_filesystem;
const _: fn(&Path) -> io::Result<File> = create_private_file;
const _: fn(&Metadata) -> bool = is_owned_by_current_user;

/// Whether `path` is on a file system the OS reports as local. `false` when it
/// can't be answered (the file is missing, the call fails), which makes the
/// caller copy instead of opening in place.
pub(crate) use imp::is_local_filesystem;

/// Creates `path` exclusively (it must not exist) for writing, readable by its
/// owner only where the OS has such a mode.
pub(crate) use imp::create_private_file;

/// Whether the file `metadata` describes belongs to the user running Cmdr (the
/// sweep of stale temp copies only deletes the user's own files).
pub(crate) use imp::is_owned_by_current_user;
