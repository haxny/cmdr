//! Turns attachment names, which are attacker-controlled, into safe, unique,
//! flat file names for the folder. The archive layer's own `sanitize_entry_name`
//! still runs over the result; this exists so a hostile or duplicate name is
//! settled here, once, with the reserved generated names in mind.

/// The longest name kept, in bytes. Leaves room for a " (n)" suffix under the
/// 255-byte limit of the file systems Cmdr runs on.
const MAX_NAME_BYTES: usize = 200;

/// The longest extension kept intact when a name is cut.
const MAX_EXTENSION_BYTES: usize = 16;

/// Characters that never survive into a name: path separators, the drive colon,
/// controls, and the invisible bidi and zero-width marks used to disguise an
/// extension (`a<RLO>fdp.exe`).
fn is_unsafe(c: char) -> bool {
    c.is_control()
        || matches!(c, '/' | '\\' | ':')
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
}

/// Splits `name` into stem and extension (with its dot), keeping a leading-dot or
/// over-long "extension" in the stem.
fn split_extension(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(dot) if dot > 0 && name.len() - dot <= MAX_EXTENSION_BYTES => name.split_at(dot),
        _ => (name, ""),
    }
}

/// One name made safe: last path component only, no unsafe characters, no
/// leading dots, no trailing dots or spaces, cut to [`MAX_NAME_BYTES`] on a
/// character boundary with the extension kept. Empty results become `fallback`.
fn sanitize(raw: &str, fallback: &str) -> String {
    let last = raw
        .trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default();
    let cleaned: String = last.chars().map(|c| if is_unsafe(c) { '_' } else { c }).collect();
    let trimmed = cleaned
        .trim_start_matches('.')
        .trim_end_matches(['.', ' '])
        .trim_start();
    if trimmed.is_empty() {
        return fallback.to_string();
    }
    if trimmed.len() <= MAX_NAME_BYTES {
        return trimmed.to_string();
    }
    let (stem, extension) = split_extension(trimmed);
    let mut keep = MAX_NAME_BYTES.saturating_sub(extension.len());
    while !stem.is_char_boundary(keep) {
        keep -= 1;
    }
    format!("{}{extension}", &stem[..keep])
}

/// Safe, unique names for `raw` (one per attachment, `None` where the document
/// gave none), none of which collides, case-insensitively, with `reserved` or
/// with each other. A taken name gets ` (2)`, ` (3)`, ... before its extension.
pub(crate) fn assign_names(raw: &[Option<&str>], reserved: &[&str]) -> Vec<String> {
    let mut taken: std::collections::HashSet<String> = reserved.iter().map(|n| n.to_lowercase()).collect();
    raw.iter()
        .enumerate()
        .map(|(index, name)| {
            let fallback = format!("attachment-{}", index + 1);
            let base = sanitize(name.unwrap_or_default(), &fallback);
            let (stem, extension) = split_extension(&base);
            let mut candidate = base.clone();
            let mut counter = 2u32;
            while taken.contains(&candidate.to_lowercase()) {
                candidate = format!("{stem} ({counter}){extension}");
                counter += 1;
            }
            taken.insert(candidate.to_lowercase());
            candidate
        })
        .collect()
}
