//! Drawings, shapes and rubber stamps added to a page: freehand pen and
//! highlighter strokes, lines and arrows, rectangles and ovals, and stamps
//! such as APPROVED or a check mark. Everything is drawn into the page's
//! own content as paths and text (a stamp's words stay searchable), so it
//! looks the same in every PDF reader.
//!
//! Points and boxes are in points on the page as shown, from its top-left
//! corner, like the rest of [`crate::EditOp`].

use crate::edit::Geom;
use crate::{PageRect, RenderError, Result};
use pdfium_render::prelude::*;
use serde::{Deserialize, Serialize};
use std::os::raw::c_int;

/// The most shapes one change may add.
pub const MAX_SHAPES: usize = 10_000;
/// The most points the freehand strokes of one change may have.
pub const MAX_POINTS: usize = 200_000;
/// The thickest line, in points.
pub const MAX_WIDTH: f32 = 72.0;

const FILL_NONE: c_int = 0;
const FILL_WINDING: c_int = 2;
const CAP_BUTT: c_int = 0;
const CAP_ROUND: c_int = 1;
const CAP_SQUARE: c_int = 2;
const JOIN_ROUND: c_int = 1;
const JOIN_MITER: c_int = 0;
/// How far a Bézier's handles reach to draw a quarter circle.
const KAPPA: f32 = 0.552_284_8;

fn err(msg: impl Into<String>) -> RenderError {
    RenderError::Pdfium(msg.into())
}

/// What a shape is.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum ShapeKind {
    /// A freehand stroke through these points, drawn as a smooth curve.
    Pen(Vec<(f32, f32)>),
    /// A straight line, with an arrowhead at either end or both.
    Line { from: (f32, f32), to: (f32, f32), start_arrow: bool, end_arrow: bool },
    /// A rectangle.
    Rect(PageRect),
    /// An oval filling the box.
    Ellipse(PageRect),
}

/// A shape and how it is drawn.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Shape {
    pub kind: ShapeKind,
    /// The line's colour.
    pub color: [u8; 3],
    /// The inside's colour, for rectangles and ovals; none leaves it clear.
    pub fill: Option<[u8; 3]>,
    /// The line's width in points.
    pub width: f32,
    /// From 0.05 (faint) to 1 (solid).
    pub opacity: f32,
    pub dashed: bool,
    /// Drawn like a highlighter pen: square ends, and multiplied with the
    /// page so text under it stays dark.
    pub highlighter: bool,
}

impl Shape {
    /// A shape with a solid line of `color`, `width` points wide.
    pub fn new(kind: ShapeKind, color: [u8; 3], width: f32) -> Self {
        Shape { kind, color, fill: None, width, opacity: 1.0, dashed: false, highlighter: false }
    }

    /// The box that holds the shape on the page as shown, its line included.
    pub fn bounds(&self) -> PageRect {
        let pts: Vec<(f32, f32)> = match &self.kind {
            ShapeKind::Pen(p) => p.clone(),
            ShapeKind::Line { from, to, .. } => vec![*from, *to],
            ShapeKind::Rect(r) | ShapeKind::Ellipse(r) => vec![(r.x, r.y), (r.x + r.w, r.y + r.h)],
        };
        let (x0, y0) = pts.iter().fold((f32::MAX, f32::MAX), |a, p| (a.0.min(p.0), a.1.min(p.1)));
        let (x1, y1) = pts.iter().fold((f32::MIN, f32::MIN), |a, p| (a.0.max(p.0), a.1.max(p.1)));
        let pad = self.width / 2.0 + if matches!(self.kind, ShapeKind::Line { start_arrow: true, .. } | ShapeKind::Line { end_arrow: true, .. }) { arrow_size(self.width).1 } else { 0.0 };
        if pts.is_empty() {
            return PageRect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
        }
        PageRect { x: x0 - pad, y: y0 - pad, w: x1 - x0 + 2.0 * pad, h: y1 - y0 + 2.0 * pad }
    }

    /// Whether page point (x, y) is on the shape, within `slack` points.
    pub fn hit(&self, (x, y): (f32, f32), slack: f32) -> bool {
        let reach = self.width / 2.0 + slack;
        let near_seg = |a: (f32, f32), b: (f32, f32)| seg_dist((x, y), a, b) <= reach;
        match &self.kind {
            ShapeKind::Pen(p) if p.len() == 1 => near_seg(p[0], p[0]),
            ShapeKind::Pen(p) => p.windows(2).any(|s| near_seg(s[0], s[1])),
            ShapeKind::Line { from, to, .. } => near_seg(*from, *to),
            ShapeKind::Rect(r) => {
                let inside = x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h;
                let c = [(r.x, r.y), (r.x + r.w, r.y), (r.x + r.w, r.y + r.h), (r.x, r.y + r.h)];
                (self.fill.is_some() && inside) || (0..4).any(|i| near_seg(c[i], c[(i + 1) % 4]))
            }
            ShapeKind::Ellipse(r) => {
                let (rx, ry) = (r.w / 2.0, r.h / 2.0);
                let (dx, dy) = (x - r.x - rx, y - r.y - ry);
                if rx <= 0.0 || ry <= 0.0 {
                    return false;
                }
                let k = ((dx / rx).powi(2) + (dy / ry).powi(2)).sqrt();
                (self.fill.is_some() && k <= 1.0) || (k - 1.0).abs() * rx.min(ry) <= reach
            }
        }
    }

    fn check(&self) -> Result<()> {
        if !(self.width.is_finite() && self.width > 0.0 && self.width <= MAX_WIDTH) {
            return Err(err(format!("a line must be more than nothing and at most {MAX_WIDTH} points wide")));
        }
        if !(self.opacity.is_finite() && (0.05..=1.0).contains(&self.opacity)) {
            return Err(err("opacity must be between 0.05 and 1"));
        }
        let ok = |(x, y): (f32, f32)| x.is_finite() && y.is_finite() && x.abs() < 100_000.0 && y.abs() < 100_000.0;
        let ok_rect = |r: &PageRect| ok((r.x, r.y)) && ok((r.w, r.h)) && r.w >= 0.0 && r.h >= 0.0;
        let fine = match &self.kind {
            ShapeKind::Pen(p) => !p.is_empty() && p.iter().all(|&q| ok(q)),
            ShapeKind::Line { from, to, .. } => ok(*from) && ok(*to),
            ShapeKind::Rect(r) | ShapeKind::Ellipse(r) => ok_rect(r),
        };
        if fine { Ok(()) } else { Err(err("a shape has a point that isn't on the page")) }
    }
}

fn seg_dist(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
    ((p.0 - a.0 - t * dx).powi(2) + (p.1 - a.1 - t * dy).powi(2)).sqrt()
}

/// An arrowhead's length and half its width for a line `width` wide.
pub fn arrow_size(width: f32) -> (f32, f32) {
    let len = 6.0 + width * 3.0;
    (len, len * 0.45)
}

/// The three corners of the arrowhead at `tip` on the line from `from`.
pub fn arrow_head(from: (f32, f32), tip: (f32, f32), width: f32) -> [(f32, f32); 3] {
    let (len, half) = arrow_size(width);
    let (dx, dy) = (tip.0 - from.0, tip.1 - from.1);
    let d = (dx * dx + dy * dy).sqrt().max(0.001);
    let (ux, uy) = (dx / d, dy / d);
    let len = len.min(d);
    let base = (tip.0 - ux * len, tip.1 - uy * len);
    [tip, (base.0 - uy * half, base.1 + ux * half), (base.0 + uy * half, base.1 - ux * half)]
}

/// Where a line with an arrowhead at `tip` stops, so a thick line doesn't
/// poke through the arrow's point.
fn short_of(from: (f32, f32), tip: (f32, f32), width: f32) -> (f32, f32) {
    let (len, _) = arrow_size(width);
    let (dx, dy) = (tip.0 - from.0, tip.1 - from.1);
    let d = (dx * dx + dy * dy).sqrt().max(0.001);
    let back = (len * 0.6).min(d / 2.0);
    (tip.0 - dx / d * back, tip.1 - dy / d * back)
}

/// Where a line's stroke starts and ends: short of each arrowhead.
pub fn line_ends(from: (f32, f32), to: (f32, f32), start_arrow: bool, end_arrow: bool, width: f32) -> ((f32, f32), (f32, f32)) {
    let a = if start_arrow { short_of(to, from, width) } else { from };
    let z = if end_arrow { short_of(from, to, width) } else { to };
    (a, z)
}

/// One Bézier piece: its two control points and where it ends.
pub type Curve = [(f32, f32); 3];

/// The four Bézier quarters of the oval in `r`, as (start, [c1, c2, end])
/// on the page as shown.
pub fn ellipse_curves(r: PageRect) -> ((f32, f32), [Curve; 4]) {
    let (cx, cy, rx, ry) = (r.x + r.w / 2.0, r.y + r.h / 2.0, r.w / 2.0, r.h / 2.0);
    let (kx, ky) = (rx * KAPPA, ry * KAPPA);
    let start = (cx + rx, cy);
    let q = [
        [(cx + rx, cy + ky), (cx + kx, cy + ry), (cx, cy + ry)],
        [(cx - kx, cy + ry), (cx - rx, cy + ky), (cx - rx, cy)],
        [(cx - rx, cy - ky), (cx - kx, cy - ry), (cx, cy - ry)],
        [(cx + kx, cy - ry), (cx + rx, cy - ky), (cx + rx, cy)],
    ];
    (start, q)
}

/// Builds one path object, point by point, on the page as shown.
struct PathBuild<'a> {
    b: &'a dyn PdfiumLibraryBindings,
    geom: &'a Geom,
    obj: FPDF_PAGEOBJECT,
}

impl<'a> PathBuild<'a> {
    fn new(b: &'a dyn PdfiumLibraryBindings, geom: &'a Geom) -> Self {
        PathBuild { b, geom, obj: std::ptr::null_mut() }
    }

    fn move_to(&mut self, p: (f32, f32)) {
        let (x, y) = self.geom.to_pdf(p.0, p.1);
        unsafe {
            if self.obj.is_null() {
                self.obj = self.b.FPDFPageObj_CreateNewPath(x, y);
            } else {
                self.b.FPDFPath_MoveTo(self.obj, x, y);
            }
        }
    }

    fn line_to(&mut self, p: (f32, f32)) {
        let (x, y) = self.geom.to_pdf(p.0, p.1);
        unsafe { self.b.FPDFPath_LineTo(self.obj, x, y) };
    }

    fn curve_to(&mut self, c1: (f32, f32), c2: (f32, f32), p: (f32, f32)) {
        let (a, b2, c) = (self.geom.to_pdf(c1.0, c1.1), self.geom.to_pdf(c2.0, c2.1), self.geom.to_pdf(p.0, p.1));
        unsafe { self.b.FPDFPath_BezierTo(self.obj, a.0, a.1, b2.0, b2.1, c.0, c.1) };
    }

    fn close(&mut self) {
        unsafe { self.b.FPDFPath_Close(self.obj) };
    }

    /// A smooth curve through every point (Catmull-Rom as Béziers).
    fn smooth(&mut self, pts: &[(f32, f32)]) {
        self.move_to(pts[0]);
        if pts.len() == 1 {
            // A dot: a tiny line, which round ends make into a dot.
            self.line_to((pts[0].0 + 0.01, pts[0].1));
            return;
        }
        for i in 0..pts.len() - 1 {
            let p0 = pts[i.saturating_sub(1)];
            let (p1, p2) = (pts[i], pts[i + 1]);
            let p3 = pts[(i + 2).min(pts.len() - 1)];
            let c1 = (p1.0 + (p2.0 - p0.0) / 6.0, p1.1 + (p2.1 - p0.1) / 6.0);
            let c2 = (p2.0 - (p3.0 - p1.0) / 6.0, p2.1 - (p3.1 - p1.1) / 6.0);
            self.curve_to(c1, c2, p2);
        }
    }

    fn rect(&mut self, r: PageRect) {
        self.move_to((r.x, r.y));
        self.line_to((r.x + r.w, r.y));
        self.line_to((r.x + r.w, r.y + r.h));
        self.line_to((r.x, r.y + r.h));
        self.close();
    }

    fn rounded(&mut self, r: PageRect, radius: f32) {
        let k = radius.min(r.w / 2.0).min(r.h / 2.0);
        if k <= 0.0 {
            return self.rect(r);
        }
        let (x0, y0, x1, y1) = (r.x, r.y, r.x + r.w, r.y + r.h);
        let c = k * (1.0 - KAPPA);
        self.move_to((x0 + k, y0));
        self.line_to((x1 - k, y0));
        self.curve_to((x1 - c, y0), (x1, y0 + c), (x1, y0 + k));
        self.line_to((x1, y1 - k));
        self.curve_to((x1, y1 - c), (x1 - c, y1), (x1 - k, y1));
        self.line_to((x0 + k, y1));
        self.curve_to((x0 + c, y1), (x0, y1 - c), (x0, y1 - k));
        self.line_to((x0, y0 + k));
        self.curve_to((x0, y0 + c), (x0 + c, y0), (x0 + k, y0));
        self.close();
    }

    fn ellipse(&mut self, r: PageRect) {
        let (start, quarters) = ellipse_curves(r);
        self.move_to(start);
        for [c1, c2, p] in quarters {
            self.curve_to(c1, c2, p);
        }
        self.close();
    }

    fn polygon(&mut self, pts: &[(f32, f32)]) {
        self.move_to(pts[0]);
        for &p in &pts[1..] {
            self.line_to(p);
        }
        self.close();
    }

    /// The finished path, or an error when nothing was drawn.
    fn take(self) -> Result<FPDF_PAGEOBJECT> {
        if self.obj.is_null() { Err(err("could not draw the shape")) } else { Ok(self.obj) }
    }
}

/// How a path object is painted.
struct Paint {
    stroke: Option<([u8; 3], f32)>,
    fill: Option<[u8; 3]>,
    alpha: u32,
    cap: c_int,
    join: c_int,
    dash: Option<[f32; 2]>,
    multiply: bool,
}

fn finish(b: &dyn PdfiumLibraryBindings, p: FPDF_PAGE, obj: FPDF_PAGEOBJECT, paint: &Paint) {
    unsafe {
        if let Some((c, w)) = paint.stroke {
            b.FPDFPageObj_SetStrokeColor(obj, c[0] as _, c[1] as _, c[2] as _, paint.alpha);
            b.FPDFPageObj_SetStrokeWidth(obj, w);
            b.FPDFPageObj_SetLineCap(obj, paint.cap);
            b.FPDFPageObj_SetLineJoin(obj, paint.join);
            if let Some(d) = paint.dash {
                b.FPDFPageObj_SetDashArray(obj, d.as_ptr(), 2, 0.0);
            }
        }
        if let Some(c) = paint.fill {
            b.FPDFPageObj_SetFillColor(obj, c[0] as _, c[1] as _, c[2] as _, paint.alpha);
        }
        if paint.multiply {
            b.FPDFPageObj_SetBlendMode(obj, "Multiply");
        }
        let fill = if paint.fill.is_some() { FILL_WINDING } else { FILL_NONE };
        b.FPDFPath_SetDrawMode(obj, fill, paint.stroke.is_some() as FPDF_BOOL);
        b.FPDFPage_InsertObject(p, obj);
    }
}

fn generate(b: &dyn PdfiumLibraryBindings, p: FPDF_PAGE) -> Result<()> {
    if unsafe { b.FPDFPage_GenerateContent(p) } == 0 {
        return Err(err("could not write the page"));
    }
    Ok(())
}

/// Adds `shapes` to page `p`, in order (later ones on top).
pub(crate) fn add_shapes(b: &dyn PdfiumLibraryBindings, p: FPDF_PAGE, shapes: &[Shape]) -> Result<()> {
    if shapes.is_empty() {
        return Err(err("there is nothing drawn to add"));
    }
    if shapes.len() > MAX_SHAPES {
        return Err(err("too many shapes at once"));
    }
    let points: usize = shapes.iter().map(|s| if let ShapeKind::Pen(p) = &s.kind { p.len() } else { 2 }).sum();
    if points > MAX_POINTS {
        return Err(err("the drawing has too many points"));
    }
    for s in shapes {
        s.check()?;
    }
    let geom = Geom::of(b, p);
    for s in shapes {
        let alpha = (s.opacity * 255.0).round().clamp(13.0, 255.0) as u32;
        let dash = s.dashed.then(|| [(s.width * 3.0).max(4.0), (s.width * 2.0).max(3.0)]);
        let mut path = PathBuild::new(b, &geom);
        let mut paint = Paint {
            stroke: Some((s.color, s.width)),
            fill: None,
            alpha,
            cap: if s.highlighter { CAP_SQUARE } else if s.dashed { CAP_BUTT } else { CAP_ROUND },
            join: JOIN_ROUND,
            dash,
            multiply: s.highlighter,
        };
        let mut heads: Vec<[(f32, f32); 3]> = Vec::new();
        match &s.kind {
            ShapeKind::Pen(pts) => path.smooth(pts),
            ShapeKind::Line { from, to, start_arrow, end_arrow } => {
                let (a, z) = line_ends(*from, *to, *start_arrow, *end_arrow, s.width);
                if *end_arrow {
                    heads.push(arrow_head(*from, *to, s.width));
                }
                if *start_arrow {
                    heads.push(arrow_head(*to, *from, s.width));
                }
                path.move_to(a);
                path.line_to(z);
            }
            ShapeKind::Rect(r) => {
                path.rect(*r);
                paint.fill = s.fill;
                paint.join = JOIN_MITER;
            }
            ShapeKind::Ellipse(r) => {
                path.ellipse(*r);
                paint.fill = s.fill;
            }
        }
        finish(b, p, path.take()?, &paint);
        for h in heads {
            let mut head = PathBuild::new(b, &geom);
            head.polygon(&h);
            let solid = Paint {
                stroke: Some((s.color, (s.width * 0.5).min(2.0))),
                fill: Some(s.color),
                alpha,
                cap: CAP_ROUND,
                join: JOIN_MITER,
                dash: None,
                multiply: s.highlighter,
            };
            finish(b, p, head.take()?, &solid);
        }
    }
    generate(b, p)
}

/// What a rubber stamp shows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum StampFace {
    /// Words in capitals in a frame, such as APPROVED, with an optional
    /// smaller second line, such as a name and date.
    Words { text: String, detail: String },
    /// A check mark.
    Check,
    /// A cross.
    Cross,
    /// A filled dot.
    Dot,
}

/// A rubber stamp: a face in a colour.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RubberStamp {
    pub face: StampFace,
    pub color: [u8; 3],
}

pub const STAMP_GREEN: [u8; 3] = [30, 130, 60];
pub const STAMP_RED: [u8; 3] = [200, 30, 40];
pub const STAMP_BLUE: [u8; 3] = [30, 70, 170];
pub const STAMP_GREY: [u8; 3] = [90, 90, 90];

/// The ready-made stamps and their usual colours.
pub const STAMP_PRESETS: &[(&str, [u8; 3])] = &[
    ("APPROVED", STAMP_GREEN),
    ("NOT APPROVED", STAMP_RED),
    ("DRAFT", STAMP_BLUE),
    ("FINAL", STAMP_GREEN),
    ("CONFIDENTIAL", STAMP_RED),
    ("FOR REVIEW", STAMP_BLUE),
    ("RECEIVED", STAMP_BLUE),
    ("PAID", STAMP_GREEN),
    ("COMPLETED", STAMP_GREEN),
    ("REJECTED", STAMP_RED),
    ("VOID", STAMP_RED),
    ("COPY", STAMP_GREY),
];

/// Share of the height the main words' capitals take, alone and with a
/// second line.
const CAPS_ALONE: f32 = 0.42;
const CAPS_WITH_DETAIL: f32 = 0.34;
/// Size of the second line, as a share of the height.
const DETAIL_SIZE: f32 = 0.17;
/// Capital height of Helvetica Bold, in ems.
const CAP_HEIGHT: f32 = 0.718;
/// Room left and right of the words, as a share of the height.
const SIDE_PAD: f32 = 0.32;

/// The letters a stamp's words can use in the built-in fonts: the Western
/// European set every PDF reader has. Words with other letters are set in an
/// installed font that has them.
pub fn stamp_letter_ok(c: char) -> bool {
    matches!(c as u32, 0x20..=0x7e | 0xa0..=0xff) || "€‚ƒ„…†‡ˆ‰Š‹ŒŽ‘’“”•–—˜™š›œžŸ".contains(c)
}

/// The width of `text` in Helvetica Bold, in ems (close enough for layout;
/// the stamp itself measures its words with the real font).
pub fn helvetica_bold_width(text: &str) -> f32 {
    text.chars()
        .map(|c| match c {
            ' ' => 0.278,
            'I' => 0.278,
            'J' | 'L' | 'F' | 'T' | 'Z' => 0.611,
            'E' | 'P' | 'S' | 'V' | 'X' | 'Y' => 0.667,
            'G' | 'O' | 'Q' => 0.778,
            'M' => 0.833,
            'W' => 0.944,
            'A'..='Z' => 0.722,
            'i' | 'j' | 'l' => 0.278,
            'f' | 't' => 0.333,
            'r' => 0.389,
            'm' => 0.889,
            'w' => 0.778,
            'a'..='z' => 0.58,
            '0'..='9' => 0.556,
            '.' | ',' | ':' | ';' => 0.278,
            '-' | '(' | ')' | '/' => 0.333,
            '·' => 0.278,
            // Chinese, Japanese and Korean letters are about square.
            c if c >= '\u{2E80}' => 1.0,
            _ => 0.6,
        })
        .sum()
}

/// The width of a stamp's words in ems: Helvetica Bold's for the letters it
/// has, else measured in the installed font they will be set in (once the
/// fonts have been looked through; remembered, as stamps are laid out on
/// every frame).
pub fn words_width(text: &str) -> f32 {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    if text.chars().all(stamp_letter_ok) || crate::writing::installed_fonts_ready().is_none() {
        return helvetica_bold_width(text);
    }
    static SEEN: OnceLock<Mutex<HashMap<String, f32>>> = OnceLock::new();
    let seen = SEEN.get_or_init(Default::default);
    if let Some(&w) = seen.lock().expect("stamp widths").get(text) {
        return w;
    }
    let w = crate::writing::font_for(text, true)
        .and_then(|f| crate::writing::typeset(&f.source(), text, 1.0).ok())
        .map_or_else(|| helvetica_bold_width(text), |t| t.width());
    let mut seen = seen.lock().expect("stamp widths");
    if seen.len() > 200 {
        seen.clear();
    }
    seen.insert(text.to_owned(), w);
    w
}

/// How much smaller to set words in other scripts, whose letters stand
/// taller over the baseline than Helvetica's capitals (marks above the line
/// in Indian scripts, square Chinese letters).
fn script_scale(text: &str) -> f32 {
    if text.chars().all(stamp_letter_ok) { 1.0 } else { 0.8 }
}

impl RubberStamp {
    /// A ready-made or own words stamp, in `color`.
    pub fn words(text: &str, detail: &str, color: [u8; 3]) -> Self {
        RubberStamp { face: StampFace::Words { text: text.trim().to_uppercase(), detail: detail.trim().to_owned() }, color }
    }

    /// Width over height of the box the stamp is drawn in.
    pub fn aspect(&self) -> f32 {
        match &self.face {
            StampFace::Words { text, detail } => {
                let caps = if detail.is_empty() { CAPS_ALONE } else { CAPS_WITH_DETAIL };
                let main = words_width(text) * script_scale(text) * caps / CAP_HEIGHT;
                let second = words_width(detail) * script_scale(detail) * DETAIL_SIZE * 0.93;
                (main.max(second) + 2.0 * SIDE_PAD).clamp(1.0, 40.0)
            }
            StampFace::Check | StampFace::Cross | StampFace::Dot => 1.0,
        }
    }

    /// A short name for lists and the history.
    pub fn label(&self) -> String {
        match &self.face {
            StampFace::Words { text, .. } => text.clone(),
            StampFace::Check => "Check mark".into(),
            StampFace::Cross => "Cross".into(),
            StampFace::Dot => "Dot".into(),
        }
    }

    /// The stamp's frame and marks, as lines and filled shapes inside a box
    /// `rect`: (rounded frames as (box, corner radius, line width), lines as
    /// (points, width), filled ovals). For drawing it and for previews.
    pub fn outline(&self, rect: PageRect) -> StampOutline {
        let (w, h) = (rect.w, rect.h);
        let m = w.min(h);
        let sq = PageRect { x: rect.x + (w - m) / 2.0, y: rect.y + (h - m) / 2.0, w: m, h: m };
        let sq_at = |u: f32, v: f32| (sq.x + u * m, sq.y + v * m);
        let mut o = StampOutline::default();
        match &self.face {
            StampFace::Words { .. } => {
                let outer = h * 0.07;
                o.frames.push((inset(rect, outer / 2.0), h * 0.16, outer));
                let gap = h * 0.13;
                o.frames.push((inset(rect, gap), h * 0.1, h * 0.025));
            }
            StampFace::Check => o.lines.push((vec![sq_at(0.12, 0.55), sq_at(0.4, 0.82), sq_at(0.88, 0.2)], m * 0.14)),
            StampFace::Cross => {
                o.lines.push((vec![sq_at(0.2, 0.2), sq_at(0.8, 0.8)], m * 0.13));
                o.lines.push((vec![sq_at(0.8, 0.2), sq_at(0.2, 0.8)], m * 0.13));
            }
            StampFace::Dot => o.dots.push(PageRect { x: sq.x + m * 0.2, y: sq.y + m * 0.2, w: m * 0.6, h: m * 0.6 }),
        }
        o
    }

    /// The words on the stamp in a box `rect`: (text, size in points, bold,
    /// centre of its baseline on the page as shown).
    pub fn text_lines(&self, rect: PageRect) -> Vec<(String, f32, bool, (f32, f32))> {
        let StampFace::Words { text, detail } = &self.face else { return Vec::new() };
        let (h, cx) = (rect.h, rect.x + rect.w / 2.0);
        let room = (rect.w - 2.0 * SIDE_PAD * h * 0.85).max(1.0);
        let fit = |size: f32, width_em: f32| if width_em * size > room { room / width_em.max(0.001) } else { size };
        if detail.is_empty() {
            let size = fit(h * CAPS_ALONE / CAP_HEIGHT * script_scale(text), words_width(text));
            vec![(text.clone(), size, true, (cx, rect.y + h / 2.0 + size * CAP_HEIGHT / 2.0))]
        } else {
            let size = fit(h * CAPS_WITH_DETAIL / CAP_HEIGHT * script_scale(text), words_width(text));
            let small = fit(h * DETAIL_SIZE * script_scale(detail), words_width(detail) * 0.93);
            vec![
                (text.clone(), size, true, (cx, rect.y + h * 0.53)),
                (detail.clone(), small, false, (cx, rect.y + h * 0.77)),
            ]
        }
    }

    /// Why the stamp can't be put on a page, if it can't.
    pub fn problem(&self) -> Option<String> {
        self.check().err().map(|e| e.to_string())
    }

    fn check(&self) -> Result<()> {
        if let StampFace::Words { text, detail } = &self.face {
            if text.trim().is_empty() {
                return Err(err("a stamp needs some words"));
            }
            if text.chars().count() > 60 || detail.chars().count() > 80 {
                return Err(err("a stamp's words are too long"));
            }
            if text.chars().chain(detail.chars()).any(crate::writing::no_fixed_meaning) {
                return Err(err("the stamp's words have private-use characters, which each font draws differently; type them as ordinary letters"));
            }
            // Other letters are set in an installed font that has them;
            // when the fonts have been looked through, say now if none
            // can write the script.
            if let Some(fonts) = crate::writing::installed_fonts_ready() {
                for line in [text, detail] {
                    if line.chars().all(stamp_letter_ok) {
                        continue;
                    }
                    let need = crate::writing::writings_in(line);
                    if !fonts.iter().any(|f| f.writes(need)) {
                        let scripts = crate::writing::writing_names(need).join(", ");
                        return Err(err(format!("no font on this computer can write these words ({scripts})")));
                    }
                }
            }
        }
        Ok(())
    }
}

/// The lines and shapes of a stamp; see [`RubberStamp::outline`].
#[derive(Debug, Default, Clone, PartialEq)]
pub struct StampOutline {
    pub frames: Vec<(PageRect, f32, f32)>,
    pub lines: Vec<(Vec<(f32, f32)>, f32)>,
    pub dots: Vec<PageRect>,
}

fn inset(r: PageRect, by: f32) -> PageRect {
    PageRect { x: r.x + by, y: r.y + by, w: (r.w - 2.0 * by).max(0.0), h: (r.h - 2.0 * by).max(0.0) }
}

/// Adds `stamp` to page `p` in box `rect` (on the page as shown).
pub(crate) fn add_stamp(b: &dyn PdfiumLibraryBindings, doc: FPDF_DOCUMENT, p: FPDF_PAGE, rect: PageRect, stamp: &RubberStamp) -> Result<()> {
    let finite = [rect.x, rect.y, rect.w, rect.h].iter().all(|v| v.is_finite());
    if !finite || rect.w < 2.0 || rect.h < 2.0 || rect.w > 20_000.0 || rect.h > 20_000.0 {
        return Err(err("the stamp's box is too small or too big"));
    }
    stamp.check()?;
    let geom = Geom::of(b, p);
    let c = stamp.color;
    let outline = stamp.outline(rect);
    for (r, radius, width) in &outline.frames {
        let mut path = PathBuild::new(b, &geom);
        path.rounded(*r, *radius);
        let paint = Paint { stroke: Some((c, *width)), fill: None, alpha: 255, cap: CAP_ROUND, join: JOIN_ROUND, dash: None, multiply: false };
        finish(b, p, path.take()?, &paint);
    }
    for (pts, width) in &outline.lines {
        let mut path = PathBuild::new(b, &geom);
        path.move_to(pts[0]);
        for &q in &pts[1..] {
            path.line_to(q);
        }
        let paint = Paint { stroke: Some((c, *width)), fill: None, alpha: 255, cap: CAP_ROUND, join: JOIN_ROUND, dash: None, multiply: false };
        finish(b, p, path.take()?, &paint);
    }
    for r in &outline.dots {
        let mut path = PathBuild::new(b, &geom);
        path.ellipse(*r);
        let paint = Paint { stroke: None, fill: Some(c), alpha: 255, cap: CAP_ROUND, join: JOIN_ROUND, dash: None, multiply: false };
        finish(b, p, path.take()?, &paint);
    }
    for (text, size, bold, (cx, baseline)) in stamp.text_lines(rect) {
        if !text.chars().all(stamp_letter_ok) {
            // Another script: set in an installed font that has its
            // letters, shaped, and made smaller if it would reach past the
            // frame.
            let font = crate::writing::font_for(&text, bold).ok_or_else(|| {
                let scripts = crate::writing::writing_names(crate::writing::writings_in(&text)).join(", ");
                err(format!("no font on this computer can write the stamp's words ({scripts})"))
            })?;
            let t = crate::writing::typeset(&font.source(), &text, size)?;
            let room = rect.w - 2.0 * rect.h * 0.18;
            let width = t.width().max(0.001);
            let k = if width > room { room / width } else { 1.0 };
            crate::writing::place(b, doc, p, &t, c, (cx - width * k / 2.0, baseline - t.ascent * k), k)?;
            continue;
        }
        let name = if bold { "Helvetica-Bold" } else { "Helvetica" };
        let font = unsafe { b.FPDFText_LoadStandardFont(doc, name) };
        if font.is_null() {
            return Err(err(format!("could not load the font {name}")));
        }
        let obj = unsafe { b.FPDFPageObj_CreateTextObj(doc, font, size) };
        if obj.is_null() {
            unsafe { b.FPDFFont_Close(font) };
            return Err(err("could not add the stamp's words"));
        }
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe { b.FPDFText_SetText(obj, wide.as_ptr()) };
        // Measure the words with the real font, then centre them, made
        // smaller if they would reach past the frame.
        let (mut l, mut bt, mut r, mut t) = (0f32, 0f32, 0f32, 0f32);
        let measured = unsafe { b.FPDFPageObj_GetBounds(obj, &mut l, &mut bt, &mut r, &mut t) } != 0;
        let est = helvetica_bold_width(&text) * size * if bold { 1.0 } else { 0.93 };
        let width = if measured && r > l { r - l } else { est };
        let room = rect.w - 2.0 * rect.h * 0.18;
        let k = if width > room { room / width } else { 1.0 };
        let x = cx - width * k / 2.0;
        let (ox, oy) = geom.to_pdf(x, baseline);
        let (rx, ry) = geom.to_pdf(x + k, baseline);
        let (ux, uy) = geom.to_pdf(x, baseline - k);
        let m = FS_MATRIX { a: rx - ox, b: ry - oy, c: ux - ox, d: uy - oy, e: ox, f: oy };
        unsafe {
            b.FPDFPageObj_SetFillColor(obj, c[0] as _, c[1] as _, c[2] as _, 255);
            b.FPDFPageObj_SetMatrix(obj, &m);
            b.FPDFPage_InsertObject(p, obj);
            b.FPDFFont_Close(font);
        }
    }
    generate(b, p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(x: f32, y: f32, w: f32, h: f32) -> PageRect {
        PageRect { x, y, w, h }
    }

    #[test]
    fn shapes_are_hit_on_their_lines_and_filled_insides() {
        let mut rect = Shape::new(ShapeKind::Rect(r(10.0, 10.0, 100.0, 50.0)), [0; 3], 2.0);
        assert!(rect.hit((10.5, 30.0), 1.0), "on the left edge");
        assert!(!rect.hit((60.0, 35.0), 1.0), "inside an empty rectangle");
        rect.fill = Some([255, 0, 0]);
        assert!(rect.hit((60.0, 35.0), 1.0), "inside a filled one");
        let oval = Shape::new(ShapeKind::Ellipse(r(0.0, 0.0, 100.0, 50.0)), [0; 3], 2.0);
        assert!(oval.hit((100.0, 25.0), 0.5) && oval.hit((50.0, 0.0), 0.5));
        assert!(!oval.hit((50.0, 25.0), 1.0) && !oval.hit((2.0, 2.0), 1.0));
        let pen = Shape::new(ShapeKind::Pen(vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)]), [0; 3], 4.0);
        assert!(pen.hit((5.0, 1.5), 0.0) && pen.hit((11.0, 5.0), 0.0) && !pen.hit((3.0, 6.0), 1.0));
    }

    #[test]
    fn an_arrowhead_points_along_its_line() {
        let h = arrow_head((0.0, 0.0), (100.0, 0.0), 2.0);
        assert_eq!(h[0], (100.0, 0.0));
        let (len, half) = arrow_size(2.0);
        assert!((h[1].0 - (100.0 - len)).abs() < 1e-4 && (h[1].1 - half).abs() < 1e-4);
        assert!((h[2].1 + half).abs() < 1e-4);
        let b = Shape::new(ShapeKind::Line { from: (0.0, 0.0), to: (100.0, 0.0), start_arrow: false, end_arrow: true }, [0; 3], 2.0).bounds();
        assert!(b.h >= 2.0 * half, "bounds take in the arrowhead: {b:?}");
    }

    #[test]
    fn a_stamp_box_fits_its_words() {
        let s = RubberStamp::words("approved", "", STAMP_GREEN);
        assert_eq!(s.label(), "APPROVED");
        let a = s.aspect();
        assert!(a > 3.0 && a < 6.0, "APPROVED is about four times wider than high: {a}");
        let long = RubberStamp::words("approved", "Vyshakh · 16 Dec 2026", STAMP_GREEN);
        assert!(long.aspect() > 2.0, "a name and date still fit: {}", long.aspect());
        let lines = long.text_lines(r(0.0, 0.0, 200.0, 50.0));
        assert_eq!(lines.len(), 2);
        assert!(lines[0].2 && !lines[1].2 && lines[0].3.1 < lines[1].3.1, "big bold words above the small line");
        assert_eq!(RubberStamp { face: StampFace::Check, color: STAMP_GREEN }.aspect(), 1.0);
        assert!(stamp_letter_ok('é') && stamp_letter_ok('€') && !stamp_letter_ok('क'));
        assert!(RubberStamp::words("  ", "", STAMP_RED).check().is_err());
    }
}
