//! The box a visible signature shows on the page: who signed, when and why,
//! in Helvetica (one of the fonts every PDF reader has).

/// Widths of Helvetica for codes 32..=126, in 1/1000 of the font size.
const HELVETICA: [u16; 95] = [
    278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584,
    584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667,
    667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556,
    500, 722, 500, 500, 500, 334, 260, 334, 584,
];

/// `text` in WinAnsi bytes: Latin-1 letters stay, anything else becomes `?`.
fn winansi(text: &str) -> Vec<u8> {
    text.chars().map(|c| if (' '..='~').contains(&c) || ('\u{a0}'..='\u{ff}').contains(&c) { c as u32 as u8 } else { b'?' }).collect()
}

fn width(bytes: &[u8], bold: bool) -> f32 {
    let units: u32 = bytes.iter().map(|b| if (32..=126).contains(b) { HELVETICA[(*b - 32) as usize] as u32 } else { 556 }).sum();
    units as f32 / 1000.0 * if bold { 1.08 } else { 1.0 }
}

/// A PDF literal string for `bytes`.
pub(crate) fn literal(bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![b'('];
    for &b in bytes {
        match b {
            b'(' | b')' | b'\\' => out.extend([b'\\', b]),
            b'\r' => out.extend(b"\\r"),
            b'\n' => out.extend(b"\\n"),
            _ => out.push(b),
        }
    }
    out.push(b')');
    out
}

/// The content stream of a box `w` × `h` points showing `lines`, the first
/// in bold.
pub(crate) fn content(w: f32, h: f32, lines: &[String]) -> Vec<u8> {
    let encoded: Vec<Vec<u8>> = lines.iter().map(|l| winansi(l)).collect();
    let pad = (h.min(w) * 0.08).clamp(2.0, 6.0);
    let n = encoded.len().max(1) as f32;
    let widest = encoded.iter().enumerate().map(|(i, l)| width(l, i == 0)).fold(0.0f32, f32::max).max(0.1);
    let size = ((h - 2.0 * pad) / (n * 1.25)).min((w - 2.0 * pad) / widest).clamp(3.0, 11.0);
    let lead = size * 1.25;
    let mut s = String::new();
    s.push_str("q\n");
    s.push_str(&format!("0.985 0.99 0.99 rg 0 0 {w:.2} {h:.2} re f\n"));
    s.push_str(&format!("0.051 0.478 0.435 RG 0.8 w 0.4 0.4 {:.2} {:.2} re S\n", w - 0.8, h - 0.8));
    s.push_str("0.12 0.14 0.15 rg BT\n");
    // Centre the block of lines vertically.
    let block = lead * (n - 1.0) + size;
    let top = (h + block) / 2.0 - size * 0.8;
    s.push_str(&format!("{pad:.2} {top:.2} Td\n"));
    let mut out = s.into_bytes();
    for (i, l) in encoded.iter().enumerate() {
        let font = if i == 0 { "/F2" } else { "/F1" };
        if i > 0 {
            out.extend(format!("0 {:.2} Td\n", -lead).into_bytes());
        }
        out.extend(format!("{font} {size:.2} Tf ").into_bytes());
        out.extend(literal(l));
        out.extend(b" Tj\n");
    }
    out.extend(b"ET\nQ\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_is_escaped_and_fits() {
        assert_eq!(literal(b"a(b)\\"), b"(a\\(b\\)\\\\)".to_vec());
        assert_eq!(winansi("Zoë ✓"), vec![b'Z', b'o', 0xeb, b' ', b'?']);
        let c = String::from_utf8_lossy(&content(200.0, 50.0, &["Digitally signed by Ann".into(), "Date: x".into()])).to_string();
        assert!(c.contains("/F2") && c.contains("(Digitally signed by Ann) Tj"));
    }
}
