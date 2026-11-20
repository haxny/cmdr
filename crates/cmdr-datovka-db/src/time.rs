//! A tolerant reader for the ISO 8601 times a message row carries, only so a
//! folder can show a modification date. The text itself stays the source of every
//! displayed claim; this is cosmetic and returns `None` on anything unexpected.

/// Days from 1970-01-01 to the civil date (proleptic Gregorian), after Howard
/// Hinnant's algorithm.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn digits(bytes: &[u8], from: usize, len: usize) -> Option<i64> {
    let part = bytes.get(from..from + len)?;
    if !part.iter().all(u8::is_ascii_digit) {
        return None;
    }
    std::str::from_utf8(part).ok()?.parse().ok()
}

/// `2026-01-02T10:11:12.000+01:00` (or a space for the `T`, a `Z`, no offset, or no
/// time at all) as Unix seconds. An absent offset reads as UTC.
pub(crate) fn parse_iso_epoch(text: &str) -> Option<i64> {
    let b = text.trim().as_bytes();
    if b.get(4) != Some(&b'-') || b.get(7) != Some(&b'-') {
        return None;
    }
    let (year, month, day) = (digits(b, 0, 4)?, digits(b, 5, 2)?, digits(b, 8, 2)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || year < 1970 {
        return None;
    }
    let mut seconds = days_from_civil(year, month, day) * 86_400;
    if matches!(b.get(10), Some(b'T' | b't' | b' ')) {
        let (h, m, s) = (digits(b, 11, 2)?, digits(b, 14, 2)?, digits(b, 17, 2)?);
        if h > 23 || m > 59 || s > 60 {
            return None;
        }
        seconds += h * 3600 + m * 60 + s;
        let mut rest = 19;
        if b.get(rest) == Some(&b'.') {
            rest += 1;
            while b.get(rest).is_some_and(u8::is_ascii_digit) {
                rest += 1;
            }
        }
        if let Some(sign @ (b'+' | b'-')) = b.get(rest) {
            let (oh, om) = (digits(b, rest + 1, 2)?, digits(b, rest + 4, 2).unwrap_or(0));
            let offset = oh * 3600 + om * 60;
            seconds -= if *sign == b'+' { offset } else { -offset };
        }
    }
    Some(seconds)
}

#[cfg(test)]
mod tests {
    use super::parse_iso_epoch;

    #[test]
    fn reads_a_time_with_an_offset_a_z_a_bare_time_and_a_bare_day() {
        // 2026-01-02T09:11:12Z
        assert_eq!(parse_iso_epoch("2026-01-02T10:11:12.000+01:00"), Some(1_767_345_072));
        assert_eq!(parse_iso_epoch("2026-01-02T09:11:12Z"), Some(1_767_345_072));
        assert_eq!(parse_iso_epoch("2026-01-02 09:11:12"), Some(1_767_345_072));
        assert_eq!(parse_iso_epoch("2026-01-02"), Some(1_767_312_000));
    }

    #[test]
    fn refuses_anything_that_is_not_a_plausible_time() {
        for bad in [
            "",
            "yesterday",
            "2026-13-01",
            "2026-01-32",
            "1969-01-01",
            "2026-01-02T25:00:00",
            "2026-1-2",
        ] {
            assert_eq!(parse_iso_epoch(bad), None, "{bad}");
        }
    }
}
