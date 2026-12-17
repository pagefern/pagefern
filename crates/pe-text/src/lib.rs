//! Fonts, shaping and line breaking for Pagefern templates, without PDFium.
//!
//! - [`FontBook`] holds the fonts a render may use: the built-in Noto
//!   families (Sans, Serif, Mono, and Noto Sans for nine Indian scripts)
//!   and fonts packed with a template. It picks a font for each letter,
//!   falling back through the template's fallback fonts and the built-in
//!   script fonts, so a Devanagari word inside a Latin line just works.
//! - [`shape`] shapes styled text with HarfRust (joining, conjuncts, vowel
//!   reordering, kerning), splits it by direction (Unicode bidi) and finds
//!   where lines may break (UAX #14); [`Shaped::break_lines`] fills lines
//!   and [`Shaped::line`] gives a line's glyphs in drawing order.
//! - [`subset`] cuts a font down to the glyphs a document uses, for
//!   embedding.

mod shape;
mod subset;

pub use shape::{Break, LineGlyph, Para, Shaped, ShapedRun, SpanIn, shape};
pub use subset::{embeddable, subset_tag};

use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// Index of a font in a [`FontBook`].
pub type FontId = usize;

type Bytes = Arc<dyn AsRef<[u8]> + Send + Sync>;

/// One font face.
pub struct Font {
    pub family: String,
    pub bold: bool,
    pub italic: bool,
    /// PostScript name, letters, digits and dashes only.
    pub ps_name: String,
    data: Bytes,
    pub index: u32,
    pub upem: f32,
    /// Above and below the baseline, as a share of the size (descent > 0).
    pub ascent: f32,
    pub descent: f32,
    /// Height of capitals, as a share of the size.
    pub cap_height: f32,
    /// Bounding box in font units.
    pub bbox: [i16; 4],
    pub italic_angle: f32,
    shaper: OnceLock<Option<harfrust::Font>>,
    cmap: OnceLock<std::collections::HashSet<u32>>,
}

impl std::fmt::Debug for Font {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Font({} {}{})", self.family, if self.bold { "bold" } else { "" }, if self.italic { " italic" } else { "" })
    }
}

impl Font {
    /// Reads face `index` of `data`.
    pub fn load(family: &str, bold: bool, italic: bool, data: Bytes, index: u32) -> Result<Font, String> {
        let face = ttf_parser::Face::parse((*data).as_ref(), index).map_err(|e| format!("not a font file this program can read ({e})"))?;
        let upem = face.units_per_em() as f32;
        let ps_name = name_of(&face, ttf_parser::name_id::POST_SCRIPT_NAME)
            .or_else(|| name_of(&face, ttf_parser::name_id::FULL_NAME))
            .unwrap_or_default();
        let mut ps_name: String = ps_name.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(60).collect();
        if ps_name.is_empty() {
            ps_name = "Font".into();
        }
        let b = face.global_bounding_box();
        let font = Font {
            family: family.to_owned(),
            bold,
            italic,
            ps_name,
            index,
            upem,
            ascent: face.ascender() as f32 / upem,
            descent: -(face.descender() as f32) / upem,
            cap_height: face.capital_height().map_or(0.7, |c| c as f32 / upem),
            bbox: [b.x_min, b.y_min, b.x_max, b.y_max],
            italic_angle: face.italic_angle(),
            data,
            shaper: OnceLock::new(),
            cmap: OnceLock::new(),
        };
        Ok(font)
    }

    pub fn data(&self) -> &[u8] {
        (*self.data).as_ref()
    }

    /// Parsed face; the data was read once already, so this cannot fail.
    pub fn face(&self) -> ttf_parser::Face<'_> {
        ttf_parser::Face::parse(self.data(), self.index).expect("font was read before")
    }

    /// Whether the font has a glyph for `c`.
    pub fn covers(&self, c: char) -> bool {
        self.cmap
            .get_or_init(|| {
                let face = self.face();
                let mut set = std::collections::HashSet::new();
                if let Some(cmap) = face.tables().cmap {
                    for st in cmap.subtables {
                        if st.is_unicode() {
                            st.codepoints(|cp| {
                                if st.glyph_index(cp).is_some_and(|g| g.0 != 0) {
                                    set.insert(cp);
                                }
                            });
                        }
                    }
                }
                set
            })
            .contains(&(c as u32))
    }

    fn shaper(&self) -> Option<&harfrust::Font> {
        self.shaper
            .get_or_init(|| {
                let blob: Arc<dyn AsRef<[u8]> + Send + Sync> = self.data.clone();
                harfrust::Font::new(harfrust::font::Blob::from(blob), self.index)
            })
            .as_ref()
    }

    /// Advance of glyph `g` in font units.
    pub fn advance(&self, g: u16) -> u16 {
        self.face().glyph_hor_advance(ttf_parser::GlyphId(g)).unwrap_or(0)
    }
}

fn name_of(face: &ttf_parser::Face<'_>, id: u16) -> Option<String> {
    let named = || face.names().into_iter().filter(|n| n.name_id == id && n.is_unicode());
    let english = named().filter(|n| n.platform_id != ttf_parser::PlatformId::Windows || n.language_id == 0x0409).find_map(|n| n.to_string());
    english.or_else(|| named().find_map(|n| n.to_string())).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
}

// ---------------------------------------------------------------------------
// Built-in fonts.

macro_rules! font_file {
    ($name:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/fonts/", $name))
    };
}

/// (family, bold, italic, file)
static BUILTIN_FILES: &[(&str, bool, bool, &[u8])] = &[
    ("Sans", false, false, font_file!("NotoSans-Regular.ttf")),
    ("Sans", true, false, font_file!("NotoSans-Bold.ttf")),
    ("Sans", false, true, font_file!("NotoSans-Italic.ttf")),
    ("Sans", true, true, font_file!("NotoSans-BoldItalic.ttf")),
    ("Serif", false, false, font_file!("NotoSerif-Regular.ttf")),
    ("Serif", true, false, font_file!("NotoSerif-Bold.ttf")),
    ("Serif", false, true, font_file!("NotoSerif-Italic.ttf")),
    ("Serif", true, true, font_file!("NotoSerif-BoldItalic.ttf")),
    ("Mono", false, false, font_file!("NotoSansMono-Regular.ttf")),
    ("Mono", true, false, font_file!("NotoSansMono-Bold.ttf")),
    ("Noto Sans Devanagari", false, false, font_file!("NotoSansDevanagari-Regular.ttf")),
    ("Noto Sans Devanagari", true, false, font_file!("NotoSansDevanagari-Bold.ttf")),
    ("Noto Sans Bengali", false, false, font_file!("NotoSansBengali-Regular.ttf")),
    ("Noto Sans Bengali", true, false, font_file!("NotoSansBengali-Bold.ttf")),
    ("Noto Sans Gurmukhi", false, false, font_file!("NotoSansGurmukhi-Regular.ttf")),
    ("Noto Sans Gurmukhi", true, false, font_file!("NotoSansGurmukhi-Bold.ttf")),
    ("Noto Sans Gujarati", false, false, font_file!("NotoSansGujarati-Regular.ttf")),
    ("Noto Sans Gujarati", true, false, font_file!("NotoSansGujarati-Bold.ttf")),
    ("Noto Sans Oriya", false, false, font_file!("NotoSansOriya-Regular.ttf")),
    ("Noto Sans Oriya", true, false, font_file!("NotoSansOriya-Bold.ttf")),
    ("Noto Sans Tamil", false, false, font_file!("NotoSansTamil-Regular.ttf")),
    ("Noto Sans Tamil", true, false, font_file!("NotoSansTamil-Bold.ttf")),
    ("Noto Sans Telugu", false, false, font_file!("NotoSansTelugu-Regular.ttf")),
    ("Noto Sans Telugu", true, false, font_file!("NotoSansTelugu-Bold.ttf")),
    ("Noto Sans Kannada", false, false, font_file!("NotoSansKannada-Regular.ttf")),
    ("Noto Sans Kannada", true, false, font_file!("NotoSansKannada-Bold.ttf")),
    ("Noto Sans Malayalam", false, false, font_file!("NotoSansMalayalam-Regular.ttf")),
    ("Noto Sans Malayalam", true, false, font_file!("NotoSansMalayalam-Bold.ttf")),
];

/// Built-in families a template may name, besides the script fonts.
pub const BUILTIN_FAMILIES: &[&str] = &["Sans", "Serif", "Mono"];

/// The licence of the built-in fonts.
pub const FONT_LICENSE: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/fonts/OFL.txt"));

fn builtins() -> &'static [Arc<Font>] {
    static FONTS: OnceLock<Vec<Arc<Font>>> = OnceLock::new();
    FONTS.get_or_init(|| {
        BUILTIN_FILES
            .iter()
            .map(|&(family, bold, italic, data)| {
                let bytes: Bytes = Arc::new(data);
                Arc::new(Font::load(family, bold, italic, bytes, 0).expect("built-in font"))
            })
            .collect()
    })
}

/// The built-in script fonts by Unicode block: (first, last, family).
const SCRIPT_FONTS: &[(u32, u32, &str)] = &[
    (0x0900, 0x097F, "Noto Sans Devanagari"),
    (0xA8E0, 0xA8FF, "Noto Sans Devanagari"),
    (0x1CD0, 0x1CFF, "Noto Sans Devanagari"),
    (0x0980, 0x09FF, "Noto Sans Bengali"),
    (0x0A00, 0x0A7F, "Noto Sans Gurmukhi"),
    (0x0A80, 0x0AFF, "Noto Sans Gujarati"),
    (0x0B00, 0x0B7F, "Noto Sans Oriya"),
    (0x0B80, 0x0BFF, "Noto Sans Tamil"),
    (0x0C00, 0x0C7F, "Noto Sans Telugu"),
    (0x0C80, 0x0CFF, "Noto Sans Kannada"),
    (0x0D00, 0x0D7F, "Noto Sans Malayalam"),
];

/// Letters that join others into one shaped cluster; they stay in the
/// font of the letter before them.
fn joins(c: char) -> bool {
    matches!(c as u32, 0x200C | 0x200D | 0xFE00..=0xFE0F | 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x20D0..=0x20FF)
}

/// The fonts of one render.
#[derive(Debug, Clone)]
pub struct FontBook {
    fonts: Vec<Arc<Font>>,
    /// lower-case family name -> [regular, bold, italic, bold italic]
    families: HashMap<String, [Option<FontId>; 4]>,
    fallbacks: Vec<String>,
}

impl Default for FontBook {
    fn default() -> FontBook {
        FontBook::new()
    }
}

fn slot(bold: bool, italic: bool) -> usize {
    bold as usize + 2 * italic as usize
}

impl FontBook {
    /// A book with the built-in fonts.
    pub fn new() -> FontBook {
        let mut book = FontBook { fonts: Vec::new(), families: HashMap::new(), fallbacks: Vec::new() };
        for f in builtins() {
            book.push(f.clone());
        }
        book
    }

    fn push(&mut self, f: Arc<Font>) -> FontId {
        let id = self.fonts.len();
        let entry = self.families.entry(f.family.to_lowercase()).or_default();
        entry[slot(f.bold, f.italic)] = Some(id);
        self.fonts.push(f);
        id
    }

    /// Adds a font file as `family` in one style. Replaces a built-in
    /// family of the same name.
    pub fn add(&mut self, family: &str, bold: bool, italic: bool, data: Vec<u8>) -> Result<FontId, String> {
        let key = family.to_lowercase();
        let only_builtin = self.families.get(&key).is_some_and(|faces| faces.iter().flatten().all(|&id| builtins().iter().any(|b| Arc::ptr_eq(b, &self.fonts[id]))));
        if only_builtin {
            self.families.remove(&key);
        }
        let bytes: Bytes = Arc::new(data);
        let font = Font::load(family, bold, italic, bytes, 0)?;
        Ok(self.push(Arc::new(font)))
    }

    /// Families tried, in order, for letters a font doesn't have.
    pub fn set_fallbacks(&mut self, families: Vec<String>) {
        self.fallbacks = families;
    }

    pub fn has_family(&self, family: &str) -> bool {
        self.families.contains_key(&family.to_lowercase())
    }

    pub fn font(&self, id: FontId) -> &Font {
        &self.fonts[id]
    }

    pub fn len(&self) -> usize {
        self.fonts.len()
    }

    pub fn is_empty(&self) -> bool {
        self.fonts.is_empty()
    }

    /// The face of `family` closest to bold/italic; Sans when the family
    /// isn't known.
    pub fn resolve(&self, family: &str, bold: bool, italic: bool) -> FontId {
        let fam = self.families.get(&family.to_lowercase()).or_else(|| self.families.get("sans")).expect("built-in Sans");
        let order = [slot(bold, italic), slot(bold, false), slot(false, italic), 0, 1, 2, 3];
        order.iter().find_map(|&s| fam[s]).expect("a family has at least one face")
    }

    /// The font to write `c` in, for text set in `base`. `current` is the
    /// font of the letter before it.
    pub fn font_for(&self, base: FontId, current: Option<FontId>, c: char) -> FontId {
        let f = &self.fonts[base];
        if (joins(c) || c.is_whitespace() && current.is_some())
            && let Some(cur) = current
                && (self.fonts[cur].covers(c) || c.is_whitespace()) {
                    return cur;
                }
        if f.covers(c) || c.is_control() {
            return base;
        }
        if let Some(cur) = current
            && cur != base && self.fonts[cur].covers(c) {
                return cur;
            }
        let (bold, italic) = (f.bold, f.italic);
        for fam in &self.fallbacks {
            if self.has_family(fam) {
                let id = self.resolve(fam, bold, italic);
                if self.fonts[id].covers(c) {
                    return id;
                }
            }
        }
        let u = c as u32;
        if let Some(&(_, _, fam)) = SCRIPT_FONTS.iter().find(|(a, b, _)| (*a..=*b).contains(&u)) {
            let id = self.resolve(fam, bold, italic);
            if self.fonts[id].covers(c) {
                return id;
            }
        }
        for fam in ["Sans", "Serif", "Mono"] {
            let id = self.resolve(fam, bold, italic);
            if self.fonts[id].covers(c) {
                return id;
            }
        }
        for (id, font) in self.fonts.iter().enumerate() {
            if font.covers(c) {
                return id;
            }
        }
        base
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtins_load_and_cover_their_scripts() {
        let book = FontBook::new();
        let sans = book.resolve("Sans", false, false);
        assert!(book.font(sans).covers('A'));
        assert!(book.font(sans).covers('₹'));
        let deva = book.font_for(sans, None, 'क');
        assert_eq!(book.font(deva).family, "Noto Sans Devanagari");
        let tamil = book.font_for(sans, None, 'த');
        assert_eq!(book.font(tamil).family, "Noto Sans Tamil");
        let bold = book.resolve("serif", true, false);
        assert!(book.font(bold).bold && book.font(bold).family == "Serif");
        // Mono has no italic: falls back to the upright face.
        let mono = book.resolve("Mono", false, true);
        assert_eq!(book.font(mono).family, "Mono");
        // Unknown families become Sans.
        assert_eq!(book.font(book.resolve("Nope", false, false)).family, "Sans");
    }
}
