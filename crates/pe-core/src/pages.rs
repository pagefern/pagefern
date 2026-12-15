//! Page range text such as "1-3, 7" (1-based, as people type it).

use std::ops::RangeInclusive;

/// Parses a page range list against a document of `count` pages. Returns
/// the 1-based ranges in the order typed, or a message saying what is wrong.
pub fn parse_ranges(spec: &str, count: usize) -> Result<Vec<RangeInclusive<usize>>, String> {
    let mut out = Vec::new();
    for part in spec.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let num = |s: &str| s.trim().parse::<usize>().map_err(|_| format!("\"{part}\" is not a page or a range"));
        let (a, b) = match part.split_once('-') {
            Some((a, b)) => (num(a)?, num(b)?),
            None => {
                let n = num(part)?;
                (n, n)
            }
        };
        if a == 0 || b < a || b > count {
            return Err(format!("{part} is outside pages 1 to {count}"));
        }
        out.push(a..=b);
    }
    if out.is_empty() {
        return Err("no pages given".into());
    }
    Ok(out)
}

/// Writes ranges back in the compact form printers take: "1-3,7".
pub fn format_ranges(ranges: &[RangeInclusive<usize>]) -> String {
    ranges
        .iter()
        .map(|r| if r.start() == r.end() { r.start().to_string() } else { format!("{}-{}", r.start(), r.end()) })
        .collect::<Vec<_>>()
        .join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_formats() {
        let r = parse_ranges(" 1-3, 7 ,9-9", 10).unwrap();
        assert_eq!(format_ranges(&r), "1-3,7,9");
        assert!(parse_ranges("0", 10).is_err());
        assert!(parse_ranges("4-2", 10).is_err());
        assert!(parse_ranges("11", 10).is_err());
        assert!(parse_ranges("a", 10).is_err());
        assert!(parse_ranges(" , ", 10).is_err());
    }
}
