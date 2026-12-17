//! Tables: header, rows, groups, footer, carried-forward rows.

use crate::flow::{Atom, Deco, at, edges, share, stack};
use crate::style::TStyle;
use crate::text::{Setting, SpanT};
use crate::{Cx, Item, R, Stroke};
use pe_template::model::{Block, Grid, HAlign, Length, Table, TextAlign, VAlign};
use pe_template::{PageVals, Scope, Tpl, Value};

/// One visible column, placed.
#[derive(Clone)]
pub struct Col<'t> {
    /// Its place among the declared columns.
    pub decl: usize,
    pub x: f32,
    pub w: f32,
    pub align: TextAlign,
    pub valign: VAlign,
    pub style: TStyle,
    pub col: &'t pe_template::model::Column,
}

/// What a page break inside a table needs.
pub struct TableCont<'t> {
    pub path: String,
    pub header: Option<(f32, Vec<Item>)>,
    pub repeat_header: bool,
    pub cols: Vec<Col<'t>>,
    pub pad: [f32; 4],
    pub scope: Scope,
    pub foot: Option<&'t [Tpl]>,
    pub head: Option<&'t [Tpl]>,
    pub cont_style: TStyle,
    pub foot_h: f32,
    pub head_h: f32,
    pub grid: Option<(Grid, Stroke)>,
}

enum Cell<'t> {
    Text(String),
    Blocks(&'t [Block], Scope),
}

fn text_align(a: Option<HAlign>) -> Option<TextAlign> {
    a.map(|a| match a {
        HAlign::Left => TextAlign::Left,
        HAlign::Center => TextAlign::Center,
        HAlign::Right => TextAlign::Right,
    })
}

impl<'t> Cx<'t> {
    /// A row of cells: height and items, from the row's top.
    fn cells_row(&mut self, cols: &[Col<'t>], cells: Vec<Cell<'t>>, pad: [f32; 4], style_of: &dyn Fn(&Col<'t>) -> TStyle, min_h: f32) -> R<(f32, Vec<Item>)> {
        let mut laid = Vec::new();
        let mut h: f32 = min_h;
        for (c, cell) in cols.iter().zip(cells) {
            let inner = (c.w - pad[1] - pad[3]).max(1.0);
            let st = style_of(c);
            let (ch, items) = match cell {
                Cell::Text(s) => {
                    if s.is_empty() {
                        (0.0, Vec::new())
                    } else {
                        let (lines, _) = self.set_lines(&[SpanT { text: s, style: st.clone(), link: None }], Setting { width: inner, first_indent: 0.0, align: st.align, max_lines: None, ellipsis: false });
                        stack(crate::flow::lines_to_atoms(lines, c.x + pad[3], 1, 1))
                    }
                }
                Cell::Blocks(b, s) => self.boxed(b, c.x + pad[3], inner, &st, &s)?,
            };
            h = h.max(ch + pad[0] + pad[2]);
            laid.push((c.valign, ch, items));
        }
        let mut out = Vec::new();
        for (va, ch, items) in laid {
            let room = h - pad[0] - pad[2];
            let dy = pad[0]
                + match va {
                    VAlign::Top => 0.0,
                    VAlign::Middle => (room - ch) / 2.0,
                    VAlign::Bottom => room - ch,
                };
            for mut it in items {
                it.translate(0.0, dy);
                out.push(it);
            }
        }
        Ok((h, out))
    }

    /// Lines drawn with a row.
    fn grid_items(grid: &Option<(Grid, Stroke)>, cols: &[Col], h: f32, top: bool, bottom: bool) -> Vec<Item> {
        let Some((g, s)) = grid else { return Vec::new() };
        let (Some(first), Some(last)) = (cols.first(), cols.last()) else { return Vec::new() };
        let (x0, x1) = (first.x, last.x + last.w);
        let line = |x1: f32, y1: f32, x2: f32, y2: f32| Item::Line { x1, y1, x2, y2, stroke: *s };
        let mut out = Vec::new();
        match g {
            Grid::All => {
                if top {
                    out.push(line(x0, 0.0, x1, 0.0));
                }
                out.push(line(x0, h, x1, h));
                out.push(line(x0, 0.0, x0, h));
                for c in cols {
                    out.push(line(c.x + c.w, 0.0, c.x + c.w, h));
                }
            }
            Grid::Rows if bottom => out.push(line(x0, h, x1, h)),
            _ => {}
        }
        out
    }

    /// The cells of a footer-like row, one template per declared column.
    fn tpl_cells(&mut self, cols: &[Col<'t>], cells: &'t [Tpl], scope: &Scope, path: &str) -> R<Vec<Cell<'t>>> {
        let mut out = Vec::new();
        for c in cols {
            let s = match cells.get(c.decl) {
                Some(t) => self.text(t, scope, &format!("{path}[{}]", c.decl))?,
                None => String::new(),
            };
            out.push(Cell::Text(s));
        }
        Ok(out)
    }

    /// The carried-forward (foot) or brought-forward (head) row of table
    /// `i`, with the page's values.
    pub fn cont_row(&mut self, i: usize, foot: bool, p: PageVals) -> R<(f32, Vec<Item>)> {
        let tc = &self.tables[i];
        let Some(cells) = (if foot { tc.foot } else { tc.head }) else { return Ok((0.0, Vec::new())) };
        let cols = tc.cols.clone();
        let pad = tc.pad;
        let scope = tc.scope.page(p);
        let st = tc.cont_style.clone();
        let grid = tc.grid;
        let path = format!("{}.continued.{}", tc.path, if foot { "foot" } else { "head" });
        let cells = self.tpl_cells(&cols, cells, &scope, &path)?;
        let (h, mut items) = self.cells_row(&cols, cells, pad, &|c| TStyle { align: c.align, ..st.clone() }, 0.0)?;
        items.extend(Cx::grid_items(&grid, &cols, h, !foot, true));
        Ok((h, items))
    }

    pub fn flow_table(&mut self, b: &'t Block, t: &'t Table, x: f32, w: f32, st: &TStyle, scope: &Scope) -> R<Vec<Atom>> {
        let path = b.path.as_str();
        let scopes = self.loop_scopes(&t.each, scope, path)?;
        if scopes.is_empty() {
            return self.flow_blocks(&t.empty, x, w, st, scope, 0.0);
        }
        // Visible columns and their styles.
        let mut vis = Vec::new();
        for (i, c) in t.columns.iter().enumerate() {
            if let Some(wh) = &c.when
                && !self.test(wh, scope, &at(&c.path, "when"))? {
                    continue;
                }
            vis.push((i, c));
        }
        if vis.is_empty() {
            return Ok(Vec::new());
        }
        let row_style = self.style(st, &t.rows.style, scope, &at(path, "rows.style"))?;
        let head_base = self.style(st, &t.header.style, scope, &at(path, "header.style"))?;
        let pad = edges(&t.rows.padding, w);
        let mut col_styles = Vec::new();
        let mut head_styles = Vec::new();
        for (_, c) in &vis {
            let mut s = self.style(&row_style, &c.style, scope, &at(&c.path, "style"))?;
            let mut h = self.style(&head_base, &c.header_style, scope, &at(&c.path, "header_style"))?;
            if let Some(a) = text_align(c.align) {
                s.align = a;
                if c.header_style.align.is_none() && t.header.style.align.is_none() {
                    h.align = a;
                }
            }
            col_styles.push(s);
            head_styles.push(h);
        }
        // Widths: auto columns as wide as their header and text cells.
        let mut headers = Vec::new();
        for (_, c) in &vis {
            headers.push(match &c.header {
                Some(h) => self.text(h, scope, &at(&c.path, "header"))?,
                None => String::new(),
            });
        }
        let lengths: Vec<Length> = vis.iter().map(|(_, c)| c.width).collect();
        let mut natural = vec![None; vis.len()];
        for (k, (_, c)) in vis.iter().enumerate() {
            if c.width != Length::Auto || c.cell.is_none() {
                continue;
            }
            let mut m = self.natural_width(&[SpanT { text: headers[k].clone(), style: head_styles[k].clone(), link: None }]);
            for s in &scopes {
                let txt = self.text(c.cell.as_ref().unwrap(), s, &at(&c.path, "cell"))?;
                m = m.max(self.natural_width(&[SpanT { text: txt, style: col_styles[k].clone(), link: None }]));
            }
            natural[k] = Some((m + pad[1] + pad[3]).min(w));
        }
        let widths = share(&lengths, w, 0.0, &|i| natural[i]);
        let mut cols = Vec::new();
        let mut cx = x;
        for (k, (i, c)) in vis.iter().enumerate() {
            cols.push(Col { decl: *i, x: cx, w: widths[k], align: col_styles[k].align, valign: c.valign, style: col_styles[k].clone(), col: c });
            cx += widths[k];
        }
        let grid_stroke = self.stroke(&t.grid_line, scope, &at(path, "grid_line"))?;
        let grid = match (t.grid, grid_stroke) {
            (Grid::None, _) | (_, None) => None,
            (g, Some(s)) => Some((g, s)),
        };
        let mut out = Vec::new();
        if let (Grid::Outer, Some((_, s))) = (t.grid, grid) {
            out.push(Atom::Open { deco: Some(Deco { x, w, fill: None, stroke: Some(s), radius: 0.0, sides: [true; 4] }), keep: false, anchor: false });
        }
        // Header.
        let header = if t.header.show && headers.iter().any(|h| !h.is_empty()) {
            let cells = headers.into_iter().map(Cell::Text).collect();
            let hs = head_styles.clone();
            let idx: Vec<usize> = cols.iter().map(|c| c.decl).collect();
            let (h, items) = self.cells_row(&cols, cells, pad, &|c| hs[idx.iter().position(|d| *d == c.decl).unwrap_or(0)].clone(), 0.0)?;
            let mut all = Vec::new();
            if let Some(bg) = &t.header.background
                && let Some(fill) = self.color(bg, scope, &at(path, "header.background"))? {
                    all.push(Item::Rect { x, y: 0.0, w, h, fill: Some(fill), stroke: None, radius: 0.0, sides: [true; 4] });
                }
            all.extend(items);
            if let Some((g, s)) = &grid {
                match g {
                    Grid::Header | Grid::Rows => all.push(Item::Line { x1: x, y1: h, x2: x + w, y2: h, stroke: *s }),
                    Grid::All => all.extend(Cx::grid_items(&grid, &cols, h, true, true)),
                    _ => {}
                }
            }
            Some((h, all))
        } else {
            None
        };
        if let Some((h, items)) = &header {
            out.push(Atom::Box { h: *h, items: items.clone(), keep_next: true, acc: Vec::new() });
        }
        // Carried-forward rows.
        let cont_style = match &t.continued {
            Some(c) => self.style(&row_style, &c.style, scope, &at(path, "continued.style"))?,
            None => row_style.clone(),
        };
        let ti = self.tables.len();
        self.tables.push(TableCont {
            path: path.to_owned(),
            header: header.clone(),
            repeat_header: t.header.repeat,
            cols: cols.clone(),
            pad,
            scope: scope.clone(),
            foot: t.continued.as_ref().map(|c| c.foot.as_slice()).filter(|c| !c.is_empty()),
            head: t.continued.as_ref().map(|c| c.head.as_slice()).filter(|c| !c.is_empty()),
            cont_style,
            foot_h: 0.0,
            head_h: 0.0,
            grid,
        });
        // Their heights with blank values.
        let blank = PageVals { page: 1, pages: 1, acc: self.blank_acc() };
        let foot_h = self.cont_row(ti, true, blank.clone()).map(|r| r.0).unwrap_or(0.0);
        let head_h = self.cont_row(ti, false, blank).map(|r| r.0).unwrap_or(0.0);
        self.tables[ti].foot_h = foot_h;
        self.tables[ti].head_h = head_h;
        out.push(Atom::TableStart(ti));

        // Body rows.
        let accs = self.accs_over(b);
        let stripe = match &t.rows.stripe {
            Some(c) => self.color(c, scope, &at(path, "rows.stripe"))?,
            None => None,
        };
        let min_h = t.rows.min_height.and_then(|l| l.pt(0.0)).unwrap_or(0.0);
        let keep_footer = t.footer.as_ref().map_or(0, |f| f.keep_with_rows);
        let name = t.each.name.as_deref();
        let mut body: Vec<Atom> = Vec::new();
        let mut row_n = 0usize;
        let total_rows = scopes.len();
        let mut row = |cx: &mut Cx<'t>, s: &Scope, keep_first: bool, body: &mut Vec<Atom>| -> R<()> {
            let mut cells = Vec::new();
            for c in &cols {
                cells.push(if !c.col.blocks.is_empty() {
                    Cell::Blocks(&c.col.blocks, s.clone())
                } else {
                    match &c.col.cell {
                        Some(tpl) => Cell::Text(cx.text(tpl, s, &at(&c.col.path, "cell"))?),
                        None => Cell::Text(String::new()),
                    }
                });
            }
            let (h, items) = cx.cells_row(&cols, cells, pad, &|c| c.style.clone(), min_h)?;
            let mut all = Vec::new();
            if row_n % 2 == 1
                && let Some(fill) = stripe {
                    all.push(Item::Rect { x, y: 0.0, w, h, fill: Some(fill), stroke: None, radius: 0.0, sides: [true; 4] });
                }
            all.extend(items);
            all.extend(Cx::grid_items(&grid, &cols, h, header.is_none() && row_n == 0, true));
            let n = total_rows;
            let i = row_n;
            let orphans = t.rows.orphans.max(1);
            let widows = t.rows.widows.max(1).max(keep_footer.min(n));
            let keep = keep_first || (i + 1 < n && (i + 1 < orphans || i + widows >= n));
            let acc = cx.acc_values(&accs, s)?;
            body.push(Atom::Box { h, items: all, keep_next: keep, acc });
            row_n += 1;
            Ok(())
        };
        match &t.group_by {
            None => {
                for s in &scopes {
                    row(self, s, false, &mut body)?;
                }
            }
            Some(g) => {
                let gp = at(path, "group_by");
                let mut groups: Vec<(Value, Vec<Value>)> = Vec::new();
                for s in &scopes {
                    let k = self.data.eval(&g.key, s).map_err(|e| Cx::eval_err(&at(&gp, "key"), e))?;
                    let item = s.current().unwrap_or_default();
                    match groups.iter_mut().find(|(gk, _)| pe_template::value::equal(gk, &k)) {
                        Some((_, items)) => items.push(item),
                        None => groups.push((k, vec![item])),
                    }
                }
                let gst = TStyle { bold: true, ..row_style.clone() };
                for (key, items) in groups {
                    let gs = scope.group(key, Value::list(items.clone()));
                    if let Some(h) = &g.header {
                        let txt = self.text(h, &gs, &at(&gp, "header"))?;
                        let full = [Col { decl: 0, x, w, align: TextAlign::Start, valign: VAlign::Top, style: gst.clone(), col: cols[0].col }];
                        let (h, items) = self.cells_row(&full, vec![Cell::Text(txt)], pad, &|_| gst.clone(), 0.0)?;
                        let mut all = items;
                        all.extend(Cx::grid_items(&grid, &cols, h, false, true));
                        body.push(Atom::Box { h, items: all, keep_next: true, acc: Vec::new() });
                    }
                    let n = items.len();
                    for (i, it) in items.into_iter().enumerate() {
                        let s = gs.item(name, it, i, n);
                        row(self, &s, i + 1 < g.keep_header_with_rows.min(n), &mut body)?;
                    }
                    if !g.footer.is_empty() {
                        if let Some(Atom::Box { keep_next, .. }) = body.last_mut() {
                            *keep_next = true;
                        }
                        let cells = self.tpl_cells(&cols, &g.footer, &gs, &at(&gp, "footer"))?;
                        let (h, mut items) = self.cells_row(&cols, cells, pad, &|c| TStyle { bold: true, ..c.style.clone() }, 0.0)?;
                        items.extend(Cx::grid_items(&grid, &cols, h, false, true));
                        body.push(Atom::boxed(h, items));
                    }
                }
            }
        }
        drop(row);
        out.extend(body);
        out.push(Atom::TableEnd);
        // Footer rows.
        let mut rows: Vec<(&'t [Tpl], String)> = Vec::new();
        let footer_style = match &t.footer {
            Some(f) => {
                for (i, r) in f.rows.iter().enumerate() {
                    rows.push((r.as_slice(), format!("{path}.footer.rows[{i}]")));
                }
                self.style(&row_style, &f.style, scope, &at(path, "footer.style"))?
            }
            None => row_style.clone(),
        };
        let col_foot: Vec<Option<&'t Tpl>> = t.columns.iter().map(|c| c.footer.as_ref()).collect();
        let col_feet = col_foot.iter().any(|f| f.is_some());
        let n_rows = rows.len();
        for (k, (cells, p)) in rows.into_iter().enumerate() {
            let cells = self.tpl_cells(&cols, cells, scope, &p)?;
            let (h, mut items) = self.cells_row(&cols, cells, pad, &|c| TStyle { align: c.align, ..footer_style.clone() }, 0.0)?;
            items.extend(Cx::grid_items(&grid, &cols, h, false, true));
            out.push(Atom::Box { h, items, keep_next: k + 1 < n_rows || col_feet, acc: Vec::new() });
        }
        if col_feet {
            let mut cells = Vec::new();
            for c in &cols {
                cells.push(Cell::Text(match col_foot[c.decl] {
                    Some(tpl) => self.text(tpl, scope, &at(&c.col.path, "footer"))?,
                    None => String::new(),
                }));
            }
            let (h, mut items) = self.cells_row(&cols, cells, pad, &|c| TStyle { align: c.align, ..footer_style.clone() }, 0.0)?;
            items.extend(Cx::grid_items(&grid, &cols, h, false, true));
            out.push(Atom::boxed(h, items));
        }
        if let (Grid::Outer, Some(_)) = (t.grid, grid) {
            out.push(Atom::Close);
        }
        // Body rows keep with the footer.
        if keep_footer > 0 && (n_rows > 0 || col_feet) {
            // The last body row is before TableEnd.
            if let Some(pos) = out.iter().rposition(|a| matches!(a, Atom::TableEnd))
                && let Some(Atom::Box { keep_next, .. }) = out[..pos].iter_mut().rev().find(|a| matches!(a, Atom::Box { .. })) {
                    *keep_next = true;
                }
        }
        Ok(out)
    }

    /// `$acc` with every accumulator at 0.
    pub fn blank_acc(&self) -> Value {
        let mut m = std::collections::BTreeMap::new();
        for n in &self.acc_names {
            let mut a = std::collections::BTreeMap::new();
            for k in ["page", "before", "to_date", "total"] {
                a.insert(k.to_owned(), Value::Num(rust_decimal::Decimal::ZERO));
            }
            m.insert(n.clone(), Value::obj(a));
        }
        Value::obj(m)
    }
}
