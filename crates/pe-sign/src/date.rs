//! PDF dates (`D:YYYYMMDDHHmmSS+HH'mm'`) without a date library.

use std::time::{SystemTime, UNIX_EPOCH};

/// Seconds since 1970, now.
pub fn now_unix() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Days since 1970-01-01 to (year, month, day). Howard Hinnant's algorithm.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// (year, month, day) to days since 1970-01-01.
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let m = m as i64;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The parts of a time in UTC: (year, month, day, hour, minute, second).
pub(crate) fn utc_parts(unix: i64) -> (i64, u32, u32, u32, u32, u32) {
    let (y, m, d) = civil_from_days(unix.div_euclid(86_400));
    let s = unix.rem_euclid(86_400);
    (y, m, d, (s / 3600) as u32, ((s / 60) % 60) as u32, (s % 60) as u32)
}

/// `D:20261216043000+00'00'` for a time in UTC.
pub fn format_pdf_date(unix: i64) -> String {
    let (y, m, d, h, mi, s) = utc_parts(unix);
    format!("D:{y:04}{m:02}{d:02}{h:02}{mi:02}{s:02}+00'00'")
}

/// "2026-12-16 04:30 UTC", for people.
/// A time as "2026-12-16 04:40 UTC".
pub fn format_readable(unix: i64) -> String {
    let (y, m, d, h, mi, _) = utc_parts(unix);
    format!("{y:04}-{m:02}-{d:02} {h:02}:{mi:02} UTC")
}

/// A PDF date to seconds since 1970. Missing parts default as the PDF
/// specification says (month and day 1, time 00:00:00, offset UTC).
pub fn pdf_date_to_unix(s: &str) -> Option<i64> {
    let s = s.trim();
    let s = s.strip_prefix("D:").unwrap_or(s);
    let digits: String = s.chars().take_while(|c| c.is_ascii_digit()).collect();
    if digits.len() < 4 {
        return None;
    }
    let num = |a: usize, b: usize, default: u32| -> u32 { digits.get(a..b).and_then(|x| x.parse().ok()).unwrap_or(default) };
    let y: i64 = digits[0..4].parse().ok()?;
    let (mo, d, h, mi, se) = (num(4, 6, 1), num(6, 8, 1), num(8, 10, 0), num(10, 12, 0), num(12, 14, 0));
    if !(1..=12).contains(&mo) || !(1..=31).contains(&d) {
        return None;
    }
    let mut t = days_from_civil(y, mo, d) * 86_400 + (h * 3600 + mi * 60 + se) as i64;
    let rest = &s[digits.len()..];
    let mut chars = rest.chars();
    if let Some(sign @ ('+' | '-')) = chars.next() {
        let tz: String = chars.filter(|c| c.is_ascii_digit()).collect();
        let oh: i64 = tz.get(0..2).and_then(|x| x.parse().ok()).unwrap_or(0);
        let om: i64 = tz.get(2..4).and_then(|x| x.parse().ok()).unwrap_or(0);
        let off = oh * 3600 + om * 60;
        // Local time = UTC + offset, so UTC = local - offset.
        t += if sign == '+' { -off } else { off };
    }
    Some(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        for t in [0, 86_399, 951_782_400, 1_797_382_245, 4_102_444_800] {
            assert_eq!(pdf_date_to_unix(&format_pdf_date(t)), Some(t));
        }
        assert_eq!(format_pdf_date(951_782_400), "D:20000229000000+00'00'");
        assert_eq!(pdf_date_to_unix("D:20000229053000+05'30'"), Some(951_782_400));
        assert_eq!(pdf_date_to_unix("D:2000"), Some(946_684_800));
        assert_eq!(pdf_date_to_unix("D:20000229000000Z"), Some(951_782_400));
        assert_eq!(pdf_date_to_unix("nonsense"), None);
    }
}
