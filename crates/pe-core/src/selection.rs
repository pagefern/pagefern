//! Text selection: hit testing, ranges across pages, words and highlight shapes.
//!
//! Characters are given as boxes `(x, y, w, h)` in page points, top-left
//! origin, in reading order as the PDF engine reports them. A box with no
//! area is a character the engine generated (a space or line break) and is
//! never hit directly.
//!
//! Positions are *carets*: caret `i` sits before character `i`, so a page
//! with `n` characters has carets `0..=n` and a selection covers the
//! characters between its two carets.

use std::ops::Range;

pub type Box2 = (f32, f32, f32, f32);

/// A caret on a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TextPos {
    pub page: usize,
    pub caret: usize,
}

/// A selection from where the drag started (`anchor`) to where it is now (`focus`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Selection {
    pub anchor: TextPos,
    pub focus: TextPos,
}

impl Selection {
    pub fn caret(pos: TextPos) -> Self {
        Self { anchor: pos, focus: pos }
    }

    pub fn start(&self) -> TextPos {
        self.anchor.min(self.focus)
    }

    pub fn end(&self) -> TextPos {
        self.anchor.max(self.focus)
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.focus
    }

    /// Pages the selection touches.
    pub fn pages(&self) -> std::ops::RangeInclusive<usize> {
        self.start().page..=self.end().page
    }

    /// Characters selected on `page`, which has `n` characters.
    pub fn range_on(&self, page: usize, n: usize) -> Option<Range<usize>> {
        let (s, e) = (self.start(), self.end());
        if page < s.page || page > e.page {
            return None;
        }
        let from = if page == s.page { s.caret.min(n) } else { 0 };
        let to = if page == e.page { e.caret.min(n) } else { n };
        (from < to).then_some(from..to)
    }
}

fn has_area(b: &Box2) -> bool {
    b.2 > 0.0 && b.3 > 0.0
}

fn distance(b: &Box2, x: f32, y: f32) -> f32 {
    let dx = (b.0 - x).max(0.0).max(x - (b.0 + b.2));
    let dy = (b.1 - y).max(0.0).max(y - (b.1 + b.3));
    (dx * dx + dy * dy).sqrt()
}

/// The character under or nearest to `(x, y)`. A character on the same line
/// as the point is preferred over one that is closer but on another line,
/// which is how selecting past the end of a line feels right.
pub fn nearest_char(boxes: &[Box2], x: f32, y: f32) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    let mut best_on_line: Option<(usize, f32)> = None;
    for (i, b) in boxes.iter().enumerate() {
        if !has_area(b) {
            continue;
        }
        let d = distance(b, x, y);
        if d == 0.0 {
            return Some(i);
        }
        if y >= b.1 && y <= b.1 + b.3 && best_on_line.is_none_or(|(_, bd)| d < bd) {
            best_on_line = Some((i, d));
        }
        if best.is_none_or(|(_, bd)| d < bd) {
            best = Some((i, d));
        }
    }
    best_on_line.or(best).map(|(i, _)| i)
}

/// The caret nearest to `(x, y)`: before the nearest character when the
/// point is on its left half, after it otherwise.
pub fn caret_at(boxes: &[Box2], x: f32, y: f32) -> Option<usize> {
    let i = nearest_char(boxes, x, y)?;
    let b = boxes[i];
    Some(if x > b.0 + b.2 / 2.0 { i + 1 } else { i })
}

/// The word around character `i`: a run of letters and digits, or the single
/// character itself when it is punctuation or space.
pub fn word_at(chars: &[char], i: usize) -> Range<usize> {
    if i >= chars.len() {
        return chars.len()..chars.len();
    }
    let is_word = |c: char| c.is_alphanumeric() || c == '_' || c == '\'' || c == '’';
    if !is_word(chars[i]) {
        return i..i + 1;
    }
    let mut s = i;
    while s > 0 && is_word(chars[s - 1]) {
        s -= 1;
    }
    let mut e = i + 1;
    while e < chars.len() && is_word(chars[e]) {
        e += 1;
    }
    s..e
}

/// Joins the boxes of consecutive characters on the same line into one box
/// each, so a selection is drawn as a few clean bars instead of a box per letter.
pub fn line_boxes(boxes: impl IntoIterator<Item = Box2>) -> Vec<Box2> {
    let mut out: Vec<Box2> = Vec::new();
    for b in boxes.into_iter().filter(has_area) {
        if let Some(last) = out.last_mut() {
            let top = last.1.max(b.1);
            let bottom = (last.1 + last.3).min(b.1 + b.3);
            let overlap = bottom - top;
            let same_line = overlap > 0.5 * last.3.min(b.3);
            // A big jump left means a new line even if the boxes overlap vertically
            // (columns side by side).
            let forward = b.0 >= last.0 - 1.0;
            if same_line && forward {
                let x0 = last.0.min(b.0);
                let y0 = last.1.min(b.1);
                let x1 = (last.0 + last.2).max(b.0 + b.2);
                let y1 = (last.1 + last.3).max(b.1 + b.3);
                *last = (x0, y0, x1 - x0, y1 - y0);
                continue;
            }
        }
        out.push(b);
    }
    out
}

/// Text for a run of characters. Line breaks the engine generated come out as
/// `\r\n`; they are turned into plain newlines.
pub fn text_of(chars: impl IntoIterator<Item = char>) -> String {
    let s: String = chars.into_iter().filter(|c| *c != '\0').collect();
    s.replace("\r\n", "\n").replace('\r', "\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// "ab cd" on one line at y=10, then "ef" on a line at y=30.
    fn sample() -> (Vec<char>, Vec<Box2>) {
        let chars: Vec<char> = "ab cd\r\nef".chars().collect();
        let mut boxes = Vec::new();
        for (i, c) in chars.iter().enumerate() {
            let b = match (i, c) {
                (5 | 6, _) => (0.0, 0.0, 0.0, 0.0),
                (7 | 8, _) => (10.0 * (i - 7) as f32, 30.0, 8.0, 12.0),
                _ => (10.0 * i as f32, 10.0, 8.0, 12.0),
            };
            boxes.push(b);
        }
        (chars, boxes)
    }

    #[test]
    fn hit_testing_prefers_the_same_line() {
        let (_, b) = sample();
        assert_eq!(nearest_char(&b, 12.0, 15.0), Some(1));
        // Far right of line 1 picks its last char, not something on line 2.
        assert_eq!(nearest_char(&b, 300.0, 15.0), Some(4));
        // Between lines picks the closest char.
        assert_eq!(nearest_char(&b, 2.0, 27.0), Some(7));
        assert_eq!(caret_at(&b, 3.0, 15.0), Some(0));
        assert_eq!(caret_at(&b, 7.0, 15.0), Some(1));
        assert_eq!(nearest_char(&[], 0.0, 0.0), None);
    }

    #[test]
    fn ranges_span_pages_in_either_direction() {
        let a = TextPos { page: 2, caret: 3 };
        let f = TextPos { page: 0, caret: 5 };
        let s = Selection { anchor: a, focus: f };
        assert_eq!(s.range_on(0, 10), Some(5..10));
        assert_eq!(s.range_on(1, 7), Some(0..7));
        assert_eq!(s.range_on(2, 10), Some(0..3));
        assert_eq!(s.range_on(3, 10), None);
        assert!(Selection::caret(a).range_on(2, 10).is_none());
        // Carets past the end are clamped.
        let s = Selection { anchor: TextPos { page: 0, caret: 2 }, focus: TextPos { page: 0, caret: 99 } };
        assert_eq!(s.range_on(0, 4), Some(2..4));
    }

    #[test]
    fn words_lines_and_text() {
        let (c, b) = sample();
        assert_eq!(word_at(&c, 4), 3..5);
        assert_eq!(word_at(&c, 2), 2..3);
        assert_eq!(word_at(&c, 99), 9..9);
        let lines = line_boxes(b.iter().copied());
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0], (0.0, 10.0, 48.0, 12.0));
        assert_eq!(lines[1], (0.0, 30.0, 18.0, 12.0));
        assert_eq!(text_of(c.iter().copied()), "ab cd\nef");
    }
}
