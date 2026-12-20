use std::fs::{File, Metadata};
use std::io;
use std::path::Path;

/// macOS: `MNT_LOCAL` is set by the kernel for a file system whose storage is local;
/// smbfs, nfs, afpfs, webdav, and FUSE-over-network mounts don't carry it.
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
    // `MNT_LOCAL` is set by the kernel for a file system whose storage is local;
    // smbfs, nfs, afpfs, webdav, and FUSE-over-network mounts don't carry it.
    stat.f_flags & (libc::MNT_LOCAL as u32) != 0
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
