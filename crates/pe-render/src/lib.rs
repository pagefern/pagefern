//! `pe-render`: the rendering engine host.
//!
//! PDFium is not thread-safe and its document handles borrow the library
//! instance, so every PDFium call happens on one dedicated worker. The rest of
//! the app talks to that worker through [`RenderService`], which is cheap to
//! clone and safe to use from the UI thread.
//!
//! The worker can live in two places:
//! * **in process** ([`RenderService::start`]): a thread in this process. Used
//!   by tests and the CLI. A PDFium crash takes the process down with it.
//! * **isolated** ([`RenderService::start_isolated`]): a child process that
//!   speaks a small binary protocol over its stdin and stdout. If PDFium
//!   crashes on a malformed file, the child is restarted, open documents are
//!   reopened under the same ids, and the page that crashed is marked as
//!   failing, so the app carries on. The desktop app uses this mode.
//!
//! Two kinds of call exist:
//! * blocking requests (`open`, `page_text`, `search`, `render_blocking`,
//!   `page_chars`, `page_links`) that wait for a reply;
//! * asynchronous tile requests (`request_tiles`) whose results arrive on the
//!   [`RenderService::results`] channel, so the UI never waits on a render.
//!
//! Tile requests carry a *generation* number. When the UI scrolls or zooms it
//! bumps the generation; the worker drops queued work from older generations
//! instead of rendering pixels nobody will see.

mod edit;
mod scrub;
mod glyphs;
mod host;
mod library;
mod protocol;
mod worker;
#[doc(hidden)]
pub mod draw;
pub mod patch;
pub mod smart;
pub mod stamp;
pub mod testpdf;
pub mod writing;

pub use host::{HOST_FLAG, HostExe, run_host_if_requested};
pub use library::{PDFIUM_ENV_VAR, find_pdfium_library};
pub use pe_core::Rotation;

use crossbeam_channel::{Receiver, Sender, bounded, unbounded};
use protocol::{Call, Reply, Source};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

/// Identifies an open document inside the render service.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DocId(pub u64);

/// Size of a page in PDF points (1/72 inch), already accounting for /Rotate.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PageSize {
    pub width: f32,
    pub height: f32,
}

/// One entry of the document outline (bookmarks).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutlineItem {
    pub title: String,
    /// Zero-based target page, when the bookmark points into this document.
    pub page: Option<usize>,
    pub depth: usize,
}

/// Facts about a freshly opened document.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocInfo {
    pub id: DocId,
    pub path: Option<PathBuf>,
    pub page_count: usize,
    pub page_sizes: Vec<PageSize>,
    pub title: Option<String>,
    pub outline: Vec<OutlineItem>,
    /// Digital signatures in the file. A full save rewrites the file and
    /// breaks them; an incremental save keeps them valid.
    pub signature_count: usize,
    /// True if the file has an interactive form.
    pub has_form: bool,
}

/// A rectangle in page space, in points, origin at the page's top-left
/// corner, y growing downwards (the same convention as the screen).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PageRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl PageRect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }

    pub fn is_empty(&self) -> bool {
        self.w <= 0.0 || self.h <= 0.0
    }

    /// Distance from a point to the rectangle (0 inside).
    pub fn distance(&self, x: f32, y: f32) -> f32 {
        let dx = (self.x - x).max(0.0).max(x - (self.x + self.w));
        let dy = (self.y - y).max(0.0).max(y - (self.y + self.h));
        (dx * dx + dy * dy).sqrt()
    }
}

/// A text search match.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchHit {
    pub page: usize,
    pub rects: Vec<PageRect>,
}

/// One character of a page's text, in reading order as PDFium reports it.
/// Characters PDFium inserts itself (spaces between words, line breaks) have
/// `generated` set and usually an empty rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TextChar {
    pub ch: char,
    pub rect: PageRect,
    pub generated: bool,
}

/// Where a link goes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum LinkTarget {
    /// A page in this document; `top` is the y coordinate (page space, from
    /// the top) that should appear at the top of the window, when given.
    Page { page: usize, top: Option<f32> },
    /// A web address or other URI.
    Uri(String),
    /// Launch actions, links into other files and anything else we do not follow.
    Unsupported,
}

/// A clickable link area on a page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Link {
    pub rect: PageRect,
    pub target: LinkTarget,
}

/// A comment someone left on a page: a note, or text attached to a
/// highlight or other markup.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Comment {
    pub rect: PageRect,
    /// The annotation's kind as PDF names it, such as `Text` or `Highlight`.
    pub kind: String,
    pub text: String,
    pub author: Option<String>,
}

/// What to render: a tile of a page at a given scale and view rotation.
///
/// `scale` is pixels per PDF point. The page, rotated and rendered at that
/// scale, is cut into a grid of `tile_px` x `tile_px` tiles; `(tx, ty)` picks one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct TileKey {
    pub doc: DocId,
    pub page: usize,
    /// Scale in thousandths of a pixel per point, so the key can be hashed.
    pub scale_milli: u32,
    pub tile_px: u32,
    pub tx: u32,
    pub ty: u32,
    /// Clockwise quarter turns applied on top of the page's own /Rotate.
    pub rotation: u8,
}

impl TileKey {
    pub fn scale(&self) -> f32 {
        self.scale_milli as f32 / 1000.0
    }
}

/// A rendered RGBA image (straight alpha, row-major, no padding).
#[derive(Clone, Serialize, Deserialize)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    #[serde(with = "serde_bytes")]
    pub pixels: Vec<u8>,
}

impl std::fmt::Debug for RgbaImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RgbaImage({}x{})", self.width, self.height)
    }
}

impl RgbaImage {
    pub fn save_png(&self, path: impl AsRef<Path>) -> anyhow::Result<()> {
        let img = image::RgbaImage::from_raw(self.width, self.height, self.pixels.clone())
            .ok_or_else(|| anyhow::anyhow!("pixel buffer does not match image size"))?;
        img.save(path)?;
        Ok(())
    }
}

/// A finished tile, delivered on the results channel.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TileResult {
    pub key: TileKey,
    pub generation: u64,
    pub image: std::result::Result<RgbaImage, String>,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error, Serialize, Deserialize)]
pub enum RenderError {
    #[error("PDFium library could not be loaded: {0}")]
    Library(String),
    #[error("the document needs a password")]
    PasswordRequired,
    #[error("the password is wrong")]
    WrongPassword,
    #[error("PDFium error: {0}")]
    Pdfium(String),
    #[error("unknown document")]
    UnknownDocument,
    #[error("page {0} is out of range")]
    PageOutOfRange(usize),
    #[error("the renderer crashed on this request and was restarted")]
    RendererCrashed,
    #[error("page {0} crashed the renderer earlier and is skipped")]
    PageFailed(usize),
    #[error("the render worker has stopped")]
    WorkerGone,
    /// A request that can't be done, with a reason to show as it is.
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T> = std::result::Result<T, RenderError>;

/// Kinds of text markup annotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum MarkupKind {
    Highlight,
    Underline,
    StrikeOut,
}

/// One change to a document. Page numbers are zero-based and refer to the
/// document as it is when the change is applied. Positions and rectangles are
/// in points on the page as shown (after the page's own /Rotate), origin at
/// the top-left, like everything else in this crate.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum EditOp {
    /// Turns a page clockwise by `quarter_turns` (negative turns it back).
    RotatePage { page: usize, quarter_turns: i32 },
    DeletePage { page: usize },
    /// Moves page `from` so that it ends up at index `to`.
    MovePage { from: usize, to: usize },
    /// Adds an empty page before index `at` (or at the end if `at` is past it).
    InsertBlankPage { at: usize, width: f32, height: f32 },
    /// Highlight, underline or strike-out over one rectangle per text line.
    Markup { page: usize, kind: MarkupKind, rects: Vec<PageRect>, color: [u8; 4] },
    /// A sticky note whose icon's top-left corner is at `(x, y)`.
    Note { page: usize, x: f32, y: f32, text: String, color: [u8; 3] },
    /// Fills in the form field whose widget is annotation `index` on `page`
    /// (as listed by [`RenderService::page_fields`]).
    SetField { page: usize, index: usize, value: FieldValue },
    /// Replaces the text of the text object at `index` in the page's object
    /// list (as listed by [`RenderService::page_text_runs`]), keeping its
    /// font, size, colour and position.
    ReplaceText { page: usize, index: usize, text: String },
    /// Adds new text whose first line's top-left corner is at `(x, y)`.
    /// Each line of `text` becomes its own line on the page, 1.2 × `size`
    /// apart. The standard fonts cover Western European letters only;
    /// `face`, when set, is an installed font used in their place, for any
    /// script (see [`writing`]).
    AddText {
        page: usize,
        x: f32,
        y: f32,
        text: String,
        font: StdFont,
        size: f32,
        color: [u8; 3],
        #[serde(default)]
        face: Option<smart::FontSource>,
    },
    /// Replaces a paragraph (the text objects in `indices`, as listed by
    /// [`RenderService::page_paragraphs`]) with `text`, set in the first
    /// object's font, size, colour and direction, wrapped to the paragraph's
    /// width with its line spacing. A newline in `text` starts a new line.
    ReplaceParagraph { page: usize, indices: Vec<usize>, text: String },
    /// Copies what is drawn inside `shape` over `source` and places it,
    /// scaled, over `dest`, as a picture added on top of the page. With
    /// `dest` the area to hide and `source` a clean patch of the same
    /// background, this erases by covering; with any other `dest` it copies
    /// a piece of the page somewhere else. `feather` softens the edge, in
    /// points. With `redact`, what the shape hides at `dest` is also removed
    /// from the page first: letters under it leave their text objects (the
    /// letters around them keep their places) and pixels of pictures under
    /// it are painted over, so it can't be found, selected or copied. Save a
    /// redacted document in full: an incremental save keeps the old bytes.
    CopyArea {
        page: usize,
        shape: AreaShape,
        source: PageRect,
        dest: PageRect,
        feather: f32,
        #[serde(default)]
        redact: bool,
    },
    /// Covers the area `shape` makes of `dest` with clean background and
    /// removes what it hides (as [`EditOp::CopyArea`] with `redact`). The
    /// background is the `patches` repeated across the area: tiles a little
    /// smaller than the smallest patch, each taken from one of the patches
    /// at a shifted spot, every other one mirrored, with seams that fade
    /// from tile to tile (see [`patch`]). `soft` softens the cover's edge
    /// and widens the seams, in points.
    CoverArea { page: usize, shape: AreaShape, dest: PageRect, patches: Vec<PageRect>, soft: f32 },
    /// Adds a copy of `page` right after it.
    DuplicatePage { page: usize },
    /// Inserts pages of another PDF file before index `at` (at the end if
    /// `at` is past it). `pages` is a range such as `1-3,5` counted from 1,
    /// or empty for all of them.
    InsertPages { at: usize, path: PathBuf, pages: String, password: Option<String> },
    /// Crops `page` to its full sheet less `margins` (left, top, right,
    /// bottom as the page is shown, in points). All zero shows the whole
    /// sheet again. Nothing is deleted: the cropped-off part is only hidden.
    CropPage { page: usize, margins: [f32; 4] },
    /// Adds a picture over `rect`. `data` is a PNG or JPEG file: a JPEG
    /// goes into the PDF as it is (turned as the photo says); a PNG keeps
    /// its see-through parts. See [`stamp`].
    AddImage {
        page: usize,
        rect: PageRect,
        #[serde(with = "serde_bytes")]
        data: Vec<u8>,
    },
    /// Adds a drawing over `rect`, such as a signature drawn with the mouse
    /// or a name typed in a handwriting font. Each stroke is a list of
    /// points as fractions (0 to 1) of `rect`'s width and height from its
    /// top-left corner. Strokes are drawn as smooth round-ended lines `pen`
    /// × `rect`'s height wide; `filled` strokes are closed outlines, filled
    /// (nonzero winding), and `pen` is not used.
    AddInk { page: usize, rect: PageRect, strokes: Vec<Vec<(f32, f32)>>, pen: f32, color: [u8; 3], filled: bool },
    /// Adds `text` drawn in `look` (see [`smart`]) as a picture over
    /// `rect`, which should have the aspect [`smart::render_look`] gives.
    AddSmartText { page: usize, rect: PageRect, text: String, look: smart::TextLook },
    /// Adds text that is not drawn, line by line, over the words a reader
    /// found in a picture of the page (see `pe-ocr`), so a scanned page can
    /// be searched, selected and copied while it looks exactly the same.
    /// Each line is stretched to fill its box. Letters outside the Western
    /// European set are left out.
    AddHiddenText { page: usize, lines: Vec<HiddenLine> },
    /// Draws `shapes` on `page`: freehand pen and highlighter strokes,
    /// lines and arrows, rectangles and ovals (see [`draw`]), into the
    /// page's own content.
    AddShapes { page: usize, shapes: Vec<draw::Shape> },
    /// Adds a rubber stamp, such as APPROVED or a check mark, over `rect`.
    /// Its frame is drawn as lines and its words as Helvetica text, so they
    /// can be searched.
    AddStamp { page: usize, rect: PageRect, stamp: draw::RubberStamp },
    /// Redacts `areas` of `page` for good, the way a black marker on paper
    /// would if it also took the ink away. Under each area (a box on the
    /// page as shown): letters come out of the text, even letters that
    /// aren't drawn (such as a scan's searchable text); pixels of pictures
    /// are painted `color`; drawings and grouped parts that lie wholly
    /// inside come out; and annotations that touch it (comments, links,
    /// highlights, form fields with their values) are removed. Then a box
    /// filled with `color` is drawn over it. The document is then always
    /// saved in full, and objects nothing uses any more are left out of the
    /// file. Drawn lines that only cross an area's edge stay, under the box.
    Redact { page: usize, areas: Vec<PageRect>, color: [u8; 3] },
    /// Removes information a reader doesn't see on the pages, when the
    /// document is next saved (it is then saved in full): `details` is
    /// the document's title, author, subject, keywords, the program that
    /// made it and its XML metadata; `attachments` is files attached to the
    /// document or to its pages; `scripts` is JavaScript and actions that
    /// run by themselves or start other programs.
    RemoveHiddenInfo { details: bool, attachments: bool, scripts: bool },
    /// Several operations that undo and redo together, as one step.
    Batch { ops: Vec<EditOp> },
}

/// One run of text for [`EditOp::AddHiddenText`] (a line, or a single word): its box, in points on
/// the page as shown, from its top-left corner `(x, y)`, `width` along the
/// line and `height` across it, turned clockwise by `angle` radians about
/// that corner.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HiddenLine {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub angle: f32,
}

/// The fonts every PDF reader has, for new text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum StdFont {
    #[default]
    Sans,
    SansBold,
    Serif,
    SerifBold,
    Mono,
}

impl StdFont {
    pub const ALL: [StdFont; 5] = [StdFont::Sans, StdFont::SansBold, StdFont::Serif, StdFont::SerifBold, StdFont::Mono];

    /// The font's name in a PDF file.
    pub fn pdf_name(self) -> &'static str {
        match self {
            StdFont::Sans => "Helvetica",
            StdFont::SansBold => "Helvetica-Bold",
            StdFont::Serif => "Times-Roman",
            StdFont::SerifBold => "Times-Bold",
            StdFont::Mono => "Courier",
        }
    }

    /// A short name to show people.
    pub fn label(self) -> &'static str {
        match self {
            StdFont::Sans => "Sans",
            StdFont::SansBold => "Sans bold",
            StdFont::Serif => "Serif",
            StdFont::SerifBold => "Serif bold",
            StdFont::Mono => "Mono",
        }
    }

    /// The letters of `text` these fonts can't write (they use the
    /// Western European WinAnsi set).
    pub fn missing(text: &str) -> String {
        let mut m: Vec<char> = text.chars().filter(|c| !c.is_whitespace() && glyphs::win_ansi(*c).is_none()).collect();
        m.sort_unstable();
        m.dedup();
        m.into_iter().collect()
    }
}

/// The outline of an area to copy, inside its rectangle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AreaShape {
    Rect,
    /// Corner radius as a fraction (0 to 0.5) of the shorter side.
    RoundRect { radius: f32 },
    Ellipse,
    /// A closed outline, each point as fractions (0 to 1) of the
    /// rectangle's width and height from its top-left corner.
    Polygon(Vec<(f32, f32)>),
}

impl AreaShape {
    /// How much of the pixel at `(px, py)` (pixel centres, in a `w` × `h`
    /// grid over the rectangle) lies inside the shape, 0 to 1, with the edge
    /// faded over `feather` pixels.
    pub fn coverage(&self, px: f32, py: f32, w: f32, h: f32, feather: f32) -> f32 {
        let d = self.signed_distance(px, py, w, h);
        let soft = feather.max(0.5);
        (0.5 - d / (2.0 * soft)).clamp(0.0, 1.0)
    }

    /// Distance from the outline in pixels: negative inside, positive outside.
    fn signed_distance(&self, x: f32, y: f32, w: f32, h: f32) -> f32 {
        match self {
            AreaShape::Rect => rect_distance(x, y, w, h, 0.0),
            AreaShape::RoundRect { radius } => rect_distance(x, y, w, h, radius.clamp(0.0, 0.5) * w.min(h)),
            AreaShape::Ellipse => {
                let (rx, ry) = (w / 2.0, h / 2.0);
                let (dx, dy) = ((x - rx) / rx.max(1e-3), (y - ry) / ry.max(1e-3));
                let r = (dx * dx + dy * dy).sqrt();
                // Scaled to pixels along the shorter radius: good enough at the edge.
                (r - 1.0) * rx.min(ry)
            }
            AreaShape::Polygon(pts) => {
                if pts.len() < 3 {
                    return f32::MAX;
                }
                let pts: Vec<(f32, f32)> = pts.iter().map(|&(u, v)| (u * w, v * h)).collect();
                let mut inside = false;
                let mut best = f32::MAX;
                for i in 0..pts.len() {
                    let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                    if (a.1 > y) != (b.1 > y) && x < a.0 + (y - a.1) * (b.0 - a.0) / (b.1 - a.1) {
                        inside = !inside;
                    }
                    best = best.min(segment_distance((x, y), a, b));
                }
                if inside { -best } else { best }
            }
        }
    }
}

fn rect_distance(x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    // Rounded-box distance, measured from the centre.
    let qx = (x - w / 2.0).abs() - (w / 2.0 - r);
    let qy = (y - h / 2.0).abs() - (h / 2.0 - r);
    let outside = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    outside + qx.max(qy).min(0.0) - r
}

fn segment_distance(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (vx, vy) = (b.0 - a.0, b.1 - a.1);
    let len2 = vx * vx + vy * vy;
    let t = if len2 > 0.0 { (((p.0 - a.0) * vx + (p.1 - a.1) * vy) / len2).clamp(0.0, 1.0) } else { 0.0 };
    let (cx, cy) = (a.0 + t * vx, a.1 + t * vy);
    ((p.0 - cx).powi(2) + (p.1 - cy).powi(2)).sqrt()
}

/// A paragraph of a page's own text: lines in one font, size and colour,
/// evenly spaced. A piece of text that fits no paragraph is a paragraph of
/// its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Paragraph {
    /// The text objects it is made of, in page order; pass them to
    /// [`EditOp::ReplaceParagraph`] (or, for one object, the index to
    /// [`EditOp::ReplaceText`]).
    pub indices: Vec<usize>,
    /// In shown page space.
    pub rect: PageRect,
    /// The lines joined with spaces.
    pub text: String,
    pub lines: usize,
    pub font: String,
    pub size: f32,
    pub embedded: bool,
}

/// One text object on a page: a run of text in one font and size.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextRun {
    /// The object's index in the page's object list; pass it to
    /// [`EditOp::ReplaceText`].
    pub index: usize,
    /// In shown page space.
    pub rect: PageRect,
    pub text: String,
    pub font: String,
    /// Font size in points, as drawn.
    pub size: f32,
    /// The font travels inside the file. Such fonts often hold only the
    /// letters the file used; check new text with
    /// [`RenderService::missing_glyphs`].
    pub embedded: bool,
}

/// A new value for a form field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum FieldValue {
    /// Text fields, and combo boxes that allow typing.
    Text(String),
    /// Check boxes, and radio buttons (only `true`: a radio button is
    /// cleared by choosing another in its group).
    Checked(bool),
    /// Combo and list boxes: the option at this index.
    Choice(usize),
}

/// What kind of form field a widget belongs to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FieldKind {
    Text { multiline: bool, password: bool },
    CheckBox,
    Radio,
    ComboBox { editable: bool },
    ListBox { multi: bool },
    PushButton,
    Signature,
    Unknown,
}

/// One form field widget on a page.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FormField {
    /// The widget's annotation index on its page; pass it to
    /// [`EditOp::SetField`].
    pub index: usize,
    pub name: String,
    pub kind: FieldKind,
    /// In shown page space.
    pub rect: PageRect,
    /// Text value, or the chosen option's label.
    pub value: String,
    /// Check boxes and radio buttons.
    pub checked: bool,
    /// Combo and list boxes.
    pub options: Vec<String>,
    pub selected: Vec<usize>,
    pub read_only: bool,
    pub required: bool,
}

impl FormField {
    /// True for fields a person fills in (not buttons or signatures).
    pub fn is_fillable(&self) -> bool {
        !self.read_only && !matches!(self.kind, FieldKind::PushButton | FieldKind::Signature | FieldKind::Unknown)
    }
}

/// How to write a document out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SaveMode {
    /// Appends the changes to the original file, leaving its bytes untouched.
    /// Fast, and keeps existing signatures valid.
    Incremental,
    /// Rewrites the whole file.
    Full,
}

/// Where a document stands after an edit, undo, redo or save.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct EditState {
    pub can_undo: bool,
    pub can_redo: bool,
    /// True when there are changes since the document was opened or saved.
    pub dirty: bool,
    /// Number of changes applied since the document was opened.
    pub changes: usize,
    /// True when a change removed covered content. Saving then always
    /// rewrites the whole file, even when an incremental save was asked
    /// for, so the removed content isn't kept in the old bytes. That also
    /// breaks any digital signature.
    pub removes_content: bool,
}

/// The in-process render thread. PDFium's bindings are a process-wide
/// singleton in `pdfium-render`, so the thread is started once and lives
/// until the process exits; every in-process [`RenderService`] shares it.
static WORKER: OnceLock<std::result::Result<Sender<worker::Msg>, String>> = OnceLock::new();

/// The isolated render process, shared the same way.
static PROXY: OnceLock<std::result::Result<Arc<host::Proxy>, String>> = OnceLock::new();

static NEXT_HANDLE: AtomicU64 = AtomicU64::new(1);

#[derive(Clone)]
enum Backend {
    InProcess(Sender<worker::Msg>),
    Isolated(Arc<host::Proxy>),
}

/// Handle to the render worker. Each handle has its own tile results channel
/// and generation counter, so independent views do not steal each other's
/// tiles. Clones share both.
#[derive(Clone)]
pub struct RenderService {
    backend: Backend,
    handle: u64,
    results_tx: Sender<TileResult>,
    results: Receiver<TileResult>,
    generation: Arc<AtomicU64>,
}

impl RenderService {
    /// Connects to the in-process render thread, starting it on first use.
    /// `library` is the PDFium shared library to load; `None` searches the
    /// usual places (see [`find_pdfium_library`]). The library choice of the
    /// first call wins for the life of the process.
    pub fn start(library: Option<PathBuf>) -> Result<Self> {
        let tx = WORKER
            .get_or_init(|| {
                let (tx, rx) = unbounded::<worker::Msg>();
                let (ready_tx, ready_rx) = bounded::<Result<()>>(1);
                std::thread::Builder::new()
                    .name("pdfium-render".into())
                    .spawn(move || worker::run(library, rx, ready_tx, worker::Hooks::default()))
                    .map_err(|e| e.to_string())?;
                match ready_rx.recv() {
                    Ok(Ok(())) => Ok(tx),
                    Ok(Err(e)) => Err(e.to_string()),
                    Err(_) => Err("render thread exited during start-up".into()),
                }
            })
            .clone()
            .map_err(RenderError::Library)?;
        Ok(Self::with_backend(Backend::InProcess(tx)))
    }

    /// Connects to the isolated render process, starting it on first use.
    /// `host` says which executable to run (normally this program itself,
    /// which must call [`run_host_if_requested`] first thing in `main`).
    pub fn start_isolated(library: Option<PathBuf>, host: HostExe) -> Result<Self> {
        let proxy = PROXY
            .get_or_init(|| host::Proxy::start(library, host).map_err(|e| e.to_string()))
            .clone()
            .map_err(RenderError::Library)?;
        Ok(Self::with_backend(Backend::Isolated(proxy)))
    }

    fn with_backend(backend: Backend) -> Self {
        let (results_tx, results) = unbounded();
        Self {
            backend,
            handle: NEXT_HANDLE.fetch_add(1, Ordering::Relaxed),
            results_tx,
            results,
            generation: Arc::new(AtomicU64::new(0)),
        }
    }

    /// True when the worker runs in a separate process.
    pub fn is_isolated(&self) -> bool {
        matches!(self.backend, Backend::Isolated(_))
    }

    /// How many times the isolated renderer has been restarted after a crash.
    pub fn restart_count(&self) -> u64 {
        match &self.backend {
            Backend::InProcess(_) => 0,
            Backend::Isolated(p) => p.restart_count(),
        }
    }

    fn call(&self, call: Call) -> Result<Reply> {
        match self.call_raw(call)? {
            Reply::Err(e) => Err(e),
            r => Ok(r),
        }
    }

    fn call_raw(&self, call: Call) -> Result<Reply> {
        self.backend.call_raw(call)
    }

    /// A handle that renders whole pages from another thread, such as a
    /// background job that reads every page. Its calls wait their turn with
    /// the service's own.
    pub fn page_renderer(&self) -> PageRenderer {
        PageRenderer { backend: self.backend.clone() }
    }

    pub fn open_file(&self, path: impl Into<PathBuf>, password: Option<String>) -> Result<DocInfo> {
        let source = Source::File(path.into());
        match self.call(Call::Open { source, password, id: None })? {
            Reply::Opened(info) => Ok(info),
            other => Err(unexpected(other)),
        }
    }

    pub fn open_bytes(&self, bytes: Vec<u8>, password: Option<String>) -> Result<DocInfo> {
        let source = Source::Bytes(bytes);
        match self.call(Call::Open { source, password, id: None })? {
            Reply::Opened(info) => Ok(info),
            other => Err(unexpected(other)),
        }
    }

    pub fn close(&self, doc: DocId) {
        match &self.backend {
            Backend::InProcess(tx) => {
                let _ = tx.send(worker::Msg::Close { doc });
            }
            Backend::Isolated(p) => p.close(doc),
        }
    }

    pub fn page_text(&self, doc: DocId, page: usize) -> Result<String> {
        match self.call(Call::PageText { doc, page })? {
            Reply::Text(t) => Ok(t),
            other => Err(unexpected(other)),
        }
    }

    pub fn search(&self, doc: DocId, query: &str, match_case: bool) -> Result<Vec<SearchHit>> {
        let query = query.to_owned();
        match self.call(Call::Search { doc, query, match_case })? {
            Reply::Hits(h) => Ok(h),
            other => Err(unexpected(other)),
        }
    }

    /// Every character of a page with its box, for text selection.
    pub fn page_chars(&self, doc: DocId, page: usize) -> Result<Vec<TextChar>> {
        match self.call(Call::PageChars { doc, page })? {
            Reply::Chars(c) => Ok(c),
            other => Err(unexpected(other)),
        }
    }

    /// The links on a page.
    pub fn page_links(&self, doc: DocId, page: usize) -> Result<Vec<Link>> {
        match self.call(Call::PageLinks { doc, page })? {
            Reply::Links(l) => Ok(l),
            other => Err(unexpected(other)),
        }
    }

    /// Comments on a page (notes and markup with text), in shown page space.
    pub fn page_comments(&self, doc: DocId, page: usize) -> Result<Vec<Comment>> {
        match self.call(Call::PageComments { doc, page })? {
            Reply::Comments(c) => Ok(c),
            other => Err(unexpected(other)),
        }
    }

    /// Form field widgets on a page, in annotation order.
    pub fn page_fields(&self, doc: DocId, page: usize) -> Result<Vec<FormField>> {
        match self.call(Call::PageFields { doc, page })? {
            Reply::Fields(f) => Ok(f),
            other => Err(unexpected(other)),
        }
    }

    /// Text objects drawn directly on a page (not inside form objects), in
    /// page order.
    pub fn page_text_runs(&self, doc: DocId, page: usize) -> Result<Vec<TextRun>> {
        match self.call(Call::PageTextRuns { doc, page })? {
            Reply::TextRuns(r) => Ok(r),
            other => Err(unexpected(other)),
        }
    }

    /// The letters of `text` that the font of text object `index` probably
    /// can't draw. Embedded fonts often hold only the letters the file
    /// used, so a replacement can show blanks or boxes. Empty when every
    /// letter is there, or when the font isn't embedded (a reader then
    /// draws it with a font of its own).
    pub fn page_paragraphs(&self, doc: DocId, page: usize) -> Result<Vec<Paragraph>> {
        match self.call(Call::PageParagraphs { doc, page })? {
            Reply::Paragraphs(p) => Ok(p),
            other => Err(unexpected(other)),
        }
    }

    /// Draws `rect` of a page (shown page space) at `scale` pixels per point.
    pub fn render_area(&self, doc: DocId, page: usize, rect: PageRect, scale: f32) -> Result<RgbaImage> {
        match self.call(Call::RenderArea { doc, page, rect, scale })? {
            Reply::Image(i) => Ok(i),
            other => Err(unexpected(other)),
        }
    }

    /// A sample for smart text: `rect` drawn at [`smart::sample_scale`],
    /// with what the page knows about the text under it.
    pub fn smart_sample(&self, doc: DocId, page: usize, rect: PageRect) -> Result<smart::Sample> {
        let info = match self.call(Call::SampleInfo { doc, page, rect })? {
            Reply::Sample(s) => s,
            other => return Err(unexpected(other)),
        };
        let scale = smart::sample_scale(info.native_dpi, rect.w, rect.h);
        let image = self.render_area(doc, page, rect, scale)?;
        Ok(smart::Sample { image, scale, info })
    }

    pub fn missing_glyphs(&self, doc: DocId, page: usize, index: usize, text: &str) -> Result<String> {
        match self.call(Call::MissingGlyphs { doc, page, index, text: text.to_owned() })? {
            Reply::Missing(m) => Ok(m),
            other => Err(unexpected(other)),
        }
    }

    /// Applies a change. The reply describes the document after it (page
    /// count and sizes may differ); every page of `doc` should be redrawn.
    pub fn edit(&self, doc: DocId, op: EditOp) -> Result<(DocInfo, EditState)> {
        self.edit_call(Call::Edit { doc, op })
    }

    /// Takes back the last change.
    pub fn undo(&self, doc: DocId) -> Result<(DocInfo, EditState)> {
        self.edit_call(Call::Undo { doc })
    }

    /// Applies again the last change taken back.
    pub fn redo(&self, doc: DocId) -> Result<(DocInfo, EditState)> {
        self.edit_call(Call::Redo { doc })
    }

    /// Writes the document, with its changes, to `path`. The write goes to a
    /// temporary file first and replaces `path` only when complete.
    /// An incremental save writes the bytes the document was opened from,
    /// unchanged, followed by the changes, so the result is a complete file
    /// wherever it goes. A document with removed covered content is always
    /// written in full (see [`EditState::removes_content`]).
    pub fn save(&self, doc: DocId, path: impl Into<PathBuf>, mode: SaveMode) -> Result<EditState> {
        match self.call(Call::Save { doc, path: path.into(), mode })? {
            Reply::Saved(s) => Ok(s),
            other => Err(unexpected(other)),
        }
    }

    /// The changes in effect, oldest first: what undo would take back, in
    /// order. An index into this list names a change for
    /// [`Self::replace_edit`] and [`Self::remove_edit`].
    pub fn edit_history(&self, doc: DocId) -> Result<Vec<EditOp>> {
        match self.call(Call::History { doc })? {
            Reply::History(h) => Ok(h),
            other => Err(unexpected(other)),
        }
    }

    /// Changes the earlier change at `index` (in [`Self::edit_history`]) to
    /// `op` and rebuilds the document with it, keeping every later change.
    /// If a later change no longer fits, nothing changes and the error says
    /// why. One undo puts the old change back.
    pub fn replace_edit(&self, doc: DocId, index: usize, op: EditOp) -> Result<(DocInfo, EditState)> {
        self.edit_call(Call::ReplaceEdit { doc, index, op })
    }

    /// Takes out the earlier change at `index` and rebuilds the document
    /// without it, keeping every later change; undo brings it back.
    pub fn remove_edit(&self, doc: DocId, index: usize) -> Result<(DocInfo, EditState)> {
        self.edit_call(Call::RemoveEdit { doc, index })
    }

    /// Writes a new PDF at `path` holding `pages` (indices from 0, in this
    /// order) of the document as it is now, edits included. The document
    /// itself is unchanged.
    pub fn save_pages(&self, doc: DocId, pages: Vec<usize>, path: impl Into<PathBuf>) -> Result<()> {
        match self.call(Call::SavePages { doc, pages, path: path.into() })? {
            Reply::Done => Ok(()),
            other => Err(unexpected(other)),
        }
    }

    /// Page indices (from 0) for a range such as `1-3,5` counted from 1,
    /// among `count` pages; empty means all of them.
    pub fn page_range(range: &str, count: usize) -> Result<Vec<usize>> {
        edit::parse_range(range, count)
    }

    fn edit_call(&self, call: Call) -> Result<(DocInfo, EditState)> {
        match self.call(call)? {
            Reply::Edited(info, state) => Ok((info, state)),
            other => Err(unexpected(other)),
        }
    }

    /// Renders a whole page and waits for it. `scale` is pixels per point.
    pub fn render_blocking(&self, doc: DocId, page: usize, scale: f32) -> Result<RgbaImage> {
        self.render_blocking_rotated(doc, page, scale, Rotation::NONE)
    }

    /// Renders a whole page, turned clockwise by `rotation`, and waits for it.
    pub fn render_blocking_rotated(
        &self,
        doc: DocId,
        page: usize,
        scale: f32,
        rotation: Rotation,
    ) -> Result<RgbaImage> {
        let rotation = rotation.quarter_turns();
        match self.call(Call::RenderPage { doc, page, scale, rotation })? {
            Reply::Image(i) => Ok(i),
            other => Err(unexpected(other)),
        }
    }

    /// Round trip to the worker; fails if it is gone.
    pub fn ping(&self) -> Result<()> {
        match self.call(Call::Ping)? {
            Reply::Pong => Ok(()),
            other => Err(unexpected(other)),
        }
    }

    /// Test hook: makes the isolated renderer abort, as a PDFium crash would.
    /// In process it only returns an error.
    #[doc(hidden)]
    pub fn crash_for_test(&self) -> Result<()> {
        self.call(Call::Crash).map(|_| ())
    }

    /// Test hook: the isolated renderer aborts when it next renders a tile of `page`.
    #[doc(hidden)]
    pub fn crash_on_page_for_test(&self, page: usize) -> Result<()> {
        self.call(Call::ArmCrashOnPage(page)).map(|_| ())
    }

    /// Starts a new generation and returns it. Queued tiles from older
    /// generations are dropped by the worker.
    pub fn next_generation(&self) -> u64 {
        let generation = self.generation.fetch_add(1, Ordering::SeqCst) + 1;
        match &self.backend {
            Backend::InProcess(tx) => {
                let _ = tx.send(worker::Msg::Generation { handle: self.handle, generation });
            }
            Backend::Isolated(p) => p.set_generation(self.handle, generation),
        }
        generation
    }

    pub fn current_generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    /// Queues tiles for rendering, highest priority first.
    pub fn request_tiles(&self, keys: Vec<TileKey>, generation: u64) {
        if keys.is_empty() {
            return;
        }
        match &self.backend {
            Backend::InProcess(tx) => {
                let _ = tx.send(worker::Msg::Tiles {
                    handle: self.handle,
                    keys,
                    generation,
                    results: self.results_tx.clone(),
                });
            }
            Backend::Isolated(p) => {
                p.request_tiles(self.handle, keys, generation, self.results_tx.clone())
            }
        }
    }

    /// Finished tiles. Poll with `try_iter()` from the UI loop.
    pub fn results(&self) -> &Receiver<TileResult> {
        &self.results
    }
}

impl Backend {
    fn call_raw(&self, call: Call) -> Result<Reply> {
        match self {
            Backend::InProcess(tx) => {
                let (reply, rx) = bounded(1);
                tx.send(worker::Msg::Call { id: 0, call, reply })
                    .map_err(|_| RenderError::WorkerGone)?;
                rx.recv().map(|(_, r)| r).map_err(|_| RenderError::WorkerGone)
            }
            Backend::Isolated(p) => p.call(call),
        }
    }
}

/// Renders whole pages from any thread; see [`RenderService::page_renderer`].
#[derive(Clone)]
pub struct PageRenderer {
    backend: Backend,
}

impl PageRenderer {
    /// Renders a whole page, as shown, and waits for it. `scale` is pixels
    /// per point.
    pub fn render(&self, doc: DocId, page: usize, scale: f32) -> Result<RgbaImage> {
        match self.backend.call_raw(Call::RenderPage { doc, page, scale, rotation: 0 })? {
            Reply::Image(i) => Ok(i),
            Reply::Err(e) => Err(e),
            other => Err(unexpected(other)),
        }
    }
}

fn unexpected(reply: Reply) -> RenderError {
    match reply {
        Reply::Err(e) => e,
        other => RenderError::Pdfium(format!("unexpected reply {other:?}")),
    }
}
