//! Blocks into a flow of atoms.

use crate::style::TStyle;
use crate::text::{LineBox, Setting, SpanT, inline_markup};
use crate::{Cx, Dash, Item, R, Rgba, Stroke};
use pe_template::model::{Block, Edges, Fit, HAlign, ImageMissing, Kind, Length, Loop, Marker, Separator, TextAlign, TextOverflow};
use pe_template::{Scope, Value};
use rust_decimal::Decimal;
use std::sync::Arc;

/// A frame drawn around the atoms between an Open and its Close, on every
/// page they reach.
#[derive(Debug, Clone, PartialEq)]
pub struct Deco {
    pub x: f32,
    pub w: f32,
    pub fill: Option<Rgba>,
    pub stroke: Option<Stroke>,
    pub radius: f32,
    pub sides: [bool; 4],
}

impl Deco {
    pub fn items(&self, y: f32, h: f32) -> Vec<Item> {
        if h <= 0.0 {
            return Vec::new();
        }
        vec![Item::Rect { x: self.x, y, w: self.w, h, fill: self.fill, stroke: self.stroke, radius: self.radius, sides: self.sides }]
    }
}

/// A piece of the flow.
#[derive(Debug, Clone)]
pub enum Atom {
    /// Something drawn, unbreakable. Items are placed from the atom's top
    /// (x is already final). `keep_next`: no page break after it.
    Box { h: f32, items: Vec<Item>, keep_next: bool, acc: Vec<(usize, Decimal)> },
    /// Room between blocks; dropped at the top of a page.
    Gap(f32),
    /// A forced page break.
    Break,
    /// Start a new page unless this much room is left.
    Needs(f32),
    Open { deco: Option<Deco>, keep: bool, anchor: bool },
    Close,
    TableStart(usize),
    TableEnd,
    /// A bookmark where the next atom lands.
    Mark { title: String, level: usize },
}

impl Atom {
    pub fn boxed(h: f32, items: Vec<Item>) -> Atom {
        Atom::Box { h, items, keep_next: false, acc: Vec::new() }
    }
}

/// Sets keep_next on the last box.
pub fn keep_last(atoms: &mut [Atom]) {
    for a in atoms.iter_mut().rev() {
        if let Atom::Box { keep_next, .. } = a {
            *keep_next = true;
            return;
        }
    }
}

/// Stacks atoms with no page breaks: height and items from the top.
pub fn stack(atoms: Vec<Atom>) -> (f32, Vec<Item>) {
    let mut y: f32 = 0.0;
    let mut under = Vec::new();
    let mut items = Vec::new();
    let mut open: Vec<(Option<Deco>, f32)> = Vec::new();
    for a in atoms {
        match a {
            Atom::Box { h, items: its, .. } => {
                for mut i in its {
                    i.translate(0.0, y);
                    items.push(i);
                }
                y += h;
            }
            Atom::Gap(g) => y += g,
            Atom::Open { deco, .. } => open.push((deco, y)),
            Atom::Close => {
                if let Some((Some(d), y0)) = open.pop() {
                    under.extend(d.items(y0, y - y0));
                }
            }
            _ => {}
        }
    }
    under.extend(items);
    (y, under)
}

pub fn edges(e: &Edges, of: f32) -> [f32; 4] {
    [e[0].pt_or_zero(of), e[1].pt_or_zero(of), e[2].pt_or_zero(of), e[3].pt_or_zero(of)]
}

pub fn at(path: &str, k: &str) -> String {
    if path.is_empty() { k.to_owned() } else { format!("{path}.{k}") }
}

/// Shares `w` among lengths: points and percentages first, then fr
/// (auto counts as 1fr) by share.
pub fn share(lengths: &[Length], w: f32, gap: f32, auto: &dyn Fn(usize) -> Option<f32>) -> Vec<f32> {
    let n = lengths.len();
    let avail = (w - gap * n.saturating_sub(1) as f32).max(0.0);
    let mut out = vec![0.0f32; n];
    let mut used = 0.0;
    let mut frs = 0.0;
    for (i, l) in lengths.iter().enumerate() {
        match l {
            Length::Pt(_) | Length::Pct(_) => {
                out[i] = l.pt(avail).unwrap_or(0.0);
                used += out[i];
            }
            Length::Auto => match auto(i) {
                Some(a) => {
                    out[i] = a;
                    used += a;
                }
                None => frs += 1.0,
            },
            Length::Fr(f) => frs += f,
        }
    }
    let left = (avail - used).max(0.0);
    for (i, l) in lengths.iter().enumerate() {
        let f = match l {
            Length::Fr(f) => *f,
            Length::Auto if auto(i).is_none() => 1.0,
            _ => continue,
        };
        out[i] = if frs > 0.0 { left * f / frs } else { 0.0 };
    }
    out
}

impl<'t> Cx<'t> {
    /// The scopes of a loop's items, filtered and sorted.
    pub fn loop_scopes(&mut self, l: &Loop, scope: &Scope, path: &str) -> R<Vec<Scope>> {
        let items = self.data.items(&l.each, scope).map_err(|e| Cx::eval_err(&at(path, "each"), e))?;
        let name = l.name.as_deref();
        let mut kept: Vec<Value> = Vec::new();
        for (i, it) in items.iter().enumerate() {
            if let Some(f) = &l.filter {
                let s = scope.item(name, it.clone(), i, items.len());
                if !self.test(f, &s, &at(path, "where"))? {
                    continue;
                }
            }
            kept.push(it.clone());
        }
        if let Some(sb) = &l.sort_by {
            let mut keyed: Vec<(Value, Value)> = Vec::new();
            for (i, it) in kept.into_iter().enumerate() {
                let s = scope.item(name, it.clone(), i, 0);
                let k = self.data.eval(sb, &s).map_err(|e| Cx::eval_err(&at(path, "sort_by"), e))?;
                keyed.push((k, it));
            }
            keyed.sort_by(|a, b| pe_template::value::compare(&a.0, &b.0));
            kept = keyed.into_iter().map(|(_, v)| v).collect();
        }
        let n = kept.len();
        Ok(kept.into_iter().enumerate().map(|(i, v)| scope.item(name, v, i, n)).collect())
    }

    pub fn flow_blocks(&mut self, blocks: &'t [Block], x: f32, w: f32, st: &TStyle, scope: &Scope, gap: f32) -> R<Vec<Atom>> {
        let mut out = Vec::new();
        for b in blocks {
            let a = self.flow_block(b, x, w, st, scope)?;
            if a.is_empty() {
                continue;
            }
            if gap > 0.0 && !out.is_empty() {
                out.push(Atom::Gap(gap));
            }
            out.extend(a);
        }
        Ok(out)
    }

    /// Blocks laid out as one unbreakable piece: height and items.
    pub fn boxed(&mut self, blocks: &'t [Block], x: f32, w: f32, st: &TStyle, scope: &Scope) -> R<(f32, Vec<Item>)> {
        Ok(stack(self.flow_blocks(blocks, x, w, st, scope, 0.0)?))
    }

    pub fn flow_block(&mut self, b: &'t Block, x: f32, w: f32, parent: &TStyle, scope: &Scope) -> R<Vec<Atom>> {
        let c = &b.common;
        let path = b.path.as_str();
        let stretch = self.stretch.take();
        if let Some(when) = &c.when
            && !self.test(when, scope, &at(path, "when"))? {
                return Ok(Vec::new());
            }
        let st = self.style(parent, &c.style, scope, &at(path, "style"))?;
        let m = edges(&c.margin, w);
        let mut bx = x + m[3];
        let mut bw = (w - m[1] - m[3]).max(0.0);
        if let Some(cw) = c.width.pt(bw) {
            let cw = cw.min(bw);
            bx += match c.align {
                HAlign::Left => 0.0,
                HAlign::Center => (bw - cw) / 2.0,
                HAlign::Right => bw - cw,
            };
            bw = cw;
        }
        let p = edges(&c.padding, bw);
        let ix = bx + p[3];
        let iw = (bw - p[1] - p[3]).max(0.0);
        let height = c.height.pt(0.0);
        let self_sized = matches!(b.kind, Kind::Image(_) | Kind::Qr { .. } | Kind::Barcode { .. } | Kind::Signature { .. } | Kind::Spacer | Kind::Rule { .. } | Kind::Text { .. });
        let inner_h = height.map(|h| (h - p[0] - p[2]).max(0.0));
        let mut inner = self.content(b, ix, iw, &st, scope, if self_sized { inner_h } else { None })?;
        if inner.is_empty() && !matches!(b.kind, Kind::PageBreak) && height.is_none() && c.min_height.is_none() {
            return Ok(Vec::new());
        }
        if matches!(b.kind, Kind::PageBreak) {
            return Ok(vec![Atom::Break]);
        }
        // Fixed, smallest and largest heights.
        let fixed = if self_sized { None } else { inner_h };
        let max = c.max_height.and_then(|l| l.pt(0.0)).map(|h| (h - p[0] - p[2]).max(0.0));
        let mut min = c.min_height.and_then(|l| l.pt(0.0)).map(|h| (h - p[0] - p[2]).max(0.0));
        if let Some(sh) = stretch
            && fixed.is_none() {
                let want = (sh - m[0] - m[2] - p[0] - p[2]).max(0.0);
                min = Some(min.map_or(want, |v| v.max(want)));
            }
        if fixed.is_some() || max.is_some() {
            let (h, items) = stack(std::mem::take(&mut inner));
            let limit = fixed.or(max).unwrap_or(h);
            let newh = if fixed.is_some() { limit } else { h.min(limit) };
            let items = if h > limit + 0.01 {
                self.warn(path, "the content is taller than the block's height; the rest is cut off");
                vec![Item::Group { items, rotate: 0.0, center: (0.0, 0.0), opacity: 1.0, clip: Some([bx, 0.0, bw, newh]) }]
            } else {
                items
            };
            inner = vec![Atom::boxed(newh, items)];
        }
        if let Some(min) = min {
            let h: f32 = inner.iter().map(|a| match a {
                Atom::Box { h, .. } => *h,
                Atom::Gap(g) => *g,
                _ => 0.0,
            }).sum();
            if h < min {
                keep_last(&mut inner);
                inner.push(Atom::boxed(min - h, Vec::new()));
            }
        }
        // Frame and padding.
        let fill = match &c.background {
            Some(bg) => self.color(bg, scope, &at(path, "background"))?,
            None => None,
        };
        let (stroke, radius, sides) = match &c.border {
            Some(br) => (self.stroke(&br.line, scope, &at(path, "border"))?, br.radius, br.sides),
            None => (None, 0.0, [true; 4]),
        };
        let deco = (fill.is_some() || stroke.is_some()).then_some(Deco { x: bx, w: bw, fill, stroke, radius, sides });
        let mut out = Vec::new();
        if let Some(n) = c.needs.and_then(|l| l.pt(0.0)) {
            out.push(Atom::Needs(n));
        }
        if c.break_before {
            out.push(Atom::Break);
        }
        if m[0] > 0.0 {
            out.push(Atom::Gap(m[0]));
        }
        if let Some(bm) = &c.bookmark {
            let title = self.text(bm, scope, &at(path, "bookmark"))?;
            if !title.trim().is_empty() {
                out.push(Atom::Mark { title, level: 0 });
            }
        }
        let framed = deco.is_some() || c.keep_together || c.anchor_bottom;
        if framed {
            out.push(Atom::Open { deco, keep: c.keep_together, anchor: c.anchor_bottom });
        }
        if p[0] > 0.0 {
            out.push(Atom::Box { h: p[0], items: Vec::new(), keep_next: true, acc: Vec::new() });
        }
        if p[2] > 0.0 {
            keep_last(&mut inner);
        }
        out.extend(inner);
        if p[2] > 0.0 {
            out.push(Atom::boxed(p[2], Vec::new()));
        }
        if framed {
            out.push(Atom::Close);
        }
        if self.trace {
            let path: Arc<str> = Arc::from(path);
            for a in &mut out {
                if let Atom::Box { h, items, .. } = a {
                    items.push(Item::Outline { path: path.clone(), x: bx, y: 0.0, w: bw, h: *h });
                }
            }
        }
        if c.keep_with_next {
            keep_last(&mut out);
        }
        if m[2] > 0.0 {
            out.push(Atom::Gap(m[2]));
        }
        if c.break_after {
            out.push(Atom::Break);
        }
        Ok(out)
    }

    /// The block's own content, inside its padding.
    fn content(&mut self, b: &'t Block, x: f32, w: f32, st: &TStyle, scope: &Scope, h: Option<f32>) -> R<Vec<Atom>> {
        let path = b.path.as_str();
        let c = &b.common;
        match &b.kind {
            Kind::Text { text, overflow, min_size, max_lines } => {
                let s = self.text(text, scope, &at(path, "text"))?;
                let link = match &c.link {
                    Some(l) => Some(self.text(l, scope, &at(path, "link"))?).filter(|l| !l.is_empty()),
                    None => None,
                };
                let lines = self.text_lines(&s, link, st, w, *overflow, *min_size, *max_lines, h, path)?;
                let n = lines.len();
                let mut out: Vec<Atom> = lines
                    .into_iter()
                    .enumerate()
                    .map(|(i, mut l)| {
                        for it in &mut l.items {
                            it.translate(x, 0.0);
                        }
                        Atom::Box { h: l.h, items: l.items, keep_next: i + 1 < n, acc: Vec::new() }
                    })
                    .collect();
                if let Some(h) = h {
                    let (sh, items) = stack(std::mem::take(&mut out));
                    let dy = 0.0f32.max(0.0) * sh;
                    let mut items = items;
                    for it in &mut items {
                        it.translate(0.0, dy);
                    }
                    out = vec![Atom::boxed(h, items)];
                }
                Ok(out)
            }
            Kind::Paragraph { spans, markup, first_line_indent, widows, orphans, .. } => {
                let mut sp: Vec<SpanT> = Vec::new();
                for (i, s) in spans.iter().enumerate() {
                    let sp_path = format!("{path}.spans[{i}]");
                    if let Some(wh) = &s.when
                        && !self.test(wh, scope, &at(&sp_path, "when"))? {
                            continue;
                        }
                    let style = self.style(st, &s.style, scope, &at(&sp_path, "style"))?;
                    let text = self.text(&s.text, scope, &at(&sp_path, "text"))?;
                    let link = match &s.link {
                        Some(l) => Some(self.text(l, scope, &at(&sp_path, "link"))?).filter(|l| !l.is_empty()),
                        None => None,
                    };
                    if *markup {
                        sp.extend(inline_markup(&text, &style, link.as_deref()));
                    } else {
                        sp.push(SpanT { text, style, link });
                    }
                }
                if sp.iter().all(|s| s.text.is_empty()) {
                    return Ok(Vec::new());
                }
                let setting = Setting { width: w, first_indent: first_line_indent.pt_or_zero(w), align: st.align, max_lines: None, ellipsis: false };
                let (lines, _) = self.set_lines(&sp, setting);
                Ok(lines_to_atoms(lines, x, *orphans, *widows))
            }
            Kind::List(l) => self.flow_list(l, x, w, st, scope, path),
            Kind::Table(t) => self.flow_table(b, t, x, w, st, scope),
            Kind::Image(img) => self.flow_image(b, img, x, w, h, scope),
            Kind::Repeat(r) => self.flow_repeat(b, r, x, w, st, scope),
            Kind::If { test, then, otherwise } => {
                if self.test(test, scope, &at(path, "test"))? {
                    self.flow_blocks(then, x, w, st, scope, 0.0)
                } else {
                    self.flow_blocks(otherwise, x, w, st, scope, 0.0)
                }
            }
            Kind::Switch { value, cases, default } => {
                let v = self.data.eval(value, scope).map_err(|e| Cx::eval_err(&at(path, "value"), e))?.display("");
                let blocks = cases.iter().find(|(k, _)| *k == v).map(|(_, b)| b).unwrap_or(default);
                self.flow_blocks(blocks, x, w, st, scope, 0.0)
            }
            Kind::Row(r) => {
                let (h, items) = self.row_box(r, x, w, st, scope, path)?;
                Ok(vec![Atom::boxed(h, items)])
            }
            Kind::Group { blocks, gap } => {
                let g = gap.pt_or_zero(w);
                self.flow_blocks(blocks, x, w, st, scope, g)
            }
            Kind::Grid { columns, gap, row_gap, blocks } => self.flow_grid(blocks, *columns, gap, row_gap, x, w, st, scope),
            Kind::Summary(s) => self.flow_summary(s, x, w, st, scope, path),
            Kind::Rule { line } => {
                let Some(stroke) = self.stroke(line, scope, &at(path, "line"))? else { return Ok(vec![Atom::boxed(line.width, Vec::new())]) };
                let y = stroke.width / 2.0;
                Ok(vec![Atom::boxed(stroke.width, vec![Item::Line { x1: x, y1: y, x2: x + w, y2: y, stroke }])])
            }
            Kind::Spacer => Ok(vec![Atom::boxed(h.unwrap_or(0.0), Vec::new())]),
            Kind::PageBreak => Ok(vec![Atom::Break]),
            Kind::Qr { value, error_correction, quiet_zone, color } => {
                let v = self.text(value, scope, &at(path, "value"))?;
                if v.is_empty() {
                    return Ok(Vec::new());
                }
                let color = match color {
                    Some(c) => self.color(c, scope, &at(path, "color"))?.unwrap_or(crate::style::BLACK),
                    None => crate::style::BLACK,
                };
                let size = h.or_else(|| c.width.pt(w)).unwrap_or(72.0).min(w);
                let ox = x + match c.align {
                    HAlign::Left => 0.0,
                    HAlign::Center => (w - size) / 2.0,
                    HAlign::Right => w - size,
                };
                let items = qr_items(&v, *error_correction, *quiet_zone, color, ox, size).map_err(|m| pe_template::model::Diag::new("E-DATA", at(path, "value"), m))?;
                Ok(vec![Atom::boxed(h.unwrap_or(size), items)])
            }
            Kind::Signature { name, reason, location } => {
                let name = self.text(name, scope, &at(path, "name"))?;
                let name = if name.trim().is_empty() { "Signature".to_owned() } else { name };
                let opt = |t: &Option<pe_template::Tpl>, key: &str| -> Result<Option<String>, pe_template::model::Diag> {
                    Ok(match t {
                        Some(t) => Some(self.text(t, scope, &at(path, key))?).filter(|s| !s.trim().is_empty()),
                        None => None,
                    })
                };
                let reason = opt(reason, "reason")?;
                let location = opt(location, "location")?;
                let bw = c.width.pt(w).unwrap_or(w.min(170.0)).min(w);
                let bh = h.unwrap_or(50.0);
                let ox = x + match c.align {
                    HAlign::Left => 0.0,
                    HAlign::Center => (w - bw) / 2.0,
                    HAlign::Right => w - bw,
                };
                Ok(vec![Atom::boxed(bh, vec![Item::Signature { x: ox, y: 0.0, w: bw, h: bh, name, reason, location }])])
            }
            Kind::Barcode { value, symbology, show_text } => {
                let v = self.text(value, scope, &at(path, "value"))?;
                if v.is_empty() {
                    return Ok(Vec::new());
                }
                let bars = crate::barcode::encode(*symbology, &v).map_err(|m| pe_template::model::Diag::new("E-DATA", at(path, "value"), format!("can't be made into a barcode: it {m}")))?;
                let total = bars.quiet.0 + bars.modules() + bars.quiet.1;
                // A module is about 1 pt (0.35 mm) unless the block sets a width.
                let bw = c.width.pt(w).unwrap_or(total).min(w);
                let m = bw / total;
                let ox = x + match c.align {
                    HAlign::Left => 0.0,
                    HAlign::Center => (w - bw) / 2.0,
                    HAlign::Right => w - bw,
                };
                let gap = st.size * 0.2;
                let text_h = if *show_text { st.size * st.line_height + gap } else { 0.0 };
                let bar_h = h.map(|h| (h - text_h).max(m * 10.0)).unwrap_or(36.0);
                let mut items = Vec::new();
                let mut bx = ox + bars.quiet.0 * m;
                for (k, bw) in bars.widths.iter().enumerate() {
                    if k % 2 == 0 {
                        items.push(Item::Rect { x: bx, y: 0.0, w: bw * m, h: bar_h, fill: Some(st.color), stroke: None, radius: 0.0, sides: [true; 4] });
                    }
                    bx += bw * m;
                }
                if *show_text {
                    let (lines, _) = self.set_lines(&[SpanT { text: bars.text.clone(), style: st.clone(), link: None }], Setting { width: bw, first_indent: 0.0, align: TextAlign::Center, max_lines: Some(1), ellipsis: true });
                    for l in lines {
                        for mut it in l.items {
                            it.translate(ox, bar_h + gap);
                            items.push(it);
                        }
                    }
                }
                Ok(vec![Atom::boxed(h.unwrap_or(bar_h + text_h), items)])
            }
        }
    }

    /// Lines of a text block, with its overflow rule.
    #[allow(clippy::too_many_arguments)]
    pub fn text_lines(
        &mut self,
        s: &str,
        link: Option<String>,
        st: &TStyle,
        w: f32,
        overflow: TextOverflow,
        min_size: Option<f32>,
        max_lines: Option<usize>,
        h: Option<f32>,
        path: &str,
    ) -> R<Vec<LineBox>> {
        let spans = |size: f32| vec![SpanT { text: s.to_owned(), style: TStyle { size, ..st.clone() }, link: link.clone() }];
        let by_height = |size: f32| h.map(|h| ((h / (size * st.line_height)).floor() as usize).max(1));
        let limit = |size: f32| -> Option<usize> {
            let l = match overflow {
                TextOverflow::Wrap => max_lines,
                _ => Some(max_lines.unwrap_or(1)),
            };
            match (l, by_height(size)) {
                (Some(a), Some(b)) => Some(a.min(b)),
                (a, b) => a.or(b),
            }
        };
        let set = |cx: &Cx, size: f32, ellipsis: bool| cx.set_lines(&spans(size), Setting { width: w, first_indent: 0.0, align: st.align, max_lines: limit(size), ellipsis });
        Ok(match overflow {
            TextOverflow::Wrap | TextOverflow::Clip => set(self, st.size, false).0,
            TextOverflow::Ellipsis => set(self, st.size, true).0,
            TextOverflow::Shrink => {
                let min = min_size.unwrap_or(st.size * 0.5).min(st.size);
                let mut size = st.size;
                loop {
                    let (lines, cut) = set(self, size, false);
                    let too_wide = lines.iter().any(|l| l.w > w + 0.01);
                    if !cut && !too_wide {
                        break lines;
                    }
                    if size <= min {
                        break set(self, min, true).0;
                    }
                    size = (size - 0.25).max(min);
                }
            }
            TextOverflow::Error => {
                let (lines, cut) = set(self, st.size, false);
                if cut || lines.iter().any(|l| l.w > w + 0.01) {
                    return Err(pe_template::model::Diag::new("E-DATA", path, format!("the text '{}' does not fit in its box", short(s))));
                }
                lines
            }
        })
    }

    fn flow_list(&mut self, l: &'t pe_template::model::List, x: f32, w: f32, st: &TStyle, scope: &Scope, path: &str) -> R<Vec<Atom>> {
        let scopes: Vec<(Scope, Option<&'t pe_template::Tpl>)> = match &l.each {
            Some(lp) => self.loop_scopes(lp, scope, path)?.into_iter().map(|s| (s, l.text.as_ref())).collect(),
            None => l.items.iter().map(|t| (scope.clone(), Some(t))).collect(),
        };
        if scopes.is_empty() {
            return self.flow_blocks(&l.empty, x, w, st, scope, 0.0);
        }
        let indent = match l.indent {
            Length::Auto => st.size * 1.6,
            other => other.pt_or_zero(w),
        };
        let gap = match l.gap {
            Length::Auto => st.size * 0.25,
            other => other.pt_or_zero(w),
        };
        let mut out = Vec::new();
        for (i, (s, text)) in scopes.iter().enumerate() {
            let mut atoms = if !l.blocks.is_empty() {
                self.flow_blocks(&l.blocks, x + indent, w - indent, st, s, 0.0)?
            } else if let Some(t) = text {
                let txt = self.text(t, s, &at(path, if l.each.is_some() { "text" } else { "items" }))?;
                let (lines, _) = self.set_lines(&[SpanT { text: txt, style: st.clone(), link: None }], Setting { width: w - indent, first_indent: 0.0, align: st.align, max_lines: None, ellipsis: false });
                lines_to_atoms(lines, x + indent, 2, 2)
            } else {
                Vec::new()
            };
            let n = l.start + i as i64;
            let marker = match &l.marker {
                Marker::Bullet => Some("•".to_owned()),
                Marker::Dash => Some("–".to_owned()),
                Marker::Number => Some(format!("{n}.")),
                Marker::Letter => Some(format!("{}.", letters(n))),
                Marker::Roman => Some(format!("{}.", roman(n))),
                Marker::Check | Marker::None => None,
                Marker::Custom(t) => Some(self.text(t, s, &at(path, "marker"))?),
            };
            let line_h = st.size * st.line_height;
            let mut mitems: Vec<Item> = Vec::new();
            if let Some(m) = marker {
                let (lines, _) = self.set_lines(&[SpanT { text: m, style: st.clone(), link: None }], Setting { width: (indent - st.size * 0.4).max(1.0), first_indent: 0.0, align: TextAlign::Right, max_lines: Some(1), ellipsis: false });
                if let Some(mut lb) = lines.into_iter().next() {
                    for it in &mut lb.items {
                        it.translate(x, 0.0);
                    }
                    mitems = lb.items;
                }
            } else if l.marker == Marker::Check {
                let s2 = st.size * 0.7;
                mitems.push(Item::Rect {
                    x: x + indent - st.size * 0.4 - s2,
                    y: (line_h - s2) / 2.0,
                    w: s2,
                    h: s2,
                    fill: None,
                    stroke: Some(Stroke { width: 0.6, color: st.color, dash: Dash::Solid }),
                    radius: 1.0,
                    sides: [true; 4],
                });
            }
            match atoms.iter_mut().find(|a| matches!(a, Atom::Box { .. })) {
                Some(Atom::Box { items, .. }) => items.extend(mitems),
                _ => atoms.insert(0, Atom::boxed(line_h, mitems)),
            }
            if i > 0 && gap > 0.0 {
                out.push(Atom::Gap(gap));
            }
            out.extend(atoms);
        }
        Ok(out)
    }

    fn flow_repeat(&mut self, b: &'t Block, r: &'t pe_template::model::Repeat, x: f32, w: f32, st: &TStyle, scope: &Scope) -> R<Vec<Atom>> {
        let path = b.path.as_str();
        let scopes = self.loop_scopes(&r.each, scope, path)?;
        if scopes.is_empty() {
            return self.flow_blocks(&r.empty, x, w, st, scope, 0.0);
        }
        let gap = r.gap.pt_or_zero(w);
        let accs = self.accs_over(b);
        let mut out = Vec::new();
        if r.columns <= 1 {
            for (i, s) in scopes.iter().enumerate() {
                if i > 0 {
                    if r.page_between {
                        out.push(Atom::Break);
                    } else {
                        match r.separator {
                            Separator::Rule => {
                                if gap > 0.0 {
                                    out.push(Atom::Gap(gap / 2.0));
                                }
                                out.push(Atom::boxed(0.5, vec![Item::Line { x1: x, y1: 0.25, x2: x + w, y2: 0.25, stroke: Stroke { width: 0.5, color: [0xd0, 0xd7, 0xde, 255], dash: Dash::Solid } }]));
                                if gap > 0.0 {
                                    out.push(Atom::Gap(gap / 2.0));
                                }
                            }
                            Separator::Space => out.push(Atom::Gap(gap.max(st.size))),
                            Separator::None => {
                                if gap > 0.0 {
                                    out.push(Atom::Gap(gap));
                                }
                            }
                        }
                    }
                }
                let mut atoms = self.flow_blocks(&r.blocks, x, w, st, s, 0.0)?;
                let acc = self.acc_values(&accs, s)?;
                attach_acc(&mut atoms, acc);
                if r.item_keep_together {
                    out.push(Atom::Open { deco: None, keep: true, anchor: false });
                    out.extend(atoms);
                    out.push(Atom::Close);
                } else {
                    out.extend(atoms);
                }
            }
            return Ok(out);
        }
        let cols = r.columns;
        let cw = (w - gap * (cols - 1) as f32) / cols as f32;
        for (ri, chunk) in scopes.chunks(cols).enumerate() {
            if ri > 0 && gap > 0.0 {
                out.push(Atom::Gap(gap));
            }
            let mut items = Vec::new();
            let mut h: f32 = 0.0;
            let mut acc = Vec::new();
            for (ci, s) in chunk.iter().enumerate() {
                let (ih, its) = self.boxed(&r.blocks, x + ci as f32 * (cw + gap), cw, st, s)?;
                h = h.max(ih);
                items.extend(its);
                acc.extend(self.acc_values(&accs, s)?);
            }
            out.push(Atom::Box { h, items, keep_next: false, acc });
        }
        Ok(out)
    }

    /// Accumulators that sum the rows of block `b`.
    pub fn accs_over(&self, b: &Block) -> Vec<usize> {
        let Some(id) = &b.common.id else { return Vec::new() };
        self.t.accumulators.iter().enumerate().filter(|(_, a)| &a.over == id).map(|(i, _)| i).collect()
    }

    pub fn acc_values(&mut self, accs: &[usize], s: &Scope) -> R<Vec<(usize, Decimal)>> {
        let mut out = Vec::new();
        for &i in accs {
            let a = &self.t.accumulators[i];
            let v = if a.op == pe_template::model::AccOp::Count {
                Decimal::ONE
            } else {
                let v = self.data.eval(&a.value, s).map_err(|e| Cx::eval_err(&format!("accumulators.{}", a.name), e))?;
                match v.as_num() {
                    Some(n) => n,
                    None if v.is_null() => continue,
                    None => return Err(pe_template::model::Diag::new("E-DATA", format!("accumulators.{}", a.name), format!("should be a number, but is {}", v.kind()))),
                }
            };
            out.push((i, v));
        }
        Ok(out)
    }

    /// A grid: each line of cells is one box, so a page can end between
    /// lines but not inside one.
    #[allow(clippy::too_many_arguments)]
    fn flow_grid(&mut self, blocks: &'t [Block], columns: usize, gap: &Length, row_gap: &Length, x: f32, w: f32, st: &TStyle, scope: &Scope) -> R<Vec<Atom>> {
        let n = columns.max(1);
        let g = gap.pt_or_zero(w);
        let rg = row_gap.pt_or_zero(w);
        let cw = ((w - g * (n - 1) as f32) / n as f32).max(0.0);
        let mut out = Vec::new();
        for line in blocks.chunks(n) {
            // Lay the line out once to find its tallest cell, then again with
            // every cell stretched to that height, so backgrounds and borders
            // line up.
            let tables = self.tables.len();
            let mut cells = Vec::with_capacity(line.len());
            for (i, b) in line.iter().enumerate() {
                cells.push(self.boxed(std::slice::from_ref(b), x + i as f32 * (cw + g), cw, st, scope)?);
            }
            let h = cells.iter().fold(0.0f32, |m, c| m.max(c.0));
            if cells.iter().any(|c| c.0 > 0.0 && c.0 < h - 0.01) {
                self.tables.truncate(tables);
                cells.clear();
                for (i, b) in line.iter().enumerate() {
                    self.stretch = Some(h);
                    cells.push(self.boxed(std::slice::from_ref(b), x + i as f32 * (cw + g), cw, st, scope)?);
                    self.stretch = None;
                }
            }
            let h = cells.iter().fold(0.0f32, |m, c| m.max(c.0));
            let items: Vec<Item> = cells.into_iter().flat_map(|c| c.1).collect();
            if h <= 0.0 && items.is_empty() {
                continue;
            }
            if !out.is_empty() && rg > 0.0 {
                out.push(Atom::Gap(rg));
            }
            out.push(Atom::boxed(h, items));
        }
        Ok(out)
    }

    fn row_box(&mut self, r: &'t pe_template::model::Row, x: f32, w: f32, st: &TStyle, scope: &Scope, path: &str) -> R<(f32, Vec<Item>)> {
        let mut cols = Vec::new();
        for (i, c) in r.columns.iter().enumerate() {
            if let Some(wh) = &c.when
                && !self.test(wh, scope, &format!("{path}.columns[{i}].when"))? {
                    continue;
                }
            cols.push(c);
        }
        let gap = r.gap.pt_or_zero(w);
        let lengths: Vec<Length> = cols.iter().map(|c| c.width).collect();
        let widths = share(&lengths, w, gap, &|_| None);
        let mut boxes = Vec::new();
        let mut cx = x;
        let mut h: f32 = 0.0;
        for (c, cw) in cols.iter().zip(&widths) {
            let p = edges(&c.padding, *cw);
            let (ch, items) = self.boxed(&c.blocks, cx + p[3], (cw - p[1] - p[3]).max(0.0), st, scope)?;
            let total = ch + p[0] + p[2];
            h = h.max(total);
            boxes.push((c, cx, *cw, p, ch, items));
            cx += cw + gap;
        }
        let mut out = Vec::new();
        let mut under = Vec::new();
        for (c, cx, cw, p, ch, items) in boxes {
            let fill = match &c.background {
                Some(bg) => self.color(bg, scope, &format!("{}.background", c.path))?,
                None => None,
            };
            let (stroke, radius, sides) = match &c.border {
                Some(br) => (self.stroke(&br.line, scope, &format!("{}.border", c.path))?, br.radius, br.sides),
                None => (None, 0.0, [true; 4]),
            };
            if fill.is_some() || stroke.is_some() {
                under.push(Item::Rect { x: cx, y: 0.0, w: cw, h, fill, stroke, radius, sides });
            }
            let room = h - p[0] - p[2];
            let dy = p[0]
                + match c.valign {
                    pe_template::model::VAlign::Top => 0.0,
                    pe_template::model::VAlign::Middle => (room - ch) / 2.0,
                    pe_template::model::VAlign::Bottom => room - ch,
                };
            for mut it in items {
                it.translate(0.0, dy);
                out.push(it);
            }
        }
        under.extend(out);
        Ok((h, under))
    }

    fn flow_summary(&mut self, s: &'t pe_template::model::Summary, x: f32, w: f32, st: &TStyle, scope: &Scope, path: &str) -> R<Vec<Atom>> {
        let vw = s.value_width.pt(w).unwrap_or((w * 0.4).min(110.0)).min(w);
        let lw = s.label_width.pt(w).unwrap_or(w - vw).max(0.0);
        let total = (lw + vw).min(w);
        let left = x + w - total;
        let mut out = Vec::new();
        for (i, line) in s.lines.iter().enumerate() {
            let lp = format!("{path}.lines[{i}]");
            if let Some(wh) = &line.when
                && !self.test(wh, scope, &at(&lp, "when"))? {
                    continue;
                }
            let ls = self.style(st, &line.style, scope, &at(&lp, "style"))?;
            let label = self.text(&line.label, scope, &at(&lp, "label"))?;
            let value = self.text(&line.value, scope, &at(&lp, "value"))?;
            let lab = SpanT { text: label, style: TStyle { align: TextAlign::Left, ..ls.clone() }, link: None };
            let val = SpanT { text: value, style: TStyle { align: TextAlign::Right, ..ls.clone() }, link: None };
            let (l1, _) = self.set_lines(&[lab], Setting { width: total - vw, first_indent: 0.0, align: TextAlign::Left, max_lines: None, ellipsis: false });
            let (l2, _) = self.set_lines(&[val], Setting { width: vw, first_indent: 0.0, align: TextAlign::Right, max_lines: None, ellipsis: false });
            let pad = ls.size * 0.2;
            let (h1, mut i1) = stack(lines_to_atoms(l1, left, 1, 1));
            let (h2, mut i2) = stack(lines_to_atoms(l2, left + total - vw, 1, 1));
            let h = h1.max(h2) + pad * 2.0;
            for it in i1.iter_mut().chain(i2.iter_mut()) {
                it.translate(0.0, pad);
            }
            let mut items = Vec::new();
            if line.rule_above {
                items.push(Item::Line { x1: left, y1: 0.0, x2: left + total, y2: 0.0, stroke: Stroke { width: 0.6, color: ls.color, dash: Dash::Solid } });
            }
            items.extend(i1);
            items.extend(i2);
            out.push(Atom::Box { h, items, keep_next: true, acc: Vec::new() });
        }
        if let Some(Atom::Box { keep_next, .. }) = out.last_mut() {
            *keep_next = false;
        }
        Ok(out)
    }

    fn flow_image(&mut self, b: &'t Block, img: &'t pe_template::model::Image, x: f32, w: f32, h: Option<f32>, scope: &Scope) -> R<Vec<Atom>> {
        let path = b.path.as_str();
        let src = self.text(&img.src, scope, &at(path, "src"))?;
        let alt = match &img.alt {
            Some(a) => self.text(a, scope, &at(path, "alt"))?,
            None => String::new(),
        };
        let loaded = if src.trim().is_empty() { Err("no picture was given".to_owned()) } else { self.image(src.trim()) };
        let (id, data) = match loaded {
            Ok(v) => v,
            Err(why) => {
                return match img.missing {
                    ImageMissing::Hide => Ok(Vec::new()),
                    ImageMissing::Error => Err(pe_template::model::Diag::new("E-ASSET", at(path, "src"), format!("the picture '{}' {why}", short(&src)))),
                    ImageMissing::Placeholder => {
                        let bw = b.common.width.pt(w).unwrap_or(w).min(w);
                        let bh = h.unwrap_or(bw * 0.6);
                        let mut items = vec![Item::Rect {
                            x,
                            y: 0.0,
                            w: bw,
                            h: bh,
                            fill: Some([0xf0, 0xf2, 0xf4, 255]),
                            stroke: Some(Stroke { width: 0.5, color: [0xc0, 0xc6, 0xcc, 255], dash: Dash::Dashed }),
                            radius: 0.0,
                            sides: [true; 4],
                        }];
                        if !alt.is_empty() {
                            let st = TStyle { size: 7.0, color: [0x6b, 0x72, 0x80, 255], ..TStyle::default() };
                            let (lines, _) = self.set_lines(&[SpanT { text: alt, style: st, link: None }], Setting { width: (bw - 8.0).max(1.0), first_indent: 0.0, align: TextAlign::Center, max_lines: Some(3), ellipsis: true });
                            let (th, its) = stack(lines_to_atoms(lines, x + 4.0, 1, 1));
                            for mut it in its {
                                it.translate(0.0, ((bh - th) / 2.0).max(0.0));
                                items.push(it);
                            }
                        }
                        Ok(vec![Atom::boxed(bh, items)])
                    }
                };
            }
        };
        let (pw, ph) = (data.width as f32, data.height as f32);
        let dpi = img.dpi.unwrap_or(96.0);
        let natural = (pw * 72.0 / dpi, ph * 72.0 / dpi);
        let given_w = b.common.width.pt(w);
        // Box size.
        let (bw, bh) = match (given_w, h) {
            (Some(bw), Some(bh)) => (bw.min(w), bh),
            (Some(bw), None) => (bw.min(w), bw.min(w) * ph / pw),
            (None, Some(bh)) => ((bh * pw / ph).min(w), bh),
            (None, None) => {
                let s = (w / natural.0).min(1.0);
                (natural.0 * s, natural.1 * s)
            }
        };
        let ox = if given_w.is_none() && h.is_some() || given_w.is_none() && h.is_none() {
            x + match b.common.align {
                HAlign::Left => 0.0,
                HAlign::Center => (w - bw) / 2.0,
                HAlign::Right => w - bw,
            }
        } else {
            x
        };
        // Picture size in the box.
        let (iw, ih) = match img.fit {
            Fit::Fill => (bw, bh),
            Fit::Contain => {
                let s = (bw / pw).min(bh / ph);
                (pw * s, ph * s)
            }
            Fit::Cover => {
                let s = (bw / pw).max(bh / ph);
                (pw * s, ph * s)
            }
            Fit::None => natural,
        };
        let ix = ox + (bw - iw) * img.position.0;
        let iy = (bh - ih) * img.position.1;
        let clip = (iw > bw + 0.01 || ih > bh + 0.01).then_some([ox, 0.0, bw, bh]);
        let mut items = vec![Item::Image { asset: id, x: ix, y: iy, w: iw, h: ih, clip }];
        if let Some(l) = &b.common.link {
            let uri = self.text(l, scope, &at(path, "link"))?;
            if !uri.is_empty() {
                items.push(Item::Link { x: ox, y: 0.0, w: bw, h: bh, uri });
            }
        }
        Ok(vec![Atom::boxed(bh, items)])
    }
}

/// Adds accumulator values to the last box of an item.
pub fn attach_acc(atoms: &mut [Atom], acc: Vec<(usize, Decimal)>) {
    if acc.is_empty() {
        return;
    }
    for a in atoms.iter_mut().rev() {
        if let Atom::Box { acc: a, .. } = a {
            a.extend(acc);
            return;
        }
    }
}

/// Lines as boxes, with orphans and widows kept together.
pub fn lines_to_atoms(lines: Vec<LineBox>, x: f32, orphans: usize, widows: usize) -> Vec<Atom> {
    let n = lines.len();
    lines
        .into_iter()
        .enumerate()
        .map(|(i, mut l)| {
            for it in &mut l.items {
                it.translate(x, 0.0);
            }
            let keep = i + 1 < n && (i + 1 < orphans.max(1) || i + widows.max(1) >= n);
            Atom::Box { h: l.h, items: l.items, keep_next: keep, acc: Vec::new() }
        })
        .collect()
}

fn short(s: &str) -> String {
    let t: String = s.chars().take(40).collect();
    if t.len() < s.len() { format!("{t}…") } else { t }
}

fn letters(n: i64) -> String {
    let mut n = n.max(1);
    let mut s = Vec::new();
    while n > 0 {
        n -= 1;
        s.push((b'a' + (n % 26) as u8) as char);
        n /= 26;
    }
    s.iter().rev().collect()
}

fn roman(n: i64) -> String {
    if !(1..4000).contains(&n) {
        return n.to_string();
    }
    let mut n = n;
    let mut s = String::new();
    for (v, r) in [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")] {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    s
}

/// A QR code as filled squares, `size` points wide, from (x, 0).
pub fn qr_items(value: &str, ec: char, quiet: u32, color: Rgba, x: f32, size: f32) -> Result<Vec<Item>, String> {
    use qrcode::{EcLevel, QrCode};
    let level = match ec {
        'L' => EcLevel::L,
        'Q' => EcLevel::Q,
        'H' => EcLevel::H,
        _ => EcLevel::M,
    };
    let code = QrCode::with_error_correction_level(value.as_bytes(), level).map_err(|e| format!("can't be made into a QR code ({e})"))?;
    let n = code.width();
    let colors = code.to_colors();
    let total = n as f32 + 2.0 * quiet as f32;
    let m = size / total;
    let mut items = Vec::new();
    for r in 0..n {
        let mut c = 0;
        while c < n {
            if colors[r * n + c] == qrcode::Color::Dark {
                let s = c;
                while c < n && colors[r * n + c] == qrcode::Color::Dark {
                    c += 1;
                }
                items.push(Item::Rect {
                    x: x + (quiet as f32 + s as f32) * m,
                    y: (quiet as f32 + r as f32) * m,
                    w: (c - s) as f32 * m,
                    h: m,
                    fill: Some(color),
                    stroke: None,
                    radius: 0.0,
                    sides: [true; 4],
                });
            } else {
                c += 1;
            }
        }
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markers_and_shares() {
        assert_eq!(letters(1), "a");
        assert_eq!(letters(27), "aa");
        assert_eq!(roman(14), "xiv");
        let w = share(&[Length::Pt(50.0), Length::Fr(1.0), Length::Fr(3.0), Length::Pct(10.0)], 220.0, 10.0, &|_| None);
        // avail 190: 50 + 19 fixed, 121 shared 1:3.
        assert!((w[1] - 30.25).abs() < 0.01 && (w[2] - 90.75).abs() < 0.01 && (w[3] - 19.0).abs() < 0.01);
    }
}
