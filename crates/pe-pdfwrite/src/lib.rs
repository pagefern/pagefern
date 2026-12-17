//! Writes a laid-out template document as a PDF.
//!
//! The output depends only on the document: no clock, no random ids, no
//! hash-map order. Fonts are embedded as subsets (Type 0, Identity-H) with
//! a ToUnicode map, so text can be searched and copied; pictures are stored
//! once each; a letterhead page is copied in as a form.

use lopdf::{Dictionary, Document, Object, ObjectId, Stream, dictionary};
use pe_layout::{Asset, Dash, Doc, Glyph, Item, PdfStandard, Pixels, Rgba, Stroke};
use pe_text::{FontBook, FontId};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;

mod pdfa;

/// What the file says about itself.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// The render date (YYYY-MM-DD), written as the creation date.
    pub date: Option<String>,
    /// Who made the file, such as "Pagefern 0.4.0".
    pub producer: String,
}

/// The PDF bytes for `doc`.
pub fn write(doc: &Doc, book: &FontBook, opts: &Options) -> Result<Vec<u8>, String> {
    let mut w = Writer { pdf: Document::with_version("1.7"), fonts: BTreeMap::new(), alphas: BTreeMap::new(), xobjects: BTreeMap::new() };
    w.run(doc, book, opts)
}

/// Per font: the glyphs used and the text each stands for.
#[derive(Default)]
struct FontUse {
    glyphs: BTreeSet<u16>,
    text: BTreeMap<u16, String>,
}

struct Writer {
    pdf: Document,
    /// Font resource names by font.
    fonts: BTreeMap<FontId, String>,
    /// Graphics states for see-through colours, by alpha (fill, stroke).
    alphas: BTreeMap<(u8, u8), String>,
    /// Picture and form names by asset.
    xobjects: BTreeMap<usize, String>,
}

fn num(v: f32) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    if r == r.trunc() { format!("{}", r as i64) } else { format!("{r}") }
}

fn text_string(s: &str) -> Object {
    if s.is_ascii() {
        Object::string_literal(s.as_bytes().to_vec())
    } else {
        let mut b = vec![0xFEu8, 0xFF];
        b.extend(s.encode_utf16().flat_map(u16::to_be_bytes));
        Object::String(b, lopdf::StringFormat::Hexadecimal)
    }
}

fn utf16_hex(s: &str) -> String {
    s.encode_utf16().map(|u| format!("{u:04X}")).collect()
}

/// Glyphs of a text item by cluster: (start, end) indexes.
fn clusters(glyphs: &[Glyph]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < glyphs.len() {
        let mut j = i + 1;
        while j < glyphs.len() && glyphs[j].text.is_none() {
            j += 1;
        }
        out.push((i, j));
        i = j;
    }
    out
}

fn visit<'a>(items: &'a [Item], f: &mut dyn FnMut(&'a Item)) {
    for it in items {
        f(it);
        if let Item::Group { items, .. } = it {
            visit(items, f);
        }
    }
}

/// A rounded or square rectangle path, PDF coordinates (x, y bottom-left).
fn rect_path(s: &mut String, x: f32, y: f32, w: f32, h: f32, r: f32) {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    if r <= 0.01 {
        let _ = writeln!(s, "{} {} {} {} re", num(x), num(y), num(w), num(h));
        return;
    }
    let k = r * 0.552_284_8;
    let (x1, y1) = (x + w, y + h);
    let _ = writeln!(s, "{} {} m", num(x + r), num(y));
    let _ = writeln!(s, "{} {} l", num(x1 - r), num(y));
    let _ = writeln!(s, "{} {} {} {} {} {} c", num(x1 - r + k), num(y), num(x1), num(y + r - k), num(x1), num(y + r));
    let _ = writeln!(s, "{} {} l", num(x1), num(y1 - r));
    let _ = writeln!(s, "{} {} {} {} {} {} c", num(x1), num(y1 - r + k), num(x1 - r + k), num(y1), num(x1 - r), num(y1));
    let _ = writeln!(s, "{} {} l", num(x + r), num(y1));
    let _ = writeln!(s, "{} {} {} {} {} {} c", num(x + r - k), num(y1), num(x), num(y1 - r + k), num(x), num(y1 - r));
    let _ = writeln!(s, "{} {} l", num(x), num(y + r));
    let _ = writeln!(s, "{} {} {} {} {} {} c", num(x), num(y + r - k), num(x + r - k), num(y), num(x + r), num(y));
    s.push_str("h\n");
}

fn rgb(c: Rgba) -> String {
    format!("{} {} {}", num(c[0] as f32 / 255.0), num(c[1] as f32 / 255.0), num(c[2] as f32 / 255.0))
}

impl Writer {
    fn alpha(&mut self, fill: u8, stroke: u8) -> Option<String> {
        if fill == 255 && stroke == 255 {
            return None;
        }
        let n = self.alphas.len();
        Some(self.alphas.entry((fill, stroke)).or_insert_with(|| format!("GS{n}")).clone())
    }

    fn stroke_ops(&mut self, s: &mut String, st: &Stroke) {
        let _ = write!(s, "{} RG {} w ", rgb(st.color), num(st.width));
        match st.dash {
            Dash::Solid => s.push_str("[] 0 d 0 J\n"),
            Dash::Dashed => {
                let d = (st.width * 3.0).max(2.0);
                let _ = writeln!(s, "[{} {}] 0 d 0 J", num(d), num(d * 0.66));
            }
            Dash::Dotted => {
                let _ = writeln!(s, "[0 {}] 0 d 1 J", num((st.width * 2.0).max(1.5)));
            }
        }
    }

    /// Content for items on a page `ph` tall.
    fn items(&mut self, s: &mut String, items: &[Item], ph: f32, uses: &BTreeMap<FontId, FontUse>, book: &FontBook, annots: &mut Vec<Annot>) {
        for it in items {
            match it {
                Item::Text { font, size, color, glyphs } => {
                    let Some(name) = self.fonts.get(font).cloned() else { continue };
                    let f = book.font(*font);
                    let upem = f.upem;
                    let use_ = &uses[font];
                    s.push_str("q\n");
                    if let Some(gs) = self.alpha(color[3], 255) {
                        let _ = writeln!(s, "/{gs} gs");
                    }
                    let _ = writeln!(s, "{} rg BT /{name} {} Tf", rgb(*color), num(*size));
                    let mut open: Option<(f32, f32)> = None;
                    for (a, b) in clusters(glyphs) {
                        let text = glyphs[a].text.as_deref().unwrap_or("");
                        let plain = b - a == 1 && use_.text.get(&glyphs[a].id).map(String::as_str) == Some(text);
                        let marked = !plain && !text.is_empty();
                        if marked {
                            if open.take().is_some() {
                                s.push_str("] TJ\n");
                            }
                            let mut bytes = vec![0xFEu8, 0xFF];
                            bytes.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
                            let hex: String = bytes.iter().map(|b| format!("{b:02X}")).collect();
                            let _ = writeln!(s, "/Span <</ActualText <{hex}>>> BDC");
                        }
                        for g in &glyphs[a..b] {
                            let (x, y) = (g.x, ph - g.y);
                            match open {
                                Some((ox, oy)) if (oy - y).abs() < 0.001 => {
                                    let adj = (ox - x) * 1000.0 / size;
                                    if adj.abs() > 0.05 {
                                        let _ = write!(s, "{} ", num(adj));
                                    }
                                }
                                _ => {
                                    if open.take().is_some() {
                                        s.push_str("] TJ\n");
                                    }
                                    let _ = write!(s, "1 0 0 1 {} {} Tm [", num(x), num(y));
                                }
                            }
                            let _ = write!(s, "<{:04X}>", g.id);
                            open = Some((x + f.advance(g.id) as f32 * size / upem, y));
                        }
                        if marked {
                            if open.take().is_some() {
                                s.push_str("] TJ\n");
                            }
                            s.push_str("EMC\n");
                        }
                    }
                    if open.is_some() {
                        s.push_str("] TJ\n");
                    }
                    s.push_str("ET Q\n");
                }
                Item::Rect { x, y, w, h, fill, stroke, radius, sides } => {
                    s.push_str("q\n");
                    let (fa, sa) = (fill.map_or(255, |c| c[3]), stroke.map_or(255, |c| c.color[3]));
                    if let Some(gs) = self.alpha(fa, sa) {
                        let _ = writeln!(s, "/{gs} gs");
                    }
                    let (px, py) = (*x, ph - y - h);
                    if let Some(c) = fill {
                        let _ = writeln!(s, "{} rg", rgb(*c));
                        rect_path(s, px, py, *w, *h, *radius);
                        s.push_str("f\n");
                    }
                    if let Some(st) = stroke {
                        self.stroke_ops(s, st);
                        if sides.iter().all(|v| *v) {
                            rect_path(s, px, py, *w, *h, *radius);
                            s.push_str("S\n");
                        } else {
                            let (x1, y1) = (px + w, py + h);
                            let segs = [(px, y1, x1, y1), (x1, y1, x1, py), (px, py, x1, py), (px, py, px, y1)];
                            for (on, (a, b, c, d)) in sides.iter().zip(segs) {
                                if *on {
                                    let _ = writeln!(s, "{} {} m {} {} l S", num(a), num(b), num(c), num(d));
                                }
                            }
                        }
                    }
                    s.push_str("Q\n");
                }
                Item::Line { x1, y1, x2, y2, stroke } => {
                    s.push_str("q\n");
                    if let Some(gs) = self.alpha(255, stroke.color[3]) {
                        let _ = writeln!(s, "/{gs} gs");
                    }
                    self.stroke_ops(s, stroke);
                    let _ = writeln!(s, "{} {} m {} {} l S Q", num(*x1), num(ph - y1), num(*x2), num(ph - y2));
                }
                Item::Image { asset, x, y, w, h, clip } => {
                    let Some(name) = self.xobjects.get(asset).cloned() else { continue };
                    s.push_str("q\n");
                    if let Some([cx, cy, cw, ch]) = clip {
                        let _ = writeln!(s, "{} {} {} {} re W n", num(*cx), num(ph - cy - ch), num(*cw), num(*ch));
                    }
                    let _ = writeln!(s, "{} 0 0 {} {} {} cm /{name} Do Q", num(*w), num(*h), num(*x), num(ph - y - h));
                }
                Item::Pdf { asset, x, y, w, h } => {
                    let Some(name) = self.xobjects.get(asset).cloned() else { continue };
                    // The form is 1 × 1; its matrix maps the page into it.
                    let _ = writeln!(s, "q {} 0 0 {} {} {} cm /{name} Do Q", num(*w), num(*h), num(*x), num(ph - y - h));
                }
                Item::Link { x, y, w, h, uri } => annots.push(Annot::Link([*x, ph - y - h, *x + w, ph - y], uri.clone())),
                Item::Signature { x, y, w, h, name, reason, .. } => annots.push(Annot::Signature([*x, ph - y - h, *x + w, ph - y], name.clone(), reason.clone())),
                Item::Outline { .. } => {}
                Item::Group { items, rotate, center, opacity, clip } => {
                    s.push_str("q\n");
                    if *opacity < 1.0 {
                        let a = (opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
                        if let Some(gs) = self.alpha(a, a) {
                            let _ = writeln!(s, "/{gs} gs");
                        }
                    }
                    if *rotate != 0.0 {
                        let (cx, cy) = (center.0, ph - center.1);
                        let t = (-rotate).to_radians();
                        let (c, sn) = (t.cos(), t.sin());
                        let _ = writeln!(s, "1 0 0 1 {} {} cm {} {} {} {} 0 0 cm 1 0 0 1 {} {} cm", num(cx), num(cy), num(c), num(sn), num(-sn), num(c), num(-cx), num(-cy));
                    }
                    if let Some([cx, cy, cw, ch]) = clip {
                        let _ = writeln!(s, "{} {} {} {} re W n", num(*cx), num(ph - cy - ch), num(*cw), num(*ch));
                    }
                    self.items(s, items, ph, uses, book, annots);
                    s.push_str("Q\n");
                }
            }
        }
    }

    fn add_stream(&mut self, mut dict: Dictionary, data: Vec<u8>, compress: bool) -> ObjectId {
        // zlib's default level: lopdf's own compress() uses the best level,
        // which took most of the time of a render for a few percent of size.
        let data = match compress.then(|| deflate(&data)).flatten() {
            Some(z) if z.len() + 19 < data.len() => {
                dict.set("Filter", "FlateDecode");
                z
            }
            _ => data,
        };
        self.pdf.add_object(Stream::new(dict, data))
    }

    fn font_objects(&mut self, book: &FontBook, id: FontId, u: &FontUse, label: &str) -> Result<ObjectId, String> {
        let f = book.font(id);
        let (program, cff) = pe_text::embeddable(f.data(), f.index, &u.glyphs, label)?;
        let name = format!("{}+{}", pe_text::subset_tag(&u.glyphs), f.ps_name);
        let mut fd = Dictionary::new();
        if cff {
            fd.set("Subtype", Object::Name(b"OpenType".to_vec()));
        } else {
            fd.set("Length1", program.len() as i64);
        }
        let file = self.add_stream(fd, program, true);
        let s = 1000.0 / f.upem;
        let mut flags = 4;
        if f.italic {
            flags |= 64;
        }
        let mut descriptor = dictionary! {
            "Type" => "FontDescriptor",
            "FontName" => Object::Name(name.clone().into_bytes()),
            "Flags" => flags,
            "FontBBox" => f.bbox.iter().map(|v| Object::Integer((*v as f32 * s).round() as i64)).collect::<Vec<_>>(),
            "ItalicAngle" => Object::Real(f.italic_angle),
            "Ascent" => Object::Integer((f.ascent * 1000.0).round() as i64),
            "Descent" => Object::Integer((-f.descent * 1000.0).round() as i64),
            "CapHeight" => Object::Integer((f.cap_height * 1000.0).round() as i64),
            "StemV" => if f.bold { 120 } else { 80 },
        };
        descriptor.set(if cff { "FontFile3" } else { "FontFile2" }, Object::Reference(file));
        let descriptor = self.pdf.add_object(descriptor);
        let mut widths: Vec<Object> = Vec::new();
        for &g in &u.glyphs {
            widths.push((g as i64).into());
            widths.push(Object::Array(vec![Object::Integer((f.advance(g) as f32 * s).round() as i64)]));
        }
        let mut cid = dictionary! {
            "Type" => "Font",
            "Subtype" => if cff { "CIDFontType0" } else { "CIDFontType2" },
            "BaseFont" => Object::Name(name.clone().into_bytes()),
            "CIDSystemInfo" => dictionary! {
                "Registry" => Object::string_literal("Adobe"),
                "Ordering" => Object::string_literal("Identity"),
                "Supplement" => 0,
            },
            "FontDescriptor" => descriptor,
            "DW" => 0,
            "W" => widths,
        };
        if !cff {
            cid.set("CIDToGIDMap", "Identity");
        }
        let cid = self.pdf.add_object(cid);
        let mut cmap = String::from(
            "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
             /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
        );
        let entries: Vec<(&u16, &String)> = u.text.iter().filter(|(_, t)| !t.is_empty()).collect();
        for chunk in entries.chunks(100) {
            let _ = writeln!(cmap, "{} beginbfchar", chunk.len());
            for (g, t) in chunk {
                let _ = writeln!(cmap, "<{:04X}> <{}>", g, utf16_hex(t));
            }
            cmap.push_str("endbfchar\n");
        }
        cmap.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
        let cmap = self.add_stream(Dictionary::new(), cmap.into_bytes(), true);
        Ok(self.pdf.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type0",
            "BaseFont" => Object::Name(name.into_bytes()),
            "Encoding" => "Identity-H",
            "DescendantFonts" => vec![Object::Reference(cid)],
            "ToUnicode" => cmap,
        }))
    }

    fn image_object(&mut self, img: &pe_layout::ImageData) -> ObjectId {
        let (w, h) = (img.width as i64, img.height as i64);
        match &img.pixels {
            Pixels::Jpeg { data, gray } => {
                let d = dictionary! {
                    "Type" => "XObject", "Subtype" => "Image", "Width" => w, "Height" => h,
                    "ColorSpace" => if *gray { "DeviceGray" } else { "DeviceRGB" },
                    "BitsPerComponent" => 8, "Filter" => "DCTDecode",
                };
                self.add_stream(d, data.clone(), false)
            }
            Pixels::Raw { samples, gray, alpha } => {
                let mut d = dictionary! {
                    "Type" => "XObject", "Subtype" => "Image", "Width" => w, "Height" => h,
                    "ColorSpace" => if *gray { "DeviceGray" } else { "DeviceRGB" },
                    "BitsPerComponent" => 8,
                };
                if let Some(a) = alpha {
                    let m = dictionary! {
                        "Type" => "XObject", "Subtype" => "Image", "Width" => w, "Height" => h,
                        "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8,
                    };
                    let mask = self.add_stream(m, a.clone(), true);
                    d.set("SMask", mask);
                }
                self.add_stream(d, samples.clone(), true)
            }
        }
    }

    /// Copies page `page` (from 1) of a PDF in as a form one unit square.
    fn form_object(&mut self, data: &[u8], page: u32) -> Result<ObjectId, String> {
        let src = Document::load_mem(data).map_err(|e| format!("the letterhead PDF could not be read ({e})"))?;
        let pages = src.get_pages();
        let pid = *pages.get(&page.max(1)).ok_or_else(|| format!("the letterhead PDF has no page {page}"))?;
        let content = src.get_page_content(pid).map_err(|e| format!("the letterhead page could not be read ({e})"))?;
        // Resources and media box may be on the page or its parents.
        let mut resources = None;
        let mut media = None;
        let mut cur = Some(pid);
        while let Some(id) = cur {
            let Ok(d) = src.get_dictionary(id) else { break };
            if resources.is_none() {
                resources = d.get(b"Resources").ok().cloned();
            }
            if media.is_none() {
                media = d.get(b"MediaBox").ok().cloned();
            }
            cur = d.get(b"Parent").ok().and_then(|p| p.as_reference().ok());
        }
        let deref = |o: Object| -> Object {
            match o {
                Object::Reference(r) => src.get_object(r).cloned().unwrap_or(Object::Null),
                o => o,
            }
        };
        let media: Vec<f32> = match media.map(deref) {
            Some(Object::Array(a)) => a.iter().filter_map(|v| v.as_float().ok()).collect(),
            _ => vec![0.0, 0.0, 612.0, 792.0],
        };
        let [x0, y0, x1, y1] = <[f32; 4]>::try_from(media.as_slice()).unwrap_or([0.0, 0.0, 612.0, 792.0]);
        let (bw, bh) = ((x1 - x0).max(1.0), (y1 - y0).max(1.0));
        let mut map = HashMap::new();
        let res = match resources {
            Some(r) => copy(&src, &r, &mut self.pdf, &mut map),
            None => Object::Dictionary(Dictionary::new()),
        };
        let d = dictionary! {
            "Type" => "XObject",
            "Subtype" => "Form",
            "BBox" => vec![Object::Real(x0), Object::Real(y0), Object::Real(x1), Object::Real(y1)],
            "Matrix" => vec![Object::Real(1.0 / bw), 0.into(), 0.into(), Object::Real(1.0 / bh), Object::Real(-x0 / bw), Object::Real(-y0 / bh)],
            "Resources" => res,
        };
        Ok(self.add_stream(d, content, true))
    }

    fn run(&mut self, doc: &Doc, book: &FontBook, opts: &Options) -> Result<Vec<u8>, String> {
        // What every font is used for.
        let mut uses: BTreeMap<FontId, FontUse> = BTreeMap::new();
        for p in &doc.pages {
            visit(&p.items, &mut |it| {
                if let Item::Text { font, glyphs, .. } = it {
                    let u = uses.entry(*font).or_default();
                    for (a, b) in clusters(glyphs) {
                        for g in &glyphs[a..b] {
                            u.glyphs.insert(g.id);
                        }
                        if let Some(t) = &glyphs[a].text
                            && b - a == 1 {
                                u.text.entry(glyphs[a].id).or_insert_with(|| t.to_string());
                            }
                    }
                }
            });
        }
        // A glyph met only inside clusters still maps to its own letter.
        for (id, u) in uses.iter_mut() {
            let face = book.font(*id).face();
            let missing: Vec<u16> = u.glyphs.iter().filter(|g| !u.text.contains_key(g)).copied().collect();
            if missing.is_empty() {
                continue;
            }
            let mut by_glyph: BTreeMap<u16, char> = BTreeMap::new();
            if let Some(t) = face.tables().cmap {
                for st in t.subtables {
                    if !st.is_unicode() {
                        continue;
                    }
                    st.codepoints(|c| {
                        if let (Some(ch), Some(g)) = (char::from_u32(c), st.glyph_index(c))
                            && missing.contains(&g.0) {
                                by_glyph.entry(g.0).or_insert(ch);
                            }
                    });
                }
            }
            for (g, c) in by_glyph {
                u.text.insert(g, c.to_string());
            }
        }
        let mut font_dict = Dictionary::new();
        for (i, (id, u)) in uses.iter().enumerate() {
            let label = book.font(*id).family.clone();
            let oid = self.font_objects(book, *id, u, &label)?;
            let name = format!("F{i}");
            font_dict.set(name.clone(), oid);
            self.fonts.insert(*id, name);
        }
        // Pictures and letterhead pages that are drawn.
        let mut used_assets = BTreeSet::new();
        for p in &doc.pages {
            visit(&p.items, &mut |it| {
                if let Item::Image { asset, .. } | Item::Pdf { asset, .. } = it {
                    used_assets.insert(*asset);
                }
            });
        }
        let mut xo = Dictionary::new();
        for a in used_assets {
            let (oid, name) = match &doc.assets[a] {
                Asset::Image(img) => (self.image_object(img), format!("Im{a}")),
                Asset::Pdf { data, page } => (self.form_object(data, *page)?, format!("Fm{a}")),
            };
            xo.set(name.clone(), oid);
            self.xobjects.insert(a, name);
        }
        // Pages.
        let pages_id = self.pdf.new_object_id();
        let mut kids = Vec::new();
        let mut page_ids = Vec::new();
        let mut sig_fields = Vec::new();
        let mut sig_names = BTreeSet::new();
        for p in &doc.pages {
            let id = self.pdf.new_object_id();
            let mut s = String::new();
            let mut annots = Vec::new();
            self.items(&mut s, &p.items, p.height, &uses, book, &mut annots);
            let contents = self.add_stream(Dictionary::new(), s.into_bytes(), true);
            let mut d = dictionary! {
                "Type" => "Page",
                "Parent" => pages_id,
                "MediaBox" => vec![0.into(), 0.into(), Object::Real(p.width), Object::Real(p.height)],
                "Contents" => contents,
            };
            if !annots.is_empty() {
                let mut a = Vec::new();
                for an in annots {
                    let o = match an {
                        Annot::Link(r, uri) => dictionary! {
                            "Type" => "Annot",
                            "Subtype" => "Link",
                            "Rect" => r.iter().map(|v| Object::Real(*v)).collect::<Vec<_>>(),
                            "Border" => vec![0.into(), 0.into(), 0.into()],
                            "F" => 4,
                            "A" => dictionary! { "S" => "URI", "URI" => Object::string_literal(uri.into_bytes()) },
                        },
                        Annot::Signature(r, name, tip) => {
                            // Field names are unique in a form: a field in a
                            // repeat gets _2, _3 and so on.
                            let name = (1..).map(|n| if n == 1 { name.clone() } else { format!("{name}_{n}") }).find(|n| !sig_names.contains(n)).expect("a free name");
                            sig_names.insert(name.clone());
                            // An empty appearance, which PDF/A asks every
                            // widget to have.
                            let (w, h) = ((r[2] - r[0]).max(1.0), (r[3] - r[1]).max(1.0));
                            let ap = self.add_stream(
                                dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), Object::Real(w), Object::Real(h)] },
                                Vec::new(),
                                false,
                            );
                            let mut f = dictionary! {
                                "Type" => "Annot",
                                "Subtype" => "Widget",
                                "FT" => "Sig",
                                "T" => text_string(&name),
                                "Rect" => r.iter().map(|v| Object::Real(*v)).collect::<Vec<_>>(),
                                "F" => 4,
                                "P" => id,
                                "AP" => dictionary! { "N" => ap },
                            };
                            if let Some(t) = tip {
                                f.set("TU", text_string(&t));
                            }
                            let fid = self.pdf.add_object(f);
                            sig_fields.push(Object::Reference(fid));
                            a.push(Object::Reference(fid));
                            continue;
                        }
                    };
                    a.push(Object::Reference(self.pdf.add_object(o)));
                }
                d.set("Annots", a);
            }
            self.pdf.objects.insert(id, Object::Dictionary(d));
            kids.push(Object::Reference(id));
            page_ids.push(id);
        }
        let mut gs = Dictionary::new();
        for ((f, s), name) in &self.alphas {
            gs.set(name.clone(), dictionary! { "Type" => "ExtGState", "ca" => Object::Real(*f as f32 / 255.0), "CA" => Object::Real(*s as f32 / 255.0) });
        }
        let mut res = dictionary! { "Font" => font_dict, "XObject" => xo, "ExtGState" => gs };
        res.set("ProcSet", vec![Object::Name(b"PDF".to_vec()), Object::Name(b"Text".to_vec()), Object::Name(b"ImageB".to_vec()), Object::Name(b"ImageC".to_vec())]);
        let res_id = self.pdf.add_object(res);
        let count = kids.len() as i64;
        self.pdf.objects.insert(pages_id, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count, "Resources" => res_id }));
        let mut catalog = dictionary! { "Type" => "Catalog", "Pages" => pages_id, "ViewerPreferences" => dictionary! { "DisplayDocTitle" => true } };
        // Bookmarks.
        if !doc.bookmarks.is_empty() {
            let outlines = self.pdf.new_object_id();
            let ids: Vec<ObjectId> = doc.bookmarks.iter().map(|_| self.pdf.new_object_id()).collect();
            for (i, b) in doc.bookmarks.iter().enumerate() {
                let page = page_ids.get(b.page).copied().unwrap_or(page_ids[0]);
                let h = doc.pages.get(b.page).map_or(0.0, |p| p.height);
                let mut d = dictionary! {
                    "Title" => text_string(&b.title),
                    "Parent" => outlines,
                    "Dest" => vec![Object::Reference(page), Object::Name(b"XYZ".to_vec()), Object::Null, Object::Real(h - b.y), Object::Null],
                };
                if i > 0 {
                    d.set("Prev", ids[i - 1]);
                }
                if i + 1 < ids.len() {
                    d.set("Next", ids[i + 1]);
                }
                self.pdf.objects.insert(ids[i], Object::Dictionary(d));
            }
            self.pdf.objects.insert(outlines, Object::Dictionary(dictionary! { "Type" => "Outlines", "First" => ids[0], "Last" => ids[ids.len() - 1], "Count" => ids.len() as i64 }));
            catalog.set("Outlines", outlines);
            catalog.set("PageMode", "UseOutlines");
        }
        // The render date as a PDF date, D:YYYYMMDDHHmmSSZ.
        let pdf_date = opts.date.as_ref().and_then(|d| {
            let digits: String = d.chars().filter(char::is_ascii_digit).take(14).collect();
            (digits.len() >= 8).then(|| format!("D:{digits:0<14}Z"))
        });
        // Attached files.
        if !doc.meta.attachments.is_empty() {
            let mut sorted: Vec<&(String, Vec<u8>, String, String)> = doc.meta.attachments.iter().collect();
            sorted.sort_by(|a, b| a.0.cmp(&b.0));
            let mut names = Vec::new();
            let mut af = Vec::new();
            for (name, content, mime, rel) in sorted {
                let mut params = dictionary! { "Size" => content.len() as i64 };
                if let Some(t) = &pdf_date {
                    params.set("ModDate", Object::string_literal(t.clone()));
                }
                let mut d = dictionary! { "Type" => "EmbeddedFile", "Params" => params };
                // The writer escapes the / itself.
                d.set("Subtype", Object::Name(mime.clone().into_bytes()));
                let ef = self.add_stream(d, content.clone(), true);
                let rel = match rel.to_ascii_lowercase().as_str() {
                    "source" => "Source",
                    "data" => "Data",
                    "alternative" => "Alternative",
                    "supplement" => "Supplement",
                    _ => "Unspecified",
                };
                let spec = self.pdf.add_object(dictionary! {
                    "Type" => "Filespec",
                    "F" => text_string(name),
                    "UF" => text_string(name),
                    "Desc" => text_string(name),
                    "EF" => dictionary! { "F" => ef },
                    "AFRelationship" => rel,
                });
                names.push(text_string(name));
                names.push(Object::Reference(spec));
                af.push(Object::Reference(spec));
            }
            catalog.set("Names", dictionary! { "EmbeddedFiles" => dictionary! { "Names" => names } });
            catalog.set("AF", af);
        }
        // PDF/A: an sRGB output intent and XMP metadata naming the part.
        let part = match doc.meta.standard {
            PdfStandard::None => None,
            PdfStandard::PdfA2b => Some(2),
            PdfStandard::PdfA3b => Some(3),
        };
        if let Some(part) = part {
            if part == 2 && !doc.meta.attachments.is_empty() {
                return Err("PDF/A-2b files can't carry attached files; use pdf-a-3b".into());
            }
            let icc = self.add_stream(dictionary! { "N" => 3, "Alternate" => "DeviceRGB" }, pdfa::srgb_icc(), true);
            catalog.set(
                "OutputIntents",
                vec![Object::Dictionary(dictionary! {
                    "Type" => "OutputIntent",
                    "S" => "GTS_PDFA1",
                    "OutputConditionIdentifier" => Object::string_literal("sRGB IEC61966-2.1"),
                    "Info" => Object::string_literal("sRGB IEC61966-2.1"),
                    "RegistryName" => Object::string_literal("http://www.color.org"),
                    "DestOutputProfile" => icc,
                })],
            );
            let m = &doc.meta;
            let producer = (!opts.producer.is_empty()).then_some(opts.producer.as_str());
            let x = pdfa::xmp(&pdfa::Xmp {
                part,
                title: m.title.as_deref(),
                author: m.author.as_deref(),
                subject: m.subject.as_deref(),
                keywords: m.keywords.as_deref(),
                producer,
                date: pdf_date.as_deref(),
            });
            // PDF/A wants the metadata readable without decoding.
            let meta = self.add_stream(dictionary! { "Type" => "Metadata", "Subtype" => "XML" }, x.into_bytes(), false);
            catalog.set("Metadata", meta);
        }
        if !sig_fields.is_empty() {
            catalog.set("AcroForm", dictionary! { "Fields" => sig_fields });
        }
        let catalog = self.pdf.add_object(catalog);
        self.pdf.trailer.set("Root", catalog);
        // Information.
        let m = &doc.meta;
        let mut info = Dictionary::new();
        for (k, v) in [("Title", &m.title), ("Author", &m.author), ("Subject", &m.subject), ("Keywords", &m.keywords)] {
            if let Some(v) = v {
                info.set(k, text_string(v));
            }
        }
        if !opts.producer.is_empty() {
            info.set("Producer", text_string(&opts.producer));
            info.set("Creator", text_string(&opts.producer));
        }
        if let Some(s) = &pdf_date {
            info.set("CreationDate", Object::string_literal(s.clone()));
            info.set("ModDate", Object::string_literal(s.clone()));
        }
        let info = self.pdf.add_object(info);
        self.pdf.trailer.set("Info", info);
        // A file id from the content, so the same input gives the same file.
        let mut body = Vec::new();
        self.pdf.save_to(&mut body).map_err(|e| format!("could not write the PDF ({e})"))?;
        let id = fingerprint(&body);
        self.pdf.trailer.set("ID", vec![Object::String(id.clone(), lopdf::StringFormat::Hexadecimal), Object::String(id, lopdf::StringFormat::Hexadecimal)]);
        let mut out = Vec::new();
        self.pdf.save_to(&mut out).map_err(|e| format!("could not write the PDF ({e})"))?;
        Ok(out)
    }
}

/// 16 bytes from two FNV-1a passes.
fn fingerprint(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(16);
    for seed in [0xcbf2_9ce4_8422_2325u64, 0x8422_2325_cbf2_9ce4] {
        let mut h = seed;
        for x in b {
            h = (h ^ *x as u64).wrapping_mul(0x100_0000_01b3);
        }
        out.extend(h.to_be_bytes());
    }
    out
}

/// Copies an object and everything it refers to from `src` into `dst`.
fn copy(src: &Document, o: &Object, dst: &mut Document, map: &mut HashMap<ObjectId, ObjectId>) -> Object {
    match o {
        Object::Reference(r) => {
            if let Some(n) = map.get(r) {
                return Object::Reference(*n);
            }
            let n = dst.new_object_id();
            map.insert(*r, n);
            let obj = src.get_object(*r).cloned().unwrap_or(Object::Null);
            let c = copy(src, &obj, dst, map);
            dst.objects.insert(n, c);
            Object::Reference(n)
        }
        Object::Array(a) => Object::Array(a.iter().map(|v| copy(src, v, dst, map)).collect()),
        Object::Dictionary(d) => Object::Dictionary(copy_dict(src, d, dst, map)),
        Object::Stream(s) => {
            let mut s2 = Stream::new(copy_dict(src, &s.dict, dst, map), s.content.clone());
            s2.allows_compression = false;
            Object::Stream(s2)
        }
        o => o.clone(),
    }
}

fn copy_dict(src: &Document, d: &Dictionary, dst: &mut Document, map: &mut HashMap<ObjectId, ObjectId>) -> Dictionary {
    let mut out = Dictionary::new();
    for (k, v) in d.iter() {
        if k.as_slice() == b"Parent" || k.as_slice() == b"P" {
            continue;
        }
        out.set(k.clone(), copy(src, v, dst, map));
    }
    out
}

/// `data` compressed with zlib at the default level.
fn deflate(data: &[u8]) -> Option<Vec<u8>> {
    use std::io::Write;
    let mut z = flate2::write::ZlibEncoder::new(Vec::with_capacity(data.len() / 2), flate2::Compression::default());
    z.write_all(data).ok()?;
    z.finish().ok()
}

/// An annotation of a page: its rectangle in PDF points (left, bottom,
/// right, top) and what it holds.
enum Annot {
    Link([f32; 4], String),
    /// An empty signature field: its name and a tooltip.
    Signature([f32; 4], String, Option<String>),
}
