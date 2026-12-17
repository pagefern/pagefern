//! Number, money, date and amount-in-words formats for the locales built
//! in: en-IN, en-US, en-GB, de-DE, fr-FR, ar-AE and hi-IN (and their
//! language alone: en, de, fr, ar, hi).

use rust_decimal::{Decimal, RoundingStrategy};

/// How decimals are rounded (`options.rounding`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Rounding {
    #[default]
    HalfUp,
    HalfEven,
    Down,
    Up,
}

impl Rounding {
    pub fn parse(s: &str) -> Option<Rounding> {
        Some(match s {
            "half_up" => Rounding::HalfUp,
            "half_even" => Rounding::HalfEven,
            "down" => Rounding::Down,
            "up" => Rounding::Up,
            _ => return None,
        })
    }

    pub fn round(self, d: Decimal, places: u32) -> Decimal {
        let s = match self {
            Rounding::HalfUp => RoundingStrategy::MidpointAwayFromZero,
            Rounding::HalfEven => RoundingStrategy::MidpointNearestEven,
            Rounding::Down => RoundingStrategy::ToZero,
            Rounding::Up => RoundingStrategy::AwayFromZero,
        };
        d.round_dp_with_strategy(places, s)
    }
}

/// What a locale writes numbers and dates with.
#[derive(Debug)]
pub struct Locale {
    pub tag: &'static str,
    pub decimal: &'static str,
    pub group: &'static str,
    /// Groups of two after the first three (12,34,567).
    pub indian: bool,
    /// The currency sign after the amount, with a space.
    pub money_after: bool,
    pub months: [&'static str; 12],
    pub months_short: [&'static str; 12],
    /// Sunday first.
    pub days: [&'static str; 7],
    pub days_short: [&'static str; 7],
    pub am_pm: [&'static str; 2],
}

const EN_MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const EN_MONTHS_SHORT: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
const EN_DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const EN_DAYS_SHORT: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

pub const LOCALES: &[Locale] = &[
    Locale { tag: "en-US", decimal: ".", group: ",", indian: false, money_after: false, months: EN_MONTHS, months_short: EN_MONTHS_SHORT, days: EN_DAYS, days_short: EN_DAYS_SHORT, am_pm: ["AM", "PM"] },
    Locale { tag: "en-IN", decimal: ".", group: ",", indian: true, money_after: false, months: EN_MONTHS, months_short: EN_MONTHS_SHORT, days: EN_DAYS, days_short: EN_DAYS_SHORT, am_pm: ["am", "pm"] },
    Locale {
        tag: "en-GB",
        decimal: ".",
        group: ",",
        indian: false,
        money_after: false,
        months: EN_MONTHS,
        months_short: ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sept", "Oct", "Nov", "Dec"],
        days: EN_DAYS,
        days_short: EN_DAYS_SHORT,
        am_pm: ["am", "pm"],
    },
    Locale {
        tag: "de-DE",
        decimal: ",",
        group: ".",
        indian: false,
        money_after: true,
        months: ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"],
        months_short: ["Jan.", "Feb.", "März", "Apr.", "Mai", "Juni", "Juli", "Aug.", "Sept.", "Okt.", "Nov.", "Dez."],
        days: ["Sonntag", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag"],
        days_short: ["So.", "Mo.", "Di.", "Mi.", "Do.", "Fr.", "Sa."],
        am_pm: ["AM", "PM"],
    },
    Locale {
        tag: "fr-FR",
        decimal: ",",
        group: "\u{202F}",
        indian: false,
        money_after: true,
        months: ["janvier", "février", "mars", "avril", "mai", "juin", "juillet", "août", "septembre", "octobre", "novembre", "décembre"],
        months_short: ["janv.", "févr.", "mars", "avr.", "mai", "juin", "juil.", "août", "sept.", "oct.", "nov.", "déc."],
        days: ["dimanche", "lundi", "mardi", "mercredi", "jeudi", "vendredi", "samedi"],
        days_short: ["dim.", "lun.", "mar.", "mer.", "jeu.", "ven.", "sam."],
        am_pm: ["AM", "PM"],
    },
    Locale {
        tag: "ar-AE",
        decimal: ".",
        group: ",",
        indian: false,
        money_after: false,
        months: ["يناير", "فبراير", "مارس", "أبريل", "مايو", "يونيو", "يوليو", "أغسطس", "سبتمبر", "أكتوبر", "نوفمبر", "ديسمبر"],
        months_short: ["يناير", "فبراير", "مارس", "أبريل", "مايو", "يونيو", "يوليو", "أغسطس", "سبتمبر", "أكتوبر", "نوفمبر", "ديسمبر"],
        days: ["الأحد", "الاثنين", "الثلاثاء", "الأربعاء", "الخميس", "الجمعة", "السبت"],
        days_short: ["الأحد", "الاثنين", "الثلاثاء", "الأربعاء", "الخميس", "الجمعة", "السبت"],
        am_pm: ["ص", "م"],
    },
    Locale {
        tag: "hi-IN",
        decimal: ".",
        group: ",",
        indian: true,
        money_after: false,
        months: ["जनवरी", "फ़रवरी", "मार्च", "अप्रैल", "मई", "जून", "जुलाई", "अगस्त", "सितंबर", "अक्तूबर", "नवंबर", "दिसंबर"],
        months_short: ["जन॰", "फ़र॰", "मार्च", "अप्रैल", "मई", "जून", "जुल॰", "अग॰", "सित॰", "अक्तू॰", "नव॰", "दिस॰"],
        days: ["रविवार", "सोमवार", "मंगलवार", "बुधवार", "गुरुवार", "शुक्रवार", "शनिवार"],
        days_short: ["रवि", "सोम", "मंगल", "बुध", "गुरु", "शुक्र", "शनि"],
        am_pm: ["am", "pm"],
    },
];

/// The locale for a BCP 47 tag, by exact tag then by language; None when
/// it is not built in.
pub fn locale(tag: &str) -> Option<&'static Locale> {
    let t = tag.replace('_', "-");
    if let Some(l) = LOCALES.iter().find(|l| l.tag.eq_ignore_ascii_case(&t)) {
        return Some(l);
    }
    let lang = t.split('-').next().unwrap_or("").to_ascii_lowercase();
    let pick = match lang.as_str() {
        "en" => "en-US",
        "de" => "de-DE",
        "fr" => "fr-FR",
        "ar" => "ar-AE",
        "hi" => "hi-IN",
        _ => return None,
    };
    LOCALES.iter().find(|l| l.tag == pick)
}

/// Digits grouped the locale's way, with `places` decimals (None: as
/// many as the number has, trailing zeros dropped).
pub fn number(d: Decimal, places: Option<u32>, grouping: bool, loc: &Locale, rounding: Rounding) -> String {
    let d = match places {
        Some(p) => rounding.round(d, p),
        None => d.normalize(),
    };
    let neg = d.is_sign_negative() && !d.is_zero();
    let s = d.abs().to_string();
    let (int, frac) = match s.split_once('.') {
        Some((i, f)) => (i.to_owned(), f.to_owned()),
        None => (s, String::new()),
    };
    let frac = match places {
        Some(p) => {
            let mut f = frac;
            while (f.len() as u32) < p {
                f.push('0');
            }
            f
        }
        None => frac,
    };
    let int = if grouping { group(&int, loc) } else { int };
    let mut out = String::new();
    if neg {
        out.push('-');
    }
    out.push_str(&int);
    if !frac.is_empty() {
        out.push_str(loc.decimal);
        out.push_str(&frac);
    }
    out
}

fn group(int: &str, loc: &Locale) -> String {
    let digits: Vec<char> = int.chars().collect();
    let n = digits.len();
    if n <= 3 {
        return int.to_owned();
    }
    let mut cuts = Vec::new();
    let mut at = n - 3;
    cuts.push(at);
    let step = if loc.indian { 2 } else { 3 };
    while at > step {
        at -= step;
        cuts.push(at);
    }
    let mut out = String::new();
    for (i, c) in digits.iter().enumerate() {
        if i > 0 && cuts.contains(&i) {
            out.push_str(loc.group);
        }
        out.push(*c);
    }
    out
}

/// A currency's sign and usual number of decimals.
pub fn currency_info(code: &str, loc: &Locale) -> (String, u32) {
    let c = code.to_ascii_uppercase();
    let (sign, places) = match c.as_str() {
        "INR" => ("₹", 2),
        "USD" => (if loc.tag == "en-US" { "$" } else { "US$" }, 2),
        "EUR" => ("€", 2),
        "GBP" => ("£", 2),
        "JPY" => ("¥", 0),
        "CNY" => ("CN¥", 2),
        "AED" => (if loc.tag == "ar-AE" { "د.إ.\u{200F}" } else { "AED" }, 2),
        "SGD" => ("S$", 2),
        "AUD" => ("A$", 2),
        "CAD" => ("CA$", 2),
        "CHF" => ("CHF", 2),
        "SAR" => ("SAR", 2),
        "LKR" => ("LKR", 2),
        "BDT" => ("BDT", 2),
        "NPR" => ("NPR", 2),
        _ => return (c, 2),
    };
    (sign.to_owned(), places)
}

/// An amount of money in the locale's style: ₹3,58,012.00, 358.012,00 €.
pub fn currency(d: Decimal, code: &str, places: Option<u32>, loc: &Locale, rounding: Rounding) -> String {
    let (sign, usual) = currency_info(code, loc);
    let places = places.unwrap_or(usual);
    let n = number(d.abs(), Some(places), true, loc, rounding);
    let neg = rounding.round(d, places).is_sign_negative() && !rounding.round(d, places).is_zero();
    let spaced = sign.chars().all(|c| c.is_ascii_alphabetic());
    let body = if loc.money_after {
        format!("{n}\u{00A0}{sign}")
    } else if spaced {
        format!("{sign}\u{00A0}{n}")
    } else {
        format!("{sign}{n}")
    };
    if neg { format!("-{body}") } else { body }
}

// ---------------------------------------------------------------------------
// Amount in words.

const ONES: [&str; 20] = [
    "Zero", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten", "Eleven", "Twelve", "Thirteen", "Fourteen", "Fifteen", "Sixteen", "Seventeen", "Eighteen", "Nineteen",
];
const TENS: [&str; 10] = ["", "", "Twenty", "Thirty", "Forty", "Fifty", "Sixty", "Seventy", "Eighty", "Ninety"];

fn below_hundred(n: u128) -> String {
    if n < 20 {
        ONES[n as usize].to_owned()
    } else if n.is_multiple_of(10) {
        TENS[(n / 10) as usize].to_owned()
    } else {
        format!("{}-{}", TENS[(n / 10) as usize], ONES[(n % 10) as usize])
    }
}

fn below_thousand(n: u128) -> String {
    let (h, r) = (n / 100, n % 100);
    match (h, r) {
        (0, r) => below_hundred(r),
        (h, 0) => format!("{} Hundred", ONES[h as usize]),
        (h, r) => format!("{} Hundred {}", ONES[h as usize], below_hundred(r)),
    }
}

/// A whole number in words: Indian (lakh, crore) or international
/// (million, billion) grouping.
pub fn whole_words(n: u128, indian: bool) -> String {
    if n == 0 {
        return "Zero".into();
    }
    let mut parts = Vec::new();
    if indian {
        let crore = n / 10_000_000;
        let rest = n % 10_000_000;
        if crore > 0 {
            parts.push(format!("{} Crore", whole_words(crore, true)));
        }
        let (lakh, rest) = (rest / 100_000, rest % 100_000);
        if lakh > 0 {
            parts.push(format!("{} Lakh", below_hundred(lakh)));
        }
        let (thousand, rest) = (rest / 1000, rest % 1000);
        if thousand > 0 {
            parts.push(format!("{} Thousand", below_hundred(thousand)));
        }
        if rest > 0 {
            parts.push(below_thousand(rest));
        }
    } else {
        let scales = [(1_000_000_000_000_u128, "Trillion"), (1_000_000_000, "Billion"), (1_000_000, "Million"), (1000, "Thousand")];
        let mut rest = n;
        for (size, name) in scales {
            if rest >= size {
                let q = rest / size;
                parts.push(format!("{} {name}", whole_words(q, false)));
                rest %= size;
            }
        }
        if rest > 0 {
            parts.push(below_thousand(rest));
        }
    }
    parts.join(" ")
}

/// The names of a currency's unit and hundredth: (one, many, one, many).
fn currency_names(code: &str) -> (String, String, String, String) {
    let (a, b, c, d) = match code.to_ascii_uppercase().as_str() {
        "INR" => ("Rupee", "Rupees", "Paisa", "Paise"),
        "USD" | "SGD" | "AUD" | "CAD" => ("Dollar", "Dollars", "Cent", "Cents"),
        "EUR" => ("Euro", "Euros", "Cent", "Cents"),
        "GBP" => ("Pound", "Pounds", "Penny", "Pence"),
        "AED" => ("Dirham", "Dirhams", "Fil", "Fils"),
        "SAR" => ("Riyal", "Riyals", "Halala", "Halalas"),
        "JPY" => ("Yen", "Yen", "Sen", "Sen"),
        "LKR" | "NPR" => ("Rupee", "Rupees", "Cent", "Cents"),
        "BDT" => ("Taka", "Taka", "Poisha", "Poisha"),
        other => return (other.to_owned(), other.to_owned(), "Hundredth".into(), "Hundredths".into()),
    };
    (a.into(), b.into(), c.into(), d.into())
}

/// An amount in words, as on a cheque: "Rupees Twenty-Nine Thousand One
/// Hundred Eighty-Eight Only". With no currency, the number alone.
pub fn words(d: Decimal, currency: Option<&str>, indian: bool, rounding: Rounding) -> String {
    let d = rounding.round(d, 2);
    let neg = d.is_sign_negative() && !d.is_zero();
    let a = d.abs();
    let whole = a.trunc();
    let cents = ((a - whole) * Decimal::from(100)).trunc();
    let w: u128 = whole.to_string().parse().unwrap_or(0);
    let c: u128 = cents.to_string().parse().unwrap_or(0);
    let minus = if neg { "Minus " } else { "" };
    let Some(code) = currency.filter(|c| !c.is_empty()) else {
        let mut s = format!("{minus}{}", whole_words(w, indian));
        if c > 0 {
            s.push_str(&format!(" Point {}", cents_digits(c)));
        }
        return s;
    };
    let (one, many, sub_one, sub_many) = currency_names(code);
    let unit = if w == 1 { one } else { many };
    let sub = if c == 1 { sub_one } else { sub_many };
    match (w, c) {
        (_, 0) => format!("{minus}{unit} {} Only", whole_words(w, indian)),
        (0, c) => format!("{minus}{} {sub} Only", below_hundred(c)),
        (w, c) => format!("{minus}{unit} {} and {} {sub} Only", whole_words(w, indian), below_hundred(c)),
    }
}

fn cents_digits(c: u128) -> String {
    let s = format!("{c:02}");
    let s = s.trim_end_matches('0');
    s.chars().map(|d| ONES[d.to_digit(10).unwrap_or(0) as usize]).collect::<Vec<_>>().join(" ")
}

// ---------------------------------------------------------------------------
// Dates.

/// A moment: a civil date and a time of day, in the template's zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct DateTime {
    /// Days since 1970-01-01.
    pub days: i64,
    /// Seconds since midnight.
    pub secs: i64,
    /// Whether a time was given (a plain date has none).
    pub has_time: bool,
}

/// Days since 1970-01-01 of a civil date (proleptic Gregorian).
pub fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// The civil date of a day count.
pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn days_in_month(y: i64, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        _ => 28,
    }
}

/// Parses `2026-12-16`, `2026-12-16T10:30`, `2026-12-16T10:30:00Z` or
/// `...+05:30`. A time with an offset is moved into `zone`.
pub fn parse_date(s: &str, zone: &str) -> Option<DateTime> {
    let s = s.trim();
    let b = s.as_bytes();
    if b.len() < 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let y: i64 = s.get(0..4)?.parse().ok()?;
    let m: u32 = s.get(5..7)?.parse().ok()?;
    let d: u32 = s.get(8..10)?.parse().ok()?;
    if !(1..=12).contains(&m) || d == 0 || d > days_in_month(y, m) {
        return None;
    }
    let days = days_from_civil(y, m, d);
    let rest = &s[10..];
    if rest.is_empty() {
        return Some(DateTime { days, secs: 0, has_time: false });
    }
    let rest = rest.strip_prefix('T').or_else(|| rest.strip_prefix(' '))?;
    let hh: i64 = rest.get(0..2)?.parse().ok()?;
    let mm: i64 = rest.get(3..5)?.parse().ok()?;
    let mut at = 5;
    let mut ss: i64 = 0;
    if rest.as_bytes().get(5) == Some(&b':') {
        ss = rest.get(6..8)?.parse().ok()?;
        at = 8;
        if rest.as_bytes().get(8) == Some(&b'.') {
            at = 9 + rest[9..].bytes().take_while(u8::is_ascii_digit).count();
        }
    }
    let tz = &rest[at..];
    let local = hh * 3600 + mm * 60 + ss;
    let offset_given: Option<i64> = if tz.is_empty() {
        None
    } else if tz == "Z" {
        Some(0)
    } else {
        let sign = if tz.starts_with('-') { -1 } else { 1 };
        let t = &tz[1..];
        let oh: i64 = t.get(0..2)?.parse().ok()?;
        let om: i64 = t.get(t.len().saturating_sub(2)..)?.parse().ok()?;
        Some(sign * (oh * 60 + om))
    };
    let Some(off) = offset_given else {
        return Some(DateTime { days, secs: local, has_time: true });
    };
    let utc = days * 86_400 + local - off * 60;
    let shift = zone_offset_minutes(zone, utc).unwrap_or(0) * 60;
    let t = utc + shift;
    Some(DateTime { days: t.div_euclid(86_400), secs: t.rem_euclid(86_400), has_time: true })
}

/// The ISO form of a date (and time).
pub fn iso(dt: DateTime) -> String {
    let (y, m, d) = civil_from_days(dt.days);
    if dt.has_time {
        format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}", dt.secs / 3600, dt.secs / 60 % 60, dt.secs % 60)
    } else {
        format!("{y:04}-{m:02}-{d:02}")
    }
}

/// The date `n` months on, the day held back to the month's end.
pub fn add_months(dt: DateTime, n: i64) -> DateTime {
    let (y, m, d) = civil_from_days(dt.days);
    let total = y * 12 + (m as i64 - 1) + n;
    let (ny, nm) = (total.div_euclid(12), (total.rem_euclid(12) + 1) as u32);
    let nd = d.min(days_in_month(ny, nm));
    DateTime { days: days_from_civil(ny, nm, nd), ..dt }
}

/// Minutes ahead of UTC in an IANA time zone at a moment (seconds since
/// 1970 UTC). Zones with summer time follow the EU and US rules. None
/// for a zone that is not known.
pub fn zone_offset_minutes(zone: &str, utc: i64) -> Option<i64> {
    let fixed = match zone {
        "UTC" | "Etc/UTC" | "GMT" | "Africa/Abidjan" | "Atlantic/Reykjavik" => 0,
        "Asia/Kolkata" | "Asia/Calcutta" | "Asia/Colombo" => 330,
        "Asia/Kathmandu" => 345,
        "Asia/Dhaka" | "Asia/Thimphu" => 360,
        "Asia/Karachi" | "Asia/Tashkent" => 300,
        "Asia/Dubai" | "Asia/Muscat" => 240,
        "Asia/Riyadh" | "Asia/Qatar" | "Asia/Kuwait" | "Asia/Bahrain" | "Africa/Nairobi" | "Europe/Istanbul" | "Europe/Moscow" => 180,
        "Asia/Singapore" | "Asia/Shanghai" | "Asia/Hong_Kong" | "Asia/Kuala_Lumpur" | "Asia/Manila" | "Asia/Taipei" | "Australia/Perth" => 480,
        "Asia/Bangkok" | "Asia/Jakarta" | "Asia/Ho_Chi_Minh" => 420,
        "Asia/Tokyo" | "Asia/Seoul" => 540,
        "Australia/Brisbane" => 600,
        "Africa/Lagos" => 60,
        "Africa/Johannesburg" | "Africa/Cairo" => 120,
        _ => {
            let eu = |std: i64| -> i64 {
                let (y, _, _) = civil_from_days(utc.div_euclid(86_400));
                let start = last_sunday(y, 3) * 86_400 + 3600;
                let end = last_sunday(y, 10) * 86_400 + 3600;
                if (start..end).contains(&utc) { std + 60 } else { std }
            };
            let us = |std: i64| -> i64 {
                let (y, _, _) = civil_from_days(utc.div_euclid(86_400));
                let start = nth_sunday(y, 3, 2) * 86_400 + 2 * 3600 - std * 60;
                let end = nth_sunday(y, 11, 1) * 86_400 + 2 * 3600 - (std + 60) * 60;
                if (start..end).contains(&utc) { std + 60 } else { std }
            };
            return Some(match zone {
                "Europe/London" | "Europe/Dublin" | "Europe/Lisbon" => eu(0),
                "Europe/Berlin" | "Europe/Paris" | "Europe/Madrid" | "Europe/Rome" | "Europe/Amsterdam" | "Europe/Brussels" | "Europe/Vienna" | "Europe/Zurich" | "Europe/Stockholm"
                | "Europe/Oslo" | "Europe/Copenhagen" | "Europe/Warsaw" | "Europe/Prague" => eu(60),
                "Europe/Athens" | "Europe/Helsinki" | "Europe/Kyiv" | "Europe/Bucharest" => eu(120),
                "America/New_York" | "America/Toronto" => us(-300),
                "America/Chicago" => us(-360),
                "America/Denver" => us(-420),
                "America/Los_Angeles" | "America/Vancouver" => us(-480),
                "America/Phoenix" => -420,
                _ => return None,
            });
        }
    };
    Some(fixed)
}

fn last_sunday(y: i64, m: u32) -> i64 {
    let last = days_from_civil(y, m, days_in_month(y, m));
    last - weekday(last) as i64
}

fn nth_sunday(y: i64, m: u32, n: i64) -> i64 {
    let first = days_from_civil(y, m, 1);
    let to_sunday = (7 - weekday(first) as i64) % 7;
    first + to_sunday + 7 * (n - 1)
}

/// 0 for Sunday.
pub fn weekday(days: i64) -> u32 {
    (days + 4).rem_euclid(7) as u32
}

/// Formats with a CLDR-style pattern: d dd M MM MMM MMMM yy yyyy E EEE
/// EEEE H HH h hh m mm s ss a, and 'quoted text'.
pub fn date(dt: DateTime, pattern: &str, loc: &Locale) -> String {
    let (y, m, d) = civil_from_days(dt.days);
    let (hh, mi, ss) = (dt.secs / 3600, dt.secs / 60 % 60, dt.secs % 60);
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\'' {
            let mut j = i + 1;
            if chars.get(j) == Some(&'\'') {
                out.push('\'');
                i += 2;
                continue;
            }
            while j < chars.len() && chars[j] != '\'' {
                out.push(chars[j]);
                j += 1;
            }
            i = j + 1;
            continue;
        }
        if !c.is_ascii_alphabetic() {
            out.push(c);
            i += 1;
            continue;
        }
        let mut n = 1;
        while chars.get(i + n) == Some(&c) {
            n += 1;
        }
        i += n;
        let piece = match (c, n) {
            ('y', 2) => format!("{:02}", y.rem_euclid(100)),
            ('y', _) => format!("{y:0width$}", width = n.max(1)),
            ('M', 1) => m.to_string(),
            ('M', 2) => format!("{m:02}"),
            ('M', 3) => loc.months_short[m as usize - 1].to_owned(),
            ('M', _) => loc.months[m as usize - 1].to_owned(),
            ('d', 1) => d.to_string(),
            ('d', _) => format!("{d:02}"),
            ('E', 4..) => loc.days[weekday(dt.days) as usize].to_owned(),
            ('E', _) => loc.days_short[weekday(dt.days) as usize].to_owned(),
            ('H', 1) => hh.to_string(),
            ('H', _) => format!("{hh:02}"),
            ('h', k) => {
                let h12 = if hh % 12 == 0 { 12 } else { hh % 12 };
                if k == 1 { h12.to_string() } else { format!("{h12:02}") }
            }
            ('m', 1) => mi.to_string(),
            ('m', _) => format!("{mi:02}"),
            ('s', 1) => ss.to_string(),
            ('s', _) => format!("{ss:02}"),
            ('a', _) => loc.am_pm[usize::from(hh >= 12)].to_owned(),
            (other, k) => std::iter::repeat_n(other, k).collect(),
        };
        out.push_str(&piece);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    fn dec(s: &str) -> Decimal {
        Decimal::from_str(s).unwrap()
    }

    #[test]
    fn numbers_in_three_locales() {
        let inr = locale("en-IN").unwrap();
        let us = locale("en-US").unwrap();
        let de = locale("de-DE").unwrap();
        assert_eq!(number(dec("358012"), Some(2), true, inr, Rounding::HalfUp), "3,58,012.00");
        assert_eq!(number(dec("12345678.5"), Some(2), true, inr, Rounding::HalfUp), "1,23,45,678.50");
        assert_eq!(number(dec("358012"), Some(2), true, us, Rounding::HalfUp), "358,012.00");
        assert_eq!(number(dec("358012"), Some(2), true, de, Rounding::HalfUp), "358.012,00");
        assert_eq!(number(dec("-0.355"), Some(2), true, us, Rounding::HalfUp), "-0.36");
        assert_eq!(number(dec("2.50"), None, true, us, Rounding::HalfUp), "2.5");
        assert_eq!(currency(dec("29188"), "INR", None, inr, Rounding::HalfUp), "₹29,188.00");
        assert_eq!(currency(dec("-0.36"), "INR", None, inr, Rounding::HalfUp), "-₹0.36");
        assert_eq!(currency(dec("1234.5"), "EUR", None, de, Rounding::HalfUp), "1.234,50\u{a0}€");
    }

    #[test]
    fn rounding_modes() {
        assert_eq!(Rounding::HalfUp.round(dec("2.345"), 2), dec("2.35"));
        assert_eq!(Rounding::HalfEven.round(dec("2.345"), 2), dec("2.34"));
        assert_eq!(Rounding::Down.round(dec("2.349"), 2), dec("2.34"));
        assert_eq!(Rounding::Up.round(dec("2.341"), 2), dec("2.35"));
    }

    #[test]
    fn amounts_in_words() {
        assert_eq!(words(dec("29188"), Some("INR"), true, Rounding::HalfUp), "Rupees Twenty-Nine Thousand One Hundred Eighty-Eight Only");
        assert_eq!(words(dec("358012"), Some("INR"), true, Rounding::HalfUp), "Rupees Three Lakh Fifty-Eight Thousand Twelve Only");
        assert_eq!(words(dec("12500000.50"), Some("INR"), true, Rounding::HalfUp), "Rupees One Crore Twenty-Five Lakh and Fifty Paise Only");
        assert_eq!(words(dec("1"), Some("USD"), false, Rounding::HalfUp), "Dollar One Only");
        assert_eq!(words(dec("2500000"), Some("USD"), false, Rounding::HalfUp), "Dollars Two Million Five Hundred Thousand Only");
        assert_eq!(words(dec("0"), Some("INR"), true, Rounding::HalfUp), "Rupees Zero Only");
    }

    #[test]
    fn dates_and_patterns() {
        let loc = locale("en-IN").unwrap();
        let d = parse_date("2026-12-16", "Asia/Kolkata").unwrap();
        assert_eq!(date(d, "d MMM yyyy", loc), "16 Dec 2026");
        assert_eq!(date(d, "EEE, d MMM yyyy", loc), "Wed, 16 Dec 2026");
        assert_eq!(date(d, "EEEE d MMMM", locale("de").unwrap()), "Mittwoch 16 Dezember");
        let t = parse_date("2026-12-16T20:00:00Z", "Asia/Kolkata").unwrap();
        assert_eq!(iso(t), "2026-12-17T01:30:00");
        assert_eq!(iso(add_months(parse_date("2026-01-31", "UTC").unwrap(), 1)), "2026-02-28");
        assert!(parse_date("2026-02-30", "UTC").is_none());
        assert_eq!(date(t, "h:mm a 'on' d/M", locale("en-US").unwrap()), "1:30 AM on 17/12");
        // Summer time in Berlin.
        let s = parse_date("2026-07-01T10:00:00Z", "Europe/Berlin").unwrap();
        assert_eq!(iso(s), "2026-07-01T12:00:00");
        let w = parse_date("2026-12-01T10:00:00Z", "America/New_York").unwrap();
        assert_eq!(iso(w), "2026-12-01T05:00:00");
    }
}
