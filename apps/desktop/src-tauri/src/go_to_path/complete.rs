//! Tab completion of folder names for the command line's `cd`.
//!
//! Splits the typed text at the last `/` into a dir part and a name prefix,
//! reads that directory, and returns the matching sub-folders as the typed dir
//! part + name + `/`, so the caller can swap the text in verbatim (a typed `~/`
//! stays `~/`). Input handling is shared with `resolve` via `resolve_input_path`.
//!
//! No remote completion in v1: `scheme://` input answers an empty list.

use std::fs;
use std::path::Path;

use cmdr_collation::NameCollator;
use unicode_normalization::UnicodeNormalization;

use super::resolve_input_path;

/// Most entries returned; the command line shows a short candidate list.
pub const MAX_COMPLETIONS: usize = 50;

/// Case- and normalization-insensitive form of a name: a typed `č` (NFC) must
/// find a folder stored as `c` + combining caron (NFD), as on older HFS+
/// volumes, in zips, or on SMB shares.
fn match_key(name: &str) -> String {
    name.nfc().collect::<String>().to_lowercase()
}

/// Folder names completing `input`, ordered like the panes (`collator`), capped
/// at [`MAX_COMPLETIONS`]. Hidden folders only show when the prefix starts with
/// `.`. An unreadable or missing directory yields an empty list, and so does a
/// `scheme://` input. Names that are not valid UTF-8 are skipped.
pub fn complete(input: &str, base_dir: &str, collator: &NameCollator) -> Vec<String> {
    if input.contains("://") {
        return Vec::new();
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
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            if name.starts_with('.') && !want_hidden {
                return None;
            }
            if !match_key(&name).starts_with(&wanted) {
                return None;
            }
            is_dir(&entry.path()).then(|| (collator.key(&name), name))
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

/// `metadata` follows symlinks, so a symlinked folder completes and a broken
/// link is skipped.
fn is_dir(path: &Path) -> bool {
    fs::metadata(path).map(|m| m.is_dir()).unwrap_or(false)
}

#[cfg(test)]
mod tests {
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
        let expected = vec![format!("{}/", on_disk[0])];
        assert_eq!(complete(nfc, base(&dir), &collator()), expected);
        assert_eq!(complete(nfd, base(&dir), &collator()), expected);
        assert_eq!(complete("\u{10c}", base(&dir), &collator()), expected);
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
