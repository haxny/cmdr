//! Small text helpers shared by the listing and the fallback renderer. Every
//! string that reaches here came out of the database, so it is hostile.

use std::fmt::Write as _;

/// `text` on one line, hostile characters removed, cut to `max` BYTES on a
/// character boundary (Czech letters are two bytes; a character count would let a
/// long name push the day out of the folder-name cap). `/ \ :` become `_`.
/// `None` when nothing is left.
pub(crate) fn name_part(text: Option<&str>, max: usize) -> Option<String> {
    let mut cleaned = String::new();
    for c in cmdr_zfo::one_line(text?).chars() {
        let c = if matches!(c, '/' | '\\' | ':') { '_' } else { c };
        if cleaned.len() + c.len_utf8() > max {
            break;
        }
        cleaned.push(c);
    }
    let cleaned = cleaned.trim().to_string();
    (!cleaned.is_empty()).then_some(cleaned)
}

/// Appends `Label: value` when the value has text; the value is one line, cut to
/// 2,000 characters.
pub(crate) fn field(out: &mut String, label: &str, value: Option<&str>) {
    let Some(value) = value else { return };
    let line: String = cmdr_zfo::one_line(value).chars().take(2_000).collect();
    if !line.is_empty() {
        let _ = writeln!(out, "{label}: {line}");
    }
}
