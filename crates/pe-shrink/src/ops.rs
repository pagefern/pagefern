//! A small, strict reader for page content: just enough to follow the
//! drawing position (q, Q, cm) and find where pictures are drawn (Do).
//!
//! It reads the whole stream or gives up, so a page that is cut short or
//! garbled is noticed. (A reader that stops quietly at the first problem
//! could miss a place where a picture is drawn larger.)

/// One operator that matters here, with its operands.
#[derive(Debug, PartialEq)]
pub(crate) enum Op {
    Save,
    Restore,
    Transform([f32; 6]),
    Draw(Vec<u8>),
}

enum Operand {
    Number(f32),
    Name(Vec<u8>),
    Other,
}

fn is_space(b: u8) -> bool {
    matches!(b, b'\0' | b'\t' | b'\n' | b'\x0c' | b'\r' | b' ')
}

fn is_delimiter(b: u8) -> bool {
    matches!(b, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}

fn regular_end(s: &[u8], mut i: usize) -> usize {
    while i < s.len() && !is_space(s[i]) && !is_delimiter(s[i]) {
        i += 1;
    }
    i
}

fn hex(b: u8) -> Option<u8> {
    (b as char).to_digit(16).map(|v| v as u8)
}

/// The operators of a content stream, or `None` if it can't be read to the
/// end.
pub(crate) fn read(s: &[u8]) -> Option<Vec<Op>> {
    let mut ops = Vec::new();
    let mut operands: Vec<Operand> = Vec::new();
    // Open arrays and dictionaries.
    let mut depth = 0usize;
    let mut i = 0;
    while i < s.len() {
        let b = s[i];
        if is_space(b) {
            i += 1;
            continue;
        }
        match b {
            b'%' => {
                while i < s.len() && s[i] != b'\n' && s[i] != b'\r' {
                    i += 1;
                }
            }
            b'(' => {
                let mut level = 0usize;
                loop {
                    let c = *s.get(i)?;
                    i += 1;
                    match c {
                        b'\\' => i += 1,
                        b'(' => level += 1,
                        b')' => {
                            level -= 1;
                            if level == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                operands.push(Operand::Other);
            }
            b'<' if s.get(i + 1) == Some(&b'<') => {
                depth += 1;
                i += 2;
            }
            b'>' if s.get(i + 1) == Some(&b'>') => {
                depth = depth.checked_sub(1)?;
                i += 2;
                if depth == 0 {
                    operands.push(Operand::Other);
                }
            }
            b'<' => {
                i += 1;
                while *s.get(i)? != b'>' {
                    if !is_space(s[i]) && hex(s[i]).is_none() {
                        return None;
                    }
                    i += 1;
                }
                i += 1;
                operands.push(Operand::Other);
            }
            b'[' => {
                depth += 1;
                i += 1;
            }
            b']' => {
                depth = depth.checked_sub(1)?;
                i += 1;
                if depth == 0 {
                    operands.push(Operand::Other);
                }
            }
            b'/' => {
                let end = regular_end(s, i + 1);
                let mut name = Vec::with_capacity(end - i);
                let mut j = i + 1;
                while j < end {
                    if s[j] == b'#'
                        && j + 2 < end
                        && let (Some(h), Some(l)) = (hex(s[j + 1]), hex(s[j + 2]))
                    {
                        name.push(h * 16 + l);
                        j += 3;
                        continue;
                    }
                    name.push(s[j]);
                    j += 1;
                }
                i = end;
                if depth == 0 {
                    operands.push(Operand::Name(name));
                }
            }
            b')' | b'>' | b'{' | b'}' => return None,
            _ => {
                let end = regular_end(s, i);
                let word = &s[i..end];
                i = end;
                if depth > 0 {
                    continue;
                }
                if word.iter().all(|c| c.is_ascii_digit() || matches!(c, b'.' | b'+' | b'-'))
                    && let Some(n) = std::str::from_utf8(word).ok().and_then(|w| w.parse::<f32>().ok())
                {
                    operands.push(Operand::Number(n));
                    continue;
                }
                match word {
                    b"true" | b"false" | b"null" => {
                        operands.push(Operand::Other);
                        continue;
                    }
                    b"q" => ops.push(Op::Save),
                    b"Q" => ops.push(Op::Restore),
                    b"cm" => {
                        if let [Operand::Number(a), Operand::Number(b), Operand::Number(c), Operand::Number(d), Operand::Number(e), Operand::Number(f)] =
                            operands.as_slice()
                        {
                            ops.push(Op::Transform([*a, *b, *c, *d, *e, *f]));
                        }
                    }
                    b"Do" => {
                        if let Some(Operand::Name(n)) = operands.last() {
                            ops.push(Op::Draw(n.clone()));
                        }
                    }
                    b"BI" => i = skip_inline_image(s, i)?,
                    _ => {}
                }
                operands.clear();
            }
        }
    }
    if depth != 0 {
        return None;
    }
    Some(ops)
}

/// Skips an inline picture: its keys up to ID, then its data up to EI.
/// Returns where reading goes on.
fn skip_inline_image(s: &[u8], mut i: usize) -> Option<usize> {
    // Up to the ID operator.
    loop {
        while is_space(*s.get(i)?) {
            i += 1;
        }
        if s[i..].starts_with(b"ID") && s.get(i + 2).is_none_or(|&c| is_space(c)) {
            i += 3;
            break;
        }
        if is_delimiter(s[i]) {
            i += 1;
        } else {
            i = regular_end(s, i);
        }
    }
    // The data ends at EI with white space around it.
    while i + 2 <= s.len() {
        if s[i..].starts_with(b"EI") && i > 0 && is_space(s[i - 1]) && s.get(i + 2).is_none_or(|&c| is_space(c) || is_delimiter(c)) {
            return Some(i + 2);
        }
        i += 1;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_matters() {
        let ops = read(b"q 1 0 0 1 10 20 cm /Im#201 Do Q BT /F1 12 Tf [(a) -20 (b)] TJ ET << /A 1 >> BDC EMC").unwrap();
        assert_eq!(ops, vec![Op::Save, Op::Transform([1.0, 0.0, 0.0, 1.0, 10.0, 20.0]), Op::Draw(b"Im 1".to_vec()), Op::Restore]);
    }

    #[test]
    fn skips_strings_comments_and_inline_pictures() {
        let ops = read(b"(Do not \\) Do) Tj % 1 0 0 1 0 0 cm\nBI /W 2 /H 1 ID \x00EI\x01 EI q").unwrap();
        assert_eq!(ops, vec![Op::Save]);
    }

    #[test]
    fn gives_up_on_damage() {
        assert!(read(b"q (unclosed").is_none());
        assert!(read(b"[1 2").is_none());
        assert!(read(b"q ] Q").is_none());
        assert!(read(b"<zz> Tj").is_none());
        assert!(read(b"BI /W 1 ID abc").is_none());
    }
}
