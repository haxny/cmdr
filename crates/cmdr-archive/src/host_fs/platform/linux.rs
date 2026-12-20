use std::fs::{File, Metadata};
use std::io;
use std::path::Path;

/// Linux: the file system magic is checked against the network ones, since Linux
/// has no single "local" flag. An unknown magic counts as network (copied).
pub(crate) fn is_local_filesystem(path: &Path) -> bool {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt as _;

    let Ok(cpath) = CString::new(path.as_os_str().as_bytes()) else {
        return false;
    };
    let mut buf: std::mem::MaybeUninit<libc::statfs> = std::mem::MaybeUninit::uninit();
    // SAFETY: `cpath` is a valid NUL-terminated C string and `buf` is a writable `statfs` slot.
    let rc = unsafe { libc::statfs(cpath.as_ptr(), buf.as_mut_ptr()) };
    if rc != 0 {
        return false;
    }
    // SAFETY: `statfs` succeeded (`rc == 0`), so `buf` is initialized.
    let stat = unsafe { buf.assume_init() };
    // ext2/3/4, xfs, btrfs, tmpfs, f2fs, zfs, overlayfs, vfat/exfat/ntfs (local disks).
    const LOCAL: [i64; 11] = [
        0xEF53,      // ext2/3/4
        0x5846_5342, // xfs
        0x9123_683E, // btrfs
        0x0102_1994, // tmpfs
        0xF2F5_2010, // f2fs
        0x2FC1_2FC1, // zfs
        0x794C_7630, // overlayfs
        0x4D44,      // vfat
        0x2011_BAB0, // exfat
        0x5346_544E, // ntfs
        0x7366_7465, // ntfs3 fallback magic
    ];
    LOCAL.contains(&(stat.f_type as i64))
}

/// This OS: `create_new` with mode `0600`.
pub(crate) fn create_private_file(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt as _;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
}

/// This OS: the file's owner is the effective user.
pub(crate) fn is_owned_by_current_user(metadata: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    // SAFETY: `geteuid` takes no arguments, touches no memory, and cannot fail.
    metadata.uid() == unsafe { libc::geteuid() }
}
