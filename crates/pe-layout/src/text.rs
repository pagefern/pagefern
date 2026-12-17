//! Setting styled text in lines.

use crate::style::{TStyle, transform};
use crate::{Cx, Dash, Glyph, Item, Stroke};
use pe_template::model::TextAlign;
use pe_text::{Break, Shaped, SpanIn};

/// A piece of text in one style.
#[derive(Debug, Clone)]
pub struct SpanT {
    pub text: String,
    pub style: TStyle,
    pub link: Option<String>,
}

/// One set line: its height, the width its content takes and what to
/// draw, from the line's top-left corner.
#[derive(Debug, Clone)]
pub struct LineBox {
    pub h: f32,
    pub w: f32,
    pub items: Vec<Item>,
}

/// How to set a paragraph.
#[derive(Debug, Clone, Copy)]
pub struct Setting {
    pub width: f32,
    pub first_indent: f32,
    pub align: TextAlign,
    /// Keep at most this many lines.
    pub max_lines: Option<usize>,
    /// End the last kept line with … when text is cut.
    pub ellipsis: bool,
}

impl Cx<'_> {
    fn shape_spans(&self, spans: &[SpanT]) -> (Shaped, Vec<SpanT>) {
        let spans: Vec<SpanT> = spans.iter().map(|s| SpanT { text: transform(&s.text, s.style.transform), ..s.clone() }).collect();
        let ins: Vec<SpanIn<'_>> = spans
            .iter()
            .enumerate()
            .map(|(i, s)| SpanIn {
                text: &s.text,
                font: self.book.resolve(&s.style.font, s.style.bold, s.style.italic),
                size: s.style.size,
                letter_spacing: s.style.letter_spacing,
                tabular: s.style.tabular,
                tag: i as u32,
            })
            .collect();
        let shaped = pe_text::shape(self.book, &ins);
        (shaped, spans)
    }

    /// Width of the text on one line (widest forced line).
    pub fn natural_width(&self, spans: &[SpanT]) -> f32 {
        let (s, _) = self.shape_spans(spans);
        s.natural_width()
    }

    /// Sets `spans` in lines. Returns the lines and whether text was cut.
    pub fn set_lines(&self, spans: &[SpanT], st: Setting) -> (Vec<LineBox>, bool) {
        let base = spans.first().map(|s| s.style.clone()).unwrap_or_default();
        let (shaped, spans) = self.shape_spans(spans);
        let indent = st.first_indent;
        let width = st.width.max(1.0);
        let mut breaks = shaped.break_lines(&|n| if n == 0 { width - indent } else { width });
        let mut cut = false;
        if let Some(max) = st.max_lines
            && breaks.len() > max {
                cut = true;
                breaks.truncate(max.max(1));
                if st.ellipsis {
                    let last = *breaks.last().expect("one line");
                    let lw = if breaks.len() == 1 { width - indent } else { width };
                    let line = self.ellipsis_line(&shaped, &spans, last, lw, &base);
                    let n = breaks.len();
                    let mut out: Vec<LineBox> = breaks[..n - 1].iter().enumerate().map(|(i, b)| self.line_box(&shaped, &spans, *b, i, &st, &base, false)).collect();
                    let mut lb = line;
                    let off = if n == 1 { indent } else { 0.0 };
                    let ax = align_x(st.align, shaped.rtl, width - off, lb.w) + off;
                    for it in &mut lb.items {
                        it.translate(ax, 0.0);
                    }
                    out.push(lb);
                    return (out, cut);
                }
            }
        let n = breaks.len();
        let out = breaks
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let last = i + 1 == n || shaped.text[b.end..b.next].contains('\n');
                self.line_box(&shaped, &spans, *b, i, &st, &base, last)
            })
            .collect();
        (out, cut)
    }

    #[allow(clippy::too_many_arguments)]
    fn line_box(&self, shaped: &Shaped, spans: &[SpanT], b: Break, i: usize, st: &Setting, base: &TStyle, last: bool) -> LineBox {
        let mut para = shaped.line(b, self.book);
        let off = if i == 0 { st.first_indent } else { 0.0 };
        let room = st.width - off;
        let ax = if st.align == TextAlign::Justify && !last {
            para.justify(room - para.width);
            0.0
        } else {
            align_x(st.align, shaped.rtl, room, para.width)
        };
        let mut lb = self.draw_line(shaped, spans, &para, base);
        for it in &mut lb.items {
            it.translate(ax + off, 0.0);
        }
        lb
    }

    /// A line cut to fit `width` with … at its end.
    fn ellipsis_line(&self, shaped: &Shaped, spans: &[SpanT], b: Break, width: f32, base: &TStyle) -> LineBox {
        // Spans cut at byte p of the whole text, then "…".
        let cut_at = |p: usize| -> Vec<SpanT> {
            let mut out = Vec::new();
            let mut at = 0;
            for s in spans {
                let (a, e) = (at, at + s.text.len());
                at = e;
                if e <= b.start || a >= p {
                    continue;
                }
                let from = b.start.max(a) - a;
                let to = p.min(e) - a;
                out.push(SpanT { text: s.text[from..to].to_owned(), ..s.clone() });
            }
            if let Some(l) = out.last_mut() {
                l.text = l.text.trim_end().to_owned();
                l.text.push('…');
            } else {
                out.push(SpanT { text: "…".into(), style: base.clone(), link: None });
            }
            out
        };
        let text = &shaped.text;
        // Only ends whose text, as already shaped, is about as wide as the
        // line or less; the rest can't fit and would make each try reshape
        // the whole remaining text.
        let reach = width * 1.1 + base.size;
        let mut ends: Vec<usize> = text[b.start..].char_indices().map(|(i, _)| b.start + i).skip(1).take_while(|&e| shaped.width(b.start, e) <= reach).collect();
        if ends.last().is_none_or(|&e| e < text.len()) && shaped.width(b.start, text.len()) <= reach {
            ends.push(text.len());
        }
        if ends.is_empty() {
            ends.push(text[b.start..].char_indices().nth(1).map_or(text.len(), |(i, _)| b.start + i));
        }
        // Largest end that fits, found by halving.
        let fits = |p: usize| -> Option<LineBox> {
            let sp = cut_at(p);
            let (sh, sp2) = self.shape_spans(&sp);
            let br = sh.break_lines(&|_| f32::MAX);
            let para = sh.line(br[0], self.book);
            (para.width <= width + 0.01).then(|| self.draw_line(&sh, &sp2, &para, base))
        };
        let (mut lo, mut hi) = (0usize, ends.len());
        let mut best = None;
        while lo < hi {
            let mid = (lo + hi) / 2;
            match fits(ends[mid]) {
                Some(l) => {
                    best = Some(l);
                    lo = mid + 1;
                }
                None => hi = mid,
            }
        }
        best.unwrap_or_else(|| fits(b.start).unwrap_or(LineBox { h: base.size * base.line_height, w: 0.0, items: Vec::new() }))
    }

    /// Items for a line's glyphs, from the line's top-left corner.
    fn draw_line(&self, shaped: &Shaped, spans: &[SpanT], para: &pe_text::Para, base: &TStyle) -> LineBox {
        let size = if para.size > 0.0 { para.size } else { base.size };
        let lh_factor = spans.iter().map(|s| s.style.line_height).fold(0.0f32, f32::max).max(if spans.is_empty() { base.line_height } else { 0.0 });
        let h = size * lh_factor;
        let (asc, desc) = if para.size > 0.0 {
            (para.ascent, para.descent)
        } else {
            let f = self.book.font(self.book.resolve(&base.font, base.bold, base.italic));
            (f.ascent * size, f.descent * size)
        };
        let baseline = (h - (asc + desc)) / 2.0 + asc;
        let mut items: Vec<Item> = Vec::new();
        // Text items: consecutive glyphs of one run.
        let mut i = 0;
        let g = &para.glyphs;
        while i < g.len() {
            let run = &shaped.runs[g[i].run];
            let j = (i..g.len()).find(|&k| g[k].run != g[i].run).unwrap_or(g.len());
            let sty = &spans[run.tag as usize].style;
            let glyphs: Vec<Glyph> = g[i..j]
                .iter()
                .map(|lg| Glyph {
                    id: lg.id,
                    x: lg.x + lg.dx,
                    y: baseline - lg.dy,
                    text: lg.cluster_start.then(|| shaped.cluster_text(lg.cluster as usize).into()),
                })
                .collect();
            items.push(Item::Text { font: run.font, size: run.size, color: sty.color, glyphs });
            i = j;
        }
        // Underline, strike and links, per span over its glyphs.
        let mut k = 0;
        while k < g.len() {
            let tag = shaped.runs[g[k].run].tag as usize;
            let j = (k..g.len()).find(|&m| shaped.runs[g[m].run].tag as usize != tag).unwrap_or(g.len());
            let s = &spans[tag];
            let x1 = g[k].x;
            let x2 = g[j - 1].x + g[j - 1].adv;
            let sz = s.style.size;
            if s.style.underline {
                let y = baseline + sz * 0.12;
                items.push(Item::Line { x1, y1: y, x2, y2: y, stroke: Stroke { width: sz * 0.06, color: s.style.color, dash: Dash::Solid } });
            }
            if s.style.strike {
                let y = baseline - sz * 0.28;
                items.push(Item::Line { x1, y1: y, x2, y2: y, stroke: Stroke { width: sz * 0.06, color: s.style.color, dash: Dash::Solid } });
            }
            if let Some(uri) = &s.link {
                items.push(Item::Link { x: x1, y: 0.0, w: x2 - x1, h, uri: uri.clone() });
            }
            k = j;
        }
        LineBox { h, w: para.width, items }
    }
}

/// Where a line of width `w` starts in `room`.
pub fn align_x(a: TextAlign, rtl: bool, room: f32, w: f32) -> f32 {
    let right = match a {
        TextAlign::Start | TextAlign::Justify => rtl,
        TextAlign::End => !rtl,
        TextAlign::Left => false,
        TextAlign::Right => true,
        TextAlign::Center => return ((room - w) / 2.0).max(0.0),
    };
    if right { (room - w).max(0.0) } else { 0.0 }
}

/// Spans from text with `**bold**`, `*italic*` and `[text](url)`.
pub fn inline_markup(text: &str, style: &TStyle, link: Option<&str>) -> Vec<SpanT> {
    let mut out: Vec<SpanT> = Vec::new();
    let mut bold = false;
    let mut italic = false;
    let mut buf = String::new();
    let push = |out: &mut Vec<SpanT>, buf: &mut String, bold: bool, italic: bool, link: Option<&str>| {
        if !buf.is_empty() {
            let mut s = style.clone();
            s.bold |= bold;
            s.italic |= italic;
            out.push(SpanT { text: std::mem::take(buf), style: s, link: link.map(str::to_owned) });
        }
    };
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut i = 0;
    while i < chars.len() {
        let (at, c) = chars[i];
        if c == '\\' && i + 1 < chars.len() {
            buf.push(chars[i + 1].1);
            i += 2;
            continue;
        }
        if c == '*' && text[at..].starts_with("**") {
            push(&mut out, &mut buf, bold, italic, link);
            bold = !bold;
            i += 2;
            continue;
        }
        if c == '*' {
            push(&mut out, &mut buf, bold, italic, link);
            italic = !italic;
            i += 1;
            continue;
        }
        if c == '[' {
            // [label](url)
            if let Some(close) = text[at..].find("](") {
                let label = &text[at + 1..at + close];
                let rest = &text[at + close + 2..];
                if let Some(end) = rest.find(')') {
                    let url = &rest[..end];
                    if !label.contains('[') && (url.starts_with("http://") || url.starts_with("https://") || url.starts_with("mailto:")) {
                        push(&mut out, &mut buf, bold, italic, link);
                        let mut s = style.clone();
                        s.bold |= bold;
                        s.italic |= italic;
                        out.push(SpanT { text: label.to_owned(), style: s, link: Some(url.to_owned()) });
                        let next = at + close + 2 + end + 1;
                        i = chars.iter().position(|&(p, _)| p >= next).unwrap_or(chars.len());
                        continue;
                    }
                }
            }
        }
        buf.push(c);
        i += 1;
    }
    push(&mut out, &mut buf, bold, italic, link);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markup_makes_spans() {
        let st = TStyle::default();
        let s = inline_markup("a **b** *c* [d](https://x.y) e\\*", &st, None);
        let texts: Vec<&str> = s.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["a ", "b", " ", "c", " ", "d", " e*"]);
        assert!(s[1].style.bold && s[3].style.italic);
        assert_eq!(s[5].link.as_deref(), Some("https://x.y"));
    }
}
