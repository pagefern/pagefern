//! Lays out a Pagefern template and its data on pages.
//!
//! [`layout`] runs the blocks of the body into a flow of atoms (lines of
//! text, table rows, pictures, rows of columns, gaps and markers for page
//! breaks and frames), fills pages from them by the keep and break rules,
//! repeats table headers and adds carried and brought forward rows at
//! breaks, then lays out headers, footers and fixed content once the
//! page count and page totals are known. The result, a [`Doc`], is a list
//! of drawing items per page that `pe-pdfwrite` writes as PDF.

mod assets;
pub mod barcode;
mod flow;
mod paginate;
mod style;
mod table;
mod text;

pub use assets::{Assets, ImageData, NoAssets, Pixels, decode_image};
pub use pe_template::model::PdfStandard;

use pe_template::model::{Diag, Template};
use pe_template::{Data, Scope};
use pe_text::{FontBook, FontId};
use std::collections::HashMap;
use std::sync::Arc;

/// Red, green, blue, alpha.
pub type Rgba = [u8; 4];

/// A glyph placed on the page: pen position of its baseline, y down.
#[derive(Debug, Clone, PartialEq)]
pub struct Glyph {
    pub id: u16,
    pub x: f32,
    pub y: f32,
    /// The text its cluster stands for, on a cluster's first glyph.
    pub text: Option<Box<str>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Dash {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    pub width: f32,
    pub color: Rgba,
    pub dash: Dash,
}

/// One thing drawn on a page. Coordinates are points from the page's
/// top-left corner, y down.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Text { font: FontId, size: f32, color: Rgba, glyphs: Vec<Glyph> },
    Rect { x: f32, y: f32, w: f32, h: f32, fill: Option<Rgba>, stroke: Option<Stroke>, radius: f32, sides: [bool; 4] },
    Line { x1: f32, y1: f32, x2: f32, y2: f32, stroke: Stroke },
    Image { asset: usize, x: f32, y: f32, w: f32, h: f32, clip: Option<[f32; 4]> },
    /// A page of a PDF (a letterhead) drawn over the box.
    Pdf { asset: usize, x: f32, y: f32, w: f32, h: f32 },
    Link { x: f32, y: f32, w: f32, h: f32, uri: String },
    /// An empty signature field.
    Signature { x: f32, y: f32, w: f32, h: f32, name: String, reason: Option<String>, location: Option<String> },
    /// Items drawn together: turned `rotate` degrees (clockwise) about
    /// `center`, see-through by `opacity`, cut to `clip` (before turning).
    Group { items: Vec<Item>, rotate: f32, center: (f32, f32), opacity: f32, clip: Option<[f32; 4]> },
    /// Where a template block landed (its path), for the designer. Only
    /// made by [`layout_traced`]; never drawn.
    Outline { path: Arc<str>, x: f32, y: f32, w: f32, h: f32 },
}

impl Item {
    pub fn translate(&mut self, dx: f32, dy: f32) {
        match self {
            Item::Text { glyphs, .. } => {
                for g in glyphs {
                    g.x += dx;
                    g.y += dy;
                }
            }
            Item::Rect { x, y, .. } | Item::Image { x, y, .. } | Item::Pdf { x, y, .. } | Item::Link { x, y, .. } | Item::Signature { x, y, .. } | Item::Outline { x, y, .. } => {
                *x += dx;
                *y += dy;
            }
            Item::Line { x1, y1, x2, y2, .. } => {
                *x1 += dx;
                *x2 += dx;
                *y1 += dy;
                *y2 += dy;
            }
            Item::Group { items, center, clip, .. } => {
                for i in items {
                    i.translate(dx, dy);
                }
                center.0 += dx;
                center.1 += dy;
                if let Some(c) = clip {
                    c[0] += dx;
                    c[1] += dy;
                }
            }
        }
        if let Item::Image { clip: Some(c), .. } = self {
            c[0] += dx;
            c[1] += dy;
        }
    }

    /// Scales about (ox, oy).
    pub fn scale(&mut self, s: f32, ox: f32, oy: f32) {
        let px = |v: &mut f32| *v = ox + (*v - ox) * s;
        let py = |v: &mut f32| *v = oy + (*v - oy) * s;
        match self {
            Item::Text { size, glyphs, .. } => {
                *size *= s;
                for g in glyphs {
                    px(&mut g.x);
                    py(&mut g.y);
                }
            }
            Item::Rect { x, y, w, h, stroke, radius, .. } => {
                px(x);
                py(y);
                *w *= s;
                *h *= s;
                *radius *= s;
                if let Some(st) = stroke {
                    st.width *= s;
                }
            }
            Item::Image { x, y, w, h, clip, .. } => {
                px(x);
                py(y);
                *w *= s;
                *h *= s;
                if let Some(c) = clip {
                    px(&mut c[0]);
                    py(&mut c[1]);
                    c[2] *= s;
                    c[3] *= s;
                }
            }
            Item::Pdf { x, y, w, h, .. } | Item::Link { x, y, w, h, .. } | Item::Signature { x, y, w, h, .. } | Item::Outline { x, y, w, h, .. } => {
                px(x);
                py(y);
                *w *= s;
                *h *= s;
            }
            Item::Line { x1, y1, x2, y2, stroke } => {
                px(x1);
                px(x2);
                py(y1);
                py(y2);
                stroke.width *= s;
            }
            Item::Group { items, center, clip, .. } => {
                for i in items {
                    i.scale(s, ox, oy);
                }
                px(&mut center.0);
                py(&mut center.1);
                if let Some(c) = clip {
                    px(&mut c[0]);
                    py(&mut c[1]);
                    c[2] *= s;
                    c[3] *= s;
                }
            }
        }
    }
}

/// A picture or PDF page the document uses, stored once.
#[derive(Debug, Clone)]
pub enum Asset {
    Image(Arc<ImageData>),
    Pdf { data: Arc<Vec<u8>>, page: u32 },
}

#[derive(Debug, Clone, Default)]
pub struct PageOut {
    pub width: f32,
    pub height: f32,
    pub items: Vec<Item>,
}

/// A bookmark: title, page (from 0), y on the page.
#[derive(Debug, Clone, PartialEq)]
pub struct Bookmark {
    pub title: String,
    pub page: usize,
    pub y: f32,
    pub level: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Meta {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub keywords: Option<String>,
    pub standard: PdfStandard,
    /// (file name, content, mime type, relationship)
    pub attachments: Vec<(String, Vec<u8>, String, String)>,
}

/// A laid-out document.
#[derive(Debug, Clone)]
pub struct Doc {
    pub pages: Vec<PageOut>,
    pub assets: Vec<Asset>,
    pub bookmarks: Vec<Bookmark>,
    pub meta: Meta,
    /// Things that went wrong but did not stop the render.
    pub warnings: Vec<Diag>,
}

impl Doc {
    /// Adds `other`'s pages after this document's, for one file made of
    /// several renders. Both must have been laid out with the same fonts.
    /// The title and other details stay this document's.
    pub fn append(&mut self, other: Doc) {
        fn shift(items: &mut [Item], by: usize) {
            for i in items {
                match i {
                    Item::Image { asset, .. } | Item::Pdf { asset, .. } => *asset += by,
                    Item::Group { items, .. } => shift(items, by),
                    _ => {}
                }
            }
        }
        let (assets, pages) = (self.assets.len(), self.pages.len());
        for mut p in other.pages {
            shift(&mut p.items, assets);
            self.pages.push(p);
        }
        self.assets.extend(other.assets);
        self.bookmarks.extend(other.bookmarks.into_iter().map(|b| Bookmark { page: b.page + pages, ..b }));
        self.warnings.extend(other.warnings);
    }
}

/// Lays out `t` with `data`. Fonts the template packs must already be in
/// `book`. Fails with the first problem that stops the render.
pub fn layout(t: &Template, data: &Data, book: &FontBook, assets: &dyn Assets) -> Result<Doc, Vec<Diag>> {
    run(Cx::new(t, data, book, assets))
}

/// Like [`layout`], and also marks where each block landed with
/// [`Item::Outline`] items (one per piece of the block, so a block over a
/// page break or repeated for each item has several). The pages are
/// otherwise the same as [`layout`]'s.
pub fn layout_traced(t: &Template, data: &Data, book: &FontBook, assets: &dyn Assets) -> Result<Doc, Vec<Diag>> {
    let mut cx = Cx::new(t, data, book, assets);
    cx.trace = true;
    run(cx)
}

/// Removes [`Item::Outline`] items, so a traced layout can be written.
pub fn strip_outlines(doc: &mut Doc) {
    fn strip(items: &mut Vec<Item>) {
        items.retain(|i| !matches!(i, Item::Outline { .. }));
        for i in items {
            if let Item::Group { items, .. } = i {
                strip(items);
            }
        }
    }
    for p in &mut doc.pages {
        strip(&mut p.items);
    }
}

fn run(mut cx: Cx) -> Result<Doc, Vec<Diag>> {
    let r = cx.run();
    match r {
        Ok(doc) => Ok(doc),
        Err(d) => Err(vec![d]),
    }
}

/// Everything a layout run carries.
pub(crate) struct Cx<'t> {
    pub t: &'t Template,
    pub data: &'t Data,
    pub book: &'t FontBook,
    pub assets: &'t dyn Assets,
    pub warnings: Vec<Diag>,
    pub asset_ids: HashMap<String, usize>,
    pub doc_assets: Vec<Asset>,
    /// Tables with carried/brought forward rows, by table number.
    pub tables: Vec<table::TableCont<'t>>,
    /// Accumulator values seen by bands: per page, per accumulator.
    pub acc_names: Vec<String>,
    /// Mark where blocks land (see [`layout_traced`]).
    pub trace: bool,
    /// Height, margins included, that the next block laid out must reach
    /// at least (a grid cell stretched to its line's tallest cell).
    pub stretch: Option<f32>,
}

pub(crate) type R<T> = Result<T, Diag>;

impl<'t> Cx<'t> {
    fn new(t: &'t Template, data: &'t Data, book: &'t FontBook, assets: &'t dyn Assets) -> Cx<'t> {
        Cx {
            t,
            data,
            book,
            assets,
            warnings: Vec::new(),
            asset_ids: HashMap::new(),
            doc_assets: Vec::new(),
            tables: Vec::new(),
            acc_names: t.accumulators.iter().map(|a| a.name.clone()).collect(),
            trace: false,
            stretch: None,
        }
    }

    pub fn warn(&mut self, path: &str, message: impl Into<String>) {
        let d = Diag::new("W-LAYOUT", path, message);
        if !self.warnings.contains(&d) {
            self.warnings.push(d);
        }
    }

    pub fn eval_err(path: &str, e: pe_template::EvalError) -> Diag {
        Diag::new(e.code, path, e.message)
    }

    pub fn text(&self, tpl: &pe_template::Tpl, s: &Scope, path: &str) -> R<String> {
        self.data.text(tpl, s).map_err(|e| Cx::eval_err(path, e))
    }

    pub fn test(&self, e: &pe_template::Expr, s: &Scope, path: &str) -> R<bool> {
        self.data.test(e, s).map_err(|e| Cx::eval_err(path, e))
    }

    /// The asset for `src` (a picture), loaded once.
    pub fn image(&mut self, src: &str) -> Result<(usize, Arc<ImageData>), String> {
        let key = format!("img:{src}");
        if let Some(&i) = self.asset_ids.get(&key)
            && let Asset::Image(d) = &self.doc_assets[i] {
                return Ok((i, d.clone()));
            }
        let d = self.assets.image(src)?;
        // The same picture under two names is still stored once.
        let same = self.doc_assets.iter().position(|a| matches!(a, Asset::Image(x) if Arc::ptr_eq(x, &d)));
        let i = same.unwrap_or_else(|| {
            self.doc_assets.push(Asset::Image(d.clone()));
            self.doc_assets.len() - 1
        });
        self.asset_ids.insert(key, i);
        Ok((i, d))
    }

    pub fn pdf_page(&mut self, src: &str, page: u32) -> Result<usize, String> {
        let key = format!("pdf:{page}:{src}");
        if let Some(&i) = self.asset_ids.get(&key) {
            return Ok(i);
        }
        let d = self.assets.pdf(src)?;
        self.doc_assets.push(Asset::Pdf { data: d, page });
        let i = self.doc_assets.len() - 1;
        self.asset_ids.insert(key, i);
        Ok(i)
    }

    fn meta(&mut self) -> R<Meta> {
        let p = &self.t.options.pdf;
        let s = Scope::root();
        let get = |cx: &Cx, t: &Option<pe_template::Tpl>, k: &str| -> R<Option<String>> {
            match t {
                Some(t) => cx.text(t, &s, &format!("options.pdf.{k}")).map(|v| Some(v).filter(|v| !v.is_empty())),
                None => Ok(None),
            }
        };
        let mut m = Meta {
            title: get(self, &p.title, "title")?,
            author: get(self, &p.author, "author")?,
            subject: get(self, &p.subject, "subject")?,
            keywords: get(self, &p.keywords, "keywords")?,
            standard: p.standard,
            attachments: Vec::new(),
        };
        if m.title.is_none() && !self.t.name.is_empty() {
            m.title = Some(self.t.name.clone());
        }
        if p.standard == PdfStandard::PdfA2b && !p.attachments.is_empty() {
            return Err(Diag::new("E-TPL", "options.pdf.standard", "PDF/A-2b files can't carry attached files; use pdf-a-3b to attach them"));
        }
        for (i, a) in p.attachments.iter().enumerate() {
            let path = format!("options.pdf.attachments[{i}]");
            let name = self.text(&a.name, &s, &path)?;
            let content = self.text(&a.content, &s, &path)?;
            m.attachments.push((name, content.into_bytes(), a.mime.clone(), a.relationship.clone()));
        }
        Ok(m)
    }

    fn run(&mut self) -> R<Doc> {
        let meta = self.meta()?;
        let (pages, bookmarks) = paginate::run(self)?;
        fn notdef(items: &[Item]) -> Option<String> {
            items.iter().find_map(|i| match i {
                Item::Text { glyphs, .. } => glyphs.iter().find(|g| g.id == 0).map(|g| g.text.as_deref().unwrap_or("?").to_owned()),
                Item::Group { items, .. } => notdef(items),
                _ => None,
            })
        }
        if let Some(t) = pages.iter().find_map(|p| notdef(&p.items)) {
            let why = if meta.standard != PdfStandard::None { "; PDF/A doesn't allow that either" } else { "" };
            self.warn("", format!("no font in the template has a letter in {t:?}, so it shows as an empty box{why}. Pack a font that has it"));
        }
        if meta.standard != PdfStandard::None && self.doc_assets.iter().any(|a| matches!(a, Asset::Pdf { .. })) {
            self.warn("page.background.pdf", "the letterhead PDF is copied in as it is, so the file is only PDF/A if the letterhead's page also meets PDF/A");
        }
        Ok(Doc { pages, assets: std::mem::take(&mut self.doc_assets), bookmarks, meta, warnings: std::mem::take(&mut self.warnings) })
    }
}
