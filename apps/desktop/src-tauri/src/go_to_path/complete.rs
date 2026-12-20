//! Tab completion of folder names for the command line's `cd`.
//!
//! Splits the typed text at the last `/` into a dir part and a name prefix,
//! reads that directory, and returns the matching sub-folders as the typed dir
//! part + name + `/`, so the caller can swap the text in verbatim (a typed `~/`
//! stays `~/`). The typed text is read against the pane's folder lexically (`resolve_input_path`, local
//! paths only; `resolve` itself now asks the volumes, which a Tab press never waits for).
//!
//! No remote completion in v1: `scheme://` input answers an empty list.

#![allow(
    clippy::disallowed_methods,
    reason = "local folder-name completion for the command line; remote paths are refused before any read"
)]
use std::fs;
use std::path::{Component, Path, PathBuf};

use cmdr_collation::NameCollator;
use unicode_normalization::UnicodeNormalization;

/// Turns typed input into a lexically normalized path: expands a leading `~`, joins a relative
/// input against `base_dir`, then drops `.` and resolves `..`. Touches no disk.
fn resolve_input_path(input: &str, base_dir: &str) -> PathBuf {
    let expanded = cmdr_fs::tilde::expand_tilde(input);
    let expanded_path = Path::new(&expanded);
    let joined = if expanded_path.is_absolute() {
        expanded_path.to_path_buf()
    } else {
        // allowed-native-text: `base_dir` is the native working folder the user's typed path is completed against
        Path::new(base_dir).join(expanded_path)
    };
    let mut out = PathBuf::new();
    for component in joined.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                // A leading `..`, or one after the root, has nothing to pop and stays.
                if matches!(out.components().next_back(), Some(Component::Normal(_))) {
                    out.pop();
                } else {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Most entries returned; the command line shows a short candidate list.
pub const MAX_COMPLETIONS: usize = 50;

/// Most directory entries looked at. The candidates have to be sorted like the
/// panes, so the scan can't stop at the first 50; this cap keeps an empty
/// prefix in a huge network folder inside the caller's 2 s deadline. Matches
/// past it are left out (rare: the user types more of the name).
pub const MAX_SCANNED_ENTRIES: usize = 20_000;

/// Case- and normalization-insensitive form of a name: a typed `č` (NFC) must
/// find a folder stored as `c` + combining caron (NFD), as on older HFS+
/// volumes, in zips, or on SMB shares.
fn match_key(name: &str) -> String {
    name.nfc().collect::<String>().to_lowercase()
}

/// Folder names completing `input`, ordered like the panes (`collator`), capped
/// at [`MAX_COMPLETIONS`]. Hidden folders only show when the prefix starts with
/// `.`. An unreadable or missing directory yields an empty list, and so does a
/// `scheme://` input. Names that are not valid UTF-8 are skipped. A bare `~`
/// completes to `~/`, so Tab steps into home like a shell.
pub fn complete(input: &str, base_dir: &str, collator: &NameCollator) -> Vec<String> {
    if input.contains("://") {
        return Vec::new();
    }
    if input == "~" {
        return vec!["~/".to_string()];
    }
    let (dir_part, prefix) = match input.rfind('/') {
        Some(idx) => input.split_at(idx + 1),
        None => ("", input),
    };
    let dir = resolve_input_path(if dir_part.is_empty() { "." } else { dir_part }, base_dir);
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };

    let want_hidden = prefix.starts_with('.');
    let wanted = match_key(prefix);
    let mut matches: Vec<(cmdr_collation::NameKey, String)> = entries
        .take(MAX_SCANNED_ENTRIES)
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if name.starts_with('.') && !want_hidden {
                return None;
            }
            if !match_key(&name).starts_with(&wanted) {
                return None;
            }
            // The name filter runs first, so only matches pay for a type check.
            is_dir(&entry).then(|| (collator.key(&name), name))
        })
        .collect();
    matches.sort_by(|(key_a, name_a), (key_b, name_b)| {
        key_a
            .compare(key_b)
            .then_with(|| name_a.as_bytes().cmp(name_b.as_bytes()))
    });
    matches.truncate(MAX_COMPLETIONS);
    matches
        .into_iter()
        .map(|(_, name)| format!("{dir_part}{name}/"))
        .collect()
}

/// The entry's own type comes with the directory read on most filesystems, so a
/// plain folder or file costs no extra call. Only a symlink pays a `metadata`
/// (which follows it): a symlinked folder completes, a broken link is skipped.
fn is_dir(entry: &fs::DirEntry) -> bool {
    match entry.file_type() {
        Ok(kind) if kind.is_symlink() => fs::metadata(entry.path()).map(|m| m.is_dir()).unwrap_or(false),
        Ok(kind) => kind.is_dir(),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn fixture() -> tempfile::TempDir {
        let dir = tempfile::tempdir().expect("tempdir");
        for name in ["Alpha", "alps", "beta", ".hidden"] {
            fs::create_dir(dir.path().join(name)).expect("create dir");
        }
        fs::write(dir.path().join("alpine.txt"), b"x").expect("create file");
        dir
    }

    fn collator() -> NameCollator {
        NameCollator::new("en-US")
    }

    fn base(dir: &tempfile::TempDir) -> &str {
        dir.path().to_str().expect("utf8 path")
    }

    #[test]
    fn completes_relative_prefix_dirs_only() {
        let dir = fixture();
        assert_eq!(complete("al", base(&dir), &collator()), vec!["Alpha/", "alps/"]);
    }

    #[test]
    fn keeps_typed_dir_part() {
        let dir = fixture();
        fs::create_dir(dir.path().join("beta").join("xylo")).expect("create xylo");
        fs::create_dir(dir.path().join("beta").join("other")).expect("create other");
        assert_eq!(complete("beta/x", base(&dir), &collator()), vec!["beta/xylo/"]);
        assert_eq!(
            complete("./beta/", base(&dir), &collator()),
            vec!["./beta/other/", "./beta/xylo/"]
        );
    }

    #[test]
    fn tilde_input_keeps_tilde() {
        let Ok(home) = std::env::var("HOME") else { return };
        let results = complete("~/", "/", &collator());
        assert!(results.len() <= MAX_COMPLETIONS);
        for result in &results {
            let name = result
                .strip_prefix("~/")
                .and_then(|rest| rest.strip_suffix('/'))
                .unwrap_or_else(|| panic!("{result} should be ~/name/"));
            assert!(!name.starts_with('.'), "{result} is hidden");
            assert!(Path::new(&home).join(name).is_dir(), "{result} is not a folder");
        }
    }

    #[test]
    fn nfc_prefix_matches_nfd_folder_and_back() {
        let dir = tempfile::tempdir().expect("tempdir");
        let nfd = "c\u{30c}esky";
        let nfc = "\u{10d}esky";
        fs::create_dir(dir.path().join(nfd)).expect("create nfd dir");
        // Some filesystems fold the two spellings into one entry; either way the
        // on-disk spelling is what comes back.
        let on_disk: Vec<String> = fs::read_dir(dir.path())
            .expect("read")
            .filter_map(Result::ok)
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        assert_eq!(on_disk.len(), 1);
        if on_disk[0] != nfd {
            // Clippy denies `print_stderr` crate-wide; `log::info!` is the clippy-clean way to say why.
            log::info!(
                "skipped: this filesystem stored {nfd:?} as {:?}, so the NFD path can't be tested here",
                on_disk[0]
            );
            return;
        }
        let expected = vec![format!("{nfd}/")];
        assert_eq!(complete(nfc, base(&dir), &collator()), expected);
        assert_eq!(complete(nfd, base(&dir), &collator()), expected);
        assert_eq!(complete("\u{10c}", base(&dir), &collator()), expected);
    }

    #[test]
    fn bare_tilde_completes_to_home_slash() {
        let dir = fixture();
        assert_eq!(complete("~", base(&dir), &collator()), vec!["~/"]);
    }

    #[test]
    fn symlinked_folder_completes_and_broken_link_does_not() {
        let dir = fixture();
        std::os::unix::fs::symlink(dir.path().join("beta"), dir.path().join("bridge")).expect("link");
        std::os::unix::fs::symlink(dir.path().join("gone"), dir.path().join("broken")).expect("link");
        assert_eq!(complete("b", base(&dir), &collator()), vec!["beta/", "bridge/"]);
    }

    #[test]
    fn non_utf8_names_are_skipped() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        let dir = fixture();
        // APFS rejects non-UTF-8 names; skip when the filesystem refuses.
        if fs::create_dir(dir.path().join(OsStr::from_bytes(b"al\xff"))).is_err() {
            return;
        }
        assert_eq!(complete("al", base(&dir), &collator()), vec!["Alpha/", "alps/"]);
    }

    #[test]
    fn hidden_only_with_dot_prefix() {
        let dir = fixture();
        assert!(!complete("", base(&dir), &collator()).iter().any(|n| n.starts_with('.')));
        assert_eq!(complete(".", base(&dir), &collator()), vec![".hidden/"]);
    }

    #[test]
    fn missing_dir_is_empty() {
        let dir = fixture();
        assert!(complete("nope/x", base(&dir), &collator()).is_empty());
    }

    #[test]
    fn scheme_input_is_empty() {
        let dir = fixture();
        assert!(complete("smb://host/sh", base(&dir), &collator()).is_empty());
    }

    #[test]
    fn caps_at_50() {
        let dir = tempfile::tempdir().expect("tempdir");
        for i in 0..60 {
            fs::create_dir(dir.path().join(format!("d{i:02}"))).expect("create dir");
        }
        let result = complete("d", base(&dir), &collator());
        assert_eq!(result.len(), MAX_COMPLETIONS);
        assert_eq!(result[0], "d00/");
        assert_eq!(result[49], "d49/");
    }
}
