//! Pictures and drawn marks placed on a page: photos, logos, scanned
//! signatures, signatures drawn with the mouse or a pen, and names typed in a
//! handwriting font. Each lands in a rectangle on the page as shown.
//!
//! The public helpers here are for the app: reading a picture to show it
//! while it is placed, clearing the paper from a photographed signature,
//! finding handwriting fonts on the computer, turning a typed name into
//! outlines, and drawing outlines for a preview.

use crate::edit::Geom;
use crate::{PageRect, RenderError, Result};
use image::{ImageDecoder, ImageReader, metadata::Orientation};
use pdfium_render::prelude::*;
use std::ffi::c_void;
use std::io::Cursor;
use std::os::raw::{c_int, c_uchar, c_ulong};
use std::path::{Path, PathBuf};

/// The largest picture accepted, in pixels (a 50 megapixel photo).
pub const MAX_PICTURE_PIXELS: u64 = 50_000_000;
/// The most points a drawing may have.
pub const MAX_INK_POINTS: usize = 200_000;

const FILL_WINDING: c_int = 2;
const LINE_ROUND: c_int = 1;

fn err(msg: impl Into<String>) -> RenderError {
    RenderError::Pdfium(msg.into())
}

/// A picture read from a PNG or JPEG file, turned upright, as RGBA rows.
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

fn reader(data: &[u8]) -> Result<ImageReader<Cursor<&[u8]>>> {
    let r = ImageReader::new(Cursor::new(data)).with_guessed_format().map_err(|e| err(format!("can't read the picture: {e}")))?;
    match r.format() {
        Some(image::ImageFormat::Png | image::ImageFormat::Jpeg) => Ok(r),
        _ => Err(err("only PNG and JPEG pictures can be added")),
    }
}

/// Whether `data` is a JPEG file (kept as it is in the PDF).
fn is_jpeg(data: &[u8]) -> bool {
    data.starts_with(&[0xFF, 0xD8, 0xFF])
}

/// The size of the picture in `data` as it should be shown (a photo taken
/// sideways counts as turned), in pixels.
pub fn picture_size(data: &[u8]) -> Result<(u32, u32)> {
    let mut dec = reader(data)?.into_decoder().map_err(|e| err(format!("can't read the picture: {e}")))?;
    let (w, h) = dec.dimensions();
    let turned = matches!(dec.orientation(), Ok(Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH));
    if w == 0 || h == 0 {
        return Err(err("the picture is empty"));
    }
    if w as u64 * h as u64 > MAX_PICTURE_PIXELS {
        return Err(err(format!("the picture is {w} × {h} pixels; pictures up to 50 megapixels can be added")));
    }
    Ok(if turned { (h, w) } else { (w, h) })
}

/// Reads the picture in `data`, turned the way it should be shown.
pub fn decode_picture(data: &[u8]) -> Result<Picture> {
    picture_size(data)?;
    let mut dec = reader(data)?.into_decoder().map_err(|e| err(format!("can't read the picture: {e}")))?;
    let orientation = dec.orientation().unwrap_or(Orientation::NoTransforms);
    let mut img = image::DynamicImage::from_decoder(dec).map_err(|e| err(format!("can't read the picture: {e}")))?;
    img.apply_orientation(orientation);
    let rgba = img.into_rgba8();
    Ok(Picture { width: rgba.width(), height: rgba.height(), rgba: rgba.into_raw() })
}

/// Makes the paper of a photographed or scanned signature (or stamp, or
/// logo) see-through, keeping the ink in its own colour, and trims the
/// picture to the ink. Returns a PNG file.
pub fn clear_background(data: &[u8]) -> Result<Vec<u8>> {
    let pic = decode_picture(data)?;
    let rgba = clear_paper(&pic);
    let (w, h) = (pic.width as usize, pic.height as usize);
    // Trim to what is left, with a small margin.
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0usize, 0usize);
    for y in 0..h {
        for x in 0..w {
            if rgba[(y * w + x) * 4 + 3] > 24 {
                (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
            }
        }
    }
    if x0 > x1 {
        return Err(err("the picture looks blank once its background is cleared"));
    }
    let m = (w.max(h) / 100).max(2);
    let (x0, y0, x1, y1) = (x0.saturating_sub(m), y0.saturating_sub(m), (x1 + m).min(w - 1), (y1 + m).min(h - 1));
    let (cw, ch) = (x1 - x0 + 1, y1 - y0 + 1);
    let mut out = Vec::with_capacity(cw * ch * 4);
    for y in y0..=y1 {
        out.extend_from_slice(&rgba[(y * w + x0) * 4..(y * w + x1 + 1) * 4]);
    }
    let img = image::RgbaImage::from_raw(cw as u32, ch as u32, out).ok_or_else(|| err("could not trim the picture"))?;
    let mut png = Vec::new();
    img.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).map_err(|e| err(format!("could not write the picture: {e}")))?;
    Ok(png)
}

/// The picture with its paper see-through. The paper's brightness is taken
/// from the picture itself (the brightest tenth of it, which also copes with
/// grey or yellowish paper and uneven light at the edges); anything darker
/// keeps as much cover as it is darker, and its colour is the ink's own
/// colour with the paper taken out.
fn clear_paper(pic: &Picture) -> Vec<u8> {
    let n = (pic.width as usize) * (pic.height as usize);
    let luma = |p: &[u8]| (p[0] as f32 * 0.299 + p[1] as f32 * 0.587 + p[2] as f32 * 0.114) * p[3] as f32 / 255.0 + (255 - p[3]) as f32;
    let mut hist = [0usize; 256];
    for p in pic.rgba.as_chunks::<4>().0 {
        hist[luma(p).round().clamp(0.0, 255.0) as usize] += 1;
    }
    let mut seen = 0;
    let mut paper = 255.0;
    for v in (0..256).rev() {
        seen += hist[v];
        if seen * 10 >= n {
            paper = v as f32;
            break;
        }
    }
    let paper = paper.max(96.0);
    // Below `ink` it is all ink; between `ink` and `soft` it fades out.
    let soft = paper - 18.0;
    let ink = (paper * 0.55).min(soft - 1.0);
    let mut out = pic.rgba.clone();
    for p in out.as_chunks_mut::<4>().0 {
        let l = luma(p);
        let a = ((soft - l) / (soft - ink)).clamp(0.0, 1.0);
        let a = a * p[3] as f32 / 255.0;
        if a > 0.0 {
            // Take out the paper showing through a faint stroke, so the
            // edges keep the ink's colour rather than going pale.
            for c in &mut p[..3] {
                let paper_c = paper;
                let v = (*c as f32 - paper_c * (1.0 - a)) / a;
                *c = v.clamp(0.0, 255.0) as u8;
            }
        }
        p[3] = (a * 255.0).round() as u8;
    }
    out
}

/// Strokes fitted into a box: points as fractions (0 to 1) of the box.
#[derive(Debug, Clone, PartialEq)]
pub struct Fitted {
    pub strokes: Vec<Vec<(f32, f32)>>,
    /// The box's width over its height.
    pub aspect: f32,
    /// The box's height, in the units the strokes were drawn in.
    pub height: f32,
}

/// Fits strokes drawn in any units into their bounding box. A stroke of one
/// point is kept (a dot). `pad` leaves room around the ink, as a fraction of
/// the larger side, for the pen's width.
pub fn fit_strokes(strokes: &[Vec<(f32, f32)>], pad: f32) -> Option<Fitted> {
    let pts = strokes.iter().flatten();
    let (x0, y0, x1, y1) = pts.fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |a, &(x, y)| (a.0.min(x), a.1.min(y), a.2.max(x), a.3.max(y)));
    if x0 > x1 {
        return None;
    }
    let side = (x1 - x0).max(y1 - y0).max(1e-3);
    let p = side * pad;
    let (x0, y0, w, h) = (x0 - p, y0 - p, x1 - x0 + 2.0 * p, y1 - y0 + 2.0 * p);
    let (w, h) = (w.max(side * 0.05), h.max(side * 0.05));
    let out = strokes.iter().filter(|s| !s.is_empty()).map(|s| s.iter().map(|&(x, y)| ((x - x0) / w, (y - y0) / h)).collect()).collect();
    Some(Fitted { strokes: out, aspect: w / h, height: h })
}

/// A handwriting (or at least italic) font found on this computer.
#[derive(Debug, Clone, PartialEq)]
pub struct ScriptFont {
    /// The font's own name, such as "Snell Roundhand".
    pub name: String,
    pub path: PathBuf,
}

/// Words in the file names of handwriting fonts that come with macOS,
/// Windows and Linux desktops, or that people commonly install.
const SCRIPT_WORDS: [&str; 22] = [
    "script", "hand", "chancery", "brush", "zapfino", "snell", "cursive", "signature", "inkfree", "segoesc", "segoepr", "lhandw", "gabriola",
    "z003", "purisa", "savoye", "noteworthy", "marker", "satisfy", "dancing", "pacifico", "vibes",
];

/// Folders where fonts are kept.
pub(crate) fn font_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = ["/System/Library/Fonts", "/Library/Fonts", "/usr/share/fonts", "/usr/local/share/fonts", "C:\\Windows\\Fonts"]
        .iter()
        .map(PathBuf::from)
        .collect();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        dirs.extend([home.join("Library/Fonts"), home.join(".local/share/fonts"), home.join(".fonts")]);
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        dirs.push(local.join("Microsoft\\Windows\\Fonts"));
    }
    dirs
}

pub(crate) fn walk_fonts(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let path = e.path();
        if path.is_dir() {
            if depth > 0 {
                walk_fonts(&path, depth - 1, out);
            }
        } else if path.extension().and_then(|x| x.to_str()).is_some_and(|x| matches!(x.to_ascii_lowercase().as_str(), "ttf" | "otf" | "ttc")) {
            out.push(path);
        }
    }
}

/// The font's family and style, such as "Liberation Serif Italic".
fn font_name(data: &[u8]) -> Option<String> {
    let face = ttf_parser::Face::parse(data, 0).ok()?;
    // Prefer the English name (Windows language 0x0409, or a Unicode or Mac
    // entry, which carry no language), so fonts with many translated names
    // show the name their maker gave them.
    let get = |id: u16| {
        let named = || face.names().into_iter().filter(|n| n.name_id == id && n.is_unicode());
        let english = named()
            .filter(|n| n.platform_id != ttf_parser::PlatformId::Windows || n.language_id == 0x0409)
            .find_map(|n| n.to_string());
        english.or_else(|| named().find_map(|n| n.to_string())).filter(|s| !s.trim().is_empty())
    };
    get(ttf_parser::name_id::FULL_NAME).or_else(|| get(ttf_parser::name_id::FAMILY))
}

/// Handwriting fonts on this computer, best first, then a few italic fonts
/// in case there are none.
pub fn script_fonts() -> Vec<ScriptFont> {
    let mut files = Vec::new();
    for d in font_dirs() {
        walk_fonts(&d, 3, &mut files);
    }
    files.sort();
    files.dedup();
    let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase().replace([' ', '-', '_'], "")).unwrap_or_default();
    let mut script: Vec<&PathBuf> = files.iter().filter(|p| SCRIPT_WORDS.iter().any(|w| stem(p).contains(w))).collect();
    script.truncate(24);
    let serif_italic = |s: &str| (s.contains("italic") || s.ends_with("it") || s.ends_with('i')) && !s.contains("mono") && !s.contains("bold");
    let mut italic: Vec<&PathBuf> = files.iter().filter(|p| !script.contains(p) && serif_italic(&stem(p))).collect();
    // Serif italics first: they look more like handwriting.
    italic.sort_by_key(|p| {
        let s = stem(p);
        !(s.contains("serif") && !s.contains("sans") || s.contains("times") || s.contains("georgia") || s.contains("garamond") || s.contains("charter"))
    });
    italic.truncate(6);
    let mut out: Vec<ScriptFont> = Vec::new();
    for p in script.into_iter().chain(italic) {
        let Ok(data) = std::fs::read(p) else { continue };
        let Some(name) = font_name(&data) else { continue };
        if text_outline(&data, "Ab").is_some() && !out.iter().any(|f| f.name == name) {
            out.push(ScriptFont { name, path: p.clone() });
        }
    }
    out
}

/// Collects a glyph's outline as straight segments.
struct Flatten {
    contours: Vec<Vec<(f32, f32)>>,
    at: (f32, f32),
    dx: f32,
}

impl Flatten {
    fn push(&mut self, x: f32, y: f32) {
        self.at = (x, y);
        if let Some(c) = self.contours.last_mut() {
            c.push((x + self.dx, -y));
        }
    }
}

const CURVE_STEPS: usize = 8;

impl ttf_parser::OutlineBuilder for Flatten {
    fn move_to(&mut self, x: f32, y: f32) {
        self.contours.push(Vec::new());
        self.push(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.push(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (x0, y0) = self.at;
        for i in 1..=CURVE_STEPS {
            let t = i as f32 / CURVE_STEPS as f32;
            let u = 1.0 - t;
            self.push(u * u * x0 + 2.0 * u * t * x1 + t * t * x, u * u * y0 + 2.0 * u * t * y1 + t * t * y);
        }
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (x0, y0) = self.at;
        for i in 1..=CURVE_STEPS {
            let t = i as f32 / CURVE_STEPS as f32;
            let u = 1.0 - t;
            let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            self.push(a * x0 + b * x1 + c * x2 + d * x, a * y0 + b * y1 + c * y2 + d * y);
        }
    }
    fn close(&mut self) {}
}

/// `text` set in the font file `font` (TrueType or OpenType, the first face
/// of a collection) as filled outlines, each closed outline fitted to the
/// text's bounding box. None when the font can't be read or has none of the
/// letters.
pub fn text_outline(font: &[u8], text: &str) -> Option<Fitted> {
    let face = ttf_parser::Face::parse(font, 0).ok()?;
    let mut f = Flatten { contours: Vec::new(), at: (0.0, 0.0), dx: 0.0 };
    let mut prev: Option<ttf_parser::GlyphId> = None;
    let mut drawn = false;
    for ch in text.chars() {
        let Some(g) = face.glyph_index(ch) else {
            f.dx += face.units_per_em() as f32 * 0.3;
            continue;
        };
        if let (Some(p), Some(kern)) = (prev, face.tables().kern) {
            let k = kern.subtables.into_iter().filter(|s| s.horizontal && !s.variable).find_map(|s| s.glyphs_kerning(p, g));
            f.dx += k.unwrap_or(0) as f32;
        }
        drawn |= face.outline_glyph(g, &mut f).is_some();
        f.dx += face.glyph_hor_advance(g).unwrap_or(0) as f32;
        prev = Some(g);
    }
    if !drawn {
        return None;
    }
    let contours: Vec<Vec<(f32, f32)>> = f.contours.into_iter().filter(|c| c.len() >= 3).collect();
    fit_strokes(&contours, 0.0)
}

/// Draws a drawing into a `w` × `h` RGBA picture, for a preview: filled
/// outlines (nonzero winding) or strokes `pen` (a fraction of `h`) wide, in
/// `color`, with soft edges, on a see-through background.
pub fn rasterize_ink(strokes: &[Vec<(f32, f32)>], pen: f32, filled: bool, color: [u8; 3], w: usize, h: usize) -> Vec<u8> {
    let mut cover = vec![0f32; w * h];
    if filled {
        fill_nonzero(strokes, w, h, &mut cover);
    } else {
        let r = (pen * h as f32 / 2.0).max(0.5);
        for s in strokes {
            let pts: Vec<(f32, f32)> = s.iter().map(|&(u, v)| (u * w as f32, v * h as f32)).collect();
            if pts.len() == 1 {
                stamp_segment(pts[0], pts[0], r, w, h, &mut cover);
            }
            for seg in pts.windows(2) {
                stamp_segment(seg[0], seg[1], r, w, h, &mut cover);
            }
        }
    }
    let mut out = vec![0u8; w * h * 4];
    for (i, c) in cover.iter().enumerate() {
        out[i * 4..i * 4 + 3].copy_from_slice(&color);
        out[i * 4 + 3] = (c.clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    out
}

/// A round-ended line from `a` to `b`, radius `r` pixels.
fn stamp_segment(a: (f32, f32), b: (f32, f32), r: f32, w: usize, h: usize, cover: &mut [f32]) {
    let (x0, x1) = ((a.0.min(b.0) - r - 1.0).floor().max(0.0) as usize, ((a.0.max(b.0) + r + 1.0).ceil() as usize).min(w));
    let (y0, y1) = ((a.1.min(b.1) - r - 1.0).floor().max(0.0) as usize, ((a.1.max(b.1) + r + 1.0).ceil() as usize).min(h));
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    for y in y0..y1 {
        for x in x0..x1 {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let t = if len2 > 0.0 { (((px - a.0) * dx + (py - a.1) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
            let d = ((px - a.0 - t * dx).powi(2) + (py - a.1 - t * dy).powi(2)).sqrt();
            let c = (r + 0.5 - d).clamp(0.0, 1.0);
            let k = y * w + x;
            cover[k] = cover[k].max(c);
        }
    }
}

/// Fills closed outlines with the nonzero rule, four rows of samples per
/// pixel row and exact cover along each row.
pub(crate) fn fill_nonzero(contours: &[Vec<(f32, f32)>], w: usize, h: usize, cover: &mut [f32]) {
    const SUB: usize = 4;
    let mut edges: Vec<((f32, f32), (f32, f32))> = Vec::new();
    for c in contours {
        for i in 0..c.len() {
            let (a, b) = (c[i], c[(i + 1) % c.len()]);
            edges.push(((a.0 * w as f32, a.1 * h as f32), (b.0 * w as f32, b.1 * h as f32)));
        }
    }
    let mut row = vec![0f32; w + 1];
    let mut hits: Vec<(f32, i32)> = Vec::new();
    for y in 0..h {
        row.iter_mut().for_each(|v| *v = 0.0);
        for s in 0..SUB {
            let sy = y as f32 + (s as f32 + 0.5) / SUB as f32;
            hits.clear();
            for &(a, b) in &edges {
                if (a.1 <= sy) != (b.1 <= sy) {
                    let t = (sy - a.1) / (b.1 - a.1);
                    hits.push((a.0 + t * (b.0 - a.0), if b.1 > a.1 { 1 } else { -1 }));
                }
            }
            hits.sort_by(|p, q| p.0.total_cmp(&q.0));
            let mut wind = 0;
            for k in 0..hits.len() {
                let before = wind;
                wind += hits[k].1;
                if before == 0 && wind != 0 {
                    let start = hits[k].0;
                    let end = hits[k + 1..].iter().scan(wind, |wd, h| {
                        *wd += h.1;
                        Some((h.0, *wd))
                    });
                    let mut stop = start;
                    for (x, wd) in end {
                        stop = x;
                        if wd == 0 {
                            break;
                        }
                    }
                    add_span(&mut row, start.clamp(0.0, w as f32), stop.clamp(0.0, w as f32), 1.0 / SUB as f32);
                }
            }
        }
        for x in 0..w {
            cover[y * w + x] = (cover[y * w + x] + row[x]).min(1.0);
        }
    }
}

/// Adds `amount` × the part of each pixel between `a` and `b` along a row.
fn add_span(row: &mut [f32], a: f32, b: f32, amount: f32) {
    if b <= a {
        return;
    }
    let (ia, ib) = (a.floor() as usize, b.floor() as usize);
    if ia == ib {
        if ia < row.len() {
            row[ia] += (b - a) * amount;
        }
        return;
    }
    row[ia] += (ia as f32 + 1.0 - a) * amount;
    let end = ib.min(row.len());
    for v in &mut row[ia + 1..end] {
        *v += amount;
    }
    if ib < row.len() {
        row[ib] += (b - ib as f32) * amount;
    }
}

/// Reads a JPEG file kept in memory for PDFium.
#[repr(C)]
struct MemFile<'a> {
    access: FPDF_FILEACCESS,
    data: &'a [u8],
}

unsafe extern "C" fn read_block(param: *mut c_void, position: c_ulong, buf: *mut c_uchar, size: c_ulong) -> c_int {
    // SAFETY: `param` is the `MemFile` that owns this callback; PDFium asks
    // for `size` bytes at `position` within the length it was given.
    unsafe {
        let file = &*(param as *const MemFile);
        let (at, n) = (position as usize, size as usize);
        match file.data.get(at..at + n) {
            Some(src) => {
                std::ptr::copy_nonoverlapping(src.as_ptr(), buf, n);
                1
            }
            None => 0,
        }
    }
}

/// The matrix that shows a picture's unit square upright over `dest`,
/// undoing the turn or flip its file says it was taken with.
fn picture_matrix(geom: &Geom, dest: PageRect, orientation: Orientation) -> FS_MATRIX {
    let (l, t, r, b) = (dest.x, dest.y, dest.x + dest.w, dest.y + dest.h);
    let (tl, tr, bl, br) = ((l, t), (r, t), (l, b), (r, b));
    // Where the stored picture's top-left, top-right and bottom-left corners
    // go on the page as shown.
    let (s_tl, s_tr, s_bl) = match orientation {
        Orientation::NoTransforms => (tl, tr, bl),
        Orientation::FlipHorizontal => (tr, tl, br),
        Orientation::Rotate180 => (br, bl, tr),
        Orientation::FlipVertical => (bl, br, tl),
        Orientation::Rotate90FlipH => (tl, bl, tr),
        Orientation::Rotate90 => (tr, br, tl),
        Orientation::Rotate270FlipH => (br, tr, bl),
        Orientation::Rotate270 => (bl, tl, br),
    };
    let to = |p: (f32, f32)| geom.to_pdf(p.0, p.1);
    let (a, c, o) = (to(s_tr), to(s_tl), to(s_bl));
    // The stored bottom-right corner completes the parallelogram.
    let br_ = (a.0 + o.0 - c.0, a.1 + o.1 - c.1);
    FS_MATRIX { a: br_.0 - o.0, b: br_.1 - o.1, c: c.0 - o.0, d: c.1 - o.1, e: o.0, f: o.1 }
}

fn check_rect(rect: PageRect) -> Result<()> {
    if !(rect.w >= 0.5 && rect.h >= 0.5) || !rect.x.is_finite() || !rect.y.is_finite() || rect.w > 20_000.0 || rect.h > 20_000.0 {
        return Err(err("the place for it is too small"));
    }
    Ok(())
}

/// Adds the PNG or JPEG picture in `data` over the shown-page area `rect`.
/// A JPEG goes into the PDF as it is; a PNG keeps its see-through parts.
pub(crate) fn add_image(b: &dyn PdfiumLibraryBindings, doc: FPDF_DOCUMENT, p: FPDF_PAGE, rect: PageRect, data: &[u8]) -> Result<()> {
    check_rect(rect)?;
    picture_size(data)?;
    let geom = Geom::of(b, p);
    let img = unsafe { b.FPDFPageObj_NewImageObj(doc) };
    if img.is_null() {
        return Err(err("could not make the picture"));
    }
    let fail = |msg: &str| {
        unsafe { b.FPDFPageObj_Destroy(img) };
        Err(err(msg))
    };
    let orientation;
    if is_jpeg(data) {
        orientation = reader(data)?.into_decoder().ok().and_then(|mut d| d.orientation().ok()).unwrap_or(Orientation::NoTransforms);
        let mut file = MemFile {
            access: FPDF_FILEACCESS { m_FileLen: data.len() as c_ulong, m_GetBlock: Some(read_block), m_Param: std::ptr::null_mut() },
            data,
        };
        file.access.m_Param = &mut file as *mut MemFile as *mut c_void;
        if unsafe { b.FPDFImageObj_LoadJpegFileInline(std::ptr::null_mut(), 0, img, &mut file.access) } == 0 {
            return fail("could not read that JPEG picture");
        }
    } else {
        orientation = Orientation::NoTransforms;
        let pic = decode_picture(data)?;
        let alpha = pic.rgba.as_chunks::<4>().0.iter().any(|px| px[3] != 255);
        let (w, h) = (pic.width as c_int, pic.height as c_int);
        let bitmap = unsafe { b.FPDFBitmap_Create(w, h, alpha as c_int) };
        if bitmap.is_null() {
            return fail("not enough memory for that picture");
        }
        unsafe {
            let buf = b.FPDFBitmap_GetBuffer(bitmap) as *mut u8;
            let stride = b.FPDFBitmap_GetStride(bitmap) as usize;
            for y in 0..h as usize {
                // SAFETY: the bitmap is h rows of `stride` bytes, 4 bytes a pixel.
                let row = std::slice::from_raw_parts_mut(buf.add(y * stride), w as usize * 4);
                for (d, s) in row.as_chunks_mut::<4>().0.iter_mut().zip(pic.rgba[y * w as usize * 4..].as_chunks::<4>().0) {
                    d.copy_from_slice(&[s[2], s[1], s[0], if alpha { s[3] } else { 255 }]);
                }
            }
        }
        let ok = unsafe { b.FPDFImageObj_SetBitmap(std::ptr::null_mut(), 0, img, bitmap) } != 0;
        unsafe { b.FPDFBitmap_Destroy(bitmap) };
        if !ok {
            return fail("could not make the picture");
        }
    }
    let m = picture_matrix(&geom, rect, orientation);
    unsafe {
        b.FPDFPageObj_SetMatrix(img, &m);
        b.FPDFPage_InsertObject(p, img);
    }
    if unsafe { b.FPDFPage_GenerateContent(p) } == 0 {
        return Err(err("could not write the page"));
    }
    Ok(())
}

/// Adds a drawing over the shown-page area `rect`: `strokes` as fractions of
/// it, drawn as smooth round-ended lines `pen` × the area's height wide, or,
/// when `filled`, filled as closed outlines (nonzero winding).
#[allow(clippy::too_many_arguments)]
pub(crate) fn add_ink(
    b: &dyn PdfiumLibraryBindings,
    p: FPDF_PAGE,
    rect: PageRect,
    strokes: &[Vec<(f32, f32)>],
    pen: f32,
    color: [u8; 3],
    filled: bool,
) -> Result<()> {
    check_rect(rect)?;
    let count: usize = strokes.iter().map(Vec::len).sum();
    if count == 0 {
        return Err(err("there is nothing drawn to add"));
    }
    if count > MAX_INK_POINTS {
        return Err(err("the drawing has too many points"));
    }
    // Points are fractions of the box. A little room around it is allowed
    // for a pen's edge; more would put ink where the box doesn't show it.
    let near = |t: f32| t.is_finite() && (-0.25..=1.25).contains(&t);
    if strokes.iter().flatten().any(|&(u, v)| !near(u) || !near(v)) {
        return Err(err("the drawing reaches too far outside its box"));
    }
    if !filled && !(pen > 0.0 && pen <= 0.5) {
        return Err(err("the pen width must be more than nothing and at most half the height"));
    }
    let geom = Geom::of(b, p);
    let at = |(u, v): (f32, f32)| geom.to_pdf(rect.x + u * rect.w, rect.y + v * rect.h);
    let mut path = std::ptr::null_mut();
    let start = |path: &mut FPDF_PAGEOBJECT, (x, y): (f32, f32)| unsafe {
        if path.is_null() {
            *path = b.FPDFPageObj_CreateNewPath(x, y);
        } else {
            b.FPDFPath_MoveTo(*path, x, y);
        }
    };
    for s in strokes.iter().filter(|s| !s.is_empty()) {
        let pts: Vec<(f32, f32)> = s.iter().map(|&q| at(q)).collect();
        start(&mut path, pts[0]);
        if path.is_null() {
            return Err(err("could not draw the drawing"));
        }
        if filled {
            for &(x, y) in &pts[1..] {
                unsafe { b.FPDFPath_LineTo(path, x, y) };
            }
            unsafe { b.FPDFPath_Close(path) };
        } else if pts.len() == 1 {
            // A dot: a tiny line, which the round ends make into a dot.
            unsafe { b.FPDFPath_LineTo(path, pts[0].0 + 0.01, pts[0].1) };
        } else {
            // A smooth curve through every point (Catmull-Rom as Béziers).
            for i in 0..pts.len() - 1 {
                let p0 = pts[i.saturating_sub(1)];
                let (p1, p2) = (pts[i], pts[i + 1]);
                let p3 = pts[(i + 2).min(pts.len() - 1)];
                let c1 = (p1.0 + (p2.0 - p0.0) / 6.0, p1.1 + (p2.1 - p0.1) / 6.0);
                let c2 = (p2.0 - (p3.0 - p1.0) / 6.0, p2.1 - (p3.1 - p1.1) / 6.0);
                unsafe { b.FPDFPath_BezierTo(path, c1.0, c1.1, c2.0, c2.1, p2.0, p2.1) };
            }
        }
    }
    unsafe {
        if filled {
            b.FPDFPageObj_SetFillColor(path, color[0] as _, color[1] as _, color[2] as _, 255);
            b.FPDFPath_SetDrawMode(path, FILL_WINDING, 0);
        } else {
            b.FPDFPageObj_SetStrokeColor(path, color[0] as _, color[1] as _, color[2] as _, 255);
            b.FPDFPageObj_SetStrokeWidth(path, pen * rect.h);
            b.FPDFPageObj_SetLineCap(path, LINE_ROUND);
            b.FPDFPageObj_SetLineJoin(path, LINE_ROUND);
            b.FPDFPath_SetDrawMode(path, 0, 1);
        }
        b.FPDFPage_InsertObject(p, path);
    }
    if unsafe { b.FPDFPage_GenerateContent(p) } == 0 {
        return Err(err("could not write the page"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strokes_fit_their_box() {
        let f = fit_strokes(&[vec![(10.0, 10.0), (30.0, 20.0)], vec![(20.0, 15.0)]], 0.0).unwrap();
        assert_eq!(f.strokes[0], vec![(0.0, 0.0), (1.0, 1.0)]);
        assert_eq!(f.strokes[1], vec![(0.5, 0.5)]);
        assert!((f.aspect - 2.0).abs() < 1e-5 && (f.height - 10.0).abs() < 1e-5);
        assert!(fit_strokes(&[], 0.1).is_none());
    }

    #[test]
    fn a_filled_square_with_a_hole_has_its_hole() {
        // Outer square one way, inner square the other way round.
        let outer = vec![(0.125, 0.125), (0.875, 0.125), (0.875, 0.875), (0.125, 0.875)];
        let inner = vec![(0.3, 0.3), (0.3, 0.7), (0.7, 0.7), (0.7, 0.3)];
        let px = rasterize_ink(&[outer, inner], 0.0, true, [0, 0, 0], 20, 20);
        let a = |x: usize, y: usize| px[(y * 20 + x) * 4 + 3];
        assert_eq!(a(3, 10), 255, "inside the ring");
        assert_eq!(a(10, 10), 0, "in the hole");
        assert_eq!(a(0, 0), 0, "outside");
        assert!(a(2, 10) > 100 && a(2, 10) < 160, "half-covered edge pixel: {}", a(2, 10));
    }

    #[test]
    fn paper_goes_clear_and_ink_stays() {
        // Light grey paper with a dark blue stroke and a faint edge.
        let mut rgba = Vec::new();
        for i in 0..100 {
            rgba.extend_from_slice(&match i % 10 {
                0 => [20, 30, 120, 255],
                1 => [150, 155, 190, 255],
                _ => [235, 232, 225, 255],
            });
        }
        let out = clear_paper(&Picture { width: 100, height: 1, rgba });
        assert_eq!(out[3], 255, "ink keeps its cover");
        assert_eq!(&out[0..3], &[20, 30, 120]);
        assert!(out[7] > 60 && out[7] < 255, "faint edge partly clear: {}", out[7]);
        assert!(out[6] > out[4], "faint edge keeps a blue tint");
        assert_eq!(out[11], 0, "paper clear");
    }
}
