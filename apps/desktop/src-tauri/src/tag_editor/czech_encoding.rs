//! Fixes Czech tag text that was saved in the Windows-1250 code page but read as Windows-1252 ("Uèeò" for "Učeň"),
//! with a preview first. The rule is deliberately strict, so legitimate French, German or Danish text is never
//! rewritten: a value changes only when re-reading its bytes as Windows-1250 gives text whose every non-ASCII
//! character is a Czech letter, and at least one of them is a letter only Windows-1250 has here.

use cmdr_tags::TagField;
use encoding_rs::{WINDOWS_1250, WINDOWS_1252};
use serde::{Deserialize, Serialize};

use super::error::TagEditorError;
use super::session::scoped_tags;

/// The Czech letters (with diacritics) a repaired value may hold besides ASCII.
const CZECH_LETTERS: &str = "áčďéěíňóřšťúůýžÁČĎÉĚÍŇÓŘŠŤÚŮÝŽ";

/// Letters Windows-1250 and Windows-1252 read differently: seeing one in the repaired text is the evidence a value
/// really was mis-read (á é í ó ú ý š ž and their capitals are the same byte in both, so prove nothing).
const EVIDENCE_LETTERS: &str = "čďěňřťůČĎĚŇŘŤŮ";

fn is_czech(c: char) -> bool {
    c.is_ascii() || CZECH_LETTERS.contains(c)
}

/// The text `value` was meant to be, or `None` unless every condition holds: it has a character outside ASCII;
/// Windows-1252 can hold all of it; the same bytes read as Windows-1250 differ and give only ASCII and Czech
/// letters; and at least one repaired letter is evidence (`EVIDENCE_LETTERS`) that the value lacks. A lone capital
/// `Ø` is no evidence: it is how "Øresund" reads, and the Czech `Ř` it would become is rarely what was meant.
pub fn fix_czech(value: &str) -> Option<String> {
    if value.is_ascii() {
        return None;
    }
    let (bytes, _, unmappable) = WINDOWS_1252.encode(value);
    if unmappable {
        return None;
    }
    let after = WINDOWS_1250.decode_without_bom_handling_and_without_replacement(&bytes)?;
    if after == value || !after.chars().all(is_czech) {
        return None;
    }
    let evidence = after
        .chars()
        .zip(value.chars())
        .any(|(fixed, original)| fixed != original && original != 'Ø' && EVIDENCE_LETTERS.contains(fixed));
    evidence.then(|| after.into_owned())
}

/// How many different characters the repair changes in `before`: "Uèeò" has two, "Èas" one.
pub fn changed_letters(before: &str, after: &str) -> usize {
    let mut seen: Vec<char> = before
        .chars()
        .zip(after.chars())
        .filter(|(was, now)| was != now)
        .map(|(was, _)| was)
        .collect();
    seen.sort_unstable();
    seen.dedup();
    seen.len()
}

/// One value the repair would change, for the preview table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct EncodingFixRow {
    pub path: String,
    pub file_name: String,
    pub field: TagField,
    pub before: String,
    pub after: String,
    /// Starts ticked: two or more different characters changed. A single one ("Èas", "Hélène") is as likely a
    /// real foreign letter, so that row starts unticked and the user decides.
    pub ticked: bool,
}

/// One row the user left ticked: the tool changes exactly these.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, specta::Type)]
#[serde(rename_all = "camelCase")]
pub struct EncodingFixPick {
    pub path: String,
    pub field: TagField,
    pub before: String,
}

/// Every value of `fields` in the readable tracks at `scope` that the repair would change. Read-only.
pub fn preview(
    session_id: &str,
    fields: &[TagField],
    scope: Option<Vec<String>>,
) -> Result<Vec<EncodingFixRow>, TagEditorError> {
    let (paths, tags) = scoped_tags(session_id, scope.as_deref())?;
    let mut rows = Vec::new();
    for (path, file) in paths.iter().zip(&tags) {
        let file_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        for field in fields {
            for before in file.fields.get(field).into_iter().flatten() {
                if let Some(after) = fix_czech(before) {
                    rows.push(EncodingFixRow {
                        path: path.to_string_lossy().into_owned(),
                        file_name: file_name.clone(),
                        field: *field,
                        ticked: changed_letters(before, &after) >= 2,
                        before: before.clone(),
                        after,
                    });
                }
            }
        }
    }
    Ok(rows)
}
