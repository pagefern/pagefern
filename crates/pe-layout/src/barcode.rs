//! One-dimensional barcodes: Code 128, Code 39, EAN-13, UPC-A and ITF-14.
//!
//! Each symbology turns a value into a run of bars and spaces measured in
//! modules (the width of the narrowest bar), plus the text printed under it.
//! Check digits are added when the value leaves them out and checked when it
//! doesn't.

use pe_template::model::Symbology;

/// A barcode as alternating bar and space widths, starting with a bar, in
/// modules. `quiet` is the clear space wanted on each side, in modules.
#[derive(Debug, Clone, PartialEq)]
pub struct Bars {
    pub widths: Vec<f32>,
    pub quiet: (f32, f32),
    /// The text to print under the bars.
    pub text: String,
}

impl Bars {
    /// Width of the bars alone, in modules.
    pub fn modules(&self) -> f32 {
        self.widths.iter().sum()
    }
}

/// Encode `value` in `sym`, or say why it can't be.
pub fn encode(sym: Symbology, value: &str) -> Result<Bars, String> {
    match sym {
        Symbology::Code128 => code128(value),
        Symbology::Code39 => code39(value),
        Symbology::Ean13 => ean13(value),
        Symbology::UpcA => upca(value),
        Symbology::Itf14 => itf14(value),
    }
}

/// Bars and spaces of the 107 Code 128 symbols (106 is the stop).
const C128: [&str; 107] = [
    "212222", "222122", "222221", "121223", "121322", "131222", "122213", "122312", "132212", "221213", "221312", "231212", "112232", "122132", "122231", "113222", "123122", "123221", "223211", "221132", "221231", "213212", "223112", "312131", "311222", "321122", "321221", "312212", "322112", "322211", "212123", "212321", "232121", "111323", "131123", "131321", "112313", "132113", "132311", "211313", "231113", "231311", "112133", "112331", "132131", "113123", "113321", "133121", "313121", "211331", "231131", "213113", "213311", "213131", "311123", "311321", "331121", "312113", "312311", "332111", "314111", "221411", "431111", "111224", "111422", "121124", "121421", "141122", "141221", "112214", "112412", "122114", "122411", "142112", "142211", "241211", "221114", "413111", "241112", "134111", "111242", "121142", "121241", "114212", "124112", "124211", "411212", "421112", "421211", "212141", "214121", "412121", "111143", "111341", "131141", "114113", "114311", "411113", "411311", "113141", "114131", "311141", "411131", "211412", "211214", "211232", "2331112",
];

const START_B: usize = 104;
const START_C: usize = 105;
const TO_B: usize = 100;
const TO_C: usize = 99;
const STOP: usize = 106;

fn digit_run(b: &[u8], from: usize) -> usize {
    b[from..].iter().take_while(|c| c.is_ascii_digit()).count()
}

/// The symbol values for `value`, using set B for text and set C for runs of
/// digits long enough to be shorter that way. Start and check symbols
/// included, stop left out.
pub fn code128_values(value: &str) -> Result<Vec<usize>, String> {
    if value.is_empty() {
        return Err("is empty".into());
    }
    if let Some(c) = value.chars().find(|c| !(' '..='~').contains(c)) {
        return Err(format!("has {c:?}, which Code 128 can't hold here (only printable ASCII letters, digits and signs)"));
    }
    let b = value.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    let lead = digit_run(b, 0);
    let mut in_c = lead >= 4 && (lead.is_multiple_of(2) || lead >= 5);
    out.push(if in_c { START_C } else { START_B });
    while i < b.len() {
        if in_c {
            if digit_run(b, i) >= 2 {
                out.push(((b[i] - b'0') * 10 + (b[i + 1] - b'0')) as usize);
                i += 2;
            } else {
                out.push(TO_B);
                in_c = false;
            }
        } else {
            let run = digit_run(b, i);
            if run >= 6 || (run >= 4 && i + run == b.len()) {
                if run % 2 == 1 {
                    out.push((b[i] - b' ') as usize);
                    i += 1;
                }
                out.push(TO_C);
                in_c = true;
            } else {
                out.push((b[i] - b' ') as usize);
                i += 1;
            }
        }
    }
    let check = out.iter().enumerate().map(|(k, v)| if k == 0 { *v } else { k * v }).sum::<usize>() % 103;
    out.push(check);
    Ok(out)
}

fn code128(value: &str) -> Result<Bars, String> {
    let mut values = code128_values(value)?;
    values.push(STOP);
    let widths = values.iter().flat_map(|v| C128[*v].bytes().map(|d| (d - b'0') as f32)).collect();
    Ok(Bars { widths, quiet: (10.0, 10.0), text: value.to_owned() })
}

/// Code 39 letters and which of their nine elements (bar, space, bar...)
/// are wide.
const C39: [(char, &str); 44] = [
    ('0', "000110100"), ('1', "100100001"), ('2', "001100001"), ('3', "101100000"), ('4', "000110001"), ('5', "100110000"), ('6', "001110000"), ('7', "000100101"), ('8', "100100100"), ('9', "001100100"),
    ('A', "100001001"), ('B', "001001001"), ('C', "101001000"), ('D', "000011001"), ('E', "100011000"), ('F', "001011000"), ('G', "000001101"), ('H', "100001100"), ('I', "001001100"), ('J', "000011100"),
    ('K', "100000011"), ('L', "001000011"), ('M', "101000010"), ('N', "000010011"), ('O', "100010010"), ('P', "001010010"), ('Q', "000000111"), ('R', "100000110"), ('S', "001000110"), ('T', "000010110"),
    ('U', "110000001"), ('V', "011000001"), ('W', "111000000"), ('X', "010010001"), ('Y', "110010000"), ('Z', "011010000"), ('-', "010000101"), ('.', "110000100"), (' ', "011000100"), ('*', "010010100"),
    ('$', "010101000"), ('/', "010100010"), ('+', "010001010"), ('%', "000101010"),
];

/// How much wider a wide element is than a narrow one in Code 39 and ITF.
const WIDE: f32 = 2.5;

fn code39(value: &str) -> Result<Bars, String> {
    if value.is_empty() {
        return Err("is empty".into());
    }
    let up = value.to_ascii_uppercase();
    let mut widths = Vec::new();
    for (k, c) in std::iter::once('*').chain(up.chars()).chain(std::iter::once('*')).enumerate() {
        if c == '*' && k != 0 && k != up.chars().count() + 1 {
            return Err("has *, which Code 39 keeps for its start and stop".into());
        }
        let Some((_, p)) = C39.iter().find(|(ch, _)| *ch == c) else {
            return Err(format!("has {c:?}; Code 39 holds only A to Z, 0 to 9, space and - . $ / + %"));
        };
        if k > 0 {
            widths.push(1.0);
        }
        widths.extend(p.bytes().map(|b| if b == b'1' { WIDE } else { 1.0 }));
    }
    Ok(Bars { widths, quiet: (10.0, 10.0), text: up })
}

/// The GTIN check digit for `digits` (the data without its check digit).
pub fn gtin_check(digits: &[u8]) -> u8 {
    let s: u32 = digits.iter().rev().enumerate().map(|(i, d)| *d as u32 * if i.is_multiple_of(2) { 3 } else { 1 }).sum();
    ((10 - s % 10) % 10) as u8
}

/// The digits of `value` with the check digit, which is added when `value`
/// has `len - 1` digits and checked when it has `len`.
fn gtin(value: &str, len: usize, name: &str) -> Result<Vec<u8>, String> {
    let v: String = value.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    if let Some(c) = v.chars().find(|c| !c.is_ascii_digit()) {
        return Err(format!("has {c:?}; {name} holds digits only"));
    }
    let mut d: Vec<u8> = v.bytes().map(|b| b - b'0').collect();
    if d.len() == len - 1 {
        d.push(gtin_check(&d));
    } else if d.len() == len {
        let want = gtin_check(&d[..len - 1]);
        if d[len - 1] != want {
            return Err(format!("ends in check digit {} but should end in {want}", d[len - 1]));
        }
    } else {
        return Err(format!("has {} digits; {name} needs {} (or {} without the check digit)", d.len(), len, len - 1));
    }
    Ok(d)
}

const EAN_L: [&str; 10] = ["0001101", "0011001", "0010011", "0111101", "0100011", "0110001", "0101111", "0111011", "0110111", "0001011"];
const EAN_PARITY: [&str; 10] = ["LLLLLL", "LLGLGG", "LLGGLG", "LLGGGL", "LGLLGG", "LGGLLG", "LGGGLL", "LGLGLG", "LGLGGL", "LGGLGL"];

/// Modules (true for a bar) to bar and space widths, starting with a bar.
fn runs(bits: &[bool]) -> Vec<f32> {
    let mut out = Vec::new();
    let mut want = true;
    let mut n = 0.0;
    for &b in bits {
        if b == want {
            n += 1.0;
        } else {
            out.push(n);
            want = !want;
            n = 1.0;
        }
    }
    out.push(n);
    out
}

/// The 95 modules of an EAN-13 from its 13 digits.
pub fn ean13_modules(d: &[u8]) -> Vec<bool> {
    let mut s = String::from("101");
    let parity = EAN_PARITY[d[0] as usize].as_bytes();
    for (k, &x) in d[1..7].iter().enumerate() {
        let l = EAN_L[x as usize];
        if parity[k] == b'L' {
            s.push_str(l);
        } else {
            // G: the R pattern backwards.
            s.extend(l.chars().rev().map(|c| if c == '0' { '1' } else { '0' }));
        }
    }
    s.push_str("01010");
    for &x in &d[7..13] {
        s.extend(EAN_L[x as usize].chars().map(|c| if c == '0' { '1' } else { '0' }));
    }
    s.push_str("101");
    s.bytes().map(|b| b == b'1').collect()
}

fn ean13(value: &str) -> Result<Bars, String> {
    let d = gtin(value, 13, "EAN-13")?;
    let text = d.iter().map(|x| (b'0' + x) as char).collect();
    Ok(Bars { widths: runs(&ean13_modules(&d)), quiet: (11.0, 7.0), text })
}

fn upca(value: &str) -> Result<Bars, String> {
    let d = gtin(value, 12, "UPC-A")?;
    let mut e = vec![0];
    e.extend(&d);
    let text = d.iter().map(|x| (b'0' + x) as char).collect();
    Ok(Bars { widths: runs(&ean13_modules(&e)), quiet: (9.0, 9.0), text })
}

const ITF: [&str; 10] = ["00110", "10001", "01001", "11000", "00101", "10100", "01100", "00011", "10010", "01010"];

fn itf14(value: &str) -> Result<Bars, String> {
    let d = gtin(value, 14, "ITF-14")?;
    let w = |b: u8| if b == b'1' { WIDE } else { 1.0 };
    let mut widths = vec![1.0, 1.0, 1.0, 1.0];
    for pair in d.chunks(2) {
        let (a, b) = (ITF[pair[0] as usize].as_bytes(), ITF[pair[1] as usize].as_bytes());
        for k in 0..5 {
            widths.push(w(a[k]));
            widths.push(w(b[k]));
        }
    }
    widths.extend([WIDE, 1.0, 1.0]);
    let text = d.iter().map(|x| (b'0' + x) as char).collect();
    Ok(Bars { widths, quiet: (10.0, 10.0), text })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code128_symbols_are_eleven_modules() {
        for (i, p) in C128.iter().enumerate() {
            let s: u32 = p.bytes().map(|b| (b - b'0') as u32).sum();
            assert_eq!(s, if i == STOP { 13 } else { 11 }, "symbol {i}");
        }
        let mut seen = std::collections::HashSet::new();
        assert!(C128.iter().all(|p| seen.insert(*p)), "symbols repeat");
    }

    #[test]
    fn code128_picks_sets_and_checks() {
        // "PJJ123C": a worked example with a known check value.
        assert_eq!(code128_values("PJJ123C").unwrap(), vec![START_B, 48, 42, 42, 17, 18, 19, 35, 55]);
        // All digits, even: set C from the start.
        assert_eq!(code128_values("123456").unwrap()[..4], [START_C, 12, 34, 56]);
        // Text, then a long digit run: switch to C.
        let v = code128_values("AB12345678").unwrap();
        assert_eq!(v[..4], [START_B, 33, 34, TO_C]);
        assert!(code128_values("é").is_err());
        assert!(code128_values("").is_err());
    }

    #[test]
    fn code39_has_three_wide_of_nine() {
        for (c, p) in C39 {
            assert_eq!(p.bytes().filter(|b| *b == b'1').count(), 3, "{c}");
        }
        let b = code39("ab-1").unwrap();
        assert_eq!(b.text, "AB-1");
        // Six letters with stars, nine elements each, five gaps between.
        assert_eq!(b.widths.len(), 6 * 9 + 5);
        assert!(code39("a*b").is_err());
        assert!(code39("a_b").is_err());
    }

    #[test]
    fn gtin_check_digits() {
        assert_eq!(gtin_check(&[4, 0, 0, 6, 3, 8, 1, 3, 3, 3, 9, 3]), 1);
        assert_eq!(gtin_check(&[0, 3, 6, 0, 0, 0, 2, 9, 1, 4, 5]), 2);
        assert_eq!(ean13("400638133393").unwrap().text, "4006381333931");
        assert!(ean13("4006381333932").unwrap_err().contains("should end in 1"));
        assert!(ean13("12345").is_err());
        assert_eq!(upca("03600029145").unwrap().text, "036000291452");
        assert_eq!(itf14("1540014128876").unwrap().text, "15400141288763");
    }

    #[test]
    fn ean13_is_95_modules() {
        let d = gtin("400638133393", 13, "EAN-13").unwrap();
        let m = ean13_modules(&d);
        assert_eq!(m.len(), 95);
        let s: String = m.iter().map(|b| if *b { '1' } else { '0' }).collect();
        // First digit 4 sets LGLLGG on the left half; 0 is L 0001101.
        assert!(s.starts_with("1010001101"), "{s}");
        assert_eq!(ean13("400638133393").unwrap().modules(), 95.0);
    }

    #[test]
    fn itf14_length() {
        let b = itf14("1540014128876").unwrap();
        // 7 pairs of (3 narrow + 2 wide) bars and spaces, plus start and stop.
        let want = 4.0 + 7.0 * 2.0 * (3.0 + 2.0 * WIDE) + WIDE + 2.0;
        assert!((b.modules() - want).abs() < 1e-4);
    }

    fn bits(b: &Bars, scale: f32) -> String {
        b.widths.iter().enumerate().map(|(k, w)| (if k.is_multiple_of(2) { "1" } else { "0" }).repeat((w * scale).round() as usize)).collect()
    }

    /// Module strings from python-barcode 0.15, a separate encoder.
    #[test]
    fn match_another_encoder() {
        assert_eq!(bits(&ean13("400638133393").unwrap(), 1.0), "10100011010100111010111101111010001001011001101010100001010000101000010111010010000101100110101");
        assert_eq!(bits(&upca("03600029145").unwrap(), 1.0), "10100011010111101010111100011010001101000110101010110110011101001100110101110010011101101100101");
        assert_eq!(
            bits(&itf14("15400141288763").unwrap(), 2.0),
            "1100110011111000001100110000011001111100110011001111100000110000011111001100000110011111001111100110000011000001100111110011001111100000110000011111001100110000011111001111100110011001111100000110000011000001111100000111110011001100111110011"
        );
    }
}
