//! Editing: a document held as a raw PDFium handle, changed by a log of
//! operations, and saved either in full or as an incremental update.
//!
//! The session keeps the original bytes and the list of operations applied
//! since. Undo rebuilds the document from the original bytes and replays the
//! log without its last entry, so it always lands exactly on an earlier state.
//! After every change the viewer's copy of the document is replaced by a
//! fresh snapshot of the edited one.

use crate::{AreaShape, EditOp, EditState, FieldValue, MarkupKind, PageRect, RenderError, Result, SaveMode, StdFont};
use pdfium_render::prelude::*;
use pe_core::Rotation;
use std::ffi::c_void;
use std::os::raw::{c_int, c_ulong};
use std::path::Path;

const FPDF_INCREMENTAL: u32 = 1;
const FPDF_NO_INCREMENTAL: u32 = 2;
const ANNOT_TEXT: c_int = 1;
const ANNOT_HIGHLIGHT: c_int = 9;
const ANNOT_UNDERLINE: c_int = 10;
const ANNOT_STRIKEOUT: c_int = 12;
const ANNOT_FLAG_PRINT: c_int = 4;
const COLORTYPE_COLOR: u32 = 0;
const ANNOT_WIDGET: c_int = 20;
const PAGEOBJ_TEXT: c_int = 1;
const FIELD_CHECKBOX: c_int = 2;
const FIELD_RADIO: c_int = 3;
const FIELD_COMBO: c_int = 4;
const FIELD_LIST: c_int = 5;
const FIELD_TEXT: c_int = 6;
const FIELD_SIGNATURE: c_int = 7;
const FIELD_FLAG_READONLY: c_int = 1;
const FIELD_FLAG_COMBO_EDIT: c_int = 1 << 18;
const RENDER_ANNOT: c_int = 0x01;
/// Pixels per point for copied areas (288 dpi), before any enlargement.
const COPY_SCALE: f32 = 4.0;
/// Largest side of a copied area's picture, in pixels.
const COPY_MAX_PX: f32 = 4096.0;

/// Collects what PDFium writes during a save.
#[repr(C)]
struct Sink {
    fw: FPDF_FILEWRITE,
    out: Vec<u8>,
}

unsafe extern "C" fn write_block(this: *mut FPDF_FILEWRITE, data: *const c_void, size: c_ulong) -> c_int {
    // SAFETY: `this` is the first field of a live `Sink` (repr(C)), and PDFium
    // passes a buffer of `size` bytes.
    unsafe {
        let sink = &mut *(this as *mut Sink);
        if size > 0 {
            sink.out.extend_from_slice(std::slice::from_raw_parts(data as *const u8, size as usize));
        }
    }
    1
}

pub(crate) struct Session<'a> {
    bindings: &'a dyn PdfiumLibraryBindings,
    /// The bytes the document was opened from. PDFium reads from this buffer
    /// for as long as `raw` is open, so it must not be dropped or changed.
    original: Vec<u8>,
    password: Option<String>,
    raw: FPDF_DOCUMENT,
    /// PDFium's form-filling environment for `raw`, so field changes go
    /// through PDFium's own form code and get fresh appearances.
    form: FPDF_FORMHANDLE,
    /// Must outlive `form`; PDFium keeps a pointer to it.
    form_info: Box<FPDF_FORMFILLINFO>,
    ops: Vec<EditOp>,
    redo: Vec<EditOp>,
    /// Number of operations at the last save, if saved in this session.
    saved_at: usize,
}

// SAFETY: the session is only used on the PDFium worker thread that created it.
unsafe impl Send for Session<'_> {}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        self.close();
    }
}

impl<'a> Session<'a> {
    pub(crate) fn new(bindings: &'a dyn PdfiumLibraryBindings, original: Vec<u8>, password: Option<String>) -> Result<Self> {
        // SAFETY: an all-zero FPDF_FORMFILLINFO is valid: every callback is
        // None and every pointer null, which PDFium checks before use.
        let mut form_info: Box<FPDF_FORMFILLINFO> = Box::new(unsafe { std::mem::zeroed() });
        form_info.version = 2;
        let mut s = Self {
            bindings,
            original,
            password,
            raw: std::ptr::null_mut(),
            form: std::ptr::null_mut(),
            form_info,
            ops: Vec::new(),
            redo: Vec::new(),
            saved_at: 0,
        };
        s.reload()?;
        Ok(s)
    }

    fn close(&mut self) {
        let b = self.bindings;
        if !self.form.is_null() {
            unsafe { b.FPDFDOC_ExitFormFillEnvironment(self.form) };
            self.form = std::ptr::null_mut();
        }
        if !self.raw.is_null() {
            unsafe { b.FPDF_CloseDocument(self.raw) };
            self.raw = std::ptr::null_mut();
        }
    }

    fn reload(&mut self) -> Result<()> {
        let b = self.bindings;
        self.close();
        let raw = unsafe { b.FPDF_LoadMemDocument64(&self.original, self.password.as_deref()) };
        if raw.is_null() {
            return Err(RenderError::Pdfium(format!("could not reopen the document for editing (error {})", unsafe { b.FPDF_GetLastError() })));
        }
        self.raw = raw;
        // A document without a form still gets an environment; field
        // operations then find no widgets.
        self.form = unsafe { b.FPDFDOC_InitFormFillEnvironment(raw, &mut *self.form_info) };
        Ok(())
    }

    pub(crate) fn state(&self) -> EditState {
        EditState {
            can_undo: !self.ops.is_empty(),
            can_redo: !self.redo.is_empty(),
            dirty: self.ops.len() != self.saved_at,
            changes: self.ops.len(),
        }
    }

    pub(crate) fn password(&self) -> Option<&str> {
        self.password.as_deref()
    }

    /// Applies a new operation. It is recorded only if it succeeds.
    pub(crate) fn apply(&mut self, op: EditOp) -> Result<()> {
        self.run(&op)?;
        if self.saved_at > self.ops.len() {
            // The saved state was on the branch of undone changes being dropped.
            self.saved_at = usize::MAX;
        }
        self.ops.push(op);
        self.redo.clear();
        Ok(())
    }

    pub(crate) fn undo(&mut self) -> Result<bool> {
        let Some(op) = self.ops.pop() else { return Ok(false) };
        self.redo.push(op);
        self.replay()?;
        Ok(true)
    }

    pub(crate) fn redo(&mut self) -> Result<bool> {
        let Some(op) = self.redo.pop() else { return Ok(false) };
        if let Err(e) = self.run(&op) {
            self.redo.push(op);
            return Err(e);
        }
        self.ops.push(op);
        Ok(true)
    }

    fn replay(&mut self) -> Result<()> {
        self.reload()?;
        let ops = std::mem::take(&mut self.ops);
        let mut result = Ok(());
        for op in &ops {
            if let Err(e) = self.run(op) {
                result = Err(e);
                break;
            }
        }
        self.ops = ops;
        result
    }

    /// The document as it is now, as a complete file.
    pub(crate) fn snapshot(&self) -> Result<Vec<u8>> {
        self.write(FPDF_NO_INCREMENTAL)
    }

    /// Writes the document to `path` through a temporary file in the same
    /// folder, so a failed save never leaves a half-written file behind.
    pub(crate) fn save(&mut self, path: &Path, mode: SaveMode) -> Result<()> {
        let bytes = match mode {
            SaveMode::Incremental => self.write(FPDF_INCREMENTAL)?,
            SaveMode::Full => self.write(FPDF_NO_INCREMENTAL)?,
        };
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "document.pdf".into());
        let tmp = path.with_file_name(format!(".{name}.pe-saving"));
        let io = |e: std::io::Error| RenderError::Pdfium(format!("could not write {}: {e}", path.display()));
        std::fs::write(&tmp, &bytes).map_err(io)?;
        if let Err(e) = std::fs::rename(&tmp, path) {
            let _ = std::fs::remove_file(&tmp);
            return Err(io(e));
        }
        self.saved_at = self.ops.len();
        Ok(())
    }

    fn write(&self, flags: u32) -> Result<Vec<u8>> {
        let mut sink = Sink { fw: FPDF_FILEWRITE { version: 1, WriteBlock: Some(write_block) }, out: Vec::new() };
        let ok = unsafe { self.bindings.FPDF_SaveAsCopy(self.raw, &mut sink.fw, flags as _) };
        if ok == 0 {
            return Err(RenderError::Pdfium("PDFium could not save the document".into()));
        }
        Ok(sink.out)
    }

    fn page_count(&self) -> usize {
        unsafe { self.bindings.FPDF_GetPageCount(self.raw) }.max(0) as usize
    }

    fn check_page(&self, page: usize) -> Result<()> {
        if page < self.page_count() { Ok(()) } else { Err(RenderError::PageOutOfRange(page)) }
    }

    /// Runs `f` with a loaded page, closing it afterwards.
    fn with_page<T>(&self, page: usize, f: impl FnOnce(FPDF_PAGE) -> Result<T>) -> Result<T> {
        self.check_page(page)?;
        let p = unsafe { self.bindings.FPDF_LoadPage(self.raw, page as c_int) };
        if p.is_null() {
            return Err(RenderError::Pdfium(format!("could not load page {}", page + 1)));
        }
        let r = f(p);
        unsafe { self.bindings.FPDF_ClosePage(p) };
        r
    }

    fn run(&mut self, op: &EditOp) -> Result<()> {
        let b = self.bindings;
        match op {
            EditOp::RotatePage { page, quarter_turns } => self.with_page(*page, |p| {
                let now = unsafe { b.FPDFPage_GetRotation(p) };
                unsafe { b.FPDFPage_SetRotation(p, (now + quarter_turns).rem_euclid(4)) };
                Ok(())
            }),
            EditOp::DeletePage { page } => {
                self.check_page(*page)?;
                if self.page_count() == 1 {
                    return Err(RenderError::Pdfium("a PDF needs at least one page".into()));
                }
                unsafe { b.FPDFPage_Delete(self.raw, *page as c_int) };
                Ok(())
            }
            EditOp::MovePage { from, to } => {
                self.check_page(*from)?;
                self.check_page(*to)?;
                let idx = [*from as c_int];
                let ok = unsafe { b.FPDF_MovePages(self.raw, idx.as_ptr(), 1, *to as c_int) };
                if ok == 0 { Err(RenderError::Pdfium("could not move the page".into())) } else { Ok(()) }
            }
            EditOp::InsertBlankPage { at, width, height } => {
                let at = (*at).min(self.page_count());
                let p = unsafe { b.FPDFPage_New(self.raw, at as c_int, *width as f64, *height as f64) };
                if p.is_null() {
                    return Err(RenderError::Pdfium("could not add a page".into()));
                }
                unsafe { b.FPDF_ClosePage(p) };
                Ok(())
            }
            EditOp::Markup { page, kind, rects, color } => self.with_page(*page, |p| {
                if rects.is_empty() {
                    return Err(RenderError::Pdfium("nothing to mark".into()));
                }
                let geom = Geom::of(b, p);
                let subtype = match kind {
                    MarkupKind::Highlight => ANNOT_HIGHLIGHT,
                    MarkupKind::Underline => ANNOT_UNDERLINE,
                    MarkupKind::StrikeOut => ANNOT_STRIKEOUT,
                };
                let a = unsafe { b.FPDFPage_CreateAnnot(p, subtype as _) };
                if a.is_null() {
                    return Err(RenderError::Pdfium("could not add the annotation".into()));
                }
                let mut bounds = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                for r in rects {
                    // Quad points go top-left, top-right, bottom-left, bottom-right.
                    let (x1, y1) = geom.to_pdf(r.x, r.y);
                    let (x2, y2) = geom.to_pdf(r.x + r.w, r.y);
                    let (x3, y3) = geom.to_pdf(r.x, r.y + r.h);
                    let (x4, y4) = geom.to_pdf(r.x + r.w, r.y + r.h);
                    let q = FS_QUADPOINTSF { x1, y1, x2, y2, x3, y3, x4, y4 };
                    unsafe { b.FPDFAnnot_AppendAttachmentPoints(a, &q) };
                    for (x, y) in [(x1, y1), (x2, y2), (x3, y3), (x4, y4)] {
                        bounds = (bounds.0.min(x), bounds.1.min(y), bounds.2.max(x), bounds.3.max(y));
                    }
                }
                let rect = FS_RECTF { left: bounds.0, bottom: bounds.1, right: bounds.2, top: bounds.3 };
                unsafe {
                    b.FPDFAnnot_SetRect(a, &rect);
                    b.FPDFAnnot_SetColor(a, COLORTYPE_COLOR as _, color[0] as _, color[1] as _, color[2] as _, color[3] as _);
                    b.FPDFAnnot_SetFlags(a, ANNOT_FLAG_PRINT);
                    b.FPDFPage_CloseAnnot(a);
                }
                Ok(())
            }),
            EditOp::Note { page, x, y, text, color } => self.with_page(*page, |p| {
                let geom = Geom::of(b, p);
                let (px, py) = geom.to_pdf(*x, *y);
                let a = unsafe { b.FPDFPage_CreateAnnot(p, ANNOT_TEXT as _) };
                if a.is_null() {
                    return Err(RenderError::Pdfium("could not add the note".into()));
                }
                // The icon hangs down and right from the point clicked.
                let rect = FS_RECTF { left: px, bottom: py - 20.0, right: px + 20.0, top: py };
                let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
                unsafe {
                    b.FPDFAnnot_SetRect(a, &rect);
                    b.FPDFAnnot_SetColor(a, COLORTYPE_COLOR as _, color[0] as _, color[1] as _, color[2] as _, 255);
                    b.FPDFAnnot_SetStringValue(a, "Contents", wide.as_ptr());
                    b.FPDFAnnot_SetFlags(a, ANNOT_FLAG_PRINT);
                    b.FPDFPage_CloseAnnot(a);
                }
                Ok(())
            }),
            EditOp::ReplaceText { page, index, text } => self.with_page(*page, |p| {
                let obj = unsafe { b.FPDFPage_GetObject(p, *index as c_int) };
                if obj.is_null() || unsafe { b.FPDFPageObj_GetType(obj) } as c_int != PAGEOBJ_TEXT {
                    return Err(RenderError::Pdfium("that is not a piece of text on this page".into()));
                }
                // PDFium treats an empty string badly; a space keeps the object.
                let text = if text.is_empty() { " " } else { text.as_str() };
                let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
                let ok = unsafe { b.FPDFText_SetText(obj, wide.as_ptr()) != 0 && b.FPDFPage_GenerateContent(p) != 0 };
                if ok { Ok(()) } else { Err(RenderError::Pdfium("could not change the text".into())) }
            }),
            EditOp::AddText { page, x, y, text, font, size, color } => {
                let doc = self.raw;
                self.with_page(*page, |p| add_text(b, doc, p, (*x, *y), text, *font, *size, *color))
            }
            EditOp::ReplaceParagraph { page, indices, text } => {
                let doc = self.raw;
                self.with_page(*page, |p| replace_paragraph(b, doc, p, indices, text))
            }
            EditOp::CopyArea { page, shape, source, dest, feather } => {
                let doc = self.raw;
                self.with_page(*page, |p| copy_area(b, doc, p, shape, *source, *dest, *feather))
            }
            EditOp::SetField { page, index, value } => {
                let form = self.form;
                if form.is_null() {
                    return Err(RenderError::Pdfium("this document has no form".into()));
                }
                self.with_page(*page, |p| {
                    unsafe { b.FORM_OnAfterLoadPage(p, form) };
                    let r = set_field(b, form, p, *index, value);
                    unsafe { b.FORM_OnBeforeClosePage(p, form) };
                    r
                })
            }
        }
    }
}

fn utf16z(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A matrix that puts text space's origin at shown point `(x, y)` (a
/// baseline start), with x running right and y running up as shown.
fn shown_frame(geom: &Geom, x: f32, y: f32) -> FS_MATRIX {
    let (ox, oy) = geom.to_pdf(x, y);
    let (rx, ry) = geom.to_pdf(x + 1.0, y);
    let (ux, uy) = geom.to_pdf(x, y - 1.0);
    FS_MATRIX { a: rx - ox, b: ry - oy, c: ux - ox, d: uy - oy, e: ox, f: oy }
}

#[allow(clippy::too_many_arguments)]
fn add_text(
    b: &dyn PdfiumLibraryBindings,
    doc: FPDF_DOCUMENT,
    p: FPDF_PAGE,
    (x, y): (f32, f32),
    text: &str,
    font: StdFont,
    size: f32,
    color: [u8; 3],
) -> Result<()> {
    if !(1.0..=500.0).contains(&size) {
        return Err(RenderError::Pdfium("text size must be between 1 and 500 points".into()));
    }
    if text.trim().is_empty() {
        return Err(RenderError::Pdfium("there is no text to add".into()));
    }
    let geom = Geom::of(b, p);
    let f = unsafe { b.FPDFText_LoadStandardFont(doc, font.pdf_name()) };
    if f.is_null() {
        return Err(RenderError::Pdfium(format!("could not load the font {}", font.pdf_name())));
    }
    let mut ascent = size * 0.75;
    unsafe { b.FPDFFont_GetAscent(f, size, &mut ascent) };
    let mut result = Ok(());
    for (k, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let baseline = y + ascent + k as f32 * size * 1.2;
        let obj = unsafe { b.FPDFPageObj_CreateTextObj(doc, f, size) };
        if obj.is_null() {
            result = Err(RenderError::Pdfium("could not add the text".into()));
            break;
        }
        let m = shown_frame(&geom, x, baseline);
        let wide = utf16z(line);
        unsafe {
            b.FPDFText_SetText(obj, wide.as_ptr());
            b.FPDFPageObj_SetFillColor(obj, color[0] as _, color[1] as _, color[2] as _, 255);
            b.FPDFPageObj_SetMatrix(obj, &m);
            b.FPDFPage_InsertObject(p, obj);
        }
    }
    unsafe { b.FPDFFont_Close(f) };
    result?;
    if unsafe { b.FPDFPage_GenerateContent(p) } == 0 {
        return Err(RenderError::Pdfium("could not write the page".into()));
    }
    Ok(())
}

/// Where a text object starts and how far it reaches along its own line,
/// measured from `o` along unit direction `d`, and its baseline offset along
/// unit up direction `u`.
fn reach(b: &dyn PdfiumLibraryBindings, obj: FPDF_PAGEOBJECT, o: (f32, f32), d: (f32, f32), u: (f32, f32)) -> (f32, f32, f32) {
    let mut m = FS_MATRIX { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };
    unsafe { b.FPDFPageObj_GetMatrix(obj, &mut m) };
    let (mut l, mut bo, mut r, mut t) = (0.0, 0.0, 0.0, 0.0);
    unsafe { b.FPDFPageObj_GetBounds(obj, &mut l, &mut bo, &mut r, &mut t) };
    let along = |x: f32, y: f32| (x - o.0) * d.0 + (y - o.1) * d.1;
    let far = [(l, bo), (l, t), (r, bo), (r, t)].iter().map(|&(x, y)| along(x, y)).fold(f32::MIN, f32::max);
    let start = along(m.e, m.f);
    let up = (m.e - o.0) * u.0 + (m.f - o.1) * u.1;
    (start, far, up)
}

/// The width of `text` set in `font` at `size` with matrix `m` (moved to the
/// origin), along unit direction `d`.
fn measure(b: &dyn PdfiumLibraryBindings, doc: FPDF_DOCUMENT, font: FPDF_FONT, size: f32, m: &FS_MATRIX, d: (f32, f32), text: &str) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let obj = unsafe { b.FPDFPageObj_CreateTextObj(doc, font, size) };
    if obj.is_null() {
        return 0.0;
    }
    let wide = utf16z(text);
    let at_origin = FS_MATRIX { e: 0.0, f: 0.0, ..*m };
    let (mut l, mut bo, mut r, mut t) = (0.0, 0.0, 0.0, 0.0);
    unsafe {
        b.FPDFText_SetText(obj, wide.as_ptr());
        b.FPDFPageObj_SetMatrix(obj, &at_origin);
        b.FPDFPageObj_GetBounds(obj, &mut l, &mut bo, &mut r, &mut t);
        b.FPDFPageObj_Destroy(obj);
    }
    [(l, bo), (l, t), (r, bo), (r, t)].iter().map(|&(x, y)| x * d.0 + y * d.1).fold(0.0, f32::max)
}

/// Splits `text` into lines no wider than `first` (the first line) and
/// `rest` (the others). A newline always starts a new line.
fn wrap(text: &str, first: f32, rest: f32, width: impl Fn(&str) -> f32) -> Vec<String> {
    let mut out = Vec::new();
    for hard in text.split('\n') {
        let mut line = String::new();
        for word in hard.split_whitespace() {
            let limit = if out.is_empty() { first } else { rest } * 1.01;
            let candidate = if line.is_empty() { word.to_owned() } else { format!("{line} {word}") };
            if line.is_empty() || width(&candidate) <= limit {
                line = candidate;
            } else {
                out.push(std::mem::replace(&mut line, word.to_owned()));
            }
        }
        out.push(line);
    }
    out
}

fn replace_paragraph(b: &dyn PdfiumLibraryBindings, doc: FPDF_DOCUMENT, p: FPDF_PAGE, indices: &[usize], text: &str) -> Result<()> {
    let mut idx = indices.to_vec();
    idx.sort_unstable();
    idx.dedup();
    let objs: Vec<FPDF_PAGEOBJECT> = idx.iter().map(|&i| unsafe { b.FPDFPage_GetObject(p, i as c_int) }).collect();
    if objs.is_empty() || objs.iter().any(|&o| o.is_null() || unsafe { b.FPDFPageObj_GetType(o) } as c_int != PAGEOBJ_TEXT) {
        return Err(RenderError::Pdfium("that is not a paragraph of text on this page".into()));
    }
    let first = objs[0];
    let font = unsafe { b.FPDFTextObj_GetFont(first) };
    let mut size = 0.0;
    unsafe { b.FPDFTextObj_GetFontSize(first, &mut size) };
    if font.is_null() || size <= 0.0 {
        return Err(RenderError::Pdfium("could not read the paragraph's font".into()));
    }
    let mut m = FS_MATRIX { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };
    unsafe { b.FPDFPageObj_GetMatrix(first, &mut m) };
    let (mut cr, mut cg, mut cb, mut ca) = (0, 0, 0, 255);
    unsafe { b.FPDFPageObj_GetFillColor(first, &mut cr, &mut cg, &mut cb, &mut ca) };
    let mode = unsafe { b.FPDFTextObj_GetTextRenderMode(first) };
    let norm = |x: f32, y: f32| {
        let l = (x * x + y * y).sqrt().max(1e-6);
        (x / l, y / l)
    };
    let d = norm(m.a, m.b);
    let u = norm(m.c, m.d);
    let o = (m.e, m.f);
    let height = size * (m.c * m.c + m.d * m.d).sqrt();

    // The old lines: baselines (top first), where each starts, how far they reach.
    let mut lines: Vec<(f32, f32)> = Vec::new(); // (baseline up-offset, start)
    let mut right: f32 = 0.0;
    for &obj in &objs {
        let (start, far, up) = reach(b, obj, o, d, u);
        right = right.max(far);
        match lines.iter_mut().find(|(bl, _)| (bl - up).abs() < height * 0.3) {
            Some(l) => l.1 = l.1.min(start),
            None => lines.push((up, start)),
        }
    }
    lines.sort_by(|a, b| b.0.total_cmp(&a.0));
    let step = if lines.len() >= 2 { (lines[0].0 - lines[lines.len() - 1].0) / (lines.len() - 1) as f32 } else { height * 1.2 };
    let start_first = lines[0].1;
    let start_rest = lines.get(1).map_or(start_first, |l| l.1);
    let top = lines[0].0;

    let new_lines = wrap(text, right - start_first, right - start_rest, |t| measure(b, doc, font, size, &m, d, t));
    let mut made = Vec::new();
    for (k, line) in new_lines.iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        let start = if k == 0 { start_first } else { start_rest };
        let up = top - k as f32 * step;
        let at = FS_MATRIX { e: o.0 + d.0 * start + u.0 * up, f: o.1 + d.1 * start + u.1 * up, ..m };
        let obj = unsafe { b.FPDFPageObj_CreateTextObj(doc, font, size) };
        if obj.is_null() {
            for o in made {
                unsafe { b.FPDFPageObj_Destroy(o) };
            }
            return Err(RenderError::Pdfium("could not set the new text".into()));
        }
        let wide = utf16z(line);
        unsafe {
            b.FPDFText_SetText(obj, wide.as_ptr());
            b.FPDFPageObj_SetFillColor(obj, cr, cg, cb, ca);
            b.FPDFTextObj_SetTextRenderMode(obj, mode);
            b.FPDFPageObj_SetMatrix(obj, &at);
        }
        made.push(obj);
    }
    // New lines go in before the old ones come out, so the font stays loaded.
    for &obj in &made {
        unsafe { b.FPDFPage_InsertObject(p, obj) };
    }
    for &obj in objs.iter().rev() {
        unsafe {
            if b.FPDFPage_RemoveObject(p, obj) != 0 {
                b.FPDFPageObj_Destroy(obj);
            }
        }
    }
    if unsafe { b.FPDFPage_GenerateContent(p) } == 0 {
        return Err(RenderError::Pdfium("could not write the page".into()));
    }
    Ok(())
}

fn copy_area(
    b: &dyn PdfiumLibraryBindings,
    doc: FPDF_DOCUMENT,
    p: FPDF_PAGE,
    shape: &AreaShape,
    source: PageRect,
    dest: PageRect,
    feather: f32,
) -> Result<()> {
    if source.w < 0.5 || source.h < 0.5 || dest.w < 0.5 || dest.h < 0.5 {
        return Err(RenderError::Pdfium("the area is too small".into()));
    }
    let geom = Geom::of(b, p);
    let (pw_pt, ph_pt) = (unsafe { b.FPDF_GetPageWidthF(p) }, unsafe { b.FPDF_GetPageHeightF(p) });
    // Enough pixels that the placed picture is as sharp as the page around it.
    let enlarge = (dest.w / source.w).max(dest.h / source.h).max(1.0);
    let scale = (COPY_SCALE * enlarge).min(COPY_MAX_PX / source.w.max(source.h));
    let (w, h) = ((source.w * scale).ceil().max(1.0) as c_int, (source.h * scale).ceil().max(1.0) as c_int);
    let bitmap = unsafe { b.FPDFBitmap_Create(w, h, 1) };
    if bitmap.is_null() {
        return Err(RenderError::Pdfium("not enough memory to copy that area".into()));
    }
    unsafe {
        b.FPDFBitmap_FillRect(bitmap, 0, 0, w, h, 0xFFFF_FFFF);
        b.FPDF_RenderPageBitmap(
            bitmap,
            p,
            (-source.x * scale).round() as c_int,
            (-source.y * scale).round() as c_int,
            (pw_pt * scale).round() as c_int,
            (ph_pt * scale).round() as c_int,
            0,
            RENDER_ANNOT,
        );
        // Cut the shape out: everything outside it becomes see-through.
        let buf = b.FPDFBitmap_GetBuffer(bitmap) as *mut u8;
        let stride = b.FPDFBitmap_GetStride(bitmap) as usize;
        let soft = feather.max(0.0) * scale;
        for y in 0..h as usize {
            // SAFETY: the bitmap is h rows of `stride` bytes, 4 bytes a pixel.
            let row = std::slice::from_raw_parts_mut(buf.add(y * stride), w as usize * 4);
            for x in 0..w as usize {
                let cover = shape.coverage(x as f32 + 0.5, y as f32 + 0.5, w as f32, h as f32, soft);
                row[x * 4 + 3] = (cover * 255.0).round() as u8;
            }
        }
    }
    let img = unsafe { b.FPDFPageObj_NewImageObj(doc) };
    let ok = !img.is_null() && unsafe { b.FPDFImageObj_SetBitmap(std::ptr::null_mut(), 0, img, bitmap) } != 0;
    unsafe { b.FPDFBitmap_Destroy(bitmap) };
    if !ok {
        if !img.is_null() {
            unsafe { b.FPDFPageObj_Destroy(img) };
        }
        return Err(RenderError::Pdfium("could not make the picture".into()));
    }
    // Image space is a unit square, origin at its bottom-left corner.
    let (ox, oy) = geom.to_pdf(dest.x, dest.y + dest.h);
    let (rx, ry) = geom.to_pdf(dest.x + dest.w, dest.y + dest.h);
    let (tx, ty) = geom.to_pdf(dest.x, dest.y);
    let m = FS_MATRIX { a: rx - ox, b: ry - oy, c: tx - ox, d: ty - oy, e: ox, f: oy };
    unsafe {
        b.FPDFPageObj_SetMatrix(img, &m);
        b.FPDFPage_InsertObject(p, img);
    }
    if unsafe { b.FPDFPage_GenerateContent(p) } == 0 {
        return Err(RenderError::Pdfium("could not write the page".into()));
    }
    Ok(())
}

/// Changes one field through PDFium's form code, the way a person filling
/// it in would: typing replaces the text, a click toggles a check box, and a
/// choice selects an option. PDFium then rebuilds the field's appearance.
fn set_field(b: &dyn PdfiumLibraryBindings, form: FPDF_FORMHANDLE, p: FPDF_PAGE, index: usize, value: &FieldValue) -> Result<()> {
    let a = unsafe { b.FPDFPage_GetAnnot(p, index as c_int) };
    if a.is_null() {
        return Err(RenderError::Pdfium(format!("there is no field {index} on this page")));
    }
    let r = (|| {
        if unsafe { b.FPDFAnnot_GetSubtype(a) } as c_int != ANNOT_WIDGET {
            return Err(RenderError::Pdfium("that is not a form field".into()));
        }
        let kind = unsafe { b.FPDFAnnot_GetFormFieldType(form, a) };
        let flags = unsafe { b.FPDFAnnot_GetFormFieldFlags(form, a) };
        if flags & FIELD_FLAG_READONLY != 0 {
            return Err(RenderError::Pdfium("this field is read-only".into()));
        }
        let fail = |what: &str| RenderError::Pdfium(format!("could not {what}"));
        match (kind, value) {
            (FIELD_TEXT, FieldValue::Text(text)) => type_text(b, form, p, a, text).map_err(|_| fail("fill in the field")),
            (FIELD_COMBO, FieldValue::Text(text)) if flags & FIELD_FLAG_COMBO_EDIT != 0 => {
                type_text(b, form, p, a, text).map_err(|_| fail("fill in the field"))
            }
            (FIELD_CHECKBOX | FIELD_RADIO, FieldValue::Checked(want)) => {
                let is = unsafe { b.FPDFAnnot_IsChecked(form, a) } != 0;
                if is == *want {
                    return Ok(());
                }
                if kind == FIELD_RADIO && !want {
                    return Err(RenderError::Pdfium("choose another option to clear this one".into()));
                }
                let mut rect = FS_RECTF { left: 0.0, bottom: 0.0, right: 0.0, top: 0.0 };
                unsafe { b.FPDFAnnot_GetRect(a, &mut rect) };
                let (x, y) = (((rect.left + rect.right) / 2.0) as f64, ((rect.bottom + rect.top) / 2.0) as f64);
                unsafe {
                    b.FORM_OnMouseMove(form, p, 0, x, y);
                    b.FORM_OnLButtonDown(form, p, 0, x, y);
                    b.FORM_OnLButtonUp(form, p, 0, x, y);
                    b.FORM_ForceToKillFocus(form);
                }
                if (unsafe { b.FPDFAnnot_IsChecked(form, a) } != 0) == *want { Ok(()) } else { Err(fail("change the box")) }
            }
            (FIELD_COMBO | FIELD_LIST, FieldValue::Choice(i)) => {
                let count = unsafe { b.FPDFAnnot_GetOptionCount(form, a) };
                if *i as c_int >= count {
                    return Err(RenderError::Pdfium("that option is not in the list".into()));
                }
                let ok = unsafe {
                    b.FORM_SetFocusedAnnot(form, a) != 0
                        && b.FORM_SetIndexSelected(form, p, *i as c_int, 1) != 0
                };
                unsafe { b.FORM_ForceToKillFocus(form) };
                if ok { Ok(()) } else { Err(fail("choose the option")) }
            }
            (FIELD_SIGNATURE, _) => Err(RenderError::Pdfium("signature fields are signed, not filled in".into())),
            _ => Err(RenderError::Pdfium("this field doesn't take that kind of value".into())),
        }
    })();
    unsafe { b.FPDFPage_CloseAnnot(a) };
    r
}

fn type_text(b: &dyn PdfiumLibraryBindings, form: FPDF_FORMHANDLE, p: FPDF_PAGE, a: FPDF_ANNOTATION, text: &str) -> std::result::Result<(), ()> {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        if b.FORM_SetFocusedAnnot(form, a) == 0 {
            return Err(());
        }
        b.FORM_SelectAllText(form, p);
        b.FORM_ReplaceSelection(form, p, wide.as_ptr());
        b.FORM_ForceToKillFocus(form);
    }
    Ok(())
}

/// Maps between the page as shown (points, top-left origin, after the page's
/// own /Rotate) and PDF user space (bottom-left origin, unrotated).
pub(crate) struct Geom {
    pub rot: Rotation,
    /// Unrotated page size.
    pub w0: f32,
    pub h0: f32,
}

impl Geom {
    fn of(b: &dyn PdfiumLibraryBindings, p: FPDF_PAGE) -> Self {
        let rot = Rotation::from_quarter_turns(unsafe { b.FPDFPage_GetRotation(p) });
        let w = unsafe { b.FPDF_GetPageWidthF(p) };
        let h = unsafe { b.FPDF_GetPageHeightF(p) };
        Self::new(rot, w, h)
    }

    /// `w`, `h`: the page size as shown (after rotation).
    pub fn new(rot: Rotation, w: f32, h: f32) -> Self {
        let (w0, h0) = rot.size(w, h);
        Self { rot, w0, h0 }
    }

    /// Shown point to PDF user space.
    pub fn to_pdf(&self, x: f32, y: f32) -> (f32, f32) {
        let (ux, uy) = self.rot.to_page(self.w0, self.h0, x, y);
        (ux, self.h0 - uy)
    }

    /// PDF user-space rectangle (left, bottom, right, top) to the shown page.
    pub fn rect_from_pdf(&self, left: f32, bottom: f32, right: f32, top: f32) -> PageRect {
        let (x, y, w, h) = self.rot.rect_to_display(self.w0, self.h0, (left, self.h0 - top, right - left, top - bottom));
        PageRect { x, y, w, h }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn geometry_round_trips_on_rotated_pages() {
        for q in 0..4 {
            let rot = Rotation::from_quarter_turns(q);
            let (w, h) = rot.size(612.0, 792.0);
            let g = Geom::new(rot, w, h);
            let r = g.rect_from_pdf(100.0, 600.0, 200.0, 620.0);
            let (lx, ly) = g.to_pdf(r.x, r.y);
            let (hx, hy) = g.to_pdf(r.x + r.w, r.y + r.h);
            let (l, rr) = (lx.min(hx), lx.max(hx));
            let (bt, t) = (ly.min(hy), ly.max(hy));
            assert!((l - 100.0).abs() < 1e-3 && (rr - 200.0).abs() < 1e-3, "q={q}");
            assert!((bt - 600.0).abs() < 1e-3 && (t - 620.0).abs() < 1e-3, "q={q}");
        }
    }
}
