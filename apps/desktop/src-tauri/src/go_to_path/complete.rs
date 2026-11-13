//! Tab completion of folder names for the command line's `cd`.
//!
//! Splits the typed text at the last `/` into a dir part and a name prefix,
//! reads that directory, and returns the matching sub-folders as the typed dir
//! part + name + `/`, so the caller can swap the text in verbatim (a typed `~/`
//! stays `~/`). Input handling is shared with `resolve` via `resolve_input_path`.
//!
//! No remote completion in v1: `scheme://` input answers an empty list.

use std::fs;

use super::resolve_input_path;

/// Most entries returned; the command line shows a short candidate list.
pub const MAX_COMPLETIONS: usize = 50;

/// Folder names completing `input`, sorted case-insensitively, capped at
/// [`MAX_COMPLETIONS`]. Hidden folders only show when the prefix starts with `.`.
/// An unreadable or missing directory yields an empty list.
pub fn complete(input: &str, base_dir: &str) -> Vec<String> {
    if input.contains("://") {
        return Vec::new();
    }
    let (dir_part, prefix) = match input.rfind('/') {
        Some(idx) => input.split_at(idx + 1),
        None => ("", input),
    };
    let dir = if dir_part.is_empty() {
        resolve_input_path(".", base_dir)
    } else {
        resolve_input_path(dir_part, base_dir)
    };
    let Ok(entries) = fs::read_dir(&dir) else {
        return Vec::new();
    };

    let want_hidden = prefix.starts_with('.');
    let prefix_lower = prefix.to_lowercase();
    let mut names: Vec<String> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') && !want_hidden {
                return None;
            }
            // allowed-error-string-match: matches a folder name against the typed prefix, not an error
            if !name.to_lowercase().starts_with(&prefix_lower) {
                return None;
            }
            // `metadata` follows symlinks, so a symlinked folder completes too.
            let is_dir = fs::metadata(entry.path()).map(|m| m.is_dir()).unwrap_or(false);
            is_dir.then_some(name)
        })
        .collect();
    names.sort_by_cached_key(|name| (name.to_lowercase(), name.clone()));
    names.truncate(MAX_COMPLETIONS);
    names.into_iter().map(|name| format!("{dir_part}{name}/")).collect()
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

    fn base(dir: &tempfile::TempDir) -> &str {
        dir.path().to_str().expect("utf8 path")
    }

    #[test]
    fn completes_relative_prefix_dirs_only() {
        let dir = fixture();
        assert_eq!(complete("al", base(&dir)), vec!["Alpha/", "alps/"]);
    }

    #[test]
    fn keeps_typed_dir_part() {
        let dir = fixture();
        fs::create_dir(dir.path().join("beta").join("xylo")).expect("create xylo");
        fs::create_dir(dir.path().join("beta").join("other")).expect("create other");
        assert_eq!(complete("beta/x", base(&dir)), vec!["beta/xylo/"]);
        assert_eq!(complete("./beta/", base(&dir)), vec!["./beta/other/", "./beta/xylo/"]);
    }

    #[test]
    fn tilde_input_keeps_tilde() {
        let Ok(home) = std::env::var("HOME") else { return };
        let expected: Vec<String> = {
            let mut names: Vec<String> = fs::read_dir(&home)
                .expect("read home")
                .filter_map(Result::ok)
                .filter(|e| fs::metadata(e.path()).map(|m| m.is_dir()).unwrap_or(false))
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| !n.starts_with('.'))
                .collect();
            names.sort_by_cached_key(|n| (n.to_lowercase(), n.clone()));
            names.truncate(MAX_COMPLETIONS);
            names.into_iter().map(|n| format!("~/{n}/")).collect()
        };
        assert_eq!(complete("~/", "/"), expected);
    }

    #[test]
    fn hidden_only_with_dot_prefix() {
        let dir = fixture();
        assert!(!complete("", base(&dir)).iter().any(|n| n.starts_with('.')));
        assert_eq!(complete(".", base(&dir)), vec![".hidden/"]);
    }

    #[test]
    fn missing_dir_is_empty() {
        let dir = fixture();
        assert!(complete("nope/x", base(&dir)).is_empty());
    }

    #[test]
    fn scheme_input_is_empty() {
        let dir = fixture();
        assert!(complete("smb://host/sh", base(&dir)).is_empty());
    }

    #[test]
    fn caps_at_50() {
        let dir = tempfile::tempdir().expect("tempdir");
        for i in 0..60 {
            fs::create_dir(dir.path().join(format!("d{i:02}"))).expect("create dir");
        }
        let result = complete("d", base(&dir));
        assert_eq!(result.len(), MAX_COMPLETIONS);
        assert_eq!(result[0], "d00/");
        assert_eq!(result[49], "d49/");
    }
}
