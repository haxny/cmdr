//! Whether a path lives on a LOCAL file system. SQLite must never be opened on a
//! network share (its locking over SMB and NFS corrupts databases), so the
//! Datovka database reader asks this before it hands SQLite a path; a file on
//! anything else is copied to a private local temp file and read from there.
//!
//! Positive test, not a deny list: only a file system the OS itself calls local
//! passes, so an unknown FUSE mount, WebDAV, or a future network type fails safe
//! (copied). Any doubt answers `false`.

use std::path::Path;

/// Whether `path` is on a file system the OS reports as local. `false` when it
/// can't be answered (the file is missing, the call fails, the platform has no
/// answer), which makes the caller copy instead of opening in place.
#[cfg(target_os = "macos")]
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

/// Linux: the file system magic is checked against the network ones, since Linux
/// has no single "local" flag. An unknown magic counts as network (copied).
#[cfg(target_os = "linux")]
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

/// No answer on other platforms: always copy.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(crate) fn is_local_filesystem(_path: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::is_local_filesystem;

    #[test]
    fn a_temp_dir_is_local_and_a_missing_path_is_not() {
        let dir = tempfile::tempdir().expect("temp dir");
        let file = dir.path().join("f.db");
        std::fs::write(&file, b"x").expect("write");
        // The temp dir of a developer machine or CI runner is a local disk.
        assert!(is_local_filesystem(&file));
        assert!(!is_local_filesystem(&dir.path().join("missing")));
    }
}
