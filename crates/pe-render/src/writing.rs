//! Text in any installed font and any writing system: Indian scripts such
//! as Devanagari, Bengali, Tamil or Malayalam, Arabic and Hebrew (written
//! right to left), Thai, Greek, Cyrillic, Chinese, Japanese and Korean.
//!
//! The PDF standard fonts only know Western European letters, so text in
//! any other script needs a real font. This module:
//! - lists the fonts on this computer and the scripts each can write
//!   ([`installed_fonts`]), and picks one for a piece of text
//!   ([`font_for`]);
//! - shapes the text with HarfRust (the Rust port of HarfBuzz), which
//!   joins letters, reorders vowel signs and forms conjuncts the way each
//!   script needs, and orders mixed right-to-left and left-to-right text
//!   ([`typeset`]);
//! - writes the shaped glyphs as real PDF text in a small PDF of their own
//!   ([`text_pdf`]): the font is embedded (only the glyphs used, for
//!   TrueType fonts), each glyph knows the letters it stands for, and
//!   letters that became one glyph, or one letter drawn as several, are
//!   marked with the text they stand for, so the words can be searched and
//!   copied. The page then takes that PDF in as a group ([`place`]).

use crate::smart::FontSource;
use crate::{RenderError, Result};
use lopdf::{Dictionary, Document, Object, Stream, dictionary};
use pdfium_render::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::OnceLock;

fn err(msg: impl Into<String>) -> RenderError {
    RenderError::Pdfium(msg.into())
}

/// A writing system, and the letters that show a font can write it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Writing {
    /// Its name, such as "Devanagari".
    pub name: &'static str,
    /// Languages written in it, to show people.
    pub languages: &'static str,
    /// Letters a font must have to count as writing it.
    pub sample: &'static str,
    ranges: &'static [(u32, u32)],
}

/// The writing systems this module tells apart. Fonts are listed by which
/// of these they can write; letters outside all of them (digits,
/// punctuation, symbols) are checked one by one.
pub const WRITINGS: &[Writing] = &[
    Writing { name: "Latin", languages: "English, Western European", sample: "AaZz", ranges: &[(0x41, 0x5A), (0x61, 0x7A), (0xC0, 0x24F), (0x1E00, 0x1EFF)] },
    Writing { name: "Devanagari", languages: "Hindi, Marathi, Nepali, Sanskrit", sample: "कि", ranges: &[(0x900, 0x97F), (0xA8E0, 0xA8FF)] },
    Writing { name: "Bengali", languages: "Bangla, Assamese", sample: "কি", ranges: &[(0x980, 0x9FF)] },
    Writing { name: "Gurmukhi", languages: "Punjabi", sample: "ਕਿ", ranges: &[(0xA00, 0xA7F)] },
    Writing { name: "Gujarati", languages: "Gujarati", sample: "કિ", ranges: &[(0xA80, 0xAFF)] },
    Writing { name: "Odia", languages: "Odia", sample: "କି", ranges: &[(0xB00, 0xB7F)] },
    Writing { name: "Tamil", languages: "Tamil", sample: "கி", ranges: &[(0xB80, 0xBFF)] },
    Writing { name: "Telugu", languages: "Telugu", sample: "కి", ranges: &[(0xC00, 0xC7F)] },
    Writing { name: "Kannada", languages: "Kannada", sample: "ಕಿ", ranges: &[(0xC80, 0xCFF)] },
    Writing { name: "Malayalam", languages: "Malayalam", sample: "കി", ranges: &[(0xD00, 0xD7F)] },
    Writing { name: "Sinhala", languages: "Sinhala", sample: "කි", ranges: &[(0xD80, 0xDFF)] },
    Writing { name: "Thai", languages: "Thai", sample: "กิ", ranges: &[(0xE00, 0xE7F)] },
    Writing { name: "Arabic", languages: "Arabic, Urdu, Persian", sample: "بم", ranges: &[(0x600, 0x6FF), (0x750, 0x77F), (0x8A0, 0x8FF), (0xFB50, 0xFDFF), (0xFE70, 0xFEFF)] },
    Writing { name: "Hebrew", languages: "Hebrew, Yiddish", sample: "בש", ranges: &[(0x590, 0x5FF), (0xFB1D, 0xFB4F)] },
    Writing { name: "Greek", languages: "Greek", sample: "αΩ", ranges: &[(0x370, 0x3FF), (0x1F00, 0x1FFF)] },
    Writing { name: "Cyrillic", languages: "Russian, Ukrainian, Bulgarian, Serbian", sample: "дЖ", ranges: &[(0x400, 0x52F)] },
    Writing { name: "Chinese", languages: "Chinese (Han characters)", sample: "中文", ranges: &[(0x3400, 0x4DBF), (0x4E00, 0x9FFF), (0xF900, 0xFAFF)] },
    Writing { name: "Japanese", languages: "Japanese kana", sample: "あア", ranges: &[(0x3040, 0x30FF), (0x31F0, 0x31FF)] },
    Writing { name: "Korean", languages: "Korean (Hangul)", sample: "한글", ranges: &[(0x1100, 0x11FF), (0x3130, 0x318F), (0xAC00, 0xD7AF)] },
];

/// Which of [`WRITINGS`] `c` belongs to, if any.
pub fn writing_of(c: char) -> Option<usize> {
    let u = c as u32;
    WRITINGS.iter().position(|w| w.ranges.iter().any(|&(a, b)| (a..=b).contains(&u)))
}

/// The writing systems of `text`, as a set of bits over [`WRITINGS`].
pub fn writings_in(text: &str) -> u64 {
    text.chars().filter_map(writing_of).fold(0, |m, i| m | 1 << i)
}

/// The names of the writing systems of `text`, in the order of [`WRITINGS`].
pub fn writing_names(mask: u64) -> Vec<&'static str> {
    WRITINGS.iter().enumerate().filter(|(i, _)| mask & (1 << i) != 0).map(|(_, w)| w.name).collect()
}

/// Whether `c` is a private-use letter or a noncharacter: Unicode gives it
/// no meaning, so whatever a font draws for it is that font's own idea.
pub fn no_fixed_meaning(c: char) -> bool {
    let u = c as u32;
    matches!(u, 0xE000..=0xF8FF | 0xF0000..=0x10FFFF | 0xFDD0..=0xFDEF) || u & 0xFFFE == 0xFFFE
}

/// Whether `c` has to be drawn: not a space, control or invisible joiner.
fn drawn(c: char) -> bool {
    !c.is_whitespace() && !c.is_control() && !matches!(c, '\u{200B}'..='\u{200F}' | '\u{2060}'..='\u{2064}' | '\u{FE00}'..='\u{FE0F}' | '\u{FEFF}')
}

/// A font installed on this computer, and the scripts it can write.
#[derive(Debug, Clone, PartialEq)]
pub struct InstalledFont {
    /// Full name, such as "Noto Sans Devanagari Bold".
    pub name: String,
    pub family: String,
    pub path: PathBuf,
    pub index: u32,
    pub bold: bool,
    pub italic: bool,
    /// The writing systems it has letters for, as bits over [`WRITINGS`].
    pub writings: u64,
    /// The details smart text matches against, for fonts with Latin letters.
    pub(crate) latin: Option<crate::smart::FontFace>,
    /// Its maker doesn't allow it to be put into documents, so it is never
    /// picked by itself (choosing it names the reason).
    pub restricted: bool,
}

impl InstalledFont {
    pub fn source(&self) -> FontSource {
        FontSource::File { path: self.path.clone(), index: self.index }
    }

    /// Whether it can write every script in `mask`.
    pub fn writes(&self, mask: u64) -> bool {
        self.writings & mask == mask
    }
}

/// Font files bigger than this are skipped.
const MAX_FONT_FILE: u64 = 40 << 20;

/// The installed fonts, once they have been looked through.
static INSTALLED: OnceLock<Vec<InstalledFont>> = OnceLock::new();

/// The installed fonts if they have already been looked through, without
/// waiting; a screen can show "looking" and ask again on its next frame.
pub fn installed_fonts_ready() -> Option<&'static [InstalledFont]> {
    INSTALLED.get().map(Vec::as_slice)
}

/// Every usable font on this computer (not emoji, symbol or fallback
/// fonts), sorted by name. Looked up once.
pub fn installed_fonts() -> &'static [InstalledFont] {
    INSTALLED.get_or_init(|| {
        let mut files = Vec::new();
        for d in crate::stamp::font_dirs() {
            crate::stamp::walk_fonts(&d, 4, &mut files);
        }
        files.sort();
        files.dedup();
        let mut out: Vec<InstalledFont> = Vec::new();
        for path in files {
            if std::fs::metadata(&path).map_or(true, |m| m.len() > MAX_FONT_FILE) {
                continue;
            }
            let Ok(data) = std::fs::read(&path) else { continue };
            let count = ttf_parser::fonts_in_collection(&data).unwrap_or(1).min(64);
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

fn describe(data: &[u8], path: &std::path::Path, index: u32) -> Option<InstalledFont> {
    let face = ttf_parser::Face::parse(data, index).ok()?;
    let name = crate::smart::name_of(&face, ttf_parser::name_id::FULL_NAME)?;
    let lower = name.to_lowercase();
    if ["emoji", "symbol", "unifont", "dingbat", "wingding", "webding", "fallback", "last resort", "lastresort", "mdl2", "fluent icons", "marlett"].iter().any(|w| lower.contains(w)) {
        return None;
    }
    // A font that maps whole ranges to one glyph (format 13, as Apple's
    // LastResort does) only shows placeholder boxes.
    if face.tables().cmap.is_some_and(|c| c.subtables.into_iter().any(|t| matches!(t.format, ttf_parser::cmap::Format::ManyToOneRangeMappings(_)))) {
        return None;
    }
    // Only outline fonts PDF can carry: TrueType or CFF outlines.
    let tables = face.raw_face();
    if tables.table(ttf_parser::Tag::from_bytes(b"glyf")).is_none() && tables.table(ttf_parser::Tag::from_bytes(b"CFF ")).is_none() {
        return None;
    }
    let writings = WRITINGS
        .iter()
        .enumerate()
        .filter(|(_, w)| w.sample.chars().all(|c| face.glyph_index(c).is_some_and(|g| g.0 != 0)))
        .fold(0u64, |m, (i, _)| m | 1 << i);
    if writings == 0 {
        return None;
    }
    let family = crate::smart::name_of(&face, ttf_parser::name_id::TYPOGRAPHIC_FAMILY)
        .or_else(|| crate::smart::name_of(&face, ttf_parser::name_id::FAMILY))
        .unwrap_or(name.clone());
    Some(InstalledFont {
        bold: face.is_bold() || lower.contains("bold") || lower.contains("black") || lower.contains("heavy"),
        italic: face.is_italic() || face.is_oblique() || lower.contains("italic") || lower.contains("oblique"),
        latin: crate::smart::describe(data, path, index),
        restricted: face.raw_face().table(ttf_parser::Tag::from_bytes(b"OS/2")).and_then(|t| be16(t, 8)).is_some_and(no_embedding),
        name,
        family,
        path: path.to_path_buf(),
        index,
        writings,
    })
}

/// Families that are good first choices for a script: the fonts Windows,
/// macOS and Linux use to show it, and the free Noto fonts.
const PREFERRED: &[&str] = &[
    "nirmala ui", "nirmala text", "kohinoor", "noto sans", "segoe ui", "sangam mn", "mangal", "latha", "kartika", "vrinda", "shruti", "raavi",
    "gautami", "tunga", "kalinga", "iskoola pota", "leelawadee", "thonburi", "geeza", "arial", "helvetica", "pingfang", "microsoft yahei",
    "hiragino sans", "yu gothic", "apple sd gothic", "malgun gothic", "lohit", "dejavu sans", "liberation sans",
];

fn preference(f: &InstalledFont) -> usize {
    let fam = f.family.to_lowercase();
    PREFERRED.iter().position(|p| fam.contains(p)).unwrap_or(PREFERRED.len())
}

/// The letters of `text` that the font `source` has no glyph for.
pub fn missing_letters(source: &FontSource, text: &str) -> Result<String> {
    let (data, index) = source.load()?;
    let face = ttf_parser::Face::parse(&data, index).map_err(|_| err("could not read that font"))?;
    let mut m: Vec<char> = text.chars().filter(|&c| drawn(c) && face.glyph_index(c).is_none_or(|g| g.0 == 0)).collect();
    m.sort_unstable();
    m.dedup();
    Ok(m.into_iter().collect())
}

/// An installed font that can write all of `text`, or `None` if none can.
/// Fonts that show the script on Windows, macOS and Linux come first, and
/// a bold one when `bold` is asked for.
///
/// Text with letters that mean nothing by themselves (private-use and
/// noncharacters, which each font draws as it likes) gets `None`.
pub fn font_for(text: &str, bold: bool) -> Option<&'static InstalledFont> {
    if text.chars().any(no_fixed_meaning) {
        return None;
    }
    let need = writings_in(text);
    let mut candidates: Vec<&InstalledFont> = installed_fonts().iter().filter(|f| f.writes(need) && !f.italic && !f.restricted).collect();
    candidates.sort_by_key(|f| (f.bold != bold, preference(f), f.name.len(), f.name.to_lowercase()));
    candidates.into_iter().find(|f| missing_letters(&f.source(), text).is_ok_and(|m| m.is_empty()))
}

/// One glyph, placed relative to its line's start and baseline, in points
/// (y up).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glyph {
    pub id: u16,
    pub x: f32,
    pub y: f32,
}

/// Glyphs that stand together for a piece of the text.
#[derive(Debug, Clone, PartialEq)]
pub struct Cluster {
    /// The cluster's glyphs, as a range of its line's glyphs.
    pub glyphs: std::ops::Range<usize>,
    pub text: String,
}

/// A shaped line, glyphs in the order they are drawn (left to right).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Line {
    pub glyphs: Vec<Glyph>,
    pub clusters: Vec<Cluster>,
    pub width: f32,
}

/// Text shaped in one font and size, ready to write ([`text_pdf`]).
#[derive(Debug, Clone)]
pub struct Typeset {
    pub lines: Vec<Line>,
    pub size: f32,
    /// Height of the font above and below the baseline, in points.
    pub ascent: f32,
    pub descent: f32,
    /// Distance between baselines.
    pub line_height: f32,
    font: FontSource,
}

impl Typeset {
    /// The widest line.
    pub fn width(&self) -> f32 {
        self.lines.iter().map(|l| l.width).fold(0.0, f32::max)
    }

    /// From the top of the first line to the bottom of the last.
    pub fn height(&self) -> f32 {
        self.ascent + self.descent + self.line_height * (self.lines.len().max(1) - 1) as f32
    }
}

/// Distance between lines, as a share of the size (as for the standard
/// fonts).
pub const LINE_GAP: f32 = 1.2;

/// Shapes `text` in `font` at `size` points: each line on its own, with
/// right-to-left parts in their order and each script shaped as it needs.
/// Fails when the font has no glyph for a letter.
pub fn typeset(font: &FontSource, text: &str, size: f32) -> Result<Typeset> {
    let missing = missing_letters(font, text)?;
    if !missing.is_empty() {
        return Err(err(format!("the font {} has no {missing}", font.label())));
    }
    let (data, index) = font.load()?;
    let face = ttf_parser::Face::parse(&data, index).map_err(|_| err("could not read that font"))?;
    let upem = face.units_per_em() as f32;
    let k = size / upem;
    let blob: std::sync::Arc<dyn AsRef<[u8]> + Send + Sync> = data.clone();
    let shaper = harfrust::Font::new(harfrust::font::Blob::from(blob), index).ok_or_else(|| err("could not read that font"))?;
    let shaper_font = harfrust::ShaperFont::new(&shaper);
    let mut buffer = harfrust::Buffer::new();
    let mut lines = Vec::new();
    for line in text.split('\n') {
        let line = line.trim_end_matches('\r');
        let mut out = Line::default();
        if !line.is_empty() {
            for (seg, rtl) in segments(line) {
                buffer.clear();
                buffer.push_str(seg);
                buffer.guess_segment_properties();
                buffer.set_direction(if rtl { harfrust::Direction::RightToLeft } else { harfrust::Direction::LeftToRight });
                if harfrust::shape(&shaper_font, &mut buffer, harfrust::ShapeOptions::new()).is_err() {
                    return Err(err("could not set that text in this font"));
                }
                add_shaped(&mut out, seg, buffer.glyph_infos(), buffer.glyph_positions(), k);
            }
        }
        lines.push(out);
    }
    let ascent = face.ascender() as f32 * k;
    let descent = -(face.descender() as f32) * k;
    Ok(Typeset { lines, size, ascent, descent, line_height: size * LINE_GAP, font: font.clone() })
}

/// The parts of `line` to shape one by one, in the order they are drawn
/// (left to right), and whether each is written right to left: runs of
/// one direction (Unicode's bidirectional algorithm), split where the
/// script changes.
fn segments(line: &str) -> Vec<(&str, bool)> {
    let info = unicode_bidi::BidiInfo::new(line, None);
    let mut out = Vec::new();
    for para in &info.paragraphs {
        let (levels, runs) = info.visual_runs(para, para.range.clone());
        for run in runs {
            let rtl = levels[run.start].is_rtl();
            let mut parts = by_script(&line[run.clone()]);
            if rtl {
                parts.reverse();
            }
            out.extend(parts.into_iter().map(|p| (p, rtl)));
        }
    }
    out
}

/// Splits `s` where its script changes. Digits, spaces and punctuation go
/// with the script before them (or after them, at the start).
fn by_script(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut current: Option<usize> = None;
    for (i, c) in s.char_indices() {
        let Some(w) = writing_of(c) else { continue };
        match current {
            None => current = Some(w),
            Some(cur) if cur != w => {
                parts.push(&s[start..i]);
                start = i;
                current = Some(w);
            }
            _ => {}
        }
    }
    parts.push(&s[start..]);
    parts.retain(|p| !p.is_empty());
    parts
}

fn add_shaped(out: &mut Line, seg: &str, infos: &[harfrust::GlyphInfo], positions: &[harfrust::GlyphPosition], k: f32) {
    // Where each cluster's text ends: at the next cluster's start.
    let mut starts: Vec<u32> = infos.iter().map(|g| g.cluster).collect();
    starts.sort_unstable();
    starts.dedup();
    let end_of = |c: u32| starts.iter().find(|&&s| s > c).map_or(seg.len(), |&s| s as usize);
    let mut pen = out.width;
    let mut i = 0;
    while i < infos.len() {
        let c = infos[i].cluster;
        let first = out.glyphs.len();
        while i < infos.len() && infos[i].cluster == c {
            let (g, p) = (&infos[i], &positions[i]);
            out.glyphs.push(Glyph { id: g.glyph_id.min(u16::MAX as u32) as u16, x: pen + p.x_offset as f32 * k, y: p.y_offset as f32 * k });
            pen += p.x_advance as f32 * k;
            i += 1;
        }
        let text = seg.get(c as usize..end_of(c)).unwrap_or("").to_owned();
        out.clusters.push(Cluster { glyphs: first..out.glyphs.len(), text });
    }
    out.width = pen;
}

// ----------------------------------------------------------------------------
// Writing the PDF.

/// Room left around the text in its PDF, as a share of the size, so that
/// letters reaching past the font's ascent, descent or advance aren't cut.
const MARGIN: f32 = 1.0;

/// A one-page PDF holding `t` as real text in colour `color`. The page is
/// the text's box plus a margin of `t.size * MARGIN` on every side; the
/// first line's top-left corner is at (margin, page height - margin).
pub fn text_pdf(t: &Typeset, color: [u8; 3]) -> Result<Vec<u8>> {
    text_pdf_placed(t, color, None).map(|(bytes, _)| bytes)
}

/// [`text_pdf`], or with `placed` (a PDF matrix a b c d e f) the text moved
/// to where it goes on another page, on a page from 0, 0 that holds it; also
/// gives that page's bottom-left corner.
/// Imported unmoved, the text's letters are then found where they show:
/// PDFium leaves an imported page's own matrix out of where it says some
/// letters are (those with replacement text), so it must not have one.
fn text_pdf_placed(t: &Typeset, color: [u8; 3], placed: Option<[f32; 6]>) -> Result<(Vec<u8>, (f32, f32))> {
    let (data, index) = t.font.load()?;
    let face = ttf_parser::Face::parse(&data, index).map_err(|_| err("could not read that font"))?;
    let upem = face.units_per_em() as f32;
    let used: BTreeSet<u16> = t.lines.iter().flat_map(|l| l.glyphs.iter().map(|g| g.id)).collect();
    let (program, cff) = embeddable(&data, index, &used, &t.font.label())?;

    // Glyph widths in thousandths of the size, as the PDF font gives them.
    let widths: BTreeMap<u16, f32> =
        used.iter().map(|&g| (g, face.glyph_hor_advance(ttf_parser::GlyphId(g)).unwrap_or(0) as f32 * 1000.0 / upem)).collect();
    let (to_unicode, spans) = unicode_map(t, &face);

    let m = t.size * MARGIN;
    let page_w = t.width() + 2.0 * m;
    let page_h = t.height() + 2.0 * m;
    let mut content = content_stream(t, &face, color, &widths, &spans, m, page_h - m - t.ascent);
    let mut media = [0.0, 0.0, page_w, page_h];
    if let Some([a, b, c, d, e, f]) = placed {
        content = format!("q {} {} {} {} {} {} cm\n{content}Q\n", num(a), num(b), num(c), num(d), num(e), num(f));
        let corners = [(0.0, 0.0), (page_w, 0.0), (0.0, page_h), (page_w, page_h)].map(|(x, y)| (a * x + c * y + e, b * x + d * y + f));
        let fold = |pick: fn(&(f32, f32)) -> f32, min: bool| {
            corners.iter().map(pick).fold(if min { f32::INFINITY } else { f32::NEG_INFINITY }, if min { f32::min } else { f32::max })
        };
        // Starting at 0, 0: PDFium moves an imported page by its corner.
        media = [fold(|p| p.0, true).min(0.0), fold(|p| p.1, true).min(0.0), fold(|p| p.0, false).max(1.0), fold(|p| p.1, false).max(1.0)];
    }

    let mut doc = Document::with_version("1.7");
    let pages_id = doc.new_object_id();
    let name = format!("{}+{}", subset_tag(&used), ps_name(&face));

    let mut file_dict = Dictionary::new();
    if cff {
        file_dict.set("Subtype", Object::Name(b"OpenType".to_vec()));
    } else {
        file_dict.set("Length1", program.len() as i64);
    }
    let mut file = Stream::new(file_dict, program);
    let _ = file.compress();
    let file_id = doc.add_object(file);

    let bbox = face.global_bounding_box();
    let s = 1000.0 / upem;
    let mut descriptor = dictionary! {
        "Type" => "FontDescriptor",
        "FontName" => Object::Name(name.clone().into_bytes()),
        "Flags" => 4,
        "FontBBox" => vec![
            (bbox.x_min as f32 * s).into(), (bbox.y_min as f32 * s).into(),
            (bbox.x_max as f32 * s).into(), (bbox.y_max as f32 * s).into(),
        ],
        "ItalicAngle" => face.italic_angle(),
        "Ascent" => face.ascender() as f32 * s,
        "Descent" => face.descender() as f32 * s,
        "CapHeight" => face.capital_height().unwrap_or(face.ascender()) as f32 * s,
        "StemV" => 80,
    };
    descriptor.set(if cff { "FontFile3" } else { "FontFile2" }, Object::Reference(file_id));
    let descriptor_id = doc.add_object(descriptor);

    let mut w_array: Vec<Object> = Vec::new();
    for (&g, &w) in &widths {
        w_array.push((g as i64).into());
        w_array.push(Object::Array(vec![w.round().into()]));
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
        "FontDescriptor" => descriptor_id,
        "DW" => 0,
        "W" => w_array,
    };
    if !cff {
        cid.set("CIDToGIDMap", "Identity");
    }
    let cid_id = doc.add_object(cid);
    let mut cmap = Stream::new(Dictionary::new(), to_unicode.into_bytes());
    let _ = cmap.compress();
    let cmap_id = doc.add_object(cmap);
    let font_id = doc.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type0",
        "BaseFont" => Object::Name(name.into_bytes()),
        "Encoding" => "Identity-H",
        "DescendantFonts" => vec![Object::Reference(cid_id)],
        "ToUnicode" => cmap_id,
    });
    let mut contents = Stream::new(Dictionary::new(), content.into_bytes());
    let _ = contents.compress();
    let contents_id = doc.add_object(contents);
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => media.iter().map(|&v| Object::Real(v)).collect::<Vec<_>>(),
        "Resources" => dictionary! { "Font" => dictionary! { "F1" => font_id } },
        "Contents" => contents_id,
    });
    doc.objects.insert(pages_id, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => vec![page_id.into()], "Count" => 1 }));
    let catalog_id = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog_id);
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|e| err(format!("could not write the text: {e}")))?;
    Ok((out, (media[0], media[1])))
}

/// Six capital letters naming a subset of a font, as PDF asks.
fn subset_tag(used: &BTreeSet<u16>) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for g in used {
        h = (h ^ *g as u64).wrapping_mul(0x100_0000_01b3);
    }
    (0..6).map(|i| (b'A' + ((h >> (i * 5)) % 26) as u8) as char).collect()
}

/// The font's PostScript name, cut down to letters, digits and dashes.
fn ps_name(face: &ttf_parser::Face<'_>) -> String {
    let n = crate::smart::name_of(face, ttf_parser::name_id::POST_SCRIPT_NAME)
        .or_else(|| crate::smart::name_of(face, ttf_parser::name_id::FULL_NAME))
        .unwrap_or_default();
    let n: String = n.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(60).collect();
    if n.is_empty() { "Font".into() } else { n }
}

/// What each glyph stands for (the font's ToUnicode map) and the clusters
/// that must be marked with their text, by line and cluster.
fn unicode_map(t: &Typeset, face: &ttf_parser::Face<'_>) -> (String, BTreeSet<(usize, usize)>) {
    let mut map: BTreeMap<u16, String> = BTreeMap::new();
    let mut spans = BTreeSet::new();
    // A glyph that is one letter on its own stands for that letter.
    for line in &t.lines {
        for cl in &line.clusters {
            if cl.glyphs.len() == 1 && !cl.text.is_empty() {
                map.entry(line.glyphs[cl.glyphs.start].id).or_insert_with(|| cl.text.clone());
            }
        }
    }
    // Every letter's own glyph, so a reader can find the letters of a
    // marked cluster in the font.
    for c in t.lines.iter().flat_map(|l| l.clusters.iter().flat_map(|cl| cl.text.chars())) {
        if let Some(g) = face.glyph_index(c).filter(|g| g.0 != 0) {
            map.entry(g.0).or_insert_with(|| c.to_string());
        }
    }
    for (li, line) in t.lines.iter().enumerate() {
        for (ci, cl) in line.clusters.iter().enumerate() {
            let plain = cl.glyphs.len() == 1 && map.get(&line.glyphs[cl.glyphs.start].id) == Some(&cl.text);
            if !plain && !cl.text.is_empty() && !cl.glyphs.is_empty() {
                spans.insert((li, ci));
            }
        }
    }
    let mut s = String::from(
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n",
    );
    let entries: Vec<(&u16, &String)> = map.iter().collect();
    for chunk in entries.chunks(100) {
        s.push_str(&format!("{} beginbfchar\n", chunk.len()));
        for (g, text) in chunk {
            s.push_str(&format!("<{:04X}> <{}>\n", g, utf16_hex(text)));
        }
        s.push_str("endbfchar\n");
    }
    s.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    (s, spans)
}

fn utf16_hex(s: &str) -> String {
    s.encode_utf16().map(|u| format!("{u:04X}")).collect()
}

fn num(v: f32) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    if r == r.trunc() { format!("{}", r as i64) } else { format!("{r}") }
}

/// Writes a glyph's outline as a path, placed at `(x, y)` and scaled by
/// `k` points per font unit.
struct PathOut<'a> {
    s: &'a mut String,
    x: f32,
    y: f32,
    k: f32,
    last: (f32, f32),
}

impl PathOut<'_> {
    fn pt(&self, x: f32, y: f32) -> String {
        format!("{} {}", num(self.x + x * self.k), num(self.y + y * self.k))
    }
}

impl ttf_parser::OutlineBuilder for PathOut<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        let p = self.pt(x, y);
        self.s.push_str(&format!("{p} m\n"));
        self.last = (x, y);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.pt(x, y);
        self.s.push_str(&format!("{p} l\n"));
        self.last = (x, y);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        // The cubic curve that draws the same quadratic one.
        let (x0, y0) = self.last;
        let c1 = self.pt(x0 + (x1 - x0) * 2.0 / 3.0, y0 + (y1 - y0) * 2.0 / 3.0);
        let c2 = self.pt(x + (x1 - x) * 2.0 / 3.0, y + (y1 - y) * 2.0 / 3.0);
        let p = self.pt(x, y);
        self.s.push_str(&format!("{c1} {c2} {p} c\n"));
        self.last = (x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (c1, c2, p) = (self.pt(x1, y1), self.pt(x2, y2), self.pt(x, y));
        self.s.push_str(&format!("{c1} {c2} {p} c\n"));
        self.last = (x, y);
    }
    fn close(&mut self) {
        self.s.push_str("h\n");
    }
}

/// The page's drawing: every line's glyphs at their places, in runs that
/// a reader keeps together, with marked clusters wrapped in their text.
///
/// A reader takes each run of text (each TJ) as one piece, and keeps the
/// marked text of a cluster only for its first piece; it may also reorder
/// pieces left to right. So a cluster is written as one piece: the glyphs
/// on its first glyph's baseline as text, and any glyph moved up or down
/// from it (such as a vowel sign below a letter) as a drawn shape, which
/// readers don't take for text. The cluster's marked text covers it.
fn content_stream(t: &Typeset, face: &ttf_parser::Face<'_>, color: [u8; 3], widths: &BTreeMap<u16, f32>, spans: &BTreeSet<(usize, usize)>, left: f32, first_baseline: f32) -> String {
    let mut s = String::new();
    let mut shapes = String::new();
    let k = t.size / face.units_per_em() as f32;
    let [r, g, b] = color.map(|c| c as f32 / 255.0);
    let fill = format!("{} {} {} rg", num(r), num(g), num(b));
    s.push_str(&format!("q {fill} BT /F1 {} Tf\n", num(t.size)));
    for (li, line) in t.lines.iter().enumerate() {
        let base = first_baseline - li as f32 * t.line_height;
        // Where the next glyph goes if nothing moves it, while a TJ is open.
        let mut open: Option<(f32, f32)> = None;
        let close = |s: &mut String, open: &mut Option<(f32, f32)>| {
            if open.take().is_some() {
                s.push_str("] TJ\n");
            }
        };
        let mut ci = 0;
        while ci < line.clusters.len() {
            let cl = &line.clusters[ci];
            let marked = spans.contains(&(li, ci));
            // Spaces after a marked cluster go in with it: a piece of text
            // that is only a space is lost by readers.
            let mut end = ci + 1;
            while marked && end < line.clusters.len() && line.clusters[end].text.chars().all(char::is_whitespace) && !spans.contains(&(li, end)) {
                end += 1;
            }
            let glyphs = &line.glyphs[cl.glyphs.start..line.clusters[end - 1].glyphs.end];
            let text_of: String = line.clusters[ci..end].iter().map(|c| c.text.as_str()).collect();
            ci = end;
            let Some(first) = glyphs.first() else { continue };
            if marked {
                close(&mut s, &mut open);
                let mut text = vec![0xFEu8, 0xFF];
                text.extend(text_of.encode_utf16().flat_map(u16::to_be_bytes));
                let hex: String = text.iter().map(|b| format!("{b:02X}")).collect();
                s.push_str(&format!("/Span <</ActualText <{hex}>>> BDC\n"));
            }
            for gl in glyphs {
                let (x, y) = (left + gl.x, base + gl.y);
                if (gl.y - first.y).abs() > 0.001 {
                    let mut out = PathOut { s: &mut shapes, x, y, k, last: (0.0, 0.0) };
                    if face.outline_glyph(ttf_parser::GlyphId(gl.id), &mut out).is_some() {
                        shapes.push_str("f\n");
                    }
                    continue;
                }
                match open {
                    Some((ox, oy)) if (oy - y).abs() < 0.001 => {
                        let adj = (ox - x) * 1000.0 / t.size;
                        if adj.abs() > 0.05 {
                            s.push_str(&format!("{} ", num(adj)));
                        }
                    }
                    _ => {
                        close(&mut s, &mut open);
                        s.push_str(&format!("1 0 0 1 {} {} Tm [", num(x), num(y)));
                    }
                }
                s.push_str(&format!("<{:04X}>", gl.id));
                open = Some((x + widths.get(&gl.id).copied().unwrap_or(0.0) * t.size / 1000.0, y));
            }
            if marked {
                close(&mut s, &mut open);
                s.push_str("EMC\n");
            }
        }
        close(&mut s, &mut open);
    }
    s.push_str("ET\n");
    if !shapes.is_empty() {
        s.push_str(&format!("{fill}\n{shapes}"));
    }
    s.push_str("Q\n");
    s
}

// ----------------------------------------------------------------------------
// The font program.

fn be16(d: &[u8], at: usize) -> Option<u16> {
    d.get(at..at + 2).map(|b| u16::from_be_bytes([b[0], b[1]]))
}

fn be32(d: &[u8], at: usize) -> Option<u32> {
    d.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// The tables of face `index` of a font file (or collection).
fn tables(data: &[u8], index: u32) -> Option<Vec<([u8; 4], &[u8])>> {
    let start = if data.get(0..4) == Some(b"ttcf") { be32(data, 12 + 4 * index as usize)? as usize } else { 0 };
    let n = be16(data, start + 4)? as usize;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let r = start + 12 + i * 16;
        let tag: [u8; 4] = data.get(r..r + 4)?.try_into().ok()?;
        let off = be32(data, r + 8)? as usize;
        let len = be32(data, r + 12)? as usize;
        out.push((tag, data.get(off..off.checked_add(len)?)?));
    }
    Some(out)
}

/// Whether the OS/2 embedding flags `fs_type` forbid putting the font's
/// outlines into a document: restricted licence, or bitmaps only.
fn no_embedding(fs_type: u16) -> bool {
    fs_type & 0x000F == 0x0002 || fs_type & 0x0200 != 0
}

/// The font program to embed for face `index` of `data`, and whether it
/// has CFF outlines (embedded as OpenType) rather than TrueType ones. A
/// TrueType font keeps only the glyphs in `used` (and the parts they are
/// built from); glyph numbers stay the same.
fn embeddable(data: &[u8], index: u32, used: &BTreeSet<u16>, label: &str) -> Result<(Vec<u8>, bool)> {
    let tabs = tables(data, index).ok_or_else(|| err("could not read that font"))?;
    let get = |t: &[u8; 4]| tabs.iter().find(|(tag, _)| tag == t).map(|(_, d)| *d);
    if get(b"OS/2").and_then(|os2| be16(os2, 8)).is_some_and(no_embedding) {
        return Err(err(format!("the maker of the font {label} does not allow it to be put into documents; choose another font")));
    }
    if get(b"CFF ").is_some() {
        let keep: [&[u8; 4]; 9] = [b"CFF ", b"OS/2", b"cmap", b"head", b"hhea", b"hmtx", b"maxp", b"name", b"post"];
        let picked: Vec<([u8; 4], Vec<u8>)> = keep.iter().filter_map(|t| get(t).map(|d| (**t, d.to_vec()))).collect();
        return Ok((sfnt(picked, b"OTTO"), true));
    }
    let (Some(glyf), Some(loca), Some(head)) = (get(b"glyf"), get(b"loca"), get(b"head")) else {
        return Err(err(format!("the font {label} can't be put into a PDF (it has no outlines PDF can carry); choose another font")));
    };
    let long = be16(head, 50) == Some(1);
    let count = get(b"maxp").and_then(|m| be16(m, 4)).unwrap_or(0) as usize;
    let offset = |g: usize| -> Option<usize> { if long { be32(loca, g * 4).map(|v| v as usize) } else { be16(loca, g * 2).map(|v| v as usize * 2) } };
    let glyph = |g: usize| -> &[u8] {
        match (offset(g), offset(g + 1)) {
            (Some(a), Some(b)) if a < b => glyf.get(a..b).unwrap_or(&[]),
            _ => &[],
        }
    };
    // The glyphs used, glyph 0 and every part of a composite glyph; every
    // glyph when the font's maker asks for it not to be cut down.
    let whole = get(b"OS/2").and_then(|os2| be16(os2, 8)).is_some_and(|fs| fs & 0x0100 != 0);
    let mut keep: BTreeSet<u16> = if whole { (0..count.min(u16::MAX as usize) as u16).collect() } else { used.clone() };
    keep.insert(0);
    let mut todo: Vec<u16> = keep.iter().copied().collect();
    while let Some(g) = todo.pop() {
        let d = glyph(g as usize);
        if d.len() < 10 || (d[0] as i8) >= 0 {
            continue;
        }
        let mut at = 10;
        while let (Some(flags), Some(part)) = (be16(d, at), be16(d, at + 2)) {
            if keep.insert(part) {
                todo.push(part);
            }
            at += 4 + if flags & 1 != 0 { 4 } else { 2 };
            at += if flags & 0x08 != 0 {
                2
            } else if flags & 0x40 != 0 {
                4
            } else if flags & 0x80 != 0 {
                8
            } else {
                0
            };
            if flags & 0x20 == 0 {
                break;
            }
        }
    }
    let mut new_glyf = Vec::new();
    let mut new_loca = Vec::with_capacity((count + 1) * 4);
    for g in 0..count {
        new_loca.extend((new_glyf.len() as u32).to_be_bytes());
        if keep.contains(&(g as u16)) {
            new_glyf.extend_from_slice(glyph(g));
            while new_glyf.len() % 4 != 0 {
                new_glyf.push(0);
            }
        }
    }
    new_loca.extend((new_glyf.len() as u32).to_be_bytes());
    let mut new_head = head.to_vec();
    if new_head.len() >= 54 {
        new_head[8..12].copy_from_slice(&[0; 4]);
        new_head[50..52].copy_from_slice(&1u16.to_be_bytes());
    }
    let mut picked: Vec<([u8; 4], Vec<u8>)> = vec![(*b"glyf", new_glyf), (*b"head", new_head), (*b"loca", new_loca)];
    for t in [b"OS/2", b"cmap", b"cvt ", b"fpgm", b"hhea", b"hmtx", b"maxp", b"name", b"post", b"prep"] {
        if let Some(d) = get(t) {
            picked.push((*t, d.to_vec()));
        }
    }
    Ok((sfnt(picked, &[0, 1, 0, 0]), false))
}

/// A font file made of `tables`.
fn sfnt(mut tables: Vec<([u8; 4], Vec<u8>)>, version: &[u8; 4]) -> Vec<u8> {
    tables.sort_by_key(|(t, _)| *t);
    let n = tables.len() as u16;
    let pow = 1u16 << (15 - n.max(1).leading_zeros());
    let mut out = Vec::new();
    out.extend_from_slice(version);
    out.extend(n.to_be_bytes());
    out.extend((pow * 16).to_be_bytes());
    out.extend((pow.trailing_zeros() as u16).to_be_bytes());
    out.extend((n * 16 - pow * 16).to_be_bytes());
    let mut offset = 12 + 16 * tables.len();
    for (tag, d) in &tables {
        out.extend_from_slice(tag);
        out.extend(checksum(d).to_be_bytes());
        out.extend((offset as u32).to_be_bytes());
        out.extend((d.len() as u32).to_be_bytes());
        offset += d.len().div_ceil(4) * 4;
    }
    let mut head_at = None;
    for (tag, d) in &tables {
        if tag == b"head" {
            head_at = Some(out.len());
        }
        out.extend_from_slice(d);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    if let Some(h) = head_at.filter(|h| out.len() >= h + 12) {
        let adj = 0xB1B0_AFBAu32.wrapping_sub(checksum(&out));
        out[h + 8..h + 12].copy_from_slice(&adj.to_be_bytes());
    }
    out
}

fn checksum(d: &[u8]) -> u32 {
    d.chunks(4).fold(0u32, |s, c| {
        let mut b = [0u8; 4];
        b[..c.len()].copy_from_slice(c);
        s.wrapping_add(u32::from_be_bytes(b))
    })
}

// ----------------------------------------------------------------------------
// Putting it on a page.

/// Adds `t` to page `p` with its first line's top-left corner at the shown
/// point `(x, y)`, scaled by `scale` (1 keeps its size).
pub(crate) fn place(b: &dyn PdfiumLibraryBindings, doc: FPDF_DOCUMENT, p: FPDF_PAGE, t: &Typeset, color: [u8; 3], (x, y): (f32, f32), scale: f32) -> Result<()> {
    let geom = crate::edit::Geom::of(b, p);
    // The text PDF's origin is its bottom-left corner, a margin below and
    // left of the text's box.
    let m = t.size * MARGIN * scale;
    let (ox, oy) = (x - m, y + t.height() * scale + m);
    let o = geom.to_pdf(ox, oy);
    let r = geom.to_pdf(ox + scale, oy);
    let u = geom.to_pdf(ox, oy - scale);
    let (bytes, corner) = text_pdf_placed(t, color, Some([r.0 - o.0, r.1 - o.1, u.0 - o.0, u.1 - o.1, o.0, o.1]))?;
    let scratch = unsafe { b.FPDF_LoadMemDocument(&bytes, None) };
    if scratch.is_null() {
        return Err(err("could not read the text it made"));
    }
    let made = (|| {
        let xo = unsafe { b.FPDF_NewXObjectFromPage(doc, scratch, 0) };
        if xo.is_null() {
            return None;
        }
        let obj = unsafe { b.FPDF_NewFormObjectFromXObject(xo) };
        unsafe { b.FPDF_CloseXObject(xo) };
        (!obj.is_null()).then_some(obj)
    })();
    unsafe { b.FPDF_CloseDocument(scratch) };
    let obj = made.ok_or_else(|| err("could not add the text"))?;
    unsafe {
        // Only on pages whose space reaches below 0 (rare): moved back
        // into place, though then a few letters are found off their spot.
        if corner != (0.0, 0.0) {
            let shift = FS_MATRIX { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: corner.0, f: corner.1 };
            b.FPDFPageObj_SetMatrix(obj, &shift);
        }
        b.FPDFPage_InsertObject(p, obj);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_are_told_apart() {
        assert_eq!(writing_names(writings_in("नमस्ते and മലയാളം 123")), vec!["Latin", "Devanagari", "Malayalam"]);
        assert_eq!(writings_in("123 !?"), 0);
        assert_eq!(by_script("नमस्ते world"), vec!["नमस्ते ", "world"]);
        assert_eq!(by_script("12 abc"), vec!["12 abc"]);
    }

    #[test]
    fn right_to_left_runs_come_in_drawing_order() {
        let segs = segments("abc שלום def");
        assert_eq!(segs.len(), 3);
        assert_eq!(segs[0], ("abc ", false));
        assert!(segs[1].1 && segs[1].0.contains("שלום"));
        assert_eq!(segs[2], (" def", false));
    }

    #[test]
    fn font_files_are_rebuilt_with_good_checksums() {
        let f = sfnt(vec![(*b"head", vec![0; 54]), (*b"abcd", vec![1, 2, 3])], &[0, 1, 0, 0]);
        assert_eq!(checksum(&f), 0xB1B0_AFBA);
        let t = tables(&f, 0).unwrap();
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].1, &[1, 2, 3]);
    }
}
