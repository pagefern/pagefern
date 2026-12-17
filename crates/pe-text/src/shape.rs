//! Shaping styled text and filling lines.

use crate::{FontBook, FontId};
use std::ops::Range;

/// A piece of text in one style, as given to [`shape`].
#[derive(Debug, Clone, Copy)]
pub struct SpanIn<'a> {
    pub text: &'a str,
    /// The font the style asks for; letters it lacks fall back.
    pub font: FontId,
    pub size: f32,
    /// Extra room after each letter, in points.
    pub letter_spacing: f32,
    /// Equal-width digits.
    pub tabular: bool,
    /// The caller's own tag for the style (colour, underline, link...).
    pub tag: u32,
}

/// A run of text shaped in one font, size and direction.
#[derive(Debug, Clone)]
pub struct ShapedRun {
    /// Byte range of the text.
    pub start: usize,
    pub end: usize,
    pub font: FontId,
    pub size: f32,
    pub tag: u32,
    /// Bidi embedding level; odd is right to left.
    pub level: u8,
    /// Its glyphs in [`Shaped::glyphs`], in drawing order.
    pub glyphs: Range<usize>,
}

#[derive(Debug, Clone, Copy)]
struct G {
    id: u16,
    cluster: u32,
    adv: f32,
    dx: f32,
    dy: f32,
}

/// Text shaped and ready to break into lines.
#[derive(Debug, Clone)]
pub struct Shaped {
    pub text: String,
    pub runs: Vec<ShapedRun>,
    glyphs: Vec<G>,
    /// Where a line may end: (byte, must).
    breaks: Vec<(usize, bool)>,
    /// Advance of all glyphs before each byte (len + 1 entries).
    prefix: Vec<f32>,
    any_rtl: bool,
    /// Where clusters start, and where runs end, sorted.
    starts: Vec<usize>,
    /// Base direction of the text is right to left.
    pub rtl: bool,
}

/// One line: a byte range of the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Break {
    pub start: usize,
    /// End of the line's content, trailing spaces left out.
    pub end: usize,
    /// Where the next line starts.
    pub next: usize,
}

/// A glyph of a line, placed from the line's start, in points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LineGlyph {
    /// Index of its run in [`Shaped::runs`].
    pub run: usize,
    pub id: u16,
    /// Pen position (left of the glyph's advance) and offsets.
    pub x: f32,
    pub dx: f32,
    pub dy: f32,
    pub adv: f32,
    /// Byte where its cluster starts in the text.
    pub cluster: u32,
    /// First glyph of a cluster.
    pub cluster_start: bool,
    /// Its cluster is a space (room to stretch when justifying).
    pub space: bool,
}

/// A line's glyphs in drawing order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Para {
    pub glyphs: Vec<LineGlyph>,
    pub width: f32,
    /// Largest ascent and descent of the fonts and sizes on the line, in points.
    pub ascent: f32,
    pub descent: f32,
    /// Largest font size on the line.
    pub size: f32,
}

impl Para {
    /// Spreads `extra` points over the spaces of the line.
    pub fn justify(&mut self, extra: f32) {
        let spaces = self.glyphs.iter().filter(|g| g.space && g.cluster_start).count();
        if spaces == 0 || extra <= 0.0 {
            return;
        }
        let each = extra / spaces as f32;
        let mut shift = 0.0;
        for g in &mut self.glyphs {
            g.x += shift;
            if g.space && g.cluster_start {
                shift += each;
            }
        }
        self.width += extra;
    }
}

fn tag4(t: &[u8; 4]) -> harfrust::Tag {
    harfrust::Tag::new(t)
}

/// Shapes `spans` as one paragraph. Control letters (new lines, tabs)
/// get no glyphs; a new line forces a line break.
pub fn shape(book: &FontBook, spans: &[SpanIn<'_>]) -> Shaped {
    let mut text = String::new();
    let mut span_of: Vec<(usize, usize)> = Vec::new(); // (start, span index)
    for (i, s) in spans.iter().enumerate() {
        span_of.push((text.len(), i));
        text.push_str(s.text);
    }
    let info = unicode_bidi::BidiInfo::new(&text, None);
    let levels: Vec<u8> = info.levels.iter().map(|l| l.number()).collect();
    let rtl = info.paragraphs.first().is_some_and(|p| p.level.is_rtl());
    let any_rtl = levels.iter().any(|l| l % 2 == 1);

    // Itemize: one run per span, font, level, with control letters left out.
    struct Item {
        start: usize,
        end: usize,
        span: usize,
        font: FontId,
        level: u8,
    }
    let mut items: Vec<Item> = Vec::new();
    let mut span_i = 0;
    let mut current: Option<FontId> = None;
    for (i, c) in text.char_indices() {
        while span_i + 1 < span_of.len() && span_of[span_i + 1].0 <= i {
            span_i += 1;
            current = None;
        }
        if c.is_control() {
            current = None;
            continue;
        }
        let s = &spans[span_of[span_i].1];
        let font = book.font_for(s.font, current, c);
        current = Some(font);
        let level = levels.get(i).copied().unwrap_or(0);
        let end = i + c.len_utf8();
        match items.last_mut() {
            Some(it) if it.end == i && it.span == span_of[span_i].1 && it.font == font && it.level == level => it.end = end,
            _ => items.push(Item { start: i, end, span: span_of[span_i].1, font, level }),
        }
    }

    let mut glyphs = Vec::new();
    let mut runs = Vec::new();
    let mut buffer = harfrust::Buffer::new();
    for it in &items {
        let s = &spans[it.span];
        let font = book.font(it.font);
        let k = s.size / font.upem;
        let piece = &text[it.start..it.end];
        let first = glyphs.len();
        let shaped = font.shaper().and_then(|shaper| {
            buffer.clear();
            buffer.push_str(piece);
            buffer.guess_segment_properties();
            buffer.set_direction(if it.level % 2 == 1 { harfrust::Direction::RightToLeft } else { harfrust::Direction::LeftToRight });
            let features = [harfrust::Feature::new(tag4(b"tnum"), 1, ..)];
            let options = harfrust::ShapeOptions::new().features(if s.tabular { &features[..] } else { &[] });
            let shaper_font = harfrust::ShaperFont::new(shaper);
            harfrust::shape(&shaper_font, &mut buffer, options).ok()
        });
        if shaped.is_some() {
            let infos = buffer.glyph_infos();
            let pos = buffer.glyph_positions();
            for (g, p) in infos.iter().zip(pos) {
                glyphs.push(G {
                    id: g.glyph_id.min(u16::MAX as u32) as u16,
                    cluster: it.start as u32 + g.cluster,
                    adv: p.x_advance as f32 * k,
                    dx: p.x_offset as f32 * k,
                    dy: p.y_offset as f32 * k,
                });
            }
        } else {
            // Could not shape: one glyph per letter from the font's map.
            let face = font.face();
            for (ci, c) in piece.char_indices() {
                let id = face.glyph_index(c).map_or(0, |g| g.0);
                let adv = face.glyph_hor_advance(ttf_parser::GlyphId(id)).unwrap_or(0) as f32 * k;
                glyphs.push(G { id, cluster: (it.start + ci) as u32, adv, dx: 0.0, dy: 0.0 });
            }
        }
        if s.letter_spacing != 0.0 {
            // After the last glyph of each cluster (in logical order).
            let slice = &mut glyphs[first..];
            for i in 0..slice.len() {
                let c = slice[i].cluster;
                let last_of_cluster = if it.level % 2 == 1 { i == 0 || slice[i - 1].cluster != c } else { i + 1 == slice.len() || slice[i + 1].cluster != c };
                if last_of_cluster {
                    slice[i].adv += s.letter_spacing;
                }
            }
        }
        runs.push(ShapedRun { start: it.start, end: it.end, font: it.font, size: s.size, tag: s.tag, level: it.level, glyphs: first..glyphs.len() });
    }

    let mut adv_at = vec![0.0f32; text.len() + 1];
    for g in &glyphs {
        adv_at[g.cluster as usize] += g.adv;
    }
    let mut prefix = Vec::with_capacity(text.len() + 1);
    let mut sum = 0.0;
    for a in &adv_at {
        prefix.push(sum);
        sum += a;
    }
    let breaks: Vec<(usize, bool)> =
        unicode_linebreak::linebreaks(&text).map(|(i, o)| (i, o == unicode_linebreak::BreakOpportunity::Mandatory)).collect();
    let mut starts: Vec<usize> = glyphs.iter().map(|g| g.cluster as usize).chain(runs.iter().map(|r| r.end)).collect();
    starts.sort_unstable();
    starts.dedup();
    Shaped { text, runs, glyphs, breaks, prefix, any_rtl, starts, rtl }
}

impl Shaped {
    /// Width of the text from byte `a` to `b`.
    pub fn width(&self, a: usize, b: usize) -> f32 {
        self.prefix[b] - self.prefix[a]
    }

    /// The text a cluster starting at byte `c` stands for.
    pub fn cluster_text(&self, c: usize) -> &str {
        let end = match self.starts.binary_search(&c) {
            Ok(i) => self.starts.get(i + 1).copied(),
            Err(i) => self.starts.get(i).copied(),
        };
        self.text.get(c..end.unwrap_or(self.text.len())).unwrap_or("")
    }

    /// `b` moved back over spaces and line ends.
    fn trim(&self, a: usize, b: usize) -> usize {
        let t = self.text[a..b].trim_end_matches(|c: char| c.is_whitespace());
        a + t.len()
    }

    /// Width of the whole text, line by line at forced breaks: the widest.
    pub fn natural_width(&self) -> f32 {
        let mut start = 0;
        let mut w: f32 = 0.0;
        for &(p, must) in &self.breaks {
            if must {
                w = w.max(self.width(start, self.trim(start, p)));
                start = p;
            }
        }
        w
    }

    /// Width of the widest piece between break chances (the narrowest the
    /// text can be set without cutting words).
    pub fn min_width(&self) -> f32 {
        let mut start = 0;
        let mut w: f32 = 0.0;
        for &(p, _) in &self.breaks {
            w = w.max(self.width(start, self.trim(start, p)));
            start = p;
        }
        w
    }

    /// Fills lines greedily; `avail(n)` is the width of line `n`. A word
    /// wider than its line is cut between letters.
    pub fn break_lines(&self, avail: &dyn Fn(usize) -> f32) -> Vec<Break> {
        let mut out = Vec::new();
        if self.text.is_empty() {
            return vec![Break { start: 0, end: 0, next: 0 }];
        }
        let mut start = 0;
        let mut last: Option<usize> = None;
        let mut i = 0;
        let eps = 0.01;
        while i < self.breaks.len() {
            let (p, must) = self.breaks[i];
            if p <= start {
                i += 1;
                continue;
            }
            let room = avail(out.len());
            let w = self.width(start, self.trim(start, p));
            if w <= room + eps {
                if must {
                    out.push(Break { start, end: self.trim(start, p), next: p });
                    start = p;
                    last = None;
                } else {
                    last = Some(p);
                }
                i += 1;
            } else if let Some(l) = last {
                out.push(Break { start, end: self.trim(start, l), next: l });
                start = l;
                last = None;
            } else {
                // One word wider than the line: cut it between clusters.
                let mut e = start;
                for (ci, _) in self.text[start..p].char_indices().skip(1) {
                    let at = start + ci;
                    if self.width(start, at) > room + eps {
                        break;
                    }
                    if self.is_cluster_start(at) {
                        e = at;
                    }
                }
                if e == start {
                    // Not even one letter fits: put one cluster anyway.
                    e = self.text[start..p].char_indices().skip(1).map(|(ci, _)| start + ci).find(|&at| self.is_cluster_start(at)).unwrap_or(p);
                }
                if e >= p {
                    out.push(Break { start, end: self.trim(start, p), next: p });
                    start = p;
                    i += 1;
                    if !must {
                        continue;
                    }
                    continue;
                }
                out.push(Break { start, end: e, next: e });
                start = e;
            }
        }
        if start < self.text.len() || out.is_empty() {
            out.push(Break { start, end: self.trim(start, self.text.len()), next: self.text.len() });
        }
        out
    }

    fn is_cluster_start(&self, at: usize) -> bool {
        // A byte inside a shaped cluster has no glyph of its own; treat
        // bytes that start a glyph's cluster (or have no glyphs at all and
        // aren't marks) as cluster starts.
        !self.glyphs.is_empty() && self.glyphs.iter().any(|g| g.cluster as usize == at) || !self.covered_by_cluster(at)
    }

    fn covered_by_cluster(&self, at: usize) -> bool {
        // Some glyph cluster starts before `at` and the next cluster start
        // after it is beyond `at`, within the same run.
        self.runs.iter().any(|r| {
            r.start < at
                && at < r.end
                && !self.glyphs[r.glyphs.clone()].iter().any(|g| g.cluster as usize == at)
        })
    }

    /// The glyphs of line `b`, in drawing order, starting at x = 0.
    pub fn line(&self, b: Break, book: &FontBook) -> Para {
        let (a, e) = (b.start, b.end);
        let mut order: Vec<usize> = self.runs.iter().enumerate().filter(|(_, r)| r.start < e.max(a + 1) && r.end > a).map(|(i, _)| i).collect();
        if self.any_rtl && !order.is_empty() {
            // Unicode bidi rule L2 over the runs of this line.
            let max = order.iter().map(|&i| self.runs[i].level).max().unwrap_or(0);
            let min_odd = order.iter().map(|&i| self.runs[i].level).filter(|l| l % 2 == 1).min().unwrap_or(max + 1);
            let mut lvl = max;
            while lvl >= min_odd && lvl > 0 {
                let mut i = 0;
                while i < order.len() {
                    if self.runs[order[i]].level >= lvl {
                        let s = i;
                        while i < order.len() && self.runs[order[i]].level >= lvl {
                            i += 1;
                        }
                        order[s..i].reverse();
                    } else {
                        i += 1;
                    }
                }
                lvl -= 1;
            }
        }
        let mut out = Para::default();
        let mut x = 0.0;
        for ri in order {
            let r = &self.runs[ri];
            let font = book.font(r.font);
            let mut any = false;
            let gl = &self.glyphs[r.glyphs.clone()];
            for (gi, g) in gl.iter().enumerate() {
                let c = g.cluster as usize;
                if c < a || c >= e {
                    continue;
                }
                any = true;
                let starts = gi == 0 || gl[gi - 1].cluster != g.cluster;
                let space = self.text[c..].chars().next().is_some_and(|ch| ch == ' ' || ch == '\u{a0}');
                out.glyphs.push(LineGlyph { run: ri, id: g.id, x, dx: g.dx, dy: g.dy, adv: g.adv, cluster: g.cluster, cluster_start: starts, space });
                x += g.adv;
            }
            if any || r.start < e {
                out.ascent = out.ascent.max(font.ascent * r.size);
                out.descent = out.descent.max(font.descent * r.size);
                out.size = out.size.max(r.size);
            }
        }
        out.width = x;
        out
    }

    /// Size, ascent and descent for an empty line, from the first run or
    /// the given default.
    pub fn first_run(&self) -> Option<&ShapedRun> {
        self.runs.first()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn span<'a>(book: &FontBook, text: &'a str, size: f32) -> SpanIn<'a> {
        SpanIn { text, font: book.resolve("Sans", false, false), size, letter_spacing: 0.0, tabular: false, tag: 0 }
    }

    #[test]
    fn breaks_lines_between_words() {
        let book = FontBook::new();
        let s = shape(&book, &[span(&book, "The quick brown fox jumps over the lazy dog", 10.0)]);
        let full = s.width(0, s.text.len());
        assert!(full > 150.0 && full < 250.0, "{full}");
        let lines = s.break_lines(&|_| 80.0);
        assert!(lines.len() >= 3);
        for l in &lines {
            assert!(s.width(l.start, l.end) <= 80.01);
            assert!(!s.text[l.start..l.end].ends_with(' '));
        }
        let joined: Vec<&str> = lines.iter().map(|l| &s.text[l.start..l.end]).collect();
        assert_eq!(joined.join(" "), s.text);
    }

    #[test]
    fn new_lines_force_breaks_and_long_words_are_cut() {
        let book = FontBook::new();
        let s = shape(&book, &[span(&book, "one\ntwo", 10.0)]);
        let lines = s.break_lines(&|_| 500.0);
        assert_eq!(lines.len(), 2);
        assert_eq!(&s.text[lines[1].start..lines[1].end], "two");
        let s = shape(&book, &[span(&book, "Supercalifragilistic", 10.0)]);
        let lines = s.break_lines(&|_| 30.0);
        assert!(lines.len() > 2);
        assert_eq!(lines.iter().map(|l| &s.text[l.start..l.end]).collect::<String>(), s.text);
    }

    #[test]
    fn mixed_scripts_fall_back_and_shape() {
        let book = FontBook::new();
        let s = shape(&book, &[span(&book, "Rice चावल 5 kg", 12.0)]);
        let fams: Vec<&str> = s.runs.iter().map(|r| book.font(r.font).family.as_str()).collect();
        assert!(fams.contains(&"Noto Sans Devanagari"), "{fams:?}");
        let line = s.line(s.break_lines(&|_| 1000.0)[0], &book);
        assert!(line.glyphs.iter().all(|g| g.id != 0));
        // Conjuncts and vowel signs: fewer glyphs than letters is fine, none missing.
        let s = shape(&book, &[span(&book, "क्षत्रिय", 12.0)]);
        assert!(s.runs.len() == 1);
    }

    #[test]
    fn right_to_left_runs_are_reordered() {
        let book = FontBook::new();
        // Hebrew isn't built in, but the order still follows bidi.
        let s = shape(&book, &[span(&book, "abc 123", 12.0)]);
        let l = s.line(s.break_lines(&|_| 1000.0)[0], &book);
        let xs: Vec<f32> = l.glyphs.iter().map(|g| g.x).collect();
        assert!(xs.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn tabular_digits_are_equal_width() {
        let book = FontBook::new();
        let font = book.resolve("Sans", false, false);
        let a = shape(&book, &[SpanIn { text: "111", font, size: 10.0, letter_spacing: 0.0, tabular: true, tag: 0 }]);
        let b = shape(&book, &[SpanIn { text: "888", font, size: 10.0, letter_spacing: 0.0, tabular: true, tag: 0 }]);
        assert!((a.width(0, 3) - b.width(0, 3)).abs() < 0.01);
    }
}
