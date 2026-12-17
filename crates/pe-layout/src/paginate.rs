//! Atoms onto pages, then bands, fixed content and backgrounds.

use crate::flow::{Atom, Deco, edges, stack};
use crate::style::TStyle;
use crate::{Bookmark, Cx, Item, PageOut, R};
use pe_template::model::{AccOp, Band, Diag, FixedOverflow};
use pe_template::{PageVals, Scope, Value};
use rust_decimal::Decimal;
use std::collections::BTreeMap;

const EPS: f32 = 0.01;

#[derive(Clone, Default)]
struct St {
    /// Open frames: decoration, anchored, counts as an unbreakable keep.
    frames: Vec<(Option<Deco>, bool, bool)>,
    tables: Vec<usize>,
    keep_depth: usize,
}

/// A page's atoms and the state at its start.
struct Range {
    start: usize,
    end: usize,
    st: St,
}

struct Geo {
    pw: f32,
    ph: f32,
    margin: [f32; 4],
}

fn band(bands: &[Band], page: usize, pages: usize) -> Option<&Band> {
    bands.iter().find(|b| b.on.matches(page, pages))
}

impl Geo {
    /// Top and bottom of the body area.
    fn area(&self, t: &pe_template::Template, page: usize, pages: usize) -> (f32, f32) {
        let top = self.margin[0] + band(&t.page.headers, page, pages).map_or(0.0, |b| b.height + b.gap);
        let bottom = self.ph - self.margin[2] - band(&t.page.footers, page, pages).map_or(0.0, |b| b.height + b.gap);
        (top, bottom.max(top + 1.0))
    }
}

/// Heights of the keep regions that start at each Open.
fn keep_heights(atoms: &[Atom]) -> Vec<f32> {
    let mut out = vec![0.0; atoms.len()];
    let mut open: Vec<(usize, f32)> = Vec::new();
    for (i, a) in atoms.iter().enumerate() {
        let add = match a {
            Atom::Box { h, .. } => *h,
            Atom::Gap(g) => *g,
            _ => 0.0,
        };
        for o in &mut open {
            o.1 += add;
        }
        match a {
            Atom::Open { .. } => open.push((i, 0.0)),
            Atom::Close => {
                if let Some((j, h)) = open.pop() {
                    out[j] = h;
                }
            }
            _ => {}
        }
    }
    out
}

impl<'t> Cx<'t> {
    fn cont_top(&self, st: &St) -> f32 {
        match st.tables.last() {
            Some(&t) => {
                let tc = &self.tables[t];
                (if tc.repeat_header { tc.header.as_ref().map_or(0.0, |h| h.0) } else { 0.0 }) + tc.head_h
            }
            None => 0.0,
        }
    }

    fn foot_reserve(&self, st: &St) -> f32 {
        st.tables.last().map_or(0.0, |&t| self.tables[t].foot_h)
    }

    /// Splits the atoms into pages, for a document of `pages` pages.
    fn decide(&self, atoms: &[Atom], geo: &Geo, pages: usize, keeps: &[f32]) -> Vec<Range> {
        let mut out = Vec::new();
        let mut st = St::default();
        let mut i = 0;
        loop {
            let p = out.len() + 1;
            let (top, bottom) = geo.area(self.t, p, pages);
            let room = bottom - top;
            let start_st = st.clone();
            let mut y = top + if p > 1 { self.cont_top(&st) } else { 0.0 };
            let mut has = false;
            let mut keep_prev = false;
            let mut last: Option<(usize, St)> = None;
            let mut j = i;
            let mut end = atoms.len();
            while j < atoms.len() {
                let legal = has && !keep_prev && st.keep_depth == 0 && !matches!(atoms[j], Atom::Close | Atom::TableEnd);
                if legal {
                    last = Some((j, st.clone()));
                }
                let limit = bottom - self.foot_reserve(&st);
                match &atoms[j] {
                    Atom::Box { h, keep_next, .. } => {
                        if has && y + h > limit + EPS {
                            match last.take() {
                                Some((b, s)) => {
                                    end = b;
                                    st = s;
                                }
                                None => end = j,
                            }
                            break;
                        }
                        y += h;
                        has = true;
                        keep_prev = *keep_next;
                    }
                    Atom::Gap(g) => {
                        if has {
                            y += g;
                        }
                    }
                    Atom::Break => {
                        if has {
                            end = j + 1;
                            break;
                        }
                    }
                    Atom::Needs(n) => {
                        if has && y + n > limit + EPS {
                            end = j;
                            break;
                        }
                    }
                    Atom::Open { deco, keep, anchor } => {
                        let counted = *keep && keeps[j] <= room - self.cont_top(&st) + EPS;
                        if counted {
                            st.keep_depth += 1;
                        }
                        st.frames.push((deco.clone(), *anchor, counted));
                    }
                    Atom::Close => {
                        if let Some((_, _, counted)) = st.frames.pop()
                            && counted {
                                st.keep_depth -= 1;
                            }
                    }
                    Atom::TableStart(t) => st.tables.push(*t),
                    Atom::TableEnd => {
                        st.tables.pop();
                    }
                    Atom::Mark { .. } => {}
                }
                j += 1;
            }
            out.push(Range { start: i, end, st: start_st });
            if end >= atoms.len() {
                break;
            }
            // A page break ends every keep that was counted as unbreakable.
            i = end;
        }
        out
    }

    /// Accumulator totals per page.
    fn page_accs(&self, atoms: &[Atom], ranges: &[Range]) -> Vec<Vec<Option<Decimal>>> {
        let n = self.t.accumulators.len();
        ranges
            .iter()
            .map(|r| {
                let mut v: Vec<Option<Decimal>> = vec![None; n];
                for a in &atoms[r.start..r.end] {
                    if let Atom::Box { acc, .. } = a {
                        for (k, x) in acc {
                            v[*k] = Some(combine(self.t.accumulators[*k].op, v[*k], *x));
                        }
                    }
                }
                v
            })
            .collect()
    }

    fn page_vals(&self, accs: &[Vec<Option<Decimal>>], p: usize) -> PageVals {
        let n = self.t.accumulators.len();
        let mut m = BTreeMap::new();
        for k in 0..n {
            let op = self.t.accumulators[k].op;
            let fold = |pages: &[Vec<Option<Decimal>>]| pages.iter().fold(None, |a: Option<Decimal>, pg| match pg[k] {
                Some(x) => Some(combine(op, a, x)),
                None => a,
            });
            let page = accs.get(p).and_then(|v| v[k]);
            let before = fold(&accs[..p.min(accs.len())]);
            let to_date = fold(&accs[..(p + 1).min(accs.len())]);
            let total = fold(accs);
            let num = |d: Option<Decimal>| Value::Num(d.unwrap_or(Decimal::ZERO));
            let mut o = BTreeMap::new();
            o.insert("page".to_owned(), num(page));
            o.insert("before".to_owned(), num(before));
            o.insert("to_date".to_owned(), num(to_date));
            o.insert("total".to_owned(), num(total));
            m.insert(self.t.accumulators[k].name.clone(), Value::obj(o));
        }
        PageVals { page: p + 1, pages: accs.len(), acc: Value::obj(m) }
    }

    /// The body of page `p` (from 0): items and bookmarks.
    #[allow(clippy::too_many_arguments)]
    fn place(&mut self, atoms: &[Atom], r: &Range, top: f32, bottom: f32, p: usize, accs: &[Vec<Option<Decimal>>], marks: &mut Vec<Bookmark>) -> R<Vec<Item>> {
        let mut under: Vec<Item> = Vec::new();
        let mut items: Vec<Item> = Vec::new();
        let mut y = top;
        let mut st = r.st.clone();
        if p > 0
            && let Some(&t) = st.tables.last() {
                let tc = &self.tables[t];
                if tc.repeat_header
                    && let Some((h, its)) = tc.header.clone() {
                        for mut it in its {
                            it.translate(0.0, y);
                            items.push(it);
                        }
                        y += h;
                    }
                let (h, its) = self.cont_row(t, false, self.page_vals(accs, p))?;
                for mut it in its {
                    it.translate(0.0, y);
                    items.push(it);
                }
                y += h;
            }
        // Frames carried over from the last page start at the top.
        let mut frames: Vec<(Option<Deco>, bool, f32, usize, usize)> = st.frames.iter().map(|(d, _, _)| (d.clone(), false, top, items.len(), under.len())).collect();
        let mut has = false;
        let mut anchors: Vec<(usize, usize, usize, f32)> = Vec::new();
        let mut last_box_end = y;
        for a in &atoms[r.start..r.end] {
            match a {
                Atom::Box { h, items: its, .. } => {
                    for it in its {
                        let mut it = it.clone();
                        it.translate(0.0, y);
                        items.push(it);
                    }
                    y += h;
                    has = true;
                    last_box_end = y;
                }
                Atom::Gap(g) => {
                    if has {
                        y += g;
                    }
                }
                Atom::Open { deco, anchor, .. } => frames.push((deco.clone(), *anchor, y, items.len(), under.len())),
                Atom::Close => {
                    if let Some((d, anchor, y0, istart, ustart)) = frames.pop() {
                        if let Some(d) = d {
                            under.extend(d.items(y0, y - y0));
                        }
                        if anchor {
                            anchors.push((istart, ustart, under.len(), y));
                        }
                    }
                }
                Atom::TableStart(t) => st.tables.push(*t),
                Atom::TableEnd => {
                    st.tables.pop();
                }
                Atom::Mark { title, level } => marks.push(Bookmark { title: title.clone(), page: p, y, level: *level }),
                Atom::Break | Atom::Needs(_) => {}
            }
        }
        // Frames still open run to the end of the page's content.
        while let Some((d, _, y0, _, _)) = frames.pop() {
            if let Some(d) = d {
                under.extend(d.items(y0, last_box_end - y0));
            }
        }
        // Carried forward.
        if r.end < atoms.len()
            && let Some(&t) = st.tables.last() {
                let (h, its) = self.cont_row(t, true, self.page_vals(accs, p))?;
                let _ = h;
                for mut it in its {
                    it.translate(0.0, last_box_end);
                    items.push(it);
                }
            }
        // Anchored blocks sit at the bottom when nothing follows them.
        for (istart, ustart, uend, yend) in anchors.into_iter().rev() {
            if (yend - last_box_end).abs() < EPS {
                let dy = (bottom - yend).max(0.0);
                for it in &mut items[istart..] {
                    it.translate(0.0, dy);
                }
                for it in &mut under[ustart..uend] {
                    it.translate(0.0, dy);
                }
                last_box_end += 0.0;
            }
        }
        under.extend(items);
        Ok(under)
    }

    /// Blocks in a box of the page, with the page's values.
    fn page_blocks(&mut self, blocks: &'t [pe_template::model::Block], x: f32, w: f32, base: &TStyle, scope: &Scope) -> R<(f32, Vec<Item>)> {
        let atoms = self.flow_blocks(blocks, x, w, base, scope, 0.0)?;
        Ok(stack(atoms))
    }

    fn band_items(&mut self, b: &'t Band, x: f32, w: f32, y: f32, base: &TStyle, scope: &Scope) -> R<Vec<Item>> {
        let (h, items) = self.page_blocks(&b.blocks, x, w, base, scope)?;
        if h > b.height + 0.5 {
            self.warn(&b.path, format!("the content is {h:.0}pt tall but the band is {:.0}pt; it runs over the body", b.height));
        }
        Ok(items
            .into_iter()
            .map(|mut it| {
                it.translate(0.0, y);
                it
            })
            .collect())
    }
}

fn combine(op: AccOp, a: Option<Decimal>, x: Decimal) -> Decimal {
    match (op, a) {
        (_, None) => x,
        (AccOp::Sum | AccOp::Count, Some(a)) => a + x,
        (AccOp::Min, Some(a)) => a.min(x),
        (AccOp::Max, Some(a)) => a.max(x),
    }
}

/// Lays the body out on pages: the pages and their bookmarks.
pub fn run(cx: &mut Cx) -> R<(Vec<PageOut>, Vec<Bookmark>)> {
    let t = cx.t;
    let (pw, ph) = t.page.size;
    let geo = Geo { pw, ph, margin: edges(&t.page.margin, pw) };
    let x0 = geo.margin[3];
    let w = (pw - geo.margin[1] - geo.margin[3]).max(1.0);
    let root = Scope::root();
    let base = cx.style(&TStyle::default(), &t.base, &root, "base")?;
    let atoms = cx.flow_blocks(&t.body, x0, w, &base, &root, 0.0)?;
    let keeps = keep_heights(&atoms);
    // Bands for the last page can change its size: repeat until the count holds.
    let mut pages = 1;
    let mut ranges = cx.decide(&atoms, &geo, pages, &keeps);
    for _ in 0..4 {
        if ranges.len() == pages {
            break;
        }
        pages = ranges.len();
        ranges = cx.decide(&atoms, &geo, pages, &keeps);
    }
    let n = ranges.len();
    if n > t.options.max_pages {
        return Err(Diag::new("E-LIMIT", "body", format!("the document would have {n} pages, more than the limit of {}", t.options.max_pages)));
    }
    let accs = cx.page_accs(&atoms, &ranges);
    let mut marks = Vec::new();
    let mut out = Vec::new();
    for (p, r) in ranges.iter().enumerate() {
        let (top, bottom) = geo.area(t, p + 1, n);
        let vals = cx.page_vals(&accs, p);
        let scope = root.page(vals);
        let mut items = Vec::new();
        // Background.
        if let Some(bg) = &t.page.background
            && bg.on.matches(p + 1, n) {
                if let Some(c) = &bg.color
                    && let Some(fill) = cx.color(c, &scope, "page.background.color")? {
                        items.push(Item::Rect { x: 0.0, y: 0.0, w: pw, h: ph, fill: Some(fill), stroke: None, radius: 0.0, sides: [true; 4] });
                    }
                if let Some(src) = &bg.pdf {
                    let a = cx.pdf_page(src, bg.page).map_err(|m| Diag::new("E-ASSET", "page.background.pdf", format!("the letterhead '{src}' {m}")))?;
                    items.push(Item::Pdf { asset: a, x: 0.0, y: 0.0, w: pw, h: ph });
                }
            }
        let fixed = |over: bool| t.page.fixed.iter().filter(move |f| f.over == over);
        for f in fixed(false) {
            items.extend(fixed_items(cx, f, &geo, p + 1, n, &base, &scope)?);
        }
        if let Some(b) = band(&t.page.headers, p + 1, n) {
            items.extend(cx.band_items(b, x0, w, geo.margin[0], &base, &scope)?);
        }
        items.extend(cx.place(&atoms, r, top, bottom, p, &accs, &mut marks)?);
        if let Some(b) = band(&t.page.footers, p + 1, n) {
            items.extend(cx.band_items(b, x0, w, ph - geo.margin[2] - b.height, &base, &scope)?);
        }
        for f in fixed(true) {
            items.extend(fixed_items(cx, f, &geo, p + 1, n, &base, &scope)?);
        }
        out.push(PageOut { width: pw, height: ph, items });
    }
    if !t.options.pdf.bookmarks {
        marks.clear();
    }
    Ok((out, marks))
}

fn fixed_items<'t>(cx: &mut Cx<'t>, f: &'t pe_template::model::Fixed, geo: &Geo, page: usize, pages: usize, base: &TStyle, scope: &Scope) -> R<Vec<Item>> {
    if !f.on.matches(page, pages) {
        return Ok(Vec::new());
    }
    if let Some(wh) = &f.when
        && !cx.test(wh, scope, &format!("{}.when", f.path))? {
            return Ok(Vec::new());
        }
    let x = f.x.pt_or_zero(geo.pw);
    let y = f.y.pt_or_zero(geo.ph);
    let w = f.w.pt(geo.pw).unwrap_or(geo.pw - x).max(1.0);
    let (ch, mut items) = cx.page_blocks(&f.blocks, x, w, base, scope)?;
    let h = f.h.pt(geo.ph).unwrap_or(ch);
    let mut clip = None;
    if ch > h + 0.5 {
        match f.overflow {
            FixedOverflow::Shrink => {
                let s = h / ch;
                for it in &mut items {
                    it.scale(s, x, 0.0);
                }
            }
            FixedOverflow::Clip => clip = Some([x, y, w, h]),
            FixedOverflow::Error => return Err(Diag::new("E-DATA", f.path.clone(), format!("the content is {ch:.0}pt tall but the box is {h:.0}pt"))),
        }
    }
    for it in &mut items {
        it.translate(0.0, y);
    }
    if f.rotate == 0.0 && f.opacity >= 1.0 && clip.is_none() {
        return Ok(items);
    }
    Ok(vec![Item::Group { items, rotate: f.rotate, center: (x + w / 2.0, y + h / 2.0), opacity: f.opacity, clip }])
}
