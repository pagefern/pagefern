//! The typed template: what a `template.json` says, checked and parsed
//! once, with every expression parsed and every style resolved.
//!
//! [`parse`] reads the JSON and collects every problem it finds, each with
//! its place in the file (`body[3].columns[2].cell`), instead of stopping
//! at the first.

use crate::eval::{Derive, parse_derive_key};
use crate::expr::{self, Expr, Tpl};
use crate::format::{self, Rounding};
use serde_json::{Map, Value as J};
use std::collections::BTreeMap;
use std::fmt;

/// A problem with a template or its data.
#[derive(Debug, Clone, PartialEq)]
pub struct Diag {
    /// E-TPL, E-EXPR, E-DATA, E-ASSET, E-LIMIT, W-LAYOUT, W-TPL.
    pub code: &'static str,
    /// Where: `body[3].columns[2].cell`, or a data path.
    pub path: String,
    pub message: String,
}

impl Diag {
    pub fn new(code: &'static str, path: impl Into<String>, message: impl Into<String>) -> Diag {
        Diag { code, path: path.into(), message: message.into() }
    }

    pub fn is_warning(&self) -> bool {
        self.code.starts_with('W')
    }
}

impl fmt::Display for Diag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.path.is_empty() {
            write!(f, "{}: {}", self.code, self.message)
        } else {
            write!(f, "{} at {}: {}", self.code, self.path, self.message)
        }
    }
}

// ---------------------------------------------------------------------------
// Small types.

/// A length: points, a share of the parent, a share of what is left, or
/// as much as the content needs.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Length {
    Pt(f32),
    Pct(f32),
    Fr(f32),
    #[default]
    Auto,
}

impl Length {
    /// Points, given the length a percentage is of. None for fr and auto.
    pub fn pt(&self, of: f32) -> Option<f32> {
        match *self {
            Length::Pt(p) => Some(p),
            Length::Pct(p) => Some(of * p / 100.0),
            Length::Fr(_) | Length::Auto => None,
        }
    }

    /// Points, or 0 for fr and auto.
    pub fn pt_or_zero(&self, of: f32) -> f32 {
        self.pt(of).unwrap_or(0.0)
    }
}

/// Top, right, bottom, left.
pub type Edges = [Length; 4];

pub const NO_EDGES: Edges = [Length::Pt(0.0); 4];

/// A colour: fixed, none, or worked out from the data (`{{ ... }}`).
#[derive(Debug, Clone, PartialEq)]
pub enum ColorSpec {
    None,
    Rgba([u8; 4]),
    Tpl(Tpl),
}

/// `#rrggbb`, `#rrggbbaa` or `none`. Some(None) is none.
pub fn parse_color(s: &str) -> Option<Option<[u8; 4]>> {
    let s = s.trim();
    if s == "none" || s.is_empty() {
        return Some(None);
    }
    let h = s.strip_prefix('#')?;
    if !(h.len() == 6 || h.len() == 8) || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let b = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some(Some([b(0)?, b(2)?, b(4)?, if h.len() == 8 { b(6)? } else { 255 }]))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LineStyle {
    #[default]
    Solid,
    Dashed,
    Dotted,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub width: f32,
    pub color: ColorSpec,
    pub style: LineStyle,
}

impl Default for Line {
    fn default() -> Line {
        Line { width: 0.5, color: ColorSpec::Rgba([0x1f, 0x23, 0x28, 255]), style: LineStyle::Solid }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Border {
    pub line: Line,
    pub radius: f32,
    /// Top, right, bottom, left.
    pub sides: [bool; 4],
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HAlign {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum VAlign {
    #[default]
    Top,
    Middle,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextAlign {
    #[default]
    Start,
    End,
    Left,
    Center,
    Right,
    Justify,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Transform {
    #[default]
    None,
    Upper,
    Lower,
    Title,
}

/// A text style; any field left out comes from the parent.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Style {
    pub font: Option<String>,
    pub size: Option<f32>,
    pub weight: Option<u16>,
    pub italic: Option<bool>,
    pub color: Option<ColorSpec>,
    pub line_height: Option<f32>,
    pub letter_spacing: Option<f32>,
    pub align: Option<TextAlign>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    pub transform: Option<Transform>,
    pub tabular_numbers: Option<bool>,
}

impl Style {
    /// This style with `top`'s fields over it.
    pub fn with(&self, top: &Style) -> Style {
        Style {
            font: top.font.clone().or_else(|| self.font.clone()),
            size: top.size.or(self.size),
            weight: top.weight.or(self.weight),
            italic: top.italic.or(self.italic),
            color: top.color.clone().or_else(|| self.color.clone()),
            line_height: top.line_height.or(self.line_height),
            letter_spacing: top.letter_spacing.or(self.letter_spacing),
            align: top.align.or(self.align),
            underline: top.underline.or(self.underline),
            strike: top.strike.or(self.strike),
            transform: top.transform.or(self.transform),
            tabular_numbers: top.tabular_numbers.or(self.tabular_numbers),
        }
    }

    pub fn is_empty(&self) -> bool {
        *self == Style::default()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PageOn {
    #[default]
    All,
    First,
    Rest,
    Last,
    NotLast,
    Only,
    Odd,
    Even,
    /// One page by its number, from 1.
    Page(usize),
}

impl PageOn {
    /// Whether this applies to page `page` (from 1) of `pages`.
    pub fn matches(self, page: usize, pages: usize) -> bool {
        match self {
            PageOn::All => true,
            PageOn::First => page == 1,
            PageOn::Rest => page > 1,
            PageOn::Last => page == pages,
            PageOn::NotLast => page != pages,
            PageOn::Only => pages == 1,
            PageOn::Odd => page % 2 == 1,
            PageOn::Even => page.is_multiple_of(2),
            PageOn::Page(n) => page == n,
        }
    }
}

// ---------------------------------------------------------------------------
// The template.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PdfStandard {
    #[default]
    None,
    PdfA2b,
    PdfA3b,
}

#[derive(Debug, Clone)]
pub struct Attachment {
    pub name: Tpl,
    pub content: Tpl,
    pub mime: String,
    pub relationship: String,
}

#[derive(Debug, Clone, Default)]
pub struct PdfOptions {
    pub title: Option<Tpl>,
    pub author: Option<Tpl>,
    pub subject: Option<Tpl>,
    pub keywords: Option<Tpl>,
    pub standard: PdfStandard,
    pub bookmarks: bool,
    pub attachments: Vec<Attachment>,
}

#[derive(Debug, Clone)]
pub struct Options {
    pub rounding: Rounding,
    pub strict: bool,
    pub empty_text: String,
    pub max_pages: usize,
    pub pdf: PdfOptions,
}

impl Default for Options {
    fn default() -> Options {
        Options { rounding: Rounding::HalfUp, strict: false, empty_text: String::new(), max_pages: 1000, pdf: PdfOptions::default() }
    }
}

#[derive(Debug, Clone, Default)]
pub struct FontFamily {
    pub regular: String,
    pub bold: Option<String>,
    pub italic: Option<String>,
    pub bold_italic: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AccOp {
    #[default]
    Sum,
    Count,
    Min,
    Max,
}

#[derive(Debug, Clone)]
pub struct Accumulator {
    pub name: String,
    /// id of the table or repeat whose rows it sums.
    pub over: String,
    pub value: Expr,
    pub op: AccOp,
}

#[derive(Debug, Clone)]
pub struct Background {
    pub pdf: Option<String>,
    /// From 1.
    pub page: u32,
    pub color: Option<ColorSpec>,
    pub on: PageOn,
}

#[derive(Debug, Clone)]
pub struct Band {
    pub path: String,
    pub on: PageOn,
    pub height: f32,
    pub gap: f32,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FixedOverflow {
    #[default]
    Shrink,
    Clip,
    Error,
}

#[derive(Debug, Clone)]
pub struct Fixed {
    pub path: String,
    pub on: PageOn,
    pub when: Option<Expr>,
    pub x: Length,
    pub y: Length,
    pub w: Length,
    pub h: Length,
    pub over: bool,
    pub rotate: f32,
    pub opacity: f32,
    pub overflow: FixedOverflow,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone)]
pub struct Page {
    /// Width and height in points, after orientation.
    pub size: (f32, f32),
    pub margin: Edges,
    /// Letterheads and colours behind each page; the first that matches
    /// a page is drawn.
    pub backgrounds: Vec<Background>,
    pub headers: Vec<Band>,
    pub footers: Vec<Band>,
    pub fixed: Vec<Fixed>,
}

/// A parsed template.
#[derive(Debug, Clone)]
pub struct Template {
    pub name: String,
    pub description: String,
    pub locale: String,
    pub timezone: String,
    pub currency: String,
    pub options: Options,
    pub fonts: BTreeMap<String, FontFamily>,
    pub fallback_fonts: Vec<String>,
    /// The `base` style with its extends resolved (applies to everything).
    pub base: Style,
    pub styles: BTreeMap<String, Style>,
    pub data_schema: Option<J>,
    pub samples: Vec<(String, String)>,
    pub vars: Vec<(String, Expr)>,
    pub derive: Vec<Derive>,
    pub accumulators: Vec<Accumulator>,
    pub page: Page,
    pub body: Vec<Block>,
    /// The themes the template offers, and the one it was read with.
    pub themes: Vec<crate::theme::ThemeInfo>,
    pub theme: Option<String>,
}

// ---------------------------------------------------------------------------
// Blocks.

#[derive(Debug, Clone, Default)]
pub struct Common {
    pub id: Option<String>,
    pub label: Option<String>,
    pub when: Option<Expr>,
    pub style: Style,
    pub width: Length,
    pub height: Length,
    pub min_height: Option<Length>,
    pub max_height: Option<Length>,
    pub margin: Edges,
    pub padding: Edges,
    pub border: Option<Border>,
    pub background: Option<ColorSpec>,
    pub align: HAlign,
    pub keep_together: bool,
    pub keep_with_next: bool,
    pub break_before: bool,
    pub break_after: bool,
    pub needs: Option<Length>,
    pub anchor_bottom: bool,
    pub fill: bool,
    pub bookmark: Option<Tpl>,
    pub link: Option<Tpl>,
}

#[derive(Debug, Clone)]
pub struct Block {
    /// Where it is in the template, for messages.
    pub path: String,
    pub common: Common,
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextOverflow {
    #[default]
    Wrap,
    Shrink,
    Ellipsis,
    Clip,
    Error,
}

#[derive(Debug, Clone)]
pub struct Span {
    pub text: Tpl,
    pub style: Style,
    pub link: Option<Tpl>,
    pub when: Option<Expr>,
}

/// A list of items from the data.
#[derive(Debug, Clone)]
pub struct Loop {
    pub each: Expr,
    pub name: Option<String>,
    pub filter: Option<Expr>,
    pub sort_by: Option<Expr>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Marker {
    Bullet,
    Dash,
    Number,
    Letter,
    Roman,
    Check,
    None,
    Custom(Tpl),
}

#[derive(Debug, Clone)]
pub struct List {
    pub each: Option<Loop>,
    pub items: Vec<Tpl>,
    pub text: Option<Tpl>,
    pub blocks: Vec<Block>,
    pub marker: Marker,
    pub start: i64,
    pub indent: Length,
    pub gap: Length,
    pub empty: Vec<Block>,
}

#[derive(Debug, Clone)]
pub struct Column {
    pub path: String,
    pub header: Option<Tpl>,
    pub cell: Option<Tpl>,
    pub blocks: Vec<Block>,
    pub footer: Option<Tpl>,
    pub width: Length,
    pub align: Option<HAlign>,
    pub valign: VAlign,
    pub style: Style,
    pub header_style: Style,
    pub when: Option<Expr>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Grid {
    None,
    #[default]
    Rows,
    All,
    Outer,
    Header,
}

#[derive(Debug, Clone)]
pub struct TableHeader {
    pub show: bool,
    pub repeat: bool,
    pub style: Style,
    pub background: Option<ColorSpec>,
}

#[derive(Debug, Clone)]
pub struct TableRows {
    pub style: Style,
    pub stripe: Option<ColorSpec>,
    pub min_height: Option<Length>,
    pub padding: Edges,
    pub split: bool,
    pub orphans: usize,
    pub widows: usize,
}

#[derive(Debug, Clone)]
pub struct GroupBy {
    pub key: Expr,
    pub header: Option<Tpl>,
    /// One cell per column.
    pub footer: Vec<Tpl>,
    pub keep_header_with_rows: usize,
}

#[derive(Debug, Clone)]
pub struct TableFooter {
    /// Rows of cells, one cell per column.
    pub rows: Vec<Vec<Tpl>>,
    pub style: Style,
    pub keep_with_rows: usize,
}

#[derive(Debug, Clone)]
pub struct Continued {
    pub foot: Vec<Tpl>,
    pub head: Vec<Tpl>,
    pub style: Style,
}

#[derive(Debug, Clone)]
pub struct Table {
    pub each: Loop,
    pub columns: Vec<Column>,
    pub header: TableHeader,
    pub rows: TableRows,
    pub group_by: Option<GroupBy>,
    pub footer: Option<TableFooter>,
    pub continued: Option<Continued>,
    pub grid: Grid,
    pub grid_line: Line,
    pub empty: Vec<Block>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fit {
    #[default]
    Contain,
    Cover,
    Fill,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ImageMissing {
    Hide,
    Placeholder,
    #[default]
    Error,
}

#[derive(Debug, Clone)]
pub struct Image {
    pub src: Tpl,
    pub fit: Fit,
    /// Where the picture sits in its box: 0 left/top, 0.5 centre, 1 right/bottom.
    pub position: (f32, f32),
    pub missing: ImageMissing,
    pub alt: Option<Tpl>,
    pub dpi: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Separator {
    #[default]
    None,
    Rule,
    Space,
}

#[derive(Debug, Clone)]
pub struct Repeat {
    pub each: Loop,
    pub blocks: Vec<Block>,
    pub columns: usize,
    pub gap: Length,
    pub separator: Separator,
    pub item_keep_together: bool,
    pub page_between: bool,
    pub empty: Vec<Block>,
}

#[derive(Debug, Clone)]
pub struct RowColumn {
    pub path: String,
    pub width: Length,
    pub valign: VAlign,
    pub when: Option<Expr>,
    pub padding: Edges,
    pub border: Option<Border>,
    pub background: Option<ColorSpec>,
    pub blocks: Vec<Block>,
}

#[derive(Debug, Clone)]
pub struct Row {
    pub columns: Vec<RowColumn>,
    pub gap: Length,
    pub split: bool,
}

#[derive(Debug, Clone)]
pub struct SummaryLine {
    pub label: Tpl,
    pub value: Tpl,
    pub style: Style,
    pub when: Option<Expr>,
    pub rule_above: bool,
}

#[derive(Debug, Clone)]
pub struct Summary {
    pub lines: Vec<SummaryLine>,
    pub label_width: Length,
    pub value_width: Length,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Symbology {
    Code128,
    Code39,
    Ean13,
    UpcA,
    Itf14,
}

#[derive(Debug, Clone)]
pub enum Kind {
    Text { text: Tpl, overflow: TextOverflow, min_size: Option<f32>, max_lines: Option<usize> },
    Paragraph { spans: Vec<Span>, markup: bool, first_line_indent: Length, widows: usize, orphans: usize, hyphenate: bool },
    List(Box<List>),
    Table(Box<Table>),
    Image(Box<Image>),
    Repeat(Box<Repeat>),
    If { test: Expr, then: Vec<Block>, otherwise: Vec<Block> },
    Switch { value: Expr, cases: Vec<(String, Vec<Block>)>, default: Vec<Block> },
    Row(Box<Row>),
    Group { blocks: Vec<Block>, gap: Length },
    /// Blocks set out in cells, `columns` to a line, left to right.
    Grid { columns: usize, gap: Length, row_gap: Length, blocks: Vec<Block> },
    Summary(Box<Summary>),
    Rule { line: Line },
    Spacer,
    PageBreak,
    Qr { value: Tpl, error_correction: char, quiet_zone: u32, color: Option<ColorSpec> },
    Barcode { value: Tpl, symbology: Symbology, show_text: bool },
    /// An empty signature field: filled when the render is signed, or left
    /// for the reader to sign.
    Signature { name: Tpl, reason: Option<Tpl>, location: Option<Tpl> },
}

impl Block {
    /// Every block inside this one (not this one).
    pub fn children(&self) -> Vec<&Block> {
        let mut out: Vec<&Block> = Vec::new();
        match &self.kind {
            Kind::List(l) => out.extend(l.blocks.iter().chain(&l.empty)),
            Kind::Table(t) => out.extend(t.columns.iter().flat_map(|c| c.blocks.iter()).chain(&t.empty)),
            Kind::Repeat(r) => out.extend(r.blocks.iter().chain(&r.empty)),
            Kind::If { then, otherwise, .. } => out.extend(then.iter().chain(otherwise)),
            Kind::Switch { cases, default, .. } => out.extend(cases.iter().flat_map(|(_, b)| b.iter()).chain(default)),
            Kind::Row(r) => out.extend(r.columns.iter().flat_map(|c| c.blocks.iter())),
            Kind::Group { blocks, .. } | Kind::Grid { blocks, .. } => out.extend(blocks),
            _ => {}
        }
        out
    }
}

/// Every block of a list and all blocks inside them, depth first.
pub fn walk_blocks<'a>(blocks: &'a [Block], f: &mut dyn FnMut(&'a Block)) {
    for b in blocks {
        f(b);
        let kids: Vec<&Block> = b.children();
        for k in kids {
            walk_one(k, f);
        }
    }
}

fn walk_one<'a>(b: &'a Block, f: &mut dyn FnMut(&'a Block)) {
    f(b);
    for k in b.children() {
        walk_one(k, f);
    }
}

/// Page sizes by name, portrait, in points.
pub fn page_size(name: &str) -> Option<(f32, f32)> {
    Some(match name {
        "A3" => (841.89, 1190.55),
        "A4" => (595.28, 841.89),
        "A5" => (419.53, 595.28),
        "A6" => (297.64, 419.53),
        "Letter" => (612.0, 792.0),
        "Legal" => (612.0, 1008.0),
        "Tabloid" => (792.0, 1224.0),
        "B5" => (498.9, 708.66),
        "Executive" => (521.86, 756.0),
        _ => return None,
    })
}

// ---------------------------------------------------------------------------
// Reading the JSON.

const COMMON: &[&str] = &[
    "type",
    "id",
    "label",
    "when",
    "style",
    "width",
    "height",
    "min_height",
    "max_height",
    "margin",
    "padding",
    "border",
    "background",
    "align",
    "keep_together",
    "keep_with_next",
    "break_before",
    "break_after",
    "needs",
    "anchor",
    "fill",
    "bookmark",
    "link",
];

struct Rd {
    diags: Vec<Diag>,
    styles: BTreeMap<String, Style>,
}

type Obj<'a> = &'a Map<String, J>;

fn at(path: &str, key: &str) -> String {
    if path.is_empty() { key.to_owned() } else { format!("{path}.{key}") }
}

fn idx(path: &str, i: usize) -> String {
    format!("{path}[{i}]")
}

impl Rd {
    fn err(&mut self, code: &'static str, path: &str, msg: impl Into<String>) {
        self.diags.push(Diag::new(code, path, msg));
    }

    /// The object at `path`, checking its keys against `known`.
    fn obj<'a>(&mut self, v: &'a J, path: &str, known: &[&[&str]]) -> Option<Obj<'a>> {
        let Some(m) = v.as_object() else {
            self.err("E-TPL", path, format!("should be an object, but is {}", kind(v)));
            return None;
        };
        for k in m.keys() {
            if !known.iter().any(|set| set.contains(&k.as_str())) {
                self.err("E-TPL", &at(path, k), "is not a property this takes");
            }
        }
        Some(m)
    }

    fn string(&mut self, m: Obj, key: &str, path: &str) -> Option<String> {
        let v = m.get(key)?;
        match v.as_str() {
            Some(s) => Some(s.to_owned()),
            None => {
                self.err("E-TPL", &at(path, key), format!("should be text, but is {}", kind(v)));
                None
            }
        }
    }

    fn number(&mut self, m: Obj, key: &str, path: &str) -> Option<f32> {
        let v = m.get(key)?;
        match v.as_f64() {
            Some(n) => Some(n as f32),
            None => {
                self.err("E-TPL", &at(path, key), format!("should be a number, but is {}", kind(v)));
                None
            }
        }
    }

    fn integer(&mut self, m: Obj, key: &str, path: &str, min: i64) -> Option<i64> {
        let v = m.get(key)?;
        match v.as_i64() {
            Some(n) if n >= min => Some(n),
            _ => {
                self.err("E-TPL", &at(path, key), format!("should be a whole number of at least {min}"));
                None
            }
        }
    }

    fn boolean(&mut self, m: Obj, key: &str, path: &str) -> Option<bool> {
        let v = m.get(key)?;
        match v.as_bool() {
            Some(b) => Some(b),
            None => {
                self.err("E-TPL", &at(path, key), format!("should be true or false, but is {}", kind(v)));
                None
            }
        }
    }

    fn pick<T: Copy>(&mut self, m: Obj, key: &str, path: &str, choices: &[(&str, T)]) -> Option<T> {
        let s = self.string(m, key, path)?;
        match choices.iter().find(|(n, _)| *n == s) {
            Some((_, t)) => Some(*t),
            None => {
                let names: Vec<&str> = choices.iter().map(|(n, _)| *n).collect();
                self.err("E-TPL", &at(path, key), format!("'{s}' is not one of: {}", names.join(", ")));
                None
            }
        }
    }

    fn tpl_of(&mut self, s: &str, path: &str) -> Tpl {
        match Tpl::parse(s) {
            Ok(t) => t,
            Err(e) => {
                self.err("E-EXPR", path, format!("{} (at character {} of “{s}”)", e.message, e.at + 1));
                Tpl::lit(s)
            }
        }
    }

    fn tpl(&mut self, m: Obj, key: &str, path: &str) -> Option<Tpl> {
        let s = self.string(m, key, path)?;
        Some(self.tpl_of(&s, &at(path, key)))
    }

    fn expr_of(&mut self, s: &str, path: &str) -> Option<Expr> {
        match expr::parse(s) {
            Ok(e) => Some(e),
            Err(e) => {
                self.err("E-EXPR", path, format!("{} (at character {} of “{s}”)", e.message, e.at + 1));
                None
            }
        }
    }

    fn expr(&mut self, m: Obj, key: &str, path: &str) -> Option<Expr> {
        let s = self.string(m, key, path)?;
        self.expr_of(&s, &at(path, key))
    }

    fn length_of(&mut self, v: &J, path: &str, allow_fr: bool) -> Option<Length> {
        if let Some(n) = v.as_f64() {
            return Some(Length::Pt(n as f32));
        }
        let Some(s) = v.as_str() else {
            self.err("E-TPL", path, format!("should be a length, but is {}", kind(v)));
            return None;
        };
        if s == "auto" {
            return Some(Length::Auto);
        }
        let unit_at = s.find(|c: char| c.is_ascii_alphabetic() || c == '%').unwrap_or(s.len());
        let (n, unit) = s.split_at(unit_at);
        let Ok(n) = n.trim().parse::<f32>() else {
            self.err("E-TPL", path, format!("'{s}' is not a length such as 12, \"12mm\", \"50%\" or \"1fr\""));
            return None;
        };
        Some(match unit {
            "" | "pt" => Length::Pt(n),
            "mm" => Length::Pt(n * 72.0 / 25.4),
            "cm" => Length::Pt(n * 72.0 / 2.54),
            "in" => Length::Pt(n * 72.0),
            "%" => Length::Pct(n),
            "fr" if allow_fr => Length::Fr(n),
            _ => {
                self.err("E-TPL", path, format!("'{s}' is not a length such as 12, \"12mm\", \"50%\" or \"1fr\""));
                return None;
            }
        })
    }

    fn length(&mut self, m: Obj, key: &str, path: &str) -> Option<Length> {
        let v = m.get(key)?;
        self.length_of(v, &at(path, key), true)
    }

    fn edges(&mut self, m: Obj, key: &str, path: &str) -> Option<Edges> {
        let v = m.get(key)?;
        let p = at(path, key);
        if let Some(a) = v.as_array() {
            let l: Vec<Length> = a.iter().enumerate().map(|(i, x)| self.length_of(x, &idx(&p, i), false).unwrap_or(Length::Pt(0.0))).collect();
            return match l.len() {
                1 => Some([l[0]; 4]),
                2 => Some([l[0], l[1], l[0], l[1]]),
                4 => Some([l[0], l[1], l[2], l[3]]),
                _ => {
                    self.err("E-TPL", &p, "should be one length, [vertical, horizontal] or [top, right, bottom, left]");
                    None
                }
            };
        }
        self.length_of(v, &p, false).map(|l| [l; 4])
    }

    fn color_of(&mut self, s: &str, path: &str) -> Option<ColorSpec> {
        if s.contains("{{") {
            return Some(ColorSpec::Tpl(self.tpl_of(s, path)));
        }
        match parse_color(s) {
            Some(Some(c)) => Some(ColorSpec::Rgba(c)),
            Some(None) => Some(ColorSpec::None),
            None => {
                self.err("E-TPL", path, format!("'{s}' is not a colour such as #1f2328, #1f232880 or none"));
                None
            }
        }
    }

    fn color(&mut self, m: Obj, key: &str, path: &str) -> Option<ColorSpec> {
        let s = self.string(m, key, path)?;
        self.color_of(&s, &at(path, key))
    }

    fn line(&mut self, m: Obj, key: &str, path: &str) -> Option<Line> {
        let p = at(path, key);
        let o = self.obj(m.get(key)?, &p, &[&["width", "color", "style"]])?;
        let mut l = Line::default();
        if let Some(w) = self.number(o, "width", &p) {
            l.width = w.max(0.0);
        }
        if let Some(c) = self.color(o, "color", &p) {
            l.color = c;
        }
        if let Some(s) = self.pick(o, "style", &p, &[("solid", LineStyle::Solid), ("dashed", LineStyle::Dashed), ("dotted", LineStyle::Dotted)]) {
            l.style = s;
        }
        Some(l)
    }

    fn border(&mut self, m: Obj, key: &str, path: &str) -> Option<Border> {
        let p = at(path, key);
        let o = self.obj(m.get(key)?, &p, &[&["width", "color", "style", "radius", "sides"]])?;
        let mut line = Line::default();
        if let Some(w) = self.number(o, "width", &p) {
            line.width = w.max(0.0);
        }
        if let Some(c) = self.color(o, "color", &p) {
            line.color = c;
        }
        if let Some(s) = self.pick(o, "style", &p, &[("solid", LineStyle::Solid), ("dashed", LineStyle::Dashed), ("dotted", LineStyle::Dotted)]) {
            line.style = s;
        }
        let radius = self.number(o, "radius", &p).unwrap_or(0.0).max(0.0);
        let mut sides = [true; 4];
        if let Some(s) = self.string(o, "sides", &p) {
            sides = match s.as_str() {
                "all" => [true; 4],
                "none" => [false; 4],
                t if !t.is_empty() && t.chars().all(|c| "trbl".contains(c)) => [t.contains('t'), t.contains('r'), t.contains('b'), t.contains('l')],
                _ => {
                    self.err("E-TPL", &at(&p, "sides"), "should be all, none, or letters t r b l");
                    [true; 4]
                }
            };
        }
        Some(Border { line, radius, sides })
    }

    fn style_def(&mut self, v: &J, path: &str) -> (Style, Option<String>) {
        let known: &[&str] =
            &["extends", "font", "size", "weight", "italic", "color", "line_height", "letter_spacing", "align", "underline", "strike", "transform", "tabular_numbers"];
        let Some(o) = self.obj(v, path, &[known]) else { return (Style::default(), None) };
        let weight = match o.get("weight") {
            None => None,
            Some(J::String(s)) if s == "normal" => Some(400),
            Some(J::String(s)) if s == "bold" => Some(700),
            Some(J::Number(n)) if n.as_u64().is_some_and(|w| (100..=900).contains(&w)) => n.as_u64().map(|w| w as u16),
            Some(_) => {
                self.err("E-TPL", &at(path, "weight"), "should be normal, bold or a number from 100 to 900");
                None
            }
        };
        let s = Style {
            font: self.string(o, "font", path),
            size: self.number(o, "size", path).filter(|s| *s > 0.0),
            weight,
            italic: self.boolean(o, "italic", path),
            color: self.color(o, "color", path),
            line_height: self.number(o, "line_height", path).filter(|s| *s > 0.0),
            letter_spacing: self.number(o, "letter_spacing", path),
            align: self.pick(
                o,
                "align",
                path,
                &[
                    ("left", TextAlign::Left),
                    ("center", TextAlign::Center),
                    ("right", TextAlign::Right),
                    ("justify", TextAlign::Justify),
                    ("start", TextAlign::Start),
                    ("end", TextAlign::End),
                ],
            ),
            underline: self.boolean(o, "underline", path),
            strike: self.boolean(o, "strike", path),
            transform: self.pick(o, "transform", path, &[("none", Transform::None), ("upper", Transform::Upper), ("lower", Transform::Lower), ("title", Transform::Title)]),
            tabular_numbers: self.boolean(o, "tabular_numbers", path),
        };
        (s, self.string(o, "extends", path))
    }

    /// A style reference: a name, an inline style, or a list of both,
    /// later ones winning.
    fn style_ref(&mut self, m: Obj, key: &str, path: &str) -> Style {
        let Some(v) = m.get(key) else { return Style::default() };
        let p = at(path, key);
        let parts: Vec<(String, &J)> = match v {
            J::Array(a) => a.iter().enumerate().map(|(i, x)| (idx(&p, i), x)).collect(),
            other => vec![(p.clone(), other)],
        };
        let mut out = Style::default();
        for (pp, x) in parts {
            let s = match x {
                J::String(name) => match self.styles.get(name) {
                    Some(s) => s.clone(),
                    None => {
                        self.err("E-TPL", &pp, format!("there is no style called '{name}'"));
                        Style::default()
                    }
                },
                J::Object(_) => {
                    let (s, ext) = self.style_def(x, &pp);
                    match ext {
                        Some(e) => match self.styles.get(&e) {
                            Some(base) => base.with(&s),
                            None => {
                                self.err("E-TPL", &at(&pp, "extends"), format!("there is no style called '{e}'"));
                                s
                            }
                        },
                        None => s,
                    }
                }
                other => {
                    self.err("E-TPL", &pp, format!("should be a style name or a style, but is {}", kind(other)));
                    Style::default()
                }
            };
            out = out.with(&s);
        }
        out
    }

    fn page_on(&mut self, m: Obj, path: &str) -> PageOn {
        if let Some(J::Number(n)) = m.get("on") {
            return match n.as_u64() {
                Some(n) if (1..=100_000).contains(&n) => PageOn::Page(n as usize),
                _ => {
                    self.err("E-TPL", &at(path, "on"), "a page number should be a whole number from 1");
                    PageOn::All
                }
            };
        }
        self.pick(
            m,
            "on",
            path,
            &[
                ("all", PageOn::All),
                ("first", PageOn::First),
                ("rest", PageOn::Rest),
                ("last", PageOn::Last),
                ("not_last", PageOn::NotLast),
                ("only", PageOn::Only),
                ("odd", PageOn::Odd),
                ("even", PageOn::Even),
            ],
        )
        .unwrap_or_default()
    }

    fn blocks(&mut self, m: Obj, key: &str, path: &str) -> Vec<Block> {
        let Some(v) = m.get(key) else { return Vec::new() };
        self.block_list(v, &at(path, key))
    }

    fn block_list(&mut self, v: &J, path: &str) -> Vec<Block> {
        let Some(a) = v.as_array() else {
            self.err("E-TPL", path, format!("should be a list of blocks, but is {}", kind(v)));
            return Vec::new();
        };
        a.iter().enumerate().filter_map(|(i, b)| self.block(b, &idx(path, i))).collect()
    }

    fn tpl_list(&mut self, m: Obj, key: &str, path: &str) -> Vec<Tpl> {
        let Some(v) = m.get(key) else { return Vec::new() };
        let p = at(path, key);
        let Some(a) = v.as_array() else {
            self.err("E-TPL", &p, "should be a list of texts");
            return Vec::new();
        };
        a.iter()
            .enumerate()
            .map(|(i, x)| match x.as_str() {
                Some(s) => self.tpl_of(s, &idx(&p, i)),
                None => {
                    self.err("E-TPL", &idx(&p, i), "should be text");
                    Tpl::default()
                }
            })
            .collect()
    }

    fn lp(&mut self, m: Obj, path: &str, required: bool) -> Option<Loop> {
        if !m.contains_key("each") {
            if required {
                self.err("E-TPL", &at(path, "each"), "is required: the list in the data to go through");
            }
            return None;
        }
        let each = self.expr(m, "each", path)?;
        let name = self.string(m, "as", path);
        if let Some(n) = &name
            && !(n.starts_with(|c: char| c.is_ascii_lowercase() || c == '_') && n.chars().all(|c| c == '_' || c.is_ascii_alphanumeric())) {
                self.err("E-TPL", &at(path, "as"), format!("'{n}' is not a name: use letters, digits and _"));
            }
        Some(Loop { each, name, filter: self.expr(m, "where", path), sort_by: self.expr(m, "sort_by", path) })
    }

    fn require<'a>(&mut self, m: Obj<'a>, key: &str, path: &str) -> Option<&'a J> {
        let v = m.get(key);
        if v.is_none() {
            self.err("E-TPL", &at(path, key), "is required");
        }
        v
    }

    fn block(&mut self, v: &J, path: &str) -> Option<Block> {
        let Some(m) = v.as_object() else {
            self.err("E-TPL", path, format!("should be a block (an object with a type), but is {}", kind(v)));
            return None;
        };
        let Some(t) = m.get("type").and_then(J::as_str) else {
            self.err("E-TPL", &at(path, "type"), "is required: text, paragraph, list, table, image, repeat, if, switch, row, group, grid, summary, rule, spacer, page_break, qr, barcode or signature");
            return None;
        };
        let own: &[&str] = match t {
            "text" => &["text", "overflow", "min_size", "max_lines"],
            "paragraph" => &["text", "spans", "markup", "first_line_indent", "widows", "orphans", "hyphenate"],
            "list" => &["each", "as", "where", "sort_by", "items", "text", "blocks", "marker", "start", "indent", "gap", "empty"],
            "table" => &["each", "as", "where", "sort_by", "columns", "header", "rows", "group_by", "footer", "continued", "grid", "grid_line", "empty"],
            "image" => &["src", "fit", "position", "missing", "alt", "dpi"],
            "repeat" => &["each", "as", "where", "sort_by", "blocks", "columns", "gap", "separator", "item_keep_together", "break_between", "empty"],
            "if" => &["test", "then", "else"],
            "switch" => &["value", "cases", "default"],
            "row" => &["columns", "gap", "split"],
            "group" => &["blocks", "gap"],
            "grid" => &["blocks", "columns", "gap", "row_gap"],
            "summary" => &["lines", "label_width", "value_width"],
            "rule" => &["line"],
            "spacer" | "page_break" => &[],
            "qr" => &["value", "error_correction", "quiet_zone", "color"],
            "barcode" => &["value", "symbology", "show_text"],
            "signature" => &["name", "reason", "location"],
            other => {
                self.err("E-TPL", &at(path, "type"), format!("'{other}' is not a block type"));
                return None;
            }
        };
        self.obj(v, path, &[COMMON, own]);
        let common = self.common(m, path);
        let kind = match t {
            "text" => {
                self.require(m, "text", path);
                Kind::Text {
                    text: self.tpl(m, "text", path).unwrap_or_default(),
                    overflow: self
                        .pick(
                            m,
                            "overflow",
                            path,
                            &[
                                ("wrap", TextOverflow::Wrap),
                                ("shrink", TextOverflow::Shrink),
                                ("ellipsis", TextOverflow::Ellipsis),
                                ("clip", TextOverflow::Clip),
                                ("error", TextOverflow::Error),
                            ],
                        )
                        .unwrap_or_default(),
                    min_size: self.number(m, "min_size", path),
                    max_lines: self.integer(m, "max_lines", path, 1).map(|n| n as usize),
                }
            }
            "paragraph" => {
                let mut spans = Vec::new();
                if let Some(t) = self.tpl(m, "text", path) {
                    spans.push(Span { text: t, style: Style::default(), link: None, when: None });
                }
                if let Some(a) = m.get("spans") {
                    let p = at(path, "spans");
                    match a.as_array() {
                        Some(a) => {
                            for (i, s) in a.iter().enumerate() {
                                let sp = idx(&p, i);
                                if let Some(o) = self.obj(s, &sp, &[&["text", "style", "link", "when"]]) {
                                    self.require(o, "text", &sp);
                                    spans.push(Span {
                                        text: self.tpl(o, "text", &sp).unwrap_or_default(),
                                        style: self.style_ref(o, "style", &sp),
                                        link: self.tpl(o, "link", &sp),
                                        when: self.expr(o, "when", &sp),
                                    });
                                }
                            }
                        }
                        None => self.err("E-TPL", &p, "should be a list of spans"),
                    }
                }
                if spans.is_empty() {
                    self.err("E-TPL", path, "a paragraph needs text or spans");
                }
                Kind::Paragraph {
                    spans,
                    markup: self.pick(m, "markup", path, &[("none", false), ("inline", true)]).unwrap_or(false),
                    first_line_indent: self.length(m, "first_line_indent", path).unwrap_or(Length::Pt(0.0)),
                    widows: self.integer(m, "widows", path, 1).unwrap_or(2) as usize,
                    orphans: self.integer(m, "orphans", path, 1).unwrap_or(2) as usize,
                    hyphenate: self.boolean(m, "hyphenate", path).unwrap_or(false),
                }
            }
            "list" => {
                let each = self.lp(m, path, false);
                let items = self.tpl_list(m, "items", path);
                let text = self.tpl(m, "text", path);
                let blocks = self.blocks(m, "blocks", path);
                if each.is_none() && items.is_empty() && !m.contains_key("each") {
                    self.err("E-TPL", path, "a list needs each (items from the data) or items (written in)");
                }
                if each.is_some() && text.is_none() && blocks.is_empty() {
                    self.err("E-TPL", path, "a list with each needs text or blocks for each item");
                }
                let marker = match m.get("marker") {
                    None => Marker::Bullet,
                    Some(J::String(s)) => match s.as_str() {
                        "bullet" => Marker::Bullet,
                        "dash" => Marker::Dash,
                        "number" => Marker::Number,
                        "letter" => Marker::Letter,
                        "roman" => Marker::Roman,
                        "check" => Marker::Check,
                        "none" => Marker::None,
                        other => Marker::Custom(self.tpl_of(other, &at(path, "marker"))),
                    },
                    Some(other) => {
                        self.err("E-TPL", &at(path, "marker"), format!("should be text, but is {}", kind(other)));
                        Marker::Bullet
                    }
                };
                Kind::List(Box::new(List {
                    each,
                    items,
                    text,
                    blocks,
                    marker,
                    start: self.integer(m, "start", path, i64::MIN).unwrap_or(1),
                    indent: self.length(m, "indent", path).unwrap_or(Length::Pt(14.0)),
                    gap: self.length(m, "gap", path).unwrap_or(Length::Pt(2.0)),
                    empty: self.blocks(m, "empty", path),
                }))
            }
            "table" => Kind::Table(Box::new(self.table(m, path)?)),
            "image" => {
                self.require(m, "src", path);
                let position = self.pick(
                    m,
                    "position",
                    path,
                    &[
                        ("center", (0.5, 0.5)),
                        ("top", (0.5, 0.0)),
                        ("bottom", (0.5, 1.0)),
                        ("left", (0.0, 0.5)),
                        ("right", (1.0, 0.5)),
                        ("top-left", (0.0, 0.0)),
                        ("top-right", (1.0, 0.0)),
                        ("bottom-left", (0.0, 1.0)),
                        ("bottom-right", (1.0, 1.0)),
                    ],
                ).unwrap_or((0.5, 0.5));
                Kind::Image(Box::new(Image {
                    src: self.tpl(m, "src", path).unwrap_or_default(),
                    fit: self.pick(m, "fit", path, &[("contain", Fit::Contain), ("cover", Fit::Cover), ("fill", Fit::Fill), ("none", Fit::None)]).unwrap_or_default(),
                    position,
                    missing: self.pick(m, "missing", path, &[("hide", ImageMissing::Hide), ("placeholder", ImageMissing::Placeholder), ("error", ImageMissing::Error)]).unwrap_or_default(),
                    alt: self.tpl(m, "alt", path),
                    dpi: self.number(m, "dpi", path).filter(|d| *d > 0.0),
                }))
            }
            "repeat" => {
                let each = self.lp(m, path, true)?;
                self.require(m, "blocks", path);
                Kind::Repeat(Box::new(Repeat {
                    each,
                    blocks: self.blocks(m, "blocks", path),
                    columns: self.integer(m, "columns", path, 1).unwrap_or(1) as usize,
                    gap: self.length(m, "gap", path).unwrap_or(Length::Pt(0.0)),
                    separator: self.pick(m, "separator", path, &[("none", Separator::None), ("rule", Separator::Rule), ("space", Separator::Space)]).unwrap_or_default(),
                    item_keep_together: self.boolean(m, "item_keep_together", path).unwrap_or(true),
                    page_between: self.pick(m, "break_between", path, &[("auto", false), ("page", true)]).unwrap_or(false),
                    empty: self.blocks(m, "empty", path),
                }))
            }
            "if" => {
                self.require(m, "test", path);
                self.require(m, "then", path);
                Kind::If { test: self.expr(m, "test", path).unwrap_or(Expr::Bool(false)), then: self.blocks(m, "then", path), otherwise: self.blocks(m, "else", path) }
            }
            "switch" => {
                self.require(m, "value", path);
                let value = self.expr(m, "value", path).unwrap_or(Expr::Null);
                let mut cases = Vec::new();
                if let Some(c) = self.require(m, "cases", path) {
                    let p = at(path, "cases");
                    match c.as_object() {
                        Some(o) => {
                            for (k, b) in o {
                                let bl = self.block_list(b, &at(&p, k));
                                cases.push((k.clone(), bl));
                            }
                        }
                        None => self.err("E-TPL", &p, "should be an object of value → blocks"),
                    }
                }
                Kind::Switch { value, cases, default: self.blocks(m, "default", path) }
            }
            "row" => {
                let mut columns = Vec::new();
                if let Some(c) = self.require(m, "columns", path) {
                    let p = at(path, "columns");
                    match c.as_array() {
                        Some(a) => {
                            for (i, col) in a.iter().enumerate() {
                                let cp = idx(&p, i);
                                let Some(o) = self.obj(col, &cp, &[&["width", "valign", "when", "padding", "border", "background", "blocks"]]) else { continue };
                                columns.push(RowColumn {
                                    width: self.length(o, "width", &cp).unwrap_or(Length::Fr(1.0)),
                                    valign: self.valign(o, &cp),
                                    when: self.expr(o, "when", &cp),
                                    padding: self.edges(o, "padding", &cp).unwrap_or(NO_EDGES),
                                    border: self.border(o, "border", &cp),
                                    background: self.color(o, "background", &cp),
                                    blocks: self.blocks(o, "blocks", &cp),
                                    path: cp,
                                });
                            }
                        }
                        None => self.err("E-TPL", &p, "should be a list of columns"),
                    }
                }
                Kind::Row(Box::new(Row { columns, gap: self.length(m, "gap", path).unwrap_or(Length::Pt(0.0)), split: self.boolean(m, "split", path).unwrap_or(false) }))
            }
            "group" => {
                self.require(m, "blocks", path);
                Kind::Group { blocks: self.blocks(m, "blocks", path), gap: self.length(m, "gap", path).unwrap_or(Length::Pt(0.0)) }
            }
            "grid" => {
                self.require(m, "blocks", path);
                let gap = self.length(m, "gap", path).unwrap_or(Length::Pt(8.0));
                Kind::Grid {
                    columns: self.integer(m, "columns", path, 1).unwrap_or(2).min(24) as usize,
                    gap,
                    row_gap: self.length(m, "row_gap", path).unwrap_or(gap),
                    blocks: self.blocks(m, "blocks", path),
                }
            }
            "summary" => {
                let mut lines = Vec::new();
                if let Some(l) = self.require(m, "lines", path) {
                    let p = at(path, "lines");
                    match l.as_array() {
                        Some(a) => {
                            for (i, x) in a.iter().enumerate() {
                                let lp = idx(&p, i);
                                let Some(o) = self.obj(x, &lp, &[&["label", "value", "style", "when", "rule_above"]]) else { continue };
                                lines.push(SummaryLine {
                                    label: self.tpl(o, "label", &lp).unwrap_or_default(),
                                    value: self.tpl(o, "value", &lp).unwrap_or_default(),
                                    style: self.style_ref(o, "style", &lp),
                                    when: self.expr(o, "when", &lp),
                                    rule_above: self.boolean(o, "rule_above", &lp).unwrap_or(false),
                                });
                            }
                        }
                        None => self.err("E-TPL", &p, "should be a list of lines"),
                    }
                }
                Kind::Summary(Box::new(Summary {
                    lines,
                    label_width: self.length(m, "label_width", path).unwrap_or(Length::Fr(1.0)),
                    value_width: self.length(m, "value_width", path).unwrap_or(Length::Fr(1.0)),
                }))
            }
            "rule" => Kind::Rule { line: self.line(m, "line", path).unwrap_or_default() },
            "spacer" => Kind::Spacer,
            "page_break" => Kind::PageBreak,
            "qr" => {
                self.require(m, "value", path);
                Kind::Qr {
                    value: self.tpl(m, "value", path).unwrap_or_default(),
                    error_correction: self.pick(m, "error_correction", path, &[("L", 'L'), ("M", 'M'), ("Q", 'Q'), ("H", 'H')]).unwrap_or('M'),
                    quiet_zone: self.integer(m, "quiet_zone", path, 0).unwrap_or(4) as u32,
                    color: self.color(m, "color", path),
                }
            }
            "barcode" => {
                self.require(m, "value", path);
                self.require(m, "symbology", path);
                Kind::Barcode {
                    value: self.tpl(m, "value", path).unwrap_or_default(),
                    symbology: self
                        .pick(
                            m,
                            "symbology",
                            path,
                            &[("code128", Symbology::Code128), ("code39", Symbology::Code39), ("ean13", Symbology::Ean13), ("upca", Symbology::UpcA), ("itf14", Symbology::Itf14)],
                        )
                        .unwrap_or(Symbology::Code128),
                    show_text: self.boolean(m, "show_text", path).unwrap_or(true),
                }
            }
            "signature" => Kind::Signature {
                name: self.tpl(m, "name", path).unwrap_or_else(|| Tpl::parse("Signature").expect("plain text")),
                reason: self.tpl(m, "reason", path),
                location: self.tpl(m, "location", path),
            },
            _ => unreachable!("checked above"),
        };
        Some(Block { path: path.to_owned(), common, kind })
    }

    fn valign(&mut self, m: Obj, path: &str) -> VAlign {
        self.pick(m, "valign", path, &[("top", VAlign::Top), ("middle", VAlign::Middle), ("bottom", VAlign::Bottom)]).unwrap_or_default()
    }

    fn halign(&mut self, m: Obj, path: &str) -> Option<HAlign> {
        self.pick(m, "align", path, &[("left", HAlign::Left), ("center", HAlign::Center), ("right", HAlign::Right)])
    }

    fn common(&mut self, m: Obj, path: &str) -> Common {
        let id = self.string(m, "id", path);
        if let Some(i) = &id
            && !(i.starts_with(|c: char| c.is_ascii_lowercase()) && i.chars().all(|c| c == '_' || c.is_ascii_lowercase() || c.is_ascii_digit())) {
                self.err("E-TPL", &at(path, "id"), format!("'{i}' should be lower-case letters, digits and _, starting with a letter"));
            }
        Common {
            id,
            label: self.string(m, "label", path),
            when: self.expr(m, "when", path),
            style: self.style_ref(m, "style", path),
            width: self.length(m, "width", path).unwrap_or_default(),
            height: self.length(m, "height", path).unwrap_or_default(),
            min_height: self.length(m, "min_height", path),
            max_height: self.length(m, "max_height", path),
            margin: self.edges(m, "margin", path).unwrap_or(NO_EDGES),
            padding: self.edges(m, "padding", path).unwrap_or(NO_EDGES),
            border: self.border(m, "border", path),
            background: self.color(m, "background", path),
            align: self.halign(m, path).unwrap_or_default(),
            keep_together: self.boolean(m, "keep_together", path).unwrap_or(false),
            keep_with_next: self.boolean(m, "keep_with_next", path).unwrap_or(false),
            break_before: self.pick(m, "break_before", path, &[("auto", false), ("page", true)]).unwrap_or(false),
            break_after: self.pick(m, "break_after", path, &[("auto", false), ("page", true)]).unwrap_or(false),
            needs: self.length(m, "needs", path),
            anchor_bottom: self.pick(m, "anchor", path, &[("flow", false), ("bottom", true)]).unwrap_or(false),
            fill: self.boolean(m, "fill", path).unwrap_or(false),
            bookmark: self.tpl(m, "bookmark", path),
            link: self.tpl(m, "link", path),
        }
    }

    fn table(&mut self, m: Obj, path: &str) -> Option<Table> {
        let each = self.lp(m, path, true)?;
        let mut columns = Vec::new();
        if let Some(c) = self.require(m, "columns", path) {
            let p = at(path, "columns");
            match c.as_array() {
                Some(a) => {
                    for (i, col) in a.iter().enumerate() {
                        let cp = idx(&p, i);
                        let Some(o) = self.obj(col, &cp, &[&["header", "cell", "blocks", "footer", "width", "align", "valign", "style", "header_style", "when"]]) else { continue };
                        let cell = self.tpl(o, "cell", &cp);
                        let blocks = self.blocks(o, "blocks", &cp);
                        if cell.is_some() && !blocks.is_empty() {
                            self.err("E-TPL", &cp, "a column takes cell or blocks, not both");
                        }
                        columns.push(Column {
                            header: self.tpl(o, "header", &cp),
                            cell,
                            blocks,
                            footer: self.tpl(o, "footer", &cp),
                            width: self.length(o, "width", &cp).unwrap_or(Length::Fr(1.0)),
                            align: self.halign(o, &cp),
                            valign: self.valign(o, &cp),
                            style: self.style_ref(o, "style", &cp),
                            header_style: self.style_ref(o, "header_style", &cp),
                            when: self.expr(o, "when", &cp),
                            path: cp,
                        });
                    }
                }
                None => self.err("E-TPL", &p, "should be a list of columns"),
            }
        }
        let ncols = columns.len();
        let mut header = TableHeader { show: true, repeat: true, style: Style::default(), background: None };
        if let Some(h) = m.get("header") {
            let p = at(path, "header");
            if let Some(o) = self.obj(h, &p, &[&["show", "repeat", "style", "background"]]) {
                header.show = self.boolean(o, "show", &p).unwrap_or(true);
                header.repeat = self.boolean(o, "repeat", &p).unwrap_or(true);
                header.style = self.style_ref(o, "style", &p);
                header.background = self.color(o, "background", &p);
            }
        }
        let mut rows = TableRows { style: Style::default(), stripe: None, min_height: None, padding: [Length::Pt(3.0), Length::Pt(4.0), Length::Pt(3.0), Length::Pt(4.0)], split: false, orphans: 1, widows: 1 };
        if let Some(r) = m.get("rows") {
            let p = at(path, "rows");
            if let Some(o) = self.obj(r, &p, &[&["style", "stripe", "min_height", "padding", "split", "orphans", "widows"]]) {
                rows.style = self.style_ref(o, "style", &p);
                rows.stripe = self.color(o, "stripe", &p);
                rows.min_height = self.length(o, "min_height", &p);
                if let Some(e) = self.edges(o, "padding", &p) {
                    rows.padding = e;
                }
                rows.split = self.boolean(o, "split", &p).unwrap_or(false);
                rows.orphans = self.integer(o, "orphans", &p, 1).unwrap_or(1) as usize;
                rows.widows = self.integer(o, "widows", &p, 1).unwrap_or(1) as usize;
            }
        }
        let cells_check = |rd: &mut Rd, cells: &[Tpl], p: &str| {
            if !cells.is_empty() && cells.len() != ncols {
                rd.err("E-TPL", p, format!("has {} cells but the table has {ncols} columns", cells.len()));
            }
        };
        let group_by = match m.get("group_by") {
            None => None,
            Some(g) => {
                let p = at(path, "group_by");
                match self.obj(g, &p, &[&["key", "header", "footer", "keep_header_with_rows"]]) {
                    Some(o) => {
                        self.require(o, "key", &p);
                        let footer = self.tpl_list(o, "footer", &p);
                        cells_check(self, &footer, &at(&p, "footer"));
                        Some(GroupBy {
                            key: self.expr(o, "key", &p).unwrap_or(Expr::Null),
                            header: self.tpl(o, "header", &p),
                            footer,
                            keep_header_with_rows: self.integer(o, "keep_header_with_rows", &p, 0).unwrap_or(2) as usize,
                        })
                    }
                    None => None,
                }
            }
        };
        let footer = match m.get("footer") {
            None => None,
            Some(f) => {
                let p = at(path, "footer");
                match self.obj(f, &p, &[&["rows", "style", "keep_with_rows"]]) {
                    Some(o) => {
                        let mut out_rows = Vec::new();
                        if let Some(rv) = o.get("rows") {
                            let rp = at(&p, "rows");
                            match rv.as_array() {
                                Some(a) => {
                                    for (i, row) in a.iter().enumerate() {
                                        let ip = idx(&rp, i);
                                        let cells: Vec<Tpl> = match row.as_array() {
                                            Some(c) => c
                                                .iter()
                                                .enumerate()
                                                .map(|(j, x)| match x.as_str() {
                                                    Some(s) => self.tpl_of(s, &idx(&ip, j)),
                                                    None => {
                                                        self.err("E-TPL", &idx(&ip, j), "should be text");
                                                        Tpl::default()
                                                    }
                                                })
                                                .collect(),
                                            None => {
                                                self.err("E-TPL", &ip, "should be a list of cells");
                                                Vec::new()
                                            }
                                        };
                                        cells_check(self, &cells, &ip);
                                        out_rows.push(cells);
                                    }
                                }
                                None => self.err("E-TPL", &rp, "should be a list of rows"),
                            }
                        }
                        Some(TableFooter { rows: out_rows, style: self.style_ref(o, "style", &p), keep_with_rows: self.integer(o, "keep_with_rows", &p, 0).unwrap_or(1) as usize })
                    }
                    None => None,
                }
            }
        };
        let continued = match m.get("continued") {
            None => None,
            Some(c) => {
                let p = at(path, "continued");
                match self.obj(c, &p, &[&["foot", "head", "style"]]) {
                    Some(o) => {
                        let foot = self.tpl_list(o, "foot", &p);
                        let head = self.tpl_list(o, "head", &p);
                        cells_check(self, &foot, &at(&p, "foot"));
                        cells_check(self, &head, &at(&p, "head"));
                        Some(Continued { foot, head, style: self.style_ref(o, "style", &p) })
                    }
                    None => None,
                }
            }
        };
        Some(Table {
            each,
            columns,
            header,
            rows,
            group_by,
            footer,
            continued,
            grid: self
                .pick(m, "grid", path, &[("none", Grid::None), ("rows", Grid::Rows), ("all", Grid::All), ("outer", Grid::Outer), ("header", Grid::Header)])
                .unwrap_or_default(),
            grid_line: self.line(m, "grid_line", path).unwrap_or(Line { width: 0.4, color: ColorSpec::Rgba([0xd0, 0xd7, 0xde, 255]), style: LineStyle::Solid }),
            empty: self.blocks(m, "empty", path),
        })
    }
}

fn kind(v: &J) -> &'static str {
    match v {
        J::Null => "null",
        J::Bool(_) => "true/false",
        J::Number(_) => "a number",
        J::String(_) => "text",
        J::Array(_) => "a list",
        J::Object(_) => "an object",
    }
}

/// Reads a template. Returns the template when it has no errors, and
/// every problem found (errors and warnings).
pub fn parse(json: &J) -> (Option<Template>, Vec<Diag>) {
    let themed = match crate::theme::apply(json) {
        Ok(j) => j,
        Err(errs) => return (None, errs.into_iter().map(|(p, m)| Diag::new("E-TPL", p, m)).collect()),
    };
    let (t, d) = parse_plain(&themed);
    let t = t.map(|mut t| {
        t.themes = crate::theme::list(json);
        t.theme = if t.themes.is_empty() { None } else { crate::theme::chosen(json) };
        t
    });
    (t, d)
}

fn parse_plain(json: &J) -> (Option<Template>, Vec<Diag>) {
    let mut rd = Rd { diags: Vec::new(), styles: BTreeMap::new() };
    let top: &[&str] =
        &["$schema", "format", "name", "description", "locale", "timezone", "currency", "colors", "themes", "theme", "options", "fonts", "fallback_fonts", "styles", "data", "vars", "derive", "accumulators", "page", "body"];
    let Some(m) = rd.obj(json, "", &[top]) else { return (None, rd.diags) };
    match m.get("format").and_then(J::as_str) {
        Some("pagefern-template/1") => {}
        Some(other) => rd.err("E-TPL", "format", format!("'{other}' is not a format this renderer reads (pagefern-template/1)")),
        None => rd.err("E-TPL", "format", "is required: \"pagefern-template/1\""),
    }
    let name = rd.string(m, "name", "").unwrap_or_default();
    let description = rd.string(m, "description", "").unwrap_or_default();
    let locale = rd.string(m, "locale", "").unwrap_or_else(|| "en-US".into());
    if format::locale(&locale).is_none() {
        rd.err("E-TPL", "locale", format!("'{locale}' is not a built-in locale (en-US, en-IN, en-GB, de-DE, fr-FR, ar-AE, hi-IN)"));
    }
    let timezone = rd.string(m, "timezone", "").unwrap_or_else(|| "UTC".into());
    if format::zone_offset_minutes(&timezone, 0).is_none() {
        rd.err("E-TPL", "timezone", format!("'{timezone}' is not a time zone this renderer knows"));
    }
    let currency = rd.string(m, "currency", "").unwrap_or_else(|| "USD".into());
    if !(currency.len() == 3 && currency.chars().all(|c| c.is_ascii_uppercase())) {
        rd.err("E-TPL", "currency", format!("'{currency}' is not a three-letter currency code such as INR"));
    }

    let mut options = Options::default();
    if let Some(o) = m.get("options")
        && let Some(o) = rd.obj(o, "options", &[&["rounding", "missing", "empty_text", "max_pages", "pdf"]]) {
            if let Some(r) = rd.pick(o, "rounding", "options", &[("half_up", Rounding::HalfUp), ("half_even", Rounding::HalfEven), ("down", Rounding::Down), ("up", Rounding::Up)]) {
                options.rounding = r;
            }
            options.strict = rd.pick(o, "missing", "options", &[("empty", false), ("error", true)]).unwrap_or(false);
            options.empty_text = rd.string(o, "empty_text", "options").unwrap_or_default();
            options.max_pages = rd.integer(o, "max_pages", "options", 1).unwrap_or(1000) as usize;
            if let Some(p) = o.get("pdf")
                && let Some(p) = rd.obj(p, "options.pdf", &[&["title", "author", "subject", "keywords", "standard", "bookmarks", "attachments"]]) {
                    let pp = "options.pdf";
                    options.pdf.title = rd.tpl(p, "title", pp);
                    options.pdf.author = rd.tpl(p, "author", pp);
                    options.pdf.subject = rd.tpl(p, "subject", pp);
                    options.pdf.keywords = rd.tpl(p, "keywords", pp);
                    options.pdf.standard =
                        rd.pick(p, "standard", pp, &[("none", PdfStandard::None), ("pdf-a-2b", PdfStandard::PdfA2b), ("pdf-a-3b", PdfStandard::PdfA3b)]).unwrap_or_default();
                    options.pdf.bookmarks = rd.boolean(p, "bookmarks", pp).unwrap_or(false);
                    if let Some(a) = p.get("attachments").and_then(J::as_array) {
                        for (i, x) in a.iter().enumerate() {
                            let ap = idx("options.pdf.attachments", i);
                            if let Some(o) = rd.obj(x, &ap, &[&["name", "content", "mime", "relationship"]]) {
                                options.pdf.attachments.push(Attachment {
                                    name: rd.tpl(o, "name", &ap).unwrap_or_default(),
                                    content: rd.tpl(o, "content", &ap).unwrap_or_default(),
                                    mime: rd.string(o, "mime", &ap).unwrap_or_else(|| "application/json".into()),
                                    relationship: rd.string(o, "relationship", &ap).unwrap_or_else(|| "Data".into()),
                                });
                            }
                        }
                    }
                }
        }

    let mut fonts = BTreeMap::new();
    if let Some(f) = m.get("fonts")
        && let Some(o) = f.as_object() {
            for (fam, v) in o {
                let p = at("fonts", fam);
                if let Some(x) = v.as_object() {
                    for k in x.keys() {
                        if !["regular", "bold", "italic", "bold_italic"].contains(&k.as_str()) {
                            rd.err("E-TPL", &at(&p, k), "is not a property this takes");
                        }
                    }
                    let Some(regular) = rd.string(x, "regular", &p) else {
                        rd.err("E-TPL", &at(&p, "regular"), "is required: the file of the regular face");
                        continue;
                    };
                    fonts.insert(
                        fam.clone(),
                        FontFamily { regular, bold: rd.string(x, "bold", &p), italic: rd.string(x, "italic", &p), bold_italic: rd.string(x, "bold_italic", &p) },
                    );
                } else {
                    rd.err("E-TPL", &p, "should be an object with regular, bold, italic and bold_italic files");
                }
            }
        }

    let fallback_fonts = match m.get("fallback_fonts") {
        None => Vec::new(),
        Some(v) => match v.as_array() {
            Some(a) => a.iter().filter_map(|x| x.as_str().map(str::to_owned)).collect(),
            None => {
                rd.err("E-TPL", "fallback_fonts", "should be a list of font family names");
                Vec::new()
            }
        },
    };

    // Styles, with extends resolved in any order.
    let mut raw: BTreeMap<String, (Style, Option<String>)> = BTreeMap::new();
    if let Some(s) = m.get("styles") {
        match s.as_object() {
            Some(o) => {
                for (name, v) in o {
                    let def = rd.style_def(v, &at("styles", name));
                    raw.insert(name.clone(), def);
                }
            }
            None => rd.err("E-TPL", "styles", "should be an object of named styles"),
        }
    }
    for name in raw.keys() {
        let mut chain = vec![name.clone()];
        let mut layers = vec![raw[name].0.clone()];
        let mut next = raw[name].1.clone();
        while let Some(n) = next {
            if chain.contains(&n) {
                rd.err("E-TPL", &at(&at("styles", name), "extends"), format!("styles extend each other in a circle: {} → {n}", chain.join(" → ")));
                break;
            }
            match raw.get(&n) {
                Some((s, e)) => {
                    layers.push(s.clone());
                    chain.push(n);
                    next = e.clone();
                }
                None => {
                    rd.err("E-TPL", &at(&at("styles", name), "extends"), format!("there is no style called '{n}'"));
                    break;
                }
            }
        }
        let mut s = Style::default();
        for l in layers.iter().rev() {
            s = s.with(l);
        }
        rd.styles.insert(name.clone(), s);
    }
    let base = rd.styles.get("base").cloned().unwrap_or_default();

    let mut data_schema = None;
    let mut samples = Vec::new();
    if let Some(d) = m.get("data")
        && let Some(o) = rd.obj(d, "data", &[&["schema", "samples"]]) {
            data_schema = o.get("schema").cloned();
            if let Some(s) = o.get("samples") {
                match s.as_object() {
                    Some(s) => {
                        for (k, v) in s {
                            match v.as_str() {
                                Some(f) => samples.push((k.clone(), f.to_owned())),
                                None => rd.err("E-TPL", &at("data.samples", k), "should be a file name"),
                            }
                        }
                    }
                    None => rd.err("E-TPL", "data.samples", "should be an object of name → file"),
                }
            }
        }

    let mut vars = Vec::new();
    if let Some(v) = m.get("vars") {
        match v.as_object() {
            Some(o) => {
                for (k, e) in o {
                    let p = at("vars", k);
                    if crate::eval::RESERVED.contains(&k.as_str()) {
                        rd.err("E-TPL", &p, format!("${k} is a name the engine provides; pick another name"));
                    }
                    match e.as_str() {
                        Some(s) => {
                            if let Some(x) = rd.expr_of(s, &p) {
                                vars.push((k.clone(), x));
                            }
                        }
                        None => rd.err("E-TPL", &p, "should be an expression (text)"),
                    }
                }
            }
            None => rd.err("E-TPL", "vars", "should be an object of name → expression"),
        }
    }

    let mut derive = Vec::new();
    if let Some(v) = m.get("derive") {
        match v.as_object() {
            Some(o) => {
                for (k, fields) in o {
                    let p = at("derive", k);
                    let Some(path) = parse_derive_key(k) else {
                        rd.err("E-TPL", &p, format!("'{k}' is not a list path such as lines[] or stops[].items[]"));
                        continue;
                    };
                    let mut fs = Vec::new();
                    match fields.as_object() {
                        Some(fo) => {
                            for (f, e) in fo {
                                match e.as_str() {
                                    Some(s) => {
                                        if let Some(x) = rd.expr_of(s, &at(&p, f)) {
                                            fs.push((f.clone(), x));
                                        }
                                    }
                                    None => rd.err("E-TPL", &at(&p, f), "should be an expression (text)"),
                                }
                            }
                        }
                        None => rd.err("E-TPL", &p, "should be an object of field → expression"),
                    }
                    derive.push(Derive { key: k.clone(), path, fields: fs });
                }
            }
            None => rd.err("E-TPL", "derive", "should be an object of list path → fields"),
        }
    }

    let mut accumulators = Vec::new();
    if let Some(v) = m.get("accumulators") {
        match v.as_object() {
            Some(o) => {
                for (k, a) in o {
                    let p = at("accumulators", k);
                    let Some(x) = rd.obj(a, &p, &[&["over", "value", "op"]]) else { continue };
                    rd.require(x, "over", &p);
                    rd.require(x, "value", &p);
                    let (Some(over), Some(value)) = (rd.string(x, "over", &p), rd.expr(x, "value", &p)) else { continue };
                    let op = rd.pick(x, "op", &p, &[("sum", AccOp::Sum), ("count", AccOp::Count), ("min", AccOp::Min), ("max", AccOp::Max)]).unwrap_or_default();
                    accumulators.push(Accumulator { name: k.clone(), over, value, op });
                }
            }
            None => rd.err("E-TPL", "accumulators", "should be an object of name → accumulator"),
        }
    }

    let page = read_page(&mut rd, m.get("page"));
    let body = match m.get("body") {
        Some(b) => rd.block_list(b, "body"),
        None => {
            rd.err("E-TPL", "body", "is required: the list of blocks");
            Vec::new()
        }
    };

    // Ids are unique, and accumulators name a table or repeat by id.
    let mut ids: BTreeMap<String, (String, bool)> = BTreeMap::new();
    let mut all: Vec<&Block> = Vec::new();
    walk_blocks(&body, &mut |b| all.push(b));
    for band in page.headers.iter().chain(&page.footers) {
        walk_blocks(&band.blocks, &mut |b| all.push(b));
    }
    for f in &page.fixed {
        walk_blocks(&f.blocks, &mut |b| all.push(b));
    }
    let mut dup = Vec::new();
    for b in &all {
        if let Some(id) = &b.common.id {
            let rows = matches!(b.kind, Kind::Table(_) | Kind::Repeat(_));
            if ids.insert(id.clone(), (b.path.clone(), rows)).is_some() {
                dup.push((b.path.clone(), id.clone()));
            }
        }
    }
    for (p, id) in dup {
        rd.err("E-TPL", &at(&p, "id"), format!("id '{id}' is used by more than one block"));
    }
    for a in &accumulators {
        match ids.get(&a.over) {
            Some((_, true)) => {}
            Some((p, false)) => rd.err("E-TPL", &at(&at("accumulators", &a.name), "over"), format!("'{}' is the id of {p}, which is not a table or repeat", a.over)),
            None => rd.err("E-TPL", &at(&at("accumulators", &a.name), "over"), format!("no table or repeat has the id '{}'", a.over)),
        }
    }

    let failed = rd.diags.iter().any(|d| !d.is_warning());
    let t = Template {
        name,
        description,
        locale,
        timezone,
        currency,
        options,
        fonts,
        fallback_fonts,
        base,
        styles: rd.styles.clone(),
        data_schema,
        samples,
        vars,
        derive,
        accumulators,
        page,
        body,
        themes: Vec::new(),
        theme: None,
    };
    (if failed { None } else { Some(t) }, rd.diags)
}

fn read_page(rd: &mut Rd, v: Option<&J>) -> Page {
    let mut page = Page { size: (595.28, 841.89), margin: [Length::Pt(36.0); 4], backgrounds: Vec::new(), headers: Vec::new(), footers: Vec::new(), fixed: Vec::new() };
    let Some(v) = v else { return page };
    let p = "page";
    let Some(m) = rd.obj(v, p, &[&["size", "orientation", "margin", "background", "headers", "footers", "fixed"]]) else { return page };
    match m.get("size") {
        None => {}
        Some(J::String(s)) => match page_size(s) {
            Some(sz) => page.size = sz,
            None => rd.err("E-TPL", "page.size", format!("'{s}' is not a page size (A3, A4, A5, A6, Letter, Legal, Tabloid, B5, Executive) or [width, height]")),
        },
        Some(J::Array(a)) if a.len() == 2 => {
            let w = rd.length_of(&a[0], "page.size[0]", false).and_then(|l| l.pt(0.0));
            let h = rd.length_of(&a[1], "page.size[1]", false).and_then(|l| l.pt(0.0));
            match (w, h) {
                (Some(w), Some(h)) if w >= 36.0 && h >= 36.0 && w <= 14400.0 && h <= 14400.0 => page.size = (w, h),
                _ => rd.err("E-TPL", "page.size", "a custom size needs a width and height from 0.5in to 200in"),
            }
        }
        Some(_) => rd.err("E-TPL", "page.size", "should be a size name or [width, height]"),
    }
    if rd.pick(m, "orientation", p, &[("portrait", false), ("landscape", true)]) == Some(true) {
        page.size = (page.size.1.max(page.size.0), page.size.0.min(page.size.1));
    }
    if let Some(e) = rd.edges(m, "margin", p) {
        page.margin = e;
    }
    if let Some(b) = m.get("background") {
        let one = |rd: &mut Rd, b: &J, bp: &str| -> Option<Background> {
            let o = rd.obj(b, bp, &[&["pdf", "page", "color", "on"]])?;
            Some(Background {
                pdf: rd.string(o, "pdf", bp),
                page: rd.integer(o, "page", bp, 1).unwrap_or(1) as u32,
                color: rd.color(o, "color", bp),
                on: rd.page_on(o, bp),
            })
        };
        match b {
            J::Array(a) => {
                for (i, b) in a.iter().enumerate() {
                    if let Some(bg) = one(rd, b, &idx("page.background", i)) {
                        page.backgrounds.push(bg);
                    }
                }
            }
            b => page.backgrounds.extend(one(rd, b, "page.background")),
        }
    }
    for (key, list) in [("headers", &mut page.headers), ("footers", &mut page.footers)] {
        let Some(a) = m.get(key) else { continue };
        let lp = at(p, key);
        let Some(a) = a.as_array() else {
            rd.err("E-TPL", &lp, "should be a list of bands");
            continue;
        };
        for (i, b) in a.iter().enumerate() {
            let bp = idx(&lp, i);
            let Some(o) = rd.obj(b, &bp, &[&["on", "height", "gap", "blocks"]]) else { continue };
            rd.require(o, "height", &bp);
            let height = rd.length(o, "height", &bp).and_then(|l| l.pt(0.0)).unwrap_or(0.0);
            list.push(Band { on: rd.page_on(o, &bp), height, gap: rd.length(o, "gap", &bp).and_then(|l| l.pt(0.0)).unwrap_or(6.0), blocks: rd.blocks(o, "blocks", &bp), path: bp });
        }
    }
    if let Some(a) = m.get("fixed") {
        let lp = "page.fixed";
        match a.as_array() {
            Some(a) => {
                for (i, f) in a.iter().enumerate() {
                    let fp = idx(lp, i);
                    let Some(o) = rd.obj(f, &fp, &[&["on", "when", "at", "layer", "rotate", "opacity", "overflow", "blocks"]]) else { continue };
                    let mut x = Length::Pt(0.0);
                    let mut y = Length::Pt(0.0);
                    let mut w = Length::Auto;
                    let mut h = Length::Auto;
                    if let Some(atv) = rd.require(o, "at", &fp) {
                        let ap = at(&fp, "at");
                        if let Some(a) = rd.obj(atv, &ap, &[&["x", "y", "w", "h"]]) {
                            x = rd.length(a, "x", &ap).unwrap_or(x);
                            y = rd.length(a, "y", &ap).unwrap_or(y);
                            w = rd.length(a, "w", &ap).unwrap_or(w);
                            h = rd.length(a, "h", &ap).unwrap_or(h);
                        }
                    }
                    rd.fixed_push(&mut page.fixed, o, &fp, (x, y, w, h));
                }
            }
            None => rd.err("E-TPL", lp, "should be a list of fixed boxes"),
        }
    }
    page
}

impl Rd {
    fn fixed_push(&mut self, out: &mut Vec<Fixed>, o: Obj, fp: &str, (x, y, w, h): (Length, Length, Length, Length)) {
        let opacity = self.number(o, "opacity", fp).unwrap_or(1.0);
        if !(0.0..=1.0).contains(&opacity) {
            self.err("E-TPL", &at(fp, "opacity"), "should be from 0 to 1");
        }
        out.push(Fixed {
            on: self.page_on(o, fp),
            when: self.expr(o, "when", fp),
            x,
            y,
            w,
            h,
            over: self.pick(o, "layer", fp, &[("over", true), ("under", false)]).unwrap_or(true),
            rotate: self.number(o, "rotate", fp).unwrap_or(0.0),
            opacity: opacity.clamp(0.0, 1.0),
            overflow: self.pick(o, "overflow", fp, &[("shrink", FixedOverflow::Shrink), ("clip", FixedOverflow::Clip), ("error", FixedOverflow::Error)]).unwrap_or_default(),
            blocks: self.blocks(o, "blocks", fp),
            path: fp.to_owned(),
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn samples() -> Vec<std::path::PathBuf> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/samples");
        let mut v: Vec<_> = std::fs::read_dir(root).unwrap().map(|e| e.unwrap().path().join("template.json")).collect();
        v.sort();
        v
    }

    #[test]
    fn every_sample_parses() {
        let all = samples();
        assert_eq!(all.len(), 20);
        for p in all {
            let j: J = serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap();
            let (t, diags) = parse(&j);
            assert!(diags.is_empty(), "{}: {:#?}", p.display(), diags);
            assert!(t.is_some());
        }
    }

    #[test]
    fn problems_have_places() {
        let j = serde_json::json!({
            "format": "pagefern-template/1",
            "styles": {"a": {"extends": "b"}, "b": {"extends": "a"}},
            "body": [
                {"type": "text", "text": "{{ a + }}", "colour": "#fff"},
                {"type": "table", "each": "rows", "columns": [{"cell": "x"}], "footer": {"rows": [["a", "b"]]}},
                {"type": "nope"}
            ],
            "accumulators": {"t": {"over": "missing", "value": "@.x"}}
        });
        let (t, d) = parse(&j);
        assert!(t.is_none());
        let paths: Vec<&str> = d.iter().map(|d| d.path.as_str()).collect();
        assert!(paths.contains(&"body[0].text"), "{d:#?}");
        assert!(paths.contains(&"body[0].colour"));
        assert!(paths.contains(&"body[1].footer.rows[0]"));
        assert!(paths.contains(&"body[2].type"));
        assert!(paths.contains(&"accumulators.t.over"));
        assert!(paths.iter().any(|p| p.starts_with("styles.a")));
    }

    #[test]
    fn lengths_and_styles() {
        let j = serde_json::json!({
            "format": "pagefern-template/1",
            "styles": {"base": {"size": 9, "font": "Sans"}, "h": {"extends": "base", "weight": "bold"}},
            "page": {"size": "A5", "orientation": "landscape", "margin": ["10mm", 20]},
            "body": [{"type": "text", "text": "x", "style": ["h", {"size": 14}], "width": "50%"}]
        });
        let (t, d) = parse(&j);
        assert!(d.is_empty(), "{d:#?}");
        let t = t.unwrap();
        assert_eq!(t.page.size, (595.28, 419.53));
        assert!((t.page.margin[0].pt(0.0).unwrap() - 28.346).abs() < 0.01);
        let s = &t.body[0].common.style;
        assert_eq!((s.size, s.weight, s.font.as_deref()), (Some(14.0), Some(700), Some("Sans")));
        assert_eq!(t.body[0].common.width, Length::Pct(50.0));
    }
}
