//! Smart text: new text made to look like a sample already on the page.
//!
//! The user picks a sample (a line or two of the page's own text). From
//! that sample [`analyse`] works out, offline and without any trained
//! model, the font that matches it best among the fonts on this computer
//! (or the font the PDF itself carries), its size and colour, and how clear
//! it is: how blurred, how fat or thin the ink has spread, how grainy, and,
//! for scans, the resolution it was scanned at. [`render_look`] then draws
//! any text in that look, as a picture to place anywhere on a page.
//!
//! How the look is measured:
//! - paper and ink colours come from the sample's lightness histogram;
//! - lines come from the ink per pixel row, and the x-height from each
//!   line's dense middle rows;
//! - blur comes from how steep the ink's edges are: a sharp edge blurred
//!   by a Gaussian of width σ is at most 1/(σ√2π) steep;
//! - the font is the one whose rendering of the sample's own words lines up
//!   best with the sample (normalised cross-correlation), when the words
//!   are known (from the PDF's text layer or typed by the user), or whose
//!   stroke weight is closest when they aren't;
//! - spread and blur are then tuned by trying a few values around the
//!   estimate and keeping the closest rendering.

use crate::{RenderError, Result, RgbaImage};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// Where a font comes from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FontSource {
    /// A font file on this computer; `index` is the face in a collection.
    File { path: PathBuf, index: u32 },
    /// A font program carried inside the PDF.
    Embedded {
        name: String,
        #[serde(with = "serde_bytes")]
        data: Vec<u8>,
    },
}

impl FontSource {
    /// The font's bytes and face index.
    pub fn load(&self) -> Result<(Arc<Vec<u8>>, u32)> {
        match self {
            FontSource::File { path, index } => Ok((font_file(path)?, *index)),
            FontSource::Embedded { data, .. } => Ok((Arc::new(data.clone()), 0)),
        }
    }

    /// A short name to show.
    pub fn label(&self) -> String {
        match self {
            FontSource::File { path, index } => system_fonts()
                .iter()
                .find(|f| &f.path == path && f.index == *index)
                .map(|f| f.name.clone())
                .unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()),
            FontSource::Embedded { name, .. } => format!("{name} (from the PDF)"),
        }
    }
}

/// Everything that decides how smart text looks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextLook {
    pub font: FontSource,
    /// Font size in points.
    pub size: f32,
    pub color: [u8; 3],
    /// Paints this paper colour behind the text (as scans have), or leaves
    /// the background see-through when `None`.
    pub paper: Option<[u8; 3]>,
    /// Resolution the text is drawn at, in dots per inch: low values look
    /// like a coarse scan. 0 draws it sharp.
    pub dpi: f32,
    /// Gaussian blur, in points.
    pub blur: f32,
    /// How far the ink spreads (fatter letters) or thins, in points.
    pub spread: f32,
    /// Grain, from 0 (clean) to 1 (very grainy).
    pub noise: f32,
    /// Distance between lines as a multiple of `size`; 0 uses the font's own.
    pub line_gap: f32,
}

impl TextLook {
    /// Plain, sharp black text in `font`.
    pub fn plain(font: FontSource, size: f32) -> TextLook {
        TextLook { font, size, color: [0, 0, 0], paper: None, dpi: 0.0, blur: 0.0, spread: 0.0, noise: 0.0, line_gap: 0.0 }
    }

    /// Pixels per point the text is drawn at.
    pub fn pixels_per_point(&self) -> f32 {
        if self.dpi > 0.0 { (self.dpi / 72.0).clamp(0.5, 12.0) } else { SHARP_DPI / 72.0 }
    }
}

/// Resolution of "sharp" smart text.
pub const SHARP_DPI: f32 = 600.0;

/// A font installed on this computer.
#[derive(Debug, Clone, PartialEq)]
pub struct FontFace {
    /// Full name, such as "Liberation Serif Bold".
    pub name: String,
    /// Family, such as "Liberation Serif".
    pub family: String,
    pub path: PathBuf,
    pub index: u32,
    pub bold: bool,
    pub italic: bool,
    pub mono: bool,
    /// x-height as a fraction of the em.
    pub x_height: f32,
}

impl FontFace {
    pub fn source(&self) -> FontSource {
        FontSource::File { path: self.path.clone(), index: self.index }
    }
}

/// Font files bigger than this are skipped (mostly huge CJK collections).
const MAX_FONT_FILE: u64 = 40 << 20;

/// The fonts on this computer that can draw Latin text, sorted by name.
/// Looked up once.
pub fn system_fonts() -> &'static [FontFace] {
    static FONTS: OnceLock<Vec<FontFace>> = OnceLock::new();
    FONTS.get_or_init(|| {
        let mut files = Vec::new();
        for d in crate::stamp::font_dirs() {
            crate::stamp::walk_fonts(&d, 4, &mut files);
        }
        files.sort();
        files.dedup();
        let mut out: Vec<FontFace> = Vec::new();
        for path in files {
            if std::fs::metadata(&path).map_or(true, |m| m.len() > MAX_FONT_FILE) {
                continue;
            }
            let Ok(data) = std::fs::read(&path) else { continue };
            let count = ttf_parser::fonts_in_collection(&data).unwrap_or(1).min(32);
            for index in 0..count {
                if let Some(f) = describe(&data, &path, index)
                    && !out.iter().any(|o| o.name == f.name)
                {
                    out.push(f);
                }
            }
        }
        out.sort_by_key(|f| f.name.to_lowercase());
        out
    })
}

/// Families most documents are set in: the usual Windows, Mac and Office
/// fonts, and the free fonts made to stand in for them. Matching tries
/// these first, and prefers them when a match is close.
const COMMON_FAMILIES: &[&str] = &[
    "arial", "arial narrow", "helvetica", "helvetica neue", "times new roman", "times", "calibri", "cambria", "candara", "constantia",
    "corbel", "aptos", "georgia", "verdana", "tahoma", "segoe ui", "courier new", "courier", "garamond", "palatino", "palatino linotype",
    "book antiqua", "bookman old style", "century gothic", "century schoolbook", "trebuchet ms", "franklin gothic", "consolas", "lucida console",
    "lucida grande", "lucida sans", "menlo", "monaco", "sf pro", "sf pro text", "sf pro display", "sf mono", "new york", "avenir", "avenir next",
    "gill sans", "futura", "optima", "baskerville", "didot", "american typewriter", "liberation sans", "liberation sans narrow",
    "liberation serif", "liberation mono", "dejavu sans", "dejavu serif", "dejavu sans mono", "noto sans", "noto serif", "noto sans mono",
    "roboto", "open sans", "lato", "source sans pro", "source serif pro", "carlito", "caladea", "tinos", "arimo", "cousine", "nimbus sans",
    "nimbus roman", "nimbus mono ps", "tex gyre termes", "tex gyre heros", "ubuntu", "cantarell", "freeserif", "freesans", "freemono",
];

/// A match at or above this score is a sure one; below it, the font found
/// may not be the sample's.
pub const SURE_SCORE: f32 = 0.8;

/// The head start a common font gets, so that it wins when two fonts
/// match about as well.
const COMMON_LEAN: f32 = 0.02;

/// Whether `f` is one of the fonts most documents are set in.
pub fn is_common(f: &FontFace) -> bool {
    let fam = f.family.to_lowercase();
    COMMON_FAMILIES.contains(&fam.trim())
}

/// The common fonts installed on this computer (see [`is_common`]).
pub fn common_fonts() -> &'static [FontFace] {
    static FONTS: OnceLock<Vec<FontFace>> = OnceLock::new();
    FONTS.get_or_init(|| system_fonts().iter().filter(|f| is_common(f)).cloned().collect())
}

/// Sorts best first.
fn rank(matches: &mut [FontMatch]) {
    matches.sort_by(|a, b| b.score.total_cmp(&a.score));
}

/// Gives common fonts their small head start, then sorts best first.
fn lean_to_common(matches: &mut [FontMatch]) {
    static NAMES: OnceLock<std::collections::HashSet<String>> = OnceLock::new();
    let names = NAMES.get_or_init(|| common_fonts().iter().map(|f| f.name.clone()).collect());
    for m in matches.iter_mut().filter(|m| names.contains(&m.label)) {
        m.score = (m.score + COMMON_LEAN).min(1.0);
    }
    rank(matches);
}

fn describe(data: &[u8], path: &Path, index: u32) -> Option<FontFace> {
    let face = ttf_parser::Face::parse(data, index).ok()?;
    // Latin letters and digits, and not a symbol, emoji or fallback font.
    if !"AaBbEegHhMmOoRrxz019".chars().all(|c| face.glyph_index(c).is_some()) || face.glyph_index('x') == face.glyph_index('z') {
        return None;
    }
    let name = name_of(&face, ttf_parser::name_id::FULL_NAME)?;
    let lower = name.to_lowercase();
    if ["emoji", "symbol", "unifont", "dingbat", "wingding", "webding", "fallback", "last resort"].iter().any(|w| lower.contains(w)) {
        return None;
    }
    let family = name_of(&face, ttf_parser::name_id::TYPOGRAPHIC_FAMILY).or_else(|| name_of(&face, ttf_parser::name_id::FAMILY)).unwrap_or(name.clone());
    let upem = face.units_per_em() as f32;
    let x_height = face
        .x_height()
        .filter(|&h| h > 0)
        .map(|h| h as f32)
        .or_else(|| face.glyph_bounding_box(face.glyph_index('x')?).map(|b| b.y_max as f32))?
        / upem;
    Some(FontFace {
        bold: face.is_bold() || lower.contains("bold") || lower.contains("black") || lower.contains("heavy"),
        italic: face.is_italic() || face.is_oblique() || lower.contains("italic") || lower.contains("oblique"),
        mono: face.is_monospaced() || lower.contains("mono") || lower.contains("courier"),
        name,
        family,
        path: path.to_path_buf(),
        index,
        x_height: x_height.clamp(0.2, 0.9),
    })
}

fn name_of(face: &ttf_parser::Face<'_>, id: u16) -> Option<String> {
    let named = || face.names().into_iter().filter(|n| n.name_id == id && n.is_unicode());
    let english = named().filter(|n| n.platform_id != ttf_parser::PlatformId::Windows || n.language_id == 0x0409).find_map(|n| n.to_string());
    english.or_else(|| named().find_map(|n| n.to_string())).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

/// Reads font files, keeping the last few in memory.
fn font_file(path: &Path) -> Result<Arc<Vec<u8>>> {
    type Files = (HashMap<PathBuf, Arc<Vec<u8>>>, Vec<PathBuf>);
    static CACHE: OnceLock<Mutex<Files>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(d) = cache.lock().expect("font cache").0.get(path) {
        return Ok(d.clone());
    }
    let data = Arc::new(std::fs::read(path).map_err(|e| err(format!("could not read the font {}: {e}", path.display())))?);
    let mut c = cache.lock().expect("font cache");
    c.0.insert(path.to_path_buf(), data.clone());
    c.1.push(path.to_path_buf());
    if c.1.len() > 12 {
        let old = c.1.remove(0);
        c.0.remove(&old);
    }
    Ok(data)
}

fn err(msg: impl Into<String>) -> RenderError {
    RenderError::Invalid(msg.into())
}

// ---------------------------------------------------------------------------
// Layout and drawing

/// Text laid out in a font, in points, origin at the top-left of the box,
/// y down.
struct Layout {
    contours: Vec<Vec<(f32, f32)>>,
    width: f32,
    height: f32,
}

/// Lays out `text` (one line per `\n`) in `face` at `size` points, with
/// `pad` points of room all round.
fn layout(face: &ttf_parser::Face<'_>, text: &str, size: f32, line_gap: f32, pad: f32) -> Layout {
    let upem = face.units_per_em() as f32;
    let k = size / upem;
    let asc = face.ascender() as f32 * k;
    let desc = -(face.descender() as f32) * k;
    let natural = asc + desc + face.line_gap().max(0) as f32 * k;
    let step = if line_gap > 0.0 { line_gap * size } else { natural.max(size) };
    let kern = face.tables().kern;
    let mut contours = Vec::new();
    let mut width = 0f32;
    let lines: Vec<&str> = text.split('\n').collect();
    for (i, line) in lines.iter().enumerate() {
        let base = pad + asc + i as f32 * step;
        let mut f = Pen { contours: Vec::new(), at: (0.0, 0.0), dx: 0.0, k, x0: pad, y0: base };
        let mut prev = None;
        for ch in line.chars() {
            let Some(g) = face.glyph_index(ch) else {
                f.dx += upem * 0.3;
                prev = None;
                continue;
            };
            if let (Some(p), Some(kern)) = (prev, kern) {
                let kv = kern.subtables.into_iter().filter(|s| s.horizontal && !s.variable).find_map(|s| s.glyphs_kerning(p, g));
                f.dx += kv.unwrap_or(0) as f32;
            }
            face.outline_glyph(g, &mut f);
            f.dx += face.glyph_hor_advance(g).unwrap_or(0) as f32;
            prev = Some(g);
        }
        width = width.max(f.dx * k);
        contours.extend(f.contours.into_iter().filter(|c| c.len() >= 3));
    }
    let n = lines.len().max(1) as f32;
    Layout { contours, width: width + 2.0 * pad, height: asc + desc + (n - 1.0) * step + 2.0 * pad }
}

/// Collects glyph outlines as straight segments, in points.
struct Pen {
    contours: Vec<Vec<(f32, f32)>>,
    at: (f32, f32),
    dx: f32,
    k: f32,
    x0: f32,
    y0: f32,
}

impl Pen {
    fn push(&mut self, x: f32, y: f32) {
        self.at = (x, y);
        let p = (self.x0 + (x + self.dx) * self.k, self.y0 - y * self.k);
        if let Some(c) = self.contours.last_mut() {
            c.push(p);
        }
    }
}

impl ttf_parser::OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.contours.push(Vec::new());
        self.push(x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.push(x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (x0, y0) = self.at;
        for i in 1..=8 {
            let t = i as f32 / 8.0;
            let u = 1.0 - t;
            self.push(u * u * x0 + 2.0 * u * t * x1 + t * t * x, u * u * y0 + 2.0 * u * t * y1 + t * t * y);
        }
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (x0, y0) = self.at;
        for i in 1..=8 {
            let t = i as f32 / 8.0;
            let u = 1.0 - t;
            let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
            self.push(a * x0 + b * x1 + c * x2 + d * x, a * y0 + b * y1 + c * y2 + d * y);
        }
    }
    fn close(&mut self) {}
}

/// Ink cover, 0 to 1, per pixel.
#[derive(Clone)]
struct Cover {
    w: usize,
    h: usize,
    data: Vec<f32>,
}

impl Cover {
    fn new(w: usize, h: usize) -> Cover {
        Cover { w, h, data: vec![0.0; w * h] }
    }
    fn at(&self, x: usize, y: usize) -> f32 {
        self.data[y * self.w + x]
    }
}

/// Most pixels drawn at the fine resolution before shrinking.
const MAX_FINE_PIXELS: usize = 24_000_000;
/// Most pixels in a finished picture.
const MAX_PIXELS: usize = 16_000_000;

/// The ink of `text` in `look` (without grain) at `ppp` pixels per point,
/// and the box's size in points.
fn cover(face: &ttf_parser::Face<'_>, look: &TextLook, text: &str, ppp: f32) -> (Cover, f32, f32) {
    let pad = 3.0 * look.blur.max(0.0) + look.spread.abs() + 1.5 / ppp + 0.5;
    let lay = layout(face, text, look.size.max(0.5), look.line_gap, pad);
    let mut ppp = ppp;
    let fit = (MAX_PIXELS as f32 / (lay.width * lay.height * ppp * ppp)).sqrt();
    if fit < 1.0 {
        ppp *= fit;
    }
    let w = ((lay.width * ppp).ceil() as usize).max(1);
    let h = ((lay.height * ppp).ceil() as usize).max(1);
    let mut ss = 3usize;
    while ss > 1 && w * h * ss * ss > MAX_FINE_PIXELS {
        ss -= 1;
    }
    let (fw, fh) = (w * ss, h * ss);
    let fine_ppp = ppp * ss as f32;
    let frac: Vec<Vec<(f32, f32)>> =
        lay.contours.iter().map(|c| c.iter().map(|&(x, y)| (x * fine_ppp / fw as f32, y * fine_ppp / fh as f32)).collect()).collect();
    let mut fine = Cover::new(fw, fh);
    crate::stamp::fill_nonzero(&frac, fw, fh, &mut fine.data);
    spread(&mut fine, look.spread * fine_ppp);
    let mut c = shrink(&fine, ss, w, h);
    gaussian(&mut c, look.blur.max(0.0) * ppp);
    (c, w as f32 / ppp, h as f32 / ppp)
}

/// Fattens (positive) or thins (negative) ink by `d` pixels: blur by d,
/// then cut at the level a straight edge has d pixels out (or in).
fn spread(c: &mut Cover, d: f32) {
    if d.abs() < 0.25 {
        return;
    }
    let s = d.abs();
    gaussian(c, s);
    // Φ(-1) and Φ(1): where a blurred straight edge is one σ from the edge.
    let level = if d > 0.0 { 0.158_655 } else { 0.841_345 };
    // Slope of the blurred edge there is φ(1)/σ = 0.242/σ per pixel.
    // At least steep enough that clear paper stays clear and solid ink solid.
    let gain = (s / 0.241_97).max(6.5);
    for v in &mut c.data {
        *v = (0.5 + (*v - level) * gain).clamp(0.0, 1.0);
    }
}

/// Averages `n` × `n` blocks.
fn shrink(c: &Cover, n: usize, w: usize, h: usize) -> Cover {
    if n == 1 {
        return c.clone();
    }
    let mut out = Cover::new(w, h);
    let inv = 1.0 / (n * n) as f32;
    for y in 0..h {
        for x in 0..w {
            let mut s = 0.0;
            for yy in y * n..(y * n + n).min(c.h) {
                let row = &c.data[yy * c.w..];
                for v in &row[x * n..(x * n + n).min(c.w)] {
                    s += v;
                }
            }
            out.data[y * w + x] = s * inv;
        }
    }
    out
}

/// Gaussian blur with standard deviation `sigma` pixels.
fn gaussian(c: &mut Cover, sigma: f32) {
    if sigma < 0.2 {
        return;
    }
    let r = (sigma * 3.0).ceil() as isize;
    let kernel: Vec<f32> = (-r..=r).map(|i| (-(i * i) as f32 / (2.0 * sigma * sigma)).exp()).collect();
    let sum: f32 = kernel.iter().sum();
    let kernel: Vec<f32> = kernel.iter().map(|k| k / sum).collect();
    let (w, h) = (c.w as isize, c.h as isize);
    let mut tmp = vec![0f32; c.data.len()];
    for y in 0..h {
        for x in 0..w {
            let mut s = 0.0;
            for (i, k) in kernel.iter().enumerate() {
                let xx = (x + i as isize - r).clamp(0, w - 1);
                s += k * c.data[(y * w + xx) as usize];
            }
            tmp[(y * w + x) as usize] = s;
        }
    }
    for y in 0..h {
        for x in 0..w {
            let mut s = 0.0;
            for (i, k) in kernel.iter().enumerate() {
                let yy = (y + i as isize - r).clamp(0, h - 1);
                s += k * tmp[(yy * w + x) as usize];
            }
            c.data[(y * w + x) as usize] = s;
        }
    }
}

/// A repeatable pseudo-random number, about normally distributed.
fn grain(x: usize, y: usize, seed: u64) -> f32 {
    let mut s = 0.0;
    for k in 0..3u64 {
        let mut z = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ seed.wrapping_add(k * 0x1656_67B1_9E37_79F9);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        s += (z >> 40) as f32 / (1u64 << 24) as f32;
    }
    // Sum of three uniforms: mean 1.5, deviation 0.5.
    (s - 1.5) * 2.0
}

fn seed_of(text: &str) -> u64 {
    text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

/// Draws `text` (one line per `\n`) in `look`. Returns the picture and the
/// size of its box in points. The box has room around the ink for blur and
/// spread; the first line's ascent starts just inside its top.
pub fn render_look(look: &TextLook, text: &str) -> Result<(RgbaImage, f32, f32)> {
    let (data, index) = look.font.load()?;
    let face = ttf_parser::Face::parse(&data, index).map_err(|_| err("could not read that font"))?;
    let text = if text.trim().is_empty() { " " } else { text };
    let (mut c, w_pt, h_pt) = cover(&face, look, text, look.pixels_per_point());
    let noise = look.noise.clamp(0.0, 1.0) * 0.5;
    let seed = seed_of(text);
    if noise > 0.0 {
        for y in 0..c.h {
            for x in 0..c.w {
                // Grain in the ink, even on both sides so it doesn't
                // darken or lighten on average.
                let v = &mut c.data[y * c.w + x];
                *v = (*v + noise * 1.6 * grain(x, y, seed) * *v * (1.0 - *v * 0.5)).clamp(0.0, 1.0);
            }
        }
    }
    let mut pixels = vec![0u8; c.w * c.h * 4];
    for (i, v) in c.data.iter().enumerate() {
        let px = &mut pixels[i * 4..i * 4 + 4];
        match look.paper {
            Some(paper) => {
                // The paper's own grain.
                let g = if noise > 0.0 { noise * 24.0 * grain(i % c.w, i / c.w, seed ^ 0x5bd1) } else { 0.0 };
                for k in 0..3 {
                    let p = (paper[k] as f32 + g).clamp(0.0, 255.0);
                    px[k] = (p * (1.0 - v) + look.color[k] as f32 * v).round() as u8;
                }
                px[3] = 255;
            }
            None => {
                px[..3].copy_from_slice(&look.color);
                px[3] = (v * 255.0).round() as u8;
            }
        }
    }
    Ok((RgbaImage { width: c.w as u32, height: c.h as u32, pixels }, w_pt, h_pt))
}

/// The size, in points, of the box [`render_look`] draws `text` in.
pub fn text_box(look: &TextLook, text: &str) -> Result<(f32, f32)> {
    let (data, index) = look.font.load()?;
    let face = ttf_parser::Face::parse(&data, index).map_err(|_| err("could not read that font"))?;
    let text = if text.trim().is_empty() { " " } else { text };
    let ppp = look.pixels_per_point();
    let pad = 3.0 * look.blur.max(0.0) + look.spread.abs() + 1.5 / ppp + 0.5;
    let lay = layout(&face, text, look.size.max(0.5), look.line_gap, pad);
    Ok((lay.width, lay.height))
}

/// `render_look` as a PNG file, for placing on a page.
pub fn render_png(look: &TextLook, text: &str) -> Result<(Vec<u8>, f32, f32)> {
    let (img, w, h) = render_look(look, text)?;
    let mut out = Vec::new();
    let buf = image::RgbaImage::from_raw(img.width, img.height, img.pixels).ok_or_else(|| err("picture size"))?;
    buf.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).map_err(|e| err(format!("could not make the picture: {e}")))?;
    Ok((out, w, h))
}

/// The letters of `text` that the look's font can't draw.
pub fn missing_letters(look: &TextLook, text: &str) -> String {
    let Ok((data, index)) = look.font.load() else { return text.chars().filter(|c| !c.is_whitespace()).collect() };
    let Ok(face) = ttf_parser::Face::parse(&data, index) else { return text.chars().filter(|c| !c.is_whitespace()).collect() };
    let mut out = String::new();
    for c in text.chars() {
        if !c.is_whitespace() && face.glyph_index(c).is_none() && !out.contains(c) {
            out.push(c);
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Reading a sample

/// One text object under a sample.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SampleRun {
    pub text: String,
    /// The font's name in the PDF, without a subset tag.
    pub font: String,
    pub size: f32,
    pub color: [u8; 3],
    /// The font's program, when the PDF carries one (empty otherwise).
    #[serde(with = "serde_bytes")]
    pub data: Vec<u8>,
    /// Drawn (not invisible, as the text layer of a scan is).
    pub visible: bool,
}

/// What the page holds under a sample, besides its picture.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct SampleInfo {
    /// Resolution of the scanned picture under the sample, if any.
    pub native_dpi: Option<f32>,
    pub runs: Vec<SampleRun>,
    /// The words under the sample, from the page's text layer.
    pub text: String,
}

/// A sample: its picture and what the page knows about it.
#[derive(Debug, Clone)]
pub struct Sample {
    pub image: RgbaImage,
    /// Pixels per point of `image`.
    pub scale: f32,
    pub info: SampleInfo,
}

/// The scale to draw a sample at: twice the scan's resolution, or 600 dpi
/// for type, kept under 4096 pixels a side and 4 million in all.
pub fn sample_scale(native_dpi: Option<f32>, w: f32, h: f32) -> f32 {
    let s = native_dpi.map_or(600.0 / 72.0, |d| (2.0 * d / 72.0).clamp(2.0, 12.0));
    let fit = (4_000_000.0 / (w * h * s * s).max(1.0)).sqrt().min(1.0);
    (s * fit).min(4000.0 / w.max(1.0)).min(4000.0 / h.max(1.0)).max(0.5)
}

/// A font that could be the sample's, with the size it would need.
#[derive(Debug, Clone, PartialEq)]
pub struct FontMatch {
    pub label: String,
    pub font: FontSource,
    pub size: f32,
    /// 0 to 1: how closely it matched.
    pub score: f32,
}

/// What [`analyse`] found.
#[derive(Debug, Clone, PartialEq)]
pub struct Detected {
    /// The best look found.
    pub look: TextLook,
    /// Fonts that could be the sample's, best first.
    pub matches: Vec<FontMatch>,
    /// The words the fonts were compared on (empty when unknown).
    pub sample_text: String,
    /// When the sample's words weren't known: a guess at its first line,
    /// read letter by letter ('?' for letters run together).
    pub guess: String,
    /// The sample is type in the PDF itself (not a picture of it).
    pub vector: bool,
    /// Lines found in the sample.
    pub lines: usize,
    /// Height of the sample's first line's lower-case letters, in points.
    pub x_height: f32,
}

impl Detected {
    /// The best match is a sure one (see [`SURE_SCORE`]).
    pub fn sure(&self) -> bool {
        self.matches.first().is_some_and(|m| m.score >= SURE_SCORE)
    }
}

/// Works out the look of the text in `sample`. `hint` is what the sample
/// says, typed by the user; it overrides the page's text layer. `fonts`
/// limits the fonts tried. When `None`, the common fonts (see
/// [`is_common`]) are tried first, and every installed font only when none
/// of them is a sure match.
pub fn analyse(sample: &Sample, hint: Option<&str>, fonts: Option<&[FontFace]>) -> Result<Detected> {
    if let Some(fonts) = fonts {
        return analyse_in(sample, hint, fonts);
    }
    // Type in the PDF is matched by its font's name first, which is quick
    // and exact over every font; common fonts first is for pictures.
    let vector = sample.info.native_dpi.is_none() && sample.info.runs.iter().any(|r| r.visible && !r.text.trim().is_empty());
    let common = common_fonts();
    if !vector
        && !common.is_empty()
        && common.len() < system_fonts().len()
        && let Ok(found) = analyse_in(sample, hint, common)
        && found.sure()
    {
        return Ok(found);
    }
    analyse_in(sample, hint, system_fonts())
}

fn analyse_in(sample: &Sample, hint: Option<&str>, fonts: &[FontFace]) -> Result<Detected> {
    let img = &sample.image;
    let n = (img.width * img.height) as usize;
    if n < 16 || img.pixels.len() < n * 4 {
        return Err(err("That sample is too small. Drag over a line or two of text."));
    }
    let tone = Tone::of(img);
    if tone.contrast < 0.12 {
        return Err(err("No text found there. Drag over a line or two of text."));
    }
    let full = tone.cover(img);
    let lines = find_lines(&full);
    let Some(first) = lines.first().copied() else { return Err(err("No text found there. Drag over a line or two of text.")) };
    let scale = sample.scale;
    let xh_pt = first.x_height as f32 / scale;

    // Clarity at full resolution.
    let blur_pt = measure_blur(&full) / scale;
    let noise = (tone.paper_spread / tone.contrast * 2.0).clamp(0.0, 1.0);
    let line_gap = if lines.len() >= 2 {
        let steps: Vec<f32> = lines.windows(2).map(|w| (w[1].baseline - w[0].baseline) as f32 / scale).collect();
        steps.iter().sum::<f32>() / steps.len() as f32
    } else {
        0.0
    };

    let visible: Vec<&SampleRun> = sample.info.runs.iter().filter(|r| r.visible && !r.text.trim().is_empty()).collect();
    let vector = !visible.is_empty() && sample.info.native_dpi.is_none();
    let text_known: String = match hint.map(str::trim).filter(|h| !h.is_empty()) {
        Some(h) => h.to_owned(),
        None => sample.info.text.trim().to_owned(),
    };
    let first_words = text_known.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("").chars().take(60).collect::<String>();

    // Work at a resolution where the first line's x-height is about 18 px.
    let k = (18.0 / first.x_height.max(1) as f32).min(1.0);
    let work_scale = scale * k;
    let work = resample(&full, ((full.w as f32 * k).round() as usize).max(1), ((full.h as f32 * k).round() as usize).max(1));
    let band = Band { top: (first.top as f32 * k) as usize, bottom: ((first.bottom as f32 * k).ceil() as usize).min(work.h), ..first };
    let sample_line = ink_crop(&work, band.top, band.bottom);

    let mut look = TextLook {
        font: FontSource::File { path: PathBuf::new(), index: 0 },
        size: 12.0,
        color: tone.ink,
        paper: None,
        dpi: sample.info.native_dpi.unwrap_or(0.0),
        blur: if vector { 0.0 } else { blur_pt },
        spread: 0.0,
        noise: if vector { 0.0 } else { noise },
        line_gap: 0.0,
    };
    let mut matches: Vec<FontMatch> = Vec::new();
    // What the sample says, as read letter by letter, when not known.
    let mut guess = String::new();
    if vector {
        let run = visible[0];
        look.color = run.color;
        let wanted = parse_pdf_font_name(&run.font);
        for f in fonts {
            let s = name_score(&wanted, f);
            if s > 0.0 {
                matches.push(FontMatch { label: f.name.clone(), font: f.source(), size: run.size, score: s });
            }
        }
        if !run.data.is_empty() && run.data.len() < 16 << 20 && embedded_usable(&run.data) {
            matches.push(FontMatch {
                label: format!("{} (from the PDF)", run.font),
                font: FontSource::Embedded { name: run.font.clone(), data: run.data.clone() },
                size: run.size,
                score: 0.97,
            });
        }
        rank(&mut matches);
        // Compare shapes too, so that a near name loses to the right letters.
        if let Some(line) = sample_line.as_ref()
            && !first_words.is_empty()
        {
            for m in matches.iter_mut().take(12) {
                let mut l = look.clone();
                l.font = m.font.clone();
                l.size = m.size;
                if let Some((s, _)) = compare(&l, &first_words, line, work_scale, sample.info.native_dpi) {
                    m.score = 0.5 * m.score + 0.5 * s;
                }
            }
            rank(&mut matches);
        }
    }
    if matches.is_empty() {
        let line = sample_line.as_ref().ok_or_else(|| err("No text found there. Drag over a line or two of text."))?;
        if !first_words.is_empty() {
            for f in fonts {
                let Ok(data) = font_file(&f.path) else { continue };
                let Ok(face) = ttf_parser::Face::parse(&data, f.index) else { continue };
                if first_words.chars().any(|c| !c.is_whitespace() && face.glyph_index(c).is_none()) {
                    continue;
                }
                let mut l = look.clone();
                l.font = f.source();
                l.size = xh_pt / f.x_height;
                if let Some((s, size)) = compare(&l, &first_words, line, work_scale, sample.info.native_dpi) {
                    matches.push(FontMatch { label: f.name.clone(), font: f.source(), size, score: s });
                }
            }
        } else if let Some((found, words)) = read_glyphs(&work, &band, k, work_scale, look.blur, fonts) {
            matches = found;
            guess = words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
            // Letter by letter is a rough guide; whole words, as they were
            // read, tell the close ones apart. A misread word only spoils
            // itself, and the worst words are left out.
            let usable: Vec<(Cover, &str)> = words
                .iter()
                .filter(|w| w.text.chars().count() >= 2 && w.text.chars().all(|c| c.is_alphanumeric()))
                .filter_map(|w| {
                    let x0 = w.x0.saturating_sub(2);
                    let x1 = (w.x1 + 2).min(work.w);
                    let mut c = Cover::new(x1 - x0, work.h);
                    for y in 0..work.h {
                        c.data[y * c.w..(y + 1) * c.w].copy_from_slice(&work.data[y * work.w + x0..y * work.w + x1]);
                    }
                    ink_crop(&c, band.top, band.bottom).map(|c| (c, w.text.as_str()))
                })
                .collect();
            if usable.len() >= 2 {
                // Keep to the fonts compared this way, so scores agree.
                matches.truncate(8);
                for m in matches.iter_mut() {
                    let mut l = look.clone();
                    l.font = m.font.clone();
                    l.size = m.size;
                    let mut scored: Vec<(f32, f32, f32)> = usable
                        .iter()
                        .filter_map(|(c, text)| {
                            let (s, size) = compare(&l, text, c, work_scale, sample.info.native_dpi)?;
                            Some((s * (-4.0 * (size / m.size).ln().abs()).exp(), text.chars().count() as f32, size))
                        })
                        .collect();
                    if scored.len() < 2 {
                        continue;
                    }
                    scored.sort_by(|a, b| b.0.total_cmp(&a.0));
                    let keep = (scored.len() * 3).div_ceil(4).max(2);
                    let (sum, size, n) = scored[..keep].iter().fold((0.0, 0.0, 0.0), |a, (s, n, z)| (a.0 + s * n, a.1 + z * n, a.2 + n));
                    m.score = 0.5 * m.score + 0.5 * sum / n;
                    // Word widths give the size more surely than the x-height.
                    m.size = size / n;
                }
            }
        } else {
            let want = stroke_ratio(line, band_x_height(&band, k));
            for f in fonts {
                let mut l = look.clone();
                l.font = f.source();
                l.size = xh_pt / f.x_height;
                l.noise = 0.0;
                let Ok((data, index)) = l.font.load() else { continue };
                let Ok(face) = ttf_parser::Face::parse(&data, index) else { continue };
                let (c, _, _) = cover(&face, &l, "Hamburgefonstiv", work_scale);
                let Some(r) = ink_crop(&c, 0, c.h) else { continue };
                let xh = (l.size * f.x_height * work_scale).round() as usize;
                let got = stroke_ratio(&r, xh);
                let d = (got - want) / want.max(0.02);
                matches.push(FontMatch { label: f.name.clone(), font: f.source(), size: l.size, score: (-(d * d) * 8.0).exp() * 0.6 });
            }
        }
        rank(&mut matches);
    }
    lean_to_common(&mut matches);
    matches.truncate(12);
    let best = matches.first().ok_or_else(|| err("No font on this computer can draw that text."))?;
    look.font = best.font.clone();
    look.size = best.size;

    // Tune blur and spread around the estimates.
    if let (Some(line), false) = (sample_line.as_ref(), first_words.is_empty()) {
        let mut best_score = compare(&look, &first_words, line, work_scale, sample.info.native_dpi).map_or(-1.0, |s| s.0);
        let blur0 = look.blur;
        let unit = look.size * 0.02;
        for blur in [blur0 * 0.6, blur0 * 0.8, blur0, blur0 * 1.25, blur0 * 1.5] {
            for spread in [-2.0, -1.0, 0.0, 1.0, 2.0, 3.0] {
                let mut l = look.clone();
                l.blur = blur;
                l.spread = spread * unit;
                if let Some((s, size)) = compare(&l, &first_words, line, work_scale, sample.info.native_dpi)
                    && s > best_score + 1e-4
                {
                    best_score = s;
                    look.blur = blur;
                    look.spread = l.spread;
                    look.size = size;
                }
            }
        }
        if let Some(m) = matches.first_mut() {
            m.score = m.score.max(best_score);
            m.size = look.size;
        }
    }
    if line_gap > 0.0 {
        look.line_gap = (line_gap / look.size).clamp(0.8, 4.0);
    }
    if !vector && tone.paper_is_colour() {
        look.paper = Some(tone.paper);
    }
    if !vector {
        let words = if !first_words.is_empty() {
            first_words.clone()
        } else if !guess.is_empty() && !guess.contains('?') {
            guess.clone()
        } else {
            "Hamburgefonstiv".to_owned()
        };
        deepen_ink(&mut look, &tone, &full, &words, scale);
    }
    Ok(Detected { look, matches, sample_text: text_known, guess, vector, lines: lines.len(), x_height: xh_pt })
}

/// The darkest of a scan's ink is lighter than the ink itself where blur
/// spreads thin strokes. Drawing in that colour would blur it lighter
/// again, so darken the ink until new text's darkest pixels are as dark as
/// the sample's. `sample` is the sample's ink cover at `scale` pixels per
/// point.
fn deepen_ink(look: &mut TextLook, tone: &Tone, sample: &Cover, words: &str, scale: f32) {
    let Ok((data, index)) = look.font.load() else { return };
    let Ok(face) = ttf_parser::Face::parse(&data, index) else { return };
    // Tone's ink is the darkest 1% of the sample: that share of its ink.
    let inked = sample.data.iter().filter(|&&v| v > 0.1).count();
    if inked == 0 {
        return;
    }
    let share = ((sample.data.len() / 100).max(4) as f32 / inked as f32).clamp(0.005, 1.0);
    let plain = TextLook { noise: 0.0, paper: None, ..look.clone() };
    let (c, ..) = cover(&face, &plain, words, scale);
    let mut ink: Vec<f32> = c.data.iter().copied().filter(|&v| v > 0.1).collect();
    if ink.is_empty() {
        return;
    }
    ink.sort_by(|a, b| b.total_cmp(a));
    let take = ((ink.len() as f32 * share).ceil() as usize).clamp(1, ink.len());
    let peak = ink[..take].iter().sum::<f32>() / take as f32;
    if peak >= 0.98 || peak < 0.3 {
        return;
    }
    for k in 0..3 {
        let (p, i) = (tone.paper[k] as f32, tone.ink[k] as f32);
        look.color[k] = (p + (i - p) / peak).round().clamp(0.0, 255.0) as u8;
    }
}

/// Can an embedded font draw new letters (a Unicode character map that
/// covers more than a handful of letters)?
fn embedded_usable(data: &[u8]) -> bool {
    let Ok(face) = ttf_parser::Face::parse(data, 0) else { return false };
    let Some(cmap) = face.tables().cmap else { return false };
    if !cmap.subtables.into_iter().any(|t| t.is_unicode()) {
        return false;
    }
    ('a'..='z').filter(|&c| face.glyph_index(c).is_some()).count() >= 20
}

/// Paper and ink of a sample.
struct Tone {
    paper: [u8; 3],
    ink: [u8; 3],
    paper_level: f32,
    ink_level: f32,
    contrast: f32,
    /// Spread of the paper's lightness.
    paper_spread: f32,
}

fn lightness(px: &[u8]) -> f32 {
    // Composite see-through pixels over white.
    let a = px[3] as f32 / 255.0;
    let l = (0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32) / 255.0;
    l * a + (1.0 - a)
}

impl Tone {
    fn of(img: &RgbaImage) -> Tone {
        let px: Vec<&[u8]> = img.pixels.as_chunks::<4>().0.iter().map(|p| p.as_slice()).collect();
        let ls: Vec<f32> = px.iter().map(|p| lightness(p)).collect();
        let mut hist = [0usize; 64];
        for &l in &ls {
            hist[((l * 63.0).round() as usize).min(63)] += 1;
        }
        let mode = (0..64).max_by_key(|&i| hist[i]).unwrap_or(63);
        let paper_level_bin = mode as f32 / 63.0;
        let near: Vec<usize> = (0..ls.len()).filter(|&i| (ls[i] - paper_level_bin).abs() <= 1.5 / 63.0).collect();
        let mean = |idx: &[usize]| -> [u8; 3] {
            let mut s = [0f64; 3];
            for &i in idx {
                let a = px[i][3] as f64 / 255.0;
                for k in 0..3 {
                    s[k] += px[i][k] as f64 * a + 255.0 * (1.0 - a);
                }
            }
            let n = idx.len().max(1) as f64;
            [(s[0] / n).round() as u8, (s[1] / n).round() as u8, (s[2] / n).round() as u8]
        };
        let paper = mean(&near);
        let paper_level = near.iter().map(|&i| ls[i]).sum::<f32>() / near.len().max(1) as f32;
        let paper_spread = (near.iter().map(|&i| (ls[i] - paper_level).powi(2)).sum::<f32>() / near.len().max(1) as f32).sqrt();
        // Ink: the 1% of pixels farthest from the paper.
        let mut order: Vec<usize> = (0..ls.len()).collect();
        order.sort_by(|&a, &b| (ls[b] - paper_level).abs().total_cmp(&(ls[a] - paper_level).abs()));
        let take = (ls.len() / 100).max(4).min(ls.len());
        let ink_idx = &order[..take];
        let ink = mean(ink_idx);
        let ink_level = ink_idx.iter().map(|&i| ls[i]).sum::<f32>() / take as f32;
        Tone { paper, ink, paper_level, ink_level, contrast: (paper_level - ink_level).abs(), paper_spread }
    }

    fn cover(&self, img: &RgbaImage) -> Cover {
        let (w, h) = (img.width as usize, img.height as usize);
        let mut c = Cover::new(w, h);
        let d = self.paper_level - self.ink_level;
        for (i, p) in img.pixels.as_chunks::<4>().0.iter().enumerate().take(w * h) {
            c.data[i] = ((self.paper_level - lightness(p)) / d).clamp(0.0, 1.0);
        }
        c
    }

    /// Paper that isn't white, worth painting behind new text.
    fn paper_is_colour(&self) -> bool {
        self.paper.iter().any(|&v| v < 245)
    }
}

/// A line of text in a sample, in its pixel rows.
#[derive(Debug, Clone, Copy)]
struct Band {
    top: usize,
    bottom: usize,
    baseline: usize,
    x_height: usize,
}

fn band_x_height(b: &Band, k: f32) -> usize {
    ((b.x_height as f32 * k).round() as usize).max(1)
}

/// Lines of ink, top to bottom.
fn find_lines(c: &Cover) -> Vec<Band> {
    let rows: Vec<f32> = (0..c.h).map(|y| c.data[y * c.w..(y + 1) * c.w].iter().sum()).collect();
    let max = rows.iter().cloned().fold(0.0, f32::max);
    if max <= 0.5 {
        return Vec::new();
    }
    let on: Vec<bool> = rows.iter().map(|&r| r > max * 0.04 && r > 0.6).collect();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut y = 0;
    while y < c.h {
        if on[y] {
            let s = y;
            while y < c.h && on[y] {
                y += 1;
            }
            spans.push((s, y));
        } else {
            y += 1;
        }
    }
    // Join a line's accents and dots: gaps of a few rows.
    let mut joined: Vec<(usize, usize)> = Vec::new();
    for s in spans {
        if let Some(last) = joined.last_mut() {
            let gap = s.0 - last.1;
            if gap <= 2 || (gap as f32) < 0.15 * (s.1 - last.0) as f32 && (s.1 - s.0).min(last.1 - last.0) * 3 < (s.1 - last.0) {
                last.1 = s.1;
                continue;
            }
        }
        joined.push(s);
    }
    let tall = joined.iter().map(|s| s.1 - s.0).max().unwrap_or(0);
    joined
        .into_iter()
        .filter(|s| (s.1 - s.0) * 3 >= tall && s.1 - s.0 >= 3)
        .map(|(top, bottom)| {
            // The dense middle rows are the lower-case letters' x-height.
            let peak = rows[top..bottom].iter().cloned().fold(0.0, f32::max);
            let mut best = (top, top);
            let mut y = top;
            while y < bottom {
                if rows[y] >= peak * 0.45 {
                    let s = y;
                    while y < bottom && rows[y] >= peak * 0.45 {
                        y += 1;
                    }
                    if y - s > best.1 - best.0 {
                        best = (s, y);
                    }
                } else {
                    y += 1;
                }
            }
            Band { top, bottom, baseline: best.1, x_height: (best.1 - best.0).max(1) }
        })
        .collect()
}

/// The ink of rows `top..bottom`, cut to its box with 2 pixels round it.
fn ink_crop(c: &Cover, top: usize, bottom: usize) -> Option<Cover> {
    let bottom = bottom.min(c.h);
    let (mut x0, mut x1, mut y0, mut y1) = (usize::MAX, 0, usize::MAX, 0);
    for y in top..bottom {
        for x in 0..c.w {
            if c.at(x, y) > 0.25 {
                x0 = x0.min(x);
                x1 = x1.max(x + 1);
                y0 = y0.min(y);
                y1 = y1.max(y + 1);
            }
        }
    }
    if x0 >= x1 || y0 >= y1 {
        return None;
    }
    let (x0, y0) = (x0.saturating_sub(2), y0.saturating_sub(2));
    let (x1, y1) = ((x1 + 2).min(c.w), (y1 + 2).min(bottom));
    let mut out = Cover::new(x1 - x0, y1 - y0);
    for y in y0..y1 {
        out.data[(y - y0) * out.w..(y - y0 + 1) * out.w].copy_from_slice(&c.data[y * c.w + x0..y * c.w + x1]);
    }
    Some(out)
}

/// Bilinear resize.
fn resample(c: &Cover, w: usize, h: usize) -> Cover {
    if w == c.w && h == c.h {
        return c.clone();
    }
    let mut out = Cover::new(w, h);
    // Shrinking a lot: average first, so thin strokes aren't lost.
    let n = (c.w / w.max(1)).min(c.h / h.max(1));
    let src = if n >= 2 { shrink(c, n, c.w / n, c.h / n) } else { c.clone() };
    let (sx, sy) = (src.w as f32 / w as f32, src.h as f32 / h as f32);
    for y in 0..h {
        let fy = ((y as f32 + 0.5) * sy - 0.5).clamp(0.0, (src.h - 1) as f32);
        let (y0, ty) = (fy.floor() as usize, fy.fract());
        let y1 = (y0 + 1).min(src.h - 1);
        for x in 0..w {
            let fx = ((x as f32 + 0.5) * sx - 0.5).clamp(0.0, (src.w - 1) as f32);
            let (x0, tx) = (fx.floor() as usize, fx.fract());
            let x1 = (x0 + 1).min(src.w - 1);
            let top = src.at(x0, y0) * (1.0 - tx) + src.at(x1, y0) * tx;
            let bot = src.at(x0, y1) * (1.0 - tx) + src.at(x1, y1) * tx;
            out.data[y * w + x] = top * (1.0 - ty) + bot * ty;
        }
    }
    out
}

/// Normalised cross-correlation of two same-sized covers.
fn ncc(a: &Cover, b: &Cover) -> f32 {
    let n = a.data.len() as f32;
    let (ma, mb) = (a.data.iter().sum::<f32>() / n, b.data.iter().sum::<f32>() / n);
    let (mut s, mut sa, mut sb) = (0.0, 0.0, 0.0);
    for (x, y) in a.data.iter().zip(&b.data) {
        let (da, db) = (x - ma, y - mb);
        s += da * db;
        sa += da * da;
        sb += db * db;
    }
    if sa <= 0.0 || sb <= 0.0 { 0.0 } else { s / (sa * sb).sqrt() }
}

/// How well `look` drawing `words` matches the sample line `line` (its ink
/// box, at `scale` pixels per point). Sets the size so the widths agree.
/// Returns the score (0 to 1) and that size.
fn compare(look: &TextLook, words: &str, line: &Cover, scale: f32, native_dpi: Option<f32>) -> Option<(f32, f32)> {
    let (data, index) = look.font.load().ok()?;
    let face = ttf_parser::Face::parse(&data, index).ok()?;
    let mut l = look.clone();
    l.noise = 0.0;
    let draw = |l: &TextLook| -> Option<Cover> {
        // Draw at the scan's own resolution when known, then scale to the
        // sample's, as a viewer shows a scan.
        let ppp = native_dpi.map_or(scale, |d| (d / 72.0).min(scale * 2.0));
        let (c, w_pt, h_pt) = cover(&face, l, words, ppp);
        let c = if (ppp - scale).abs() > 0.01 {
            resample(&c, ((w_pt * scale).round() as usize).max(1), ((h_pt * scale).round() as usize).max(1))
        } else {
            c
        };
        ink_crop(&c, 0, c.h)
    };
    let first = draw(&l)?;
    // Widths grow with size, less the fixed room round the ink.
    let target = line.w as f32 - 4.0;
    let got = first.w as f32 - 4.0;
    if got < 2.0 || target < 2.0 {
        return None;
    }
    l.size = (l.size * target / got).clamp(1.0, 400.0);
    let r = draw(&l)?;
    let hr = (r.h as f32 - 4.0).max(1.0) / (line.h as f32 - 4.0).max(1.0);
    let wr = (r.w as f32 - 4.0).max(1.0) / target;
    // Soften both a little, so that a fraction of a pixel out of step
    // doesn't hide letters that match.
    let mut scaled = resample(&r, line.w, line.h);
    let mut line = line.clone();
    gaussian(&mut scaled, 1.0);
    gaussian(&mut line, 1.0);
    let line = &line;
    let score = ncc(&scaled, line).max(0.0) * (-3.0 * hr.ln().abs()).exp() * (-3.0 * wr.ln().abs()).exp();
    Some((score, l.size))
}

/// Left, right, top and bottom of some ink, in pixels.
type InkBox = (usize, usize, usize, usize);

/// Letters tried when the sample's words aren't known.
const GLYPHS: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

/// One letter cut out of a line: its ink in a window from well above the
/// x-height to below the baseline, as wide as the letter.
struct Cell {
    c: Cover,
    /// Where it is along the line, in the line's pixels.
    x0: usize,
    x1: usize,
}

/// Ink on the line that isn't compared as a letter: a stop, comma or dash,
/// or letters run together. Kept for spacing a guess at the words.
struct Mark {
    x0: usize,
    x1: usize,
    ch: char,
}

/// The x-height, in pixels, letters are compared at.
const GLYPH_XH: f32 = 12.0;

/// The letters of the line in `band` of `work` (the band's rows scaled by
/// `k`), each in its own cell, at `m` times `work`'s resolution.
fn cut_letters(work: &Cover, band: &Band, k: f32, m: f32) -> (Vec<Cell>, Vec<Mark>) {
    let xh = band.x_height as f32 * k;
    let base = band.baseline as f32 * k;
    let (top, bottom) = (band.top.min(work.h), band.bottom.min(work.h));
    if bottom <= top + 2 {
        return (Vec::new(), Vec::new());
    }
    let (w, h) = (work.w, bottom - top);
    // Connected ink, 8 neighbours.
    let mut label = vec![u32::MAX; w * h];
    let mut boxes: Vec<(usize, usize, usize, usize)> = Vec::new();
    for start in 0..w * h {
        if label[start] != u32::MAX || work.data[top * w + start] <= 0.35 {
            continue;
        }
        let id = boxes.len() as u32;
        let mut stack = vec![start];
        label[start] = id;
        let mut b = (usize::MAX, 0, usize::MAX, 0);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            b = (b.0.min(x), b.1.max(x + 1), b.2.min(y), b.3.max(y + 1));
            for dy in -1isize..=1 {
                for dx in -1isize..=1 {
                    let (nx, ny) = (x as isize + dx, y as isize + dy);
                    if nx < 0 || ny < 0 || nx >= w as isize || ny >= h as isize {
                        continue;
                    }
                    let j = ny as usize * w + nx as usize;
                    if label[j] == u32::MAX && work.data[top * w + j] > 0.35 {
                        label[j] = id;
                        stack.push(j);
                    }
                }
            }
        }
        boxes.push(b);
    }
    // Join pieces stacked over each other (the dot of an i, an accent).
    let mut order: Vec<usize> = (0..boxes.len()).collect();
    order.sort_by_key(|&i| boxes[i].0);
    let mut groups: Vec<(Vec<u32>, InkBox)> = Vec::new();
    for i in order {
        let b = boxes[i];
        if let Some(g) = groups.last_mut() {
            let gb = g.1;
            let overlap = b.1.min(gb.1).saturating_sub(b.0.max(gb.0)) as f32;
            let narrow = (b.1 - b.0).min(gb.1 - gb.0).max(1) as f32;
            if overlap >= 0.5 * narrow {
                g.0.push(i as u32);
                g.1 = (gb.0.min(b.0), gb.1.max(b.1), gb.2.min(b.2), gb.3.max(b.3));
                continue;
            }
        }
        groups.push((vec![i as u32], b));
    }
    let above = (2.0 * xh).round() as isize;
    let below = (0.7 * xh).round() as isize;
    let mut cells = Vec::new();
    let mut marks = Vec::new();
    for (ids, b) in groups {
        let (bw, bh) = ((b.1 - b.0) as f32, (b.3 - b.2) as f32);
        // Letters, not dots, dashes or letters run together.
        if bh < 0.6 * xh || bw < 0.15 * xh || bw > 1.7 * xh || bh > 2.4 * xh {
            let low = (b.2 + top) as f32 > base - 0.45 * xh;
            let ch = if bw > 1.7 * xh || bh >= 0.6 * xh {
                '?'
            } else if low {
                if (b.3 + top) as f32 > base + 0.15 * xh { ',' } else { '.' }
            } else if bw > bh * 1.5 {
                '-'
            } else {
                '\''
            };
            marks.push(Mark { x0: b.0, x1: b.1, ch });
            continue;
        }
        let x0 = b.0 as isize - 2;
        let cw = (b.1 - b.0) + 4;
        let ch = (above + below) as usize;
        let y0 = base.round() as isize - top as isize - above;
        let mut c = Cover::new(cw, ch);
        for cy in 0..ch {
            let y = y0 + cy as isize;
            if y < 0 || y >= h as isize {
                continue;
            }
            for cx in 0..cw {
                let x = x0 + cx as isize;
                if x < 0 || x >= w as isize {
                    continue;
                }
                // Keep this letter's ink and the faint edge round it.
                let mut mine = false;
                'near: for dy in -1isize..=1 {
                    for dx in -1isize..=1 {
                        let (nx, ny) = (x + dx, y + dy);
                        if nx >= 0 && ny >= 0 && nx < w as isize && ny < h as isize {
                            let l = label[ny as usize * w + nx as usize];
                            if l != u32::MAX && ids.contains(&l) {
                                mine = true;
                                break 'near;
                            }
                        }
                    }
                }
                if mine {
                    c.data[cy * cw + cx] = work.data[(top + y as usize) * w + x as usize];
                }
            }
        }
        let c = resample(&c, ((cw as f32 * m).round() as usize).max(1), ((ch as f32 * m).round() as usize).max(1));
        cells.push(Cell { c, x0: b.0, x1: b.1 });
        if cells.len() >= 40 {
            break;
        }
    }
    (cells, marks)
}

/// The letters of [`GLYPHS`] in `face`, drawn as the sample's cells are cut:
/// `xh` pixels of x-height, the same window round the baseline.
fn glyph_cells(face: &ttf_parser::Face<'_>, f: &FontFace, xh: f32, blur_px: f32) -> Vec<(char, Cover)> {
    let size = 1.0;
    let ppp = xh / f.x_height;
    let look = TextLook::plain(FontSource::File { path: PathBuf::new(), index: 0 }, size);
    let look = TextLook { blur: blur_px / ppp, ..look };
    let pad = 3.0 * look.blur + 1.5 / ppp + 0.5;
    let asc = face.ascender() as f32 / face.units_per_em() as f32 * size;
    let base = ((pad + asc) * ppp).round() as isize;
    let above = (2.0 * xh).round() as isize;
    let below = (0.7 * xh).round() as isize;
    let mut out = Vec::new();
    for ch in GLYPHS.chars() {
        if face.glyph_index(ch).is_none() {
            continue;
        }
        let (c, ..) = cover(face, &look, &ch.to_string(), ppp);
        let (mut x0, mut x1) = (usize::MAX, 0);
        for y in 0..c.h {
            for x in 0..c.w {
                if c.at(x, y) > 0.35 {
                    x0 = x0.min(x);
                    x1 = x1.max(x + 1);
                }
            }
        }
        if x0 >= x1 {
            continue;
        }
        let (x0, x1) = (x0.saturating_sub(2), (x1 + 2).min(c.w));
        let (cw, chh) = (x1 - x0, (above + below) as usize);
        let mut cell = Cover::new(cw, chh);
        for cy in 0..chh {
            let y = base - above + cy as isize;
            if y < 0 || y >= c.h as isize {
                continue;
            }
            cell.data[cy * cw..(cy + 1) * cw].copy_from_slice(&c.data[y as usize * c.w + x0..y as usize * c.w + x1]);
        }
        out.push((ch, cell));
    }
    out
}

/// How alike two cells are with `b` moved by (`dx`, `dy`): normalised
/// correlation over a window as wide as the wider, both centred, less a
/// little for different widths.
fn cell_score(a: &Cover, b: &Cover, dx: isize, dy: isize) -> f32 {
    let w = a.w.max(b.w) + 2;
    let h = a.h.min(b.h);
    if h < 4 {
        return 0.0;
    }
    let oa = (w - a.w) as isize / 2;
    let ob = (w - b.w) as isize / 2 + dx;
    let (mut sa, mut sb, mut sab, mut saa, mut sbb) = (0f32, 0f32, 0f32, 0f32, 0f32);
    for y in 0..h {
        let by = y as isize - dy;
        let brow = (by >= 0 && by < b.h as isize).then(|| &b.data[by as usize * b.w..(by as usize + 1) * b.w]);
        let arow = &a.data[y * a.w..(y + 1) * a.w];
        for x in 0..w as isize {
            let ax = x - oa;
            let va = if ax >= 0 && ax < a.w as isize { arow[ax as usize] } else { 0.0 };
            let bx = x - ob;
            let vb = match brow {
                Some(r) if bx >= 0 && bx < b.w as isize => r[bx as usize],
                _ => 0.0,
            };
            sa += va;
            sb += vb;
            sab += va * vb;
            saa += va * va;
            sbb += vb * vb;
        }
    }
    let n = (w * h) as f32;
    let cov = sab - sa * sb / n;
    let va = saa - sa * sa / n;
    let vb = sbb - sb * sb / n;
    if va <= 0.0 || vb <= 0.0 {
        return 0.0;
    }
    let wr = (a.w as f32 / b.w.max(1) as f32).ln().abs();
    (cov / (va * vb).sqrt()).max(0.0) * (-1.5 * wr).exp()
}

/// The best of [`cell_score`] over the shifts `dys` and a pixel either way.
fn best_shift(a: &Cover, b: &Cover, dys: std::ops::RangeInclusive<isize>) -> f32 {
    let mut best = 0f32;
    for dy in dys {
        for dx in -1..=1 {
            best = best.max(cell_score(a, b, dx, dy));
        }
    }
    best
}

/// How well a font's letters `glyphs` match `cells`: each cell's best
/// letter, averaged. The baseline is first lined up on a few cells.
fn glyph_match(cells: &[Cell], glyphs: &[(char, Cover)]) -> f32 {
    glyph_read(cells, glyphs).0
}

/// [`glyph_match`]'s score, and each cell's best letter.
fn glyph_read(cells: &[Cell], glyphs: &[(char, Cover)]) -> (f32, Vec<char>) {
    let probe = &cells[..cells.len().min(8)];
    let mut by_dy = Vec::new();
    for dy in -4..=4isize {
        let t: f32 = probe.iter().map(|c| glyphs.iter().map(|(_, g)| best_shift(&c.c, g, dy..=dy)).fold(0.0, f32::max)).sum();
        by_dy.push((t, dy));
    }
    let dy0 = by_dy.iter().max_by(|a, b| a.0.total_cmp(&b.0)).map_or(0, |b| b.1);
    let mut total = 0.0;
    let mut read = Vec::with_capacity(cells.len());
    for c in cells {
        let (s, ch) = glyphs.iter().map(|(ch, g)| (best_shift(&c.c, g, dy0 - 1..=dy0 + 1), *ch)).fold((0.0, '?'), |a, b| if b.0 > a.0 { b } else { a });
        total += s;
        read.push(ch);
    }
    (total / cells.len().max(1) as f32, read)
}

/// Ranks `fonts` by how well their letters match the letters of the
/// sample's first line, for a sample whose words aren't known: each letter
/// is matched to the font's most alike letter. `blur` is in points.
/// A word as read letter by letter, and where it is along the line.
struct ReadWord {
    text: String,
    x0: usize,
    x1: usize,
}

fn read_glyphs(work: &Cover, band: &Band, k: f32, work_scale: f32, blur: f32, fonts: &[FontFace]) -> Option<(Vec<FontMatch>, Vec<ReadWord>)> {
    let xh_work = band.x_height as f32 * k;
    if xh_work < 5.0 {
        return None;
    }
    let m = (GLYPH_XH / xh_work).min(1.0);
    let (cells, marks) = cut_letters(work, band, k, m);
    if cells.len() < 3 {
        return None;
    }
    let xh = xh_work * m;
    let blur_px = blur * work_scale * m;
    let xh_pt = xh_work / work_scale;
    // A quick look at a few letters for every font, then a closer look at
    // the likeliest.
    let probe = &cells[..cells.len().min(8)];
    let quick = in_parallel(fonts, |f, face| {
        let glyphs = glyph_cells(face, f, xh * 0.96, blur_px);
        (glyphs.len() >= 40).then(|| glyph_match(probe, &glyphs))
    });
    let mut ranked: Vec<(f32, &FontFace)> = quick.into_iter().map(|(f, s)| (s, f)).collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
    let likely: Vec<FontFace> = ranked.iter().take(24).map(|(_, f)| (*f).clone()).collect();
    let close = in_parallel(&likely, |f, face| {
        // The measured x-height runs a little high or low.
        let mut best: Option<(f32, f32, Vec<char>)> = None;
        for scale in [0.88, 0.96, 1.04] {
            let glyphs = glyph_cells(face, f, xh * scale, blur_px);
            let (s, read) = glyph_read(&cells, &glyphs);
            if best.as_ref().is_none_or(|b| s > b.0) {
                best = Some((s, scale, read));
            }
        }
        best
    });
    let mut close = close;
    close.sort_by(|a, b| b.1.0.total_cmp(&a.1.0));
    // The best font's reading of the letters, spaced as on the line.
    let guess = close.first().map(|(_, (_, _, read))| {
        let mut items: Vec<(usize, usize, char)> = cells.iter().zip(read).map(|(c, &ch)| (c.x0, c.x1, ch)).collect();
        items.extend(marks.iter().map(|mk| (mk.x0, mk.x1, mk.ch)));
        items.sort_by_key(|i| i.0);
        let mut words: Vec<ReadWord> = Vec::new();
        for (x0, x1, ch) in items {
            match words.last_mut() {
                Some(w) if (x0 as f32 - w.x1 as f32) <= 0.4 * xh_work => {
                    w.text.push(ch);
                    w.x1 = w.x1.max(x1);
                }
                _ => words.push(ReadWord { text: ch.to_string(), x0, x1 }),
            }
        }
        words
    });
    let found: Vec<FontMatch> = close
        .into_iter()
        .map(|(f, (score, scale, _))| FontMatch { label: f.name.clone(), font: f.source(), size: xh_pt * scale / f.x_height, score })
        .collect();
    (!found.is_empty()).then(|| (found, guess.unwrap_or_default()))
}

/// Runs `job` on every font, on all cores, keeping the fonts it answers for.
fn in_parallel<T: Send>(fonts: &[FontFace], job: impl Fn(&FontFace, &ttf_parser::Face<'_>) -> Option<T> + Sync) -> Vec<(&FontFace, T)> {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 16);
    let chunk = fonts.len().div_ceil(threads).max(1);
    let job = &job;
    std::thread::scope(|scope| {
        let jobs: Vec<_> = fonts
            .chunks(chunk)
            .map(|part| {
                scope.spawn(move || {
                    let mut out = Vec::new();
                    for f in part {
                        let Ok(data) = font_file(&f.path) else { continue };
                        let Ok(face) = ttf_parser::Face::parse(&data, f.index) else { continue };
                        if let Some(t) = job(f, &face) {
                            out.push((f, t));
                        }
                    }
                    out
                })
            })
            .collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap_or_default()).collect()
    })
}

/// Stroke width over x-height: twice the ink's area over its edge length.
fn stroke_ratio(c: &Cover, x_height: usize) -> f32 {
    let area: f32 = c.data.iter().sum();
    let mut edge = 0.0;
    for y in 1..c.h.saturating_sub(1) {
        for x in 1..c.w.saturating_sub(1) {
            let gx = (c.at(x + 1, y) - c.at(x - 1, y)) * 0.5;
            let gy = (c.at(x, y + 1) - c.at(x, y - 1)) * 0.5;
            edge += (gx * gx + gy * gy).sqrt();
        }
    }
    if edge <= 0.0 { 0.0 } else { 2.0 * area / edge / x_height.max(1) as f32 }
}

/// Blur of the ink's edges, in pixels (Gaussian σ), less what drawing at
/// this resolution adds anyway.
fn measure_blur(c: &Cover) -> f32 {
    let mut steep = Vec::new();
    for y in 1..c.h.saturating_sub(1) {
        for x in 1..c.w.saturating_sub(1) {
            let v = c.at(x, y);
            if (0.3..=0.7).contains(&v) {
                let gx = (c.at(x + 1, y) - c.at(x - 1, y)) * 0.5;
                let gy = (c.at(x, y + 1) - c.at(x, y - 1)) * 0.5;
                steep.push((gx * gx + gy * gy).sqrt());
            }
        }
    }
    if steep.len() < 8 {
        return 0.0;
    }
    steep.sort_by(f32::total_cmp);
    let g = steep[steep.len() * 8 / 10].max(1e-3);
    let sigma = 1.0 / (g * (2.0 * std::f32::consts::PI).sqrt());
    // A clean edge sampled on pixels already measures about 0.5 px.
    (sigma * sigma - 0.25).max(0.0).sqrt()
}

// ---------------------------------------------------------------------------
// Font names in PDFs

/// A PDF font name taken apart.
#[derive(Debug, Clone, PartialEq)]
pub struct WantedFont {
    /// Lower case, letters and digits only, without style words.
    pub family: String,
    pub bold: bool,
    pub italic: bool,
}

/// Families that stand in for each other.
const ALIASES: [&[&str]; 7] = [
    &["helvetica", "arial", "liberationsans", "arimo", "nimbussans", "nimbussansl", "freesans", "dejavusans", "texgyreheros"],
    &["times", "timesnewroman", "timesroman", "liberationserif", "tinos", "nimbusroman", "nimbusromanno9l", "freeserif", "texgyretermes", "dejavuserif"],
    &["courier", "couriernew", "liberationmono", "cousine", "nimbusmono", "nimbusmonol", "nimbusmonops", "freemono", "dejavusansmono", "texgyrecursor"],
    &["calibri", "carlito"],
    &["cambria", "caladea"],
    &["arialnarrow", "liberationsansnarrow", "nimbussansnarrow"],
    &["georgia", "gelasio"],
];

fn squash(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase()
}

/// Splits a PDF font name such as "TimesNewRomanPS-BoldItalicMT" or
/// "Arial,Bold" into its family and style.
pub fn parse_pdf_font_name(name: &str) -> WantedFont {
    let lower = name.to_ascii_lowercase();
    let style = lower.rsplit_once(['-', ',']).map_or("", |(_, s)| s);
    let bold = ["bold", "black", "heavy", "semibold", "demi"].iter().any(|w| lower.contains(w)) || style == "bd" || style.ends_with("bd");
    let italic = ["italic", "oblique", "slanted"].iter().any(|w| lower.contains(w)) || style == "it" || style.ends_with("it") || style == "i";
    let base = lower.split(['-', ',']).next().unwrap_or(&lower);
    let mut family = squash(base);
    for tail in ["psmt", "mt", "ps", "regular", "bold", "italic", "boldoblique", "oblique"] {
        if family.len() > tail.len() + 2
            && let Some(f) = family.strip_suffix(tail)
        {
            family = f.to_owned();
        }
    }
    WantedFont { family, bold, italic }
}

fn alias_group(family: &str) -> Option<&'static [&'static str]> {
    ALIASES.iter().copied().find(|g| g.iter().any(|a| *a == family || (family.len() >= 5 && a.starts_with(family))))
}

/// How well an installed font answers a PDF font name, 0 when not at all.
pub fn name_score(w: &WantedFont, f: &FontFace) -> f32 {
    let fam = squash(&f.family);
    let full = squash(&f.name);
    let base = if fam == w.family || full == w.family {
        1.0
    } else if alias_group(&w.family).is_some_and(|g| g.contains(&fam.as_str())) {
        0.9
    } else if w.family.len() >= 4 && (fam.starts_with(&w.family) || w.family.starts_with(&fam)) && fam.len() >= 4 {
        0.7
    } else {
        return 0.0;
    };
    let style = if f.bold == w.bold { 1.0 } else { 0.75 } * if f.italic == w.italic { 1.0 } else { 0.75 };
    base * style
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdf_font_names() {
        assert_eq!(parse_pdf_font_name("TimesNewRomanPS-BoldItalicMT"), WantedFont { family: "timesnewroman".into(), bold: true, italic: true });
        assert_eq!(parse_pdf_font_name("Helvetica"), WantedFont { family: "helvetica".into(), bold: false, italic: false });
        assert_eq!(parse_pdf_font_name("Arial,Bold"), WantedFont { family: "arial".into(), bold: true, italic: false });
        assert_eq!(parse_pdf_font_name("Times-Roman").family, "times");
        assert_eq!(parse_pdf_font_name("Courier-Oblique"), WantedFont { family: "courier".into(), bold: false, italic: true });
        assert_eq!(parse_pdf_font_name("ArialMT").family, "arial");
    }

    #[test]
    fn spread_moves_edges() {
        let mut c = Cover::new(40, 1);
        c.data[20..40].fill(1.0);
        let mut fat = c.clone();
        spread(&mut fat, 3.0);
        let edge = |c: &Cover| c.data.iter().position(|&v| v >= 0.5).unwrap() as f32;
        assert!((edge(&c) - edge(&fat) - 3.0).abs() <= 1.0, "{} {}", edge(&c), edge(&fat));
        let mut thin = c.clone();
        spread(&mut thin, -3.0);
        assert!((edge(&thin) - edge(&c) - 3.0).abs() <= 1.0);
    }

    #[test]
    fn blur_is_measured() {
        let mut c = Cover::new(200, 60);
        for y in 0..60 {
            for x in 0..200 {
                c.data[y * 200 + x] = if (x / 25) % 2 == 1 { 1.0 } else { 0.0 };
            }
        }
        assert!(measure_blur(&c) < 0.6);
        let mut b = c.clone();
        gaussian(&mut b, 3.0);
        let m = measure_blur(&b);
        assert!((m - 3.0).abs() < 0.6, "{m}");
    }

    #[test]
    fn grain_is_repeatable_and_centred() {
        assert_eq!(grain(3, 4, 9), grain(3, 4, 9));
        let mean: f32 = (0..10_000).map(|i| grain(i % 100, i / 100, 1)).sum::<f32>() / 10_000.0;
        assert!(mean.abs() < 0.05, "{mean}");
    }
}
