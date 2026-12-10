//! Text helpers shared by the tag editor and Multi-Rename: diacritics removal and
//! sentence/title case.

use unicode_normalization::UnicodeNormalization;

use crate::tools::{PadNumbers, PadScope};
use unicode_normalization::char::is_combining_mark;

/// `text` without diacritics on Latin and Greek letters: each such letter is
/// decomposed (NFD) and its combining marks dropped, plus a table for the letters
/// that don't decompose (`ł`, `đ`, `ø`, `ß`, `æ`, `œ`, `þ`, `ı`), like foobar2000's
/// `$ascii()`. Every other script is left exactly as it is: a kana's dakuten, a
/// Devanagari or Thai vowel sign, and Cyrillic `й` / `ё` are part of the letter,
/// not decoration.
pub fn remove_diacritics(text: &str) -> String {
    if text.is_ascii() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    for c in text.nfc() {
        if let Some(replacement) = undecomposed(c) {
            out.push_str(replacement);
        } else if is_latin_or_greek(c) {
            out.extend(c.to_string().nfd().filter(|m| !is_combining_mark(*m)));
        } else {
            out.push(c);
        }
    }
    out
}

/// Latin (Basic through Extended Additional) and Greek letters: the scripts whose
/// marks are diacritics a name can do without.
fn is_latin_or_greek(c: char) -> bool {
    matches!(c as u32, 0x00C0..=0x024F | 0x1E00..=0x1EFF | 0x0370..=0x03FF | 0x1F00..=0x1FFF)
}

fn undecomposed(c: char) -> Option<&'static str> {
    Some(match c {
        'ł' => "l",
        'Ł' => "L",
        'đ' => "d",
        'Đ' => "D",
        'ø' => "o",
        'Ø' => "O",
        'ß' => "ss",
        'ẞ' => "SS",
        'æ' => "ae",
        'Æ' => "Ae",
        'œ' => "oe",
        'Œ' => "Oe",
        'þ' => "th",
        'Þ' => "Th",
        'ð' => "d",
        'Ð' => "D",
        'ı' => "i",
        'ħ' => "h",
        'Ħ' => "H",
        'ŧ' => "t",
        'Ŧ' => "T",
        _ => return None,
    })
}

/// `text` lowercased with its first letter uppercased. The first *letter*, not the
/// first char: a leading quote or other punctuation is skipped (`„ahoj` becomes
/// `„Ahoj`), but a leading digit ends the search, so `12 opic` stays as it is.
pub fn sentence_case(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut seeking = true;
    for c in text.chars() {
        if seeking && c.is_alphanumeric() {
            seeking = false;
            if c.is_alphabetic() {
                out.extend(c.to_uppercase());
                continue;
            }
        }
        out.extend(c.to_lowercase());
    }
    out
}

/// `text` with the first letter of each space-separated word uppercased and the
/// rest lowercased. Only spaces split words, so `o'neil` becomes `O'neil`.
pub fn title_case(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut starts_word = true;
    for c in text.chars() {
        if starts_word && c.is_alphabetic() {
            out.extend(c.to_uppercase());
        } else {
            out.extend(c.to_lowercase());
        }
        starts_word = c == ' ' || (starts_word && !c.is_alphabetic());
    }
    out
}

/// `text` without a closing full stop (and the blanks around the end; a value that is only the dot stays): `Poprava a Birgitta.` becomes
/// `Poprava a Birgitta`. An ellipsis (`...` or `…`) is not a full stop and stays.
pub fn strip_trailing_dot(text: &str) -> String {
    let trimmed = text.trim_end();
    match trimmed.strip_suffix('.') {
        // A value that is only the dot keeps it: stripping would empty the field.
        Some(rest) if !rest.ends_with('.') && !rest.trim_end().is_empty() => rest.trim_end().to_string(),
        _ => trimmed.to_string(),
    }
}

/// `text` with its numbers brought to at least `pad.digits` digits by leading zeros (`1` becomes `01`, `10` stays),
/// all of them or only the first. A number is a run of ASCII digits that stands alone: one touching a letter (`H2O`,
/// `mp3`, `5x`) or joined to another number by `.`, `,`, `:` or `/` (a decimal, a time, a date, `3/12`) is left, and
/// with [`PadScope::First`] the first run decides: when it is left, nothing is padded. A one-shot step on the values,
/// never a stored state.
pub fn pad_numbers(text: &str, pad: PadNumbers) -> String {
    let width = usize::from(pad.digits.min(9));
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len() + 4);
    let mut at = 0;
    let mut seen_number = false;
    while at < chars.len() {
        if !chars[at].is_ascii_digit() {
            out.push(chars[at]);
            at += 1;
            continue;
        }
        let start = at;
        while at < chars.len() && chars[at].is_ascii_digit() {
            at += 1;
        }
        let first = !seen_number;
        seen_number = true;
        let wanted = width > at - start && (pad.scope == PadScope::Field || first) && stands_alone(&chars, start, at);
        if wanted {
            out.extend(std::iter::repeat_n('0', width - (at - start)));
        }
        out.extend(&chars[start..at]);
    }
    out
}

/// Whether the digit run `chars[start..end]` is a number of its own: no letter touches it, and no `.` `,` `:` `/`
/// joins it to another digit.
fn stands_alone(chars: &[char], start: usize, end: usize) -> bool {
    let joins = |at: Option<usize>, beyond: Option<usize>| {
        let sep = at.and_then(|i| chars.get(i));
        let next = beyond.and_then(|i| chars.get(i));
        sep.is_some_and(|c| matches!(c, '.' | ',' | ':' | '/')) && next.is_some_and(char::is_ascii_digit)
    };
    let before = start.checked_sub(1).map(|i| chars[i]);
    let after = chars.get(end).copied();
    let touches_letter = before.is_some_and(char::is_alphabetic) || after.is_some_and(char::is_alphabetic);
    let joined_before = joins(start.checked_sub(1), start.checked_sub(2));
    let joined_after = joins(Some(end), Some(end + 1));
    !touches_letter && !joined_before && !joined_after
}
