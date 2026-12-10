//! Czech text that was stored as Windows-1250 bytes under a Latin-1 label (an ID3v2.3 text frame with encoding
//! byte 0 is the usual place) and so read as Latin-1: `čert` shows as `èert`, `přezdívaný` as `pøezdívaný`. The tag
//! itself is wrong, not the reader: the bytes are fine, the label lies, and nothing in the frame says so. So the
//! reader never guesses; [`fix_czech_mojibake`] is a user-run repair over text already read, and
//! [`mojibake_report`] only tells whether to offer it.
//!
//! The repair maps each char back to its byte (Latin-1, or Windows-1252's letters for 0x80-0x9F, which a screen
//! shows where Latin-1 holds invisible controls) and decodes the bytes as Windows-1250. It answers only when that
//! is plausibly Czech: every char that changed is a Czech letter or typographic punctuation, at least one is a
//! Czech letter, and a text whose only evidence is `ø` (Nordic names: `Nesbø`) must read as Czech around its `ř`.
//! Right text never changes (it has chars the bytes can't be, or decodes to itself), and a repaired text is left
//! alone by a second run, since it now holds letters beyond Latin-1.

use crate::model::{FileTags, TagField};

/// Windows-1250 for bytes 0x80..=0xFF; `\u{FFFD}` marks the five bytes it leaves undefined.
const CP1250: [char; 128] = [
    '€', '\u{FFFD}', '‚', '\u{FFFD}', '„', '…', '†', '‡', '\u{FFFD}', '‰', 'Š', '‹', 'Ś', 'Ť', 'Ž', 'Ź', //
    '\u{FFFD}', '‘', '’', '“', '”', '•', '–', '—', '\u{FFFD}', '™', 'š', '›', 'ś', 'ť', 'ž', 'ź', //
    '\u{A0}', 'ˇ', '˘', 'Ł', '¤', 'Ą', '¦', '§', '¨', '©', 'Ş', '«', '¬', '\u{AD}', '®', 'Ż', //
    '°', '±', '˛', 'ł', '´', 'µ', '¶', '·', '¸', 'ą', 'ş', '»', 'Ľ', '˝', 'ľ', 'ż', //
    'Ŕ', 'Á', 'Â', 'Ă', 'Ä', 'Ĺ', 'Ć', 'Ç', 'Č', 'É', 'Ę', 'Ë', 'Ě', 'Í', 'Î', 'Ď', //
    'Đ', 'Ń', 'Ň', 'Ó', 'Ô', 'Ő', 'Ö', '×', 'Ř', 'Ů', 'Ú', 'Ű', 'Ü', 'Ý', 'Ţ', 'ß', //
    'ŕ', 'á', 'â', 'ă', 'ä', 'ĺ', 'ć', 'ç', 'č', 'é', 'ę', 'ë', 'ě', 'í', 'î', 'ď', //
    'đ', 'ń', 'ň', 'ó', 'ô', 'ő', 'ö', '÷', 'ř', 'ů', 'ú', 'ű', 'ü', 'ý', 'ţ', '˙',
];

/// What Windows-1252 shows for bytes 0x80..=0x9F, where it differs from the C1 control Latin-1 holds there.
const CP1252_C1: [(char, u8); 27] = [
    ('€', 0x80),
    ('‚', 0x82),
    ('ƒ', 0x83),
    ('„', 0x84),
    ('…', 0x85),
    ('†', 0x86),
    ('‡', 0x87),
    ('ˆ', 0x88),
    ('‰', 0x89),
    ('Š', 0x8A),
    ('‹', 0x8B),
    ('Œ', 0x8C),
    ('Ž', 0x8E),
    ('‘', 0x91),
    ('’', 0x92),
    ('“', 0x93),
    ('”', 0x94),
    ('•', 0x95),
    ('–', 0x96),
    ('—', 0x97),
    ('˜', 0x98),
    ('™', 0x99),
    ('š', 0x9A),
    ('›', 0x9B),
    ('œ', 0x9C),
    ('ž', 0x9E),
    ('Ÿ', 0x9F),
];

/// The letters only Czech text among the repaired ones has (the ones a repair must produce to count).
const CZECH_LETTERS: &str = "čďěňřšťůžČĎĚŇŘŠŤŮŽ";
/// What a repair may turn a control or symbol into: typographic punctuation Windows-1250 holds in 0x80..=0x9F.
const PUNCTUATION: &str = "€‚„…†‡‰‹‘’“”•–—™›";

fn byte_of(c: char) -> Option<u8> {
    if let Ok(byte) = u8::try_from(u32::from(c)) {
        return Some(byte);
    }
    CP1252_C1.iter().find(|(shown, _)| *shown == c).map(|(_, byte)| *byte)
}

fn cp1250(byte: u8) -> char {
    if byte < 0x80 {
        char::from(byte)
    } else {
        CP1250[usize::from(byte - 0x80)]
    }
}

/// Whether `text` holds a C1 control (U+0080..=U+009F), which real text never does: the conclusive sign.
fn has_c1_control(text: &str) -> bool {
    text.chars().any(|c| ('\u{80}'..='\u{9F}').contains(&c))
}

fn is_vowel(c: char) -> bool {
    "aeiouyáéíóúýěůAEIOUYÁÉÍÓÚÝĚŮ".contains(c)
}

/// An `ř` that Czech spells: after a consonant or vowel Czech puts it behind, and before a vowel.
fn czech_r_caron_context(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    chars
        .iter()
        .enumerate()
        .filter(|(_, c)| matches!(c, 'ř' | 'Ř'))
        .all(|(at, _)| {
            let before = at.checked_sub(1).map(|i| chars[i]);
            let after = chars.get(at + 1).copied();
            before.is_some_and(|b| is_vowel(b) || "ptkbdhcmvzsPTKBDHCMVZSčČ".contains(b)) && after.is_some_and(is_vowel)
        })
}

/// Whether every changed letter of `text` (against `fixed`) is a whole word or the last letter of its word.
fn only_word_final_or_alone(text: &str, fixed: &str) -> bool {
    let a: Vec<char> = text.chars().collect();
    let b: Vec<char> = fixed.chars().collect();
    let letter = |c: char| c.is_alphabetic();
    a.iter()
        .zip(&b)
        .enumerate()
        .filter(|(_, (x, y))| x != y && CZECH_LETTERS.contains(**y))
        .all(|(i, _)| !a.get(i + 1).copied().is_some_and(letter))
}

/// `text` as Czech, when it is Windows-1250 bytes read as Latin-1 (or Windows-1252); `None` when it isn't plausibly
/// that, or there is nothing to change.
pub fn fix_czech_mojibake(text: &str) -> Option<String> {
    if text.is_ascii() {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut letters = Vec::new();
    for c in text.chars() {
        let decoded = cp1250(byte_of(c)?);
        if decoded != c {
            if CZECH_LETTERS.contains(decoded) {
                letters.push(decoded);
            } else if !PUNCTUATION.contains(decoded) {
                return None;
            }
        }
        out.push(decoded);
    }
    if letters.is_empty() {
        return None;
    }
    // Italian and French accents (`è ì ò ù`) are the same bytes as Czech `č ě ň ů`: without a control char to prove it, a
    // word that is one changed letter (`è`), or whose only changed letters end their words (`caffè`, `così`, `più`), is
    // taken as right text.
    if !has_c1_control(text) && only_word_final_or_alone(text, &out) {
        return None;
    }
    let only_o_stroke = letters.iter().all(|c| matches!(c, 'ř' | 'Ř')) && !has_c1_control(text);
    if only_o_stroke && !czech_r_caron_context(&out) {
        return None;
    }
    Some(out)
}

/// One value the repair would change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MojibakeSample {
    /// The field it is in.
    pub field: TagField,
    /// The value as it is.
    pub before: String,
    /// The value repaired.
    pub after: String,
}

/// What a repair over some fields of some files would do.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MojibakeReport {
    /// The fields with at least one value the repair changes.
    pub fields: Vec<TagField>,
    /// How many values it changes.
    pub count: usize,
    /// How many values each field has that the repair changes, in field order.
    pub by_field: Vec<(TagField, usize)>,
    /// The first few distinct changes, to show before and after.
    pub samples: Vec<MojibakeSample>,
    /// Whether the evidence is enough to offer the repair unasked: a value with a C1 control, or three or more
    /// changed values with at least two different repaired letters. One `très` is not (French has `è`); the Clean up dialog still offers it on request.
    pub strong: bool,
}

/// How many samples a report carries.
pub const MAX_SAMPLES: usize = 5;
const STRONG_COUNT: usize = 3;

/// What [`crate::tools::fix_mojibake`] over `fields` of `files` would change.
pub fn mojibake_report(files: &[FileTags], fields: &[TagField]) -> MojibakeReport {
    let mut report = MojibakeReport::default();
    let mut conclusive = false;
    let mut kinds = std::collections::BTreeSet::new();
    for file in files {
        for field in fields {
            for value in file.fields.get(field).into_iter().flatten() {
                let Some(after) = fix_czech_mojibake(value) else {
                    continue;
                };
                report.count += 1;
                conclusive |= has_c1_control(value);
                kinds.extend(value.chars().zip(after.chars()).filter(|(x, y)| x != y).map(|(x, _)| x));
                if !report.fields.contains(field) {
                    report.fields.push(*field);
                }
                match report.by_field.iter_mut().find(|(f, _)| f == field) {
                    Some((_, n)) => *n += 1,
                    None => report.by_field.push((*field, 1)),
                }
                let seen = report.samples.iter().any(|s| s.before == *value);
                if report.samples.len() < MAX_SAMPLES && !seen {
                    report.samples.push(MojibakeSample {
                        field: *field,
                        before: value.clone(),
                        after,
                    });
                }
            }
        }
    }
    report.fields.sort();
    report.by_field.sort();
    report.strong = conclusive || (report.count >= STRONG_COUNT && kinds.len() >= 2);
    report
}
