//! Editing: a document held as a raw PDFium handle, changed by a log of
//! operations, and saved either in full or as an incremental update.
//!
//! The session keeps the original bytes and the list of operations applied
//! since. Undo rebuilds the document from the original bytes and replays the
//! log without its last entry, so it always lands exactly on an earlier state.
//! After every change the viewer's copy of the document is replaced by a
//! fresh snapshot of the edited one.

use crate::scrub::{self, Scrub};
use crate::{AreaShape, EditOp, EditState, FieldValue, HiddenLine, MarkupKind, PageRect, RenderError, Result, SaveMode, StdFont};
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
/// Pixels per point for small pictures standing in for letters (288 dpi).
const COPY_SCALE: f32 = 4.0;
const RENDER_NO_SMOOTH_IMAGE: c_int = 0x2000;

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
    /// The changes in effect, oldest first. The document is always the
    /// original with these applied in order.
    ops: Vec<EditOp>,
    /// The list of changes before each undoable step, newest last.
    undo: Vec<Vec<EditOp>>,
    /// The lists undone, for redo, newest last.
    redo: Vec<Vec<EditOp>>,
    /// The list of changes at the last save (empty when opened), or None
    /// when that state can no longer be reached.
    saved: Option<Vec<EditOp>>,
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
            undo: Vec::new(),
            redo: Vec::new(),
            saved: Some(Vec::new()),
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
            can_undo: !self.undo.is_empty(),
            can_redo: !self.redo.is_empty(),
            dirty: self.saved.as_ref() != Some(&self.ops),
            changes: self.ops.len(),
            removes_content: self.removes_content(),
        }
    }

    /// Whether a change removed covered content. Such a document is always
    /// saved in full, because an incremental save would keep the old bytes,
    /// with the removed content, at the start of the file.
    fn removes_content(&self) -> bool {
        fn removes(op: &EditOp) -> bool {
            match op {
                EditOp::CopyArea { redact, .. } => *redact,
                EditOp::CoverArea { .. } | EditOp::Redact { .. } | EditOp::RemoveHiddenInfo { .. } => true,
                EditOp::Batch { ops } => ops.iter().any(removes),
                _ => false,
            }
        }
        self.ops.iter().any(removes)
    }

    /// What the last pass over a saved file takes out (see [`scrub`]).
    fn scrub(&self) -> Scrub {
        fn of(op: &EditOp) -> Scrub {
            match op {
                EditOp::Redact { .. } => Scrub { leftovers: true, ..Scrub::default() },
                EditOp::RemoveHiddenInfo { details, attachments, scripts } => {
                    Scrub { details: *details, attachments: *attachments, scripts: *scripts, leftovers: true }
                }
                EditOp::Batch { ops } => ops.iter().map(of).fold(Scrub::default(), Scrub::or),
                _ => Scrub::default(),
            }
        }
        self.ops.iter().map(of).fold(Scrub::default(), Scrub::or)
    }

    /// Whether the document is protected with a password.
    fn encrypted(&self) -> bool {
        (unsafe { self.bindings.FPDF_GetSecurityHandlerRevision(self.raw) }) >= 0
    }

    pub(crate) fn password(&self) -> Option<&str> {
        self.password.as_deref()
    }

    /// Applies a new operation. It is recorded only if it succeeds.
    pub(crate) fn apply(&mut self, op: EditOp) -> Result<()> {
        if let Err(e) = self.run(&op) {
            if matches!(op, EditOp::Batch { .. }) {
                // Part of the batch may have run: go back to the state before it.
                let _ = self.replay();
            }
            return Err(e);
        }
        self.undo.push(self.ops.clone());
        self.ops.push(op);
        self.redo.clear();
        Ok(())
    }

    /// The changes in effect, oldest first.
    pub(crate) fn history(&self) -> &[EditOp] {
        &self.ops
    }

    /// Changes the earlier change at `index` to `op` and rebuilds the
    /// document with it, keeping every later change. If the rebuilt
    /// document can't take it (a later change no longer fits), nothing
    /// changes. Undo puts the old change back.
    pub(crate) fn replace(&mut self, index: usize, op: EditOp) -> Result<()> {
        if index >= self.ops.len() {
            return Err(RenderError::Pdfium("that change is no longer in the list".into()));
        }
        let mut next = self.ops.clone();
        next[index] = op;
        self.change_to(next)
    }

    /// Takes out the earlier change at `index` and rebuilds the document
    /// without it, keeping every later change; as with [`Self::replace`],
    /// nothing changes if a later change no longer fits.
    pub(crate) fn remove(&mut self, index: usize) -> Result<()> {
        if index >= self.ops.len() {
            return Err(RenderError::Pdfium("that change is no longer in the list".into()));
        }
        let mut next = self.ops.clone();
        next.remove(index);
        self.change_to(next)
    }

    /// Rebuilds the document with the list `next` as one undoable step.
    fn change_to(&mut self, next: Vec<EditOp>) -> Result<()> {
        let before = std::mem::replace(&mut self.ops, next);
        if let Err(e) = self.replay() {
            self.ops = before;
            let _ = self.replay();
            return Err(e);
        }
        self.undo.push(before);
        self.redo.clear();
        Ok(())
    }

    /// Goes to the list `next`, adding one change at the end without a
    /// rebuild when that is all that differs.
    fn go_to(&mut self, next: Vec<EditOp>) -> Result<()> {
        if next.len() == self.ops.len() + 1 && next[..self.ops.len()] == self.ops[..] {
            self.run(next.last().expect("one longer"))?;
            self.ops = next;
            return Ok(());
        }
        let before = std::mem::replace(&mut self.ops, next);
        if let Err(e) = self.replay() {
            self.ops = before;
            let _ = self.replay();
            return Err(e);
        }
        Ok(())
    }

    pub(crate) fn undo(&mut self) -> Result<bool> {
        let Some(prev) = self.undo.pop() else { return Ok(false) };
        let now = self.ops.clone();
        if let Err(e) = self.go_to(prev.clone()) {
            self.undo.push(prev);
            return Err(e);
        }
        self.redo.push(now);
        Ok(true)
    }

    pub(crate) fn redo(&mut self) -> Result<bool> {
        let Some(next) = self.redo.pop() else { return Ok(false) };
        let now = self.ops.clone();
        if let Err(e) = self.go_to(next.clone()) {
            self.redo.push(next);
            return Err(e);
        }
        self.undo.push(now);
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
        let bytes = self.write(FPDF_NO_INCREMENTAL)?;
        // Hidden information comes out of the viewer's copy too, so the
        // document's details show what will be saved. A redaction's
        // leftovers wait for the save.
        let s = Scrub { leftovers: false, ..self.scrub() };
        if s.any() { scrub::clean(&bytes, s) } else { Ok(bytes) }
    }

    /// Writes the document to `path` through a temporary file in the same
    /// folder, so a failed save never leaves a half-written file behind.
    pub(crate) fn save(&mut self, path: &Path, mode: SaveMode) -> Result<()> {
        let bytes = match mode {
            SaveMode::Incremental if !self.removes_content() => self.write(FPDF_INCREMENTAL)?,
            _ => {
                let bytes = self.write(FPDF_NO_INCREMENTAL)?;
                let s = self.scrub();
                if s.any() { scrub::clean(&bytes, s)? } else { bytes }
            }
        };
        write_atomically(path, &bytes)?;
        self.saved = Some(self.ops.clone());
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

    /// Writes a new PDF holding `pages` of the document as it is now.
    pub(crate) fn save_pages(&self, pages: &[usize], path: &Path) -> Result<()> {
        let b = self.bindings;
        for &p in pages {
            self.check_page(p)?;
        }
        if pages.is_empty() {
            return Err(RenderError::Pdfium("no pages to save".into()));
        }
        let out = unsafe { b.FPDF_CreateNewDocument() };
        if out.is_null() {
            return Err(RenderError::Pdfium("could not start a new document".into()));
        }
        let idx: Vec<c_int> = pages.iter().map(|&p| p as c_int).collect();
        let ok = unsafe { b.FPDF_ImportPagesByIndex(out, self.raw, idx.as_ptr(), idx.len() as c_ulong, 0) };
        let mut sink = Sink { fw: FPDF_FILEWRITE { version: 1, WriteBlock: Some(write_block) }, out: Vec::new() };
        let saved = ok != 0 && unsafe { b.FPDF_SaveAsCopy(out, &mut sink.fw, FPDF_NO_INCREMENTAL as _) } != 0;
        unsafe { b.FPDF_CloseDocument(out) };
        if !saved {
            return Err(RenderError::Pdfium("could not copy the pages".into()));
        }
        write_atomically(path, &sink.out)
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
            EditOp::AddText { page, x, y, text, font, size, color, face } => {
                let doc = self.raw;
                match face {
                    Some(face) => self.with_page(*page, |p| add_font_text(b, doc, p, (*x, *y), text, face, *size, *color)),
                    None => self.with_page(*page, |p| add_text(b, doc, p, (*x, *y), text, *font, *size, *color)),
                }
            }
            EditOp::ReplaceParagraph { page, indices, text } => {
                let doc = self.raw;
                self.with_page(*page, |p| replace_paragraph(b, doc, p, indices, text))
            }
            EditOp::CopyArea { page, shape, source, dest, feather, redact } => {
                let doc = self.raw;
                self.with_page(*page, |p| copy_area(b, doc, p, *page as c_int, shape, *source, *dest, *feather, *redact))
            }
            EditOp::CoverArea { page, shape, dest, patches, soft } => {
                let doc = self.raw;
                self.with_page(*page, |p| cover_area(b, doc, p, shape, *dest, patches, *soft))
            }
            EditOp::Redact { page, areas, color } => {
                if self.encrypted() {
                    return Err(RenderError::Pdfium(NO_REDACT_ENCRYPTED.into()));
                }
                let doc = self.raw;
                self.with_page(*page, |p| redact(b, doc, p, areas, *color))
            }
            EditOp::RemoveHiddenInfo { attachments, .. } => {
                if self.encrypted() {
                    return Err(RenderError::Pdfium(NO_REDACT_ENCRYPTED.into()));
                }
                if *attachments {
                    // Attached files come out now, so the viewer stops
                    // listing them; the rest goes when the file is saved.
                    for i in (0..unsafe { b.FPDFDoc_GetAttachmentCount(self.raw) }).rev() {
                        unsafe { b.FPDFDoc_DeleteAttachment(self.raw, i) };
                    }
                }
                Ok(())
            }
            EditOp::DuplicatePage { page } => {
                self.check_page(*page)?;
                // PDFium copies between two documents, so the page comes from
                // a copy of this one as it is now.
                let bytes = self.write(FPDF_NO_INCREMENTAL)?;
                let src = unsafe { b.FPDF_LoadMemDocument(&bytes, self.password.as_deref()) };
                if src.is_null() {
                    return Err(RenderError::Pdfium("could not copy the page".into()));
                }
                let idx = [*page as c_int];
                let ok = unsafe { b.FPDF_ImportPagesByIndex(self.raw, src, idx.as_ptr(), 1, (*page + 1) as c_int) };
                unsafe { b.FPDF_CloseDocument(src) };
                if ok == 0 { Err(RenderError::Pdfium("could not copy the page".into())) } else { Ok(()) }
            }
            EditOp::InsertPages { at, path, pages, password } => {
                let at = (*at).min(self.page_count());
                let name = path.to_str().ok_or_else(|| RenderError::Pdfium(format!("can't read {}", path.display())))?;
                let src = unsafe { b.FPDF_LoadDocument(name, password.as_deref()) };
                if src.is_null() {
                    return Err(RenderError::Pdfium(format!("could not open {} (missing, damaged or needs a password)", path.display())));
                }
                let count = unsafe { b.FPDF_GetPageCount(src) }.max(0) as usize;
                let range = pages.trim();
                let result = match parse_range(range, count) {
                    Ok(list) => {
                        let idx: Vec<c_int> = list.iter().map(|&i| i as c_int).collect();
                        let ok = unsafe { b.FPDF_ImportPagesByIndex(self.raw, src, idx.as_ptr(), idx.len() as c_ulong, at as c_int) };
                        if ok == 0 { Err(RenderError::Pdfium("could not insert the pages".into())) } else { Ok(()) }
                    }
                    Err(e) => Err(e),
                };
                unsafe { b.FPDF_CloseDocument(src) };
                result
            }
            EditOp::CropPage { page, margins } => self.with_page(*page, |p| {
                let (mut l, mut bt, mut r, mut t) = (0f32, 0f32, 0f32, 0f32);
                if unsafe { b.FPDFPage_GetMediaBox(p, &mut l, &mut bt, &mut r, &mut t) } == 0 {
                    // No media box of its own: the page's size is the sheet.
                    l = 0.0;
                    bt = 0.0;
                    r = unsafe { b.FPDF_GetPageWidthF(p) };
                    t = unsafe { b.FPDF_GetPageHeightF(p) };
                }
                let [ml, mt, mr, mb] = margins.map(|m| m.max(0.0));
                // Margins are given as the page is shown; map them to the
                // sheet's own sides through its rotation.
                let (sl, st, sr, sb) = match unsafe { b.FPDFPage_GetRotation(p) }.rem_euclid(4) {
                    1 => (mt, mr, mb, ml),
                    2 => (mr, mb, ml, mt),
                    3 => (mb, ml, mt, mr),
                    _ => (ml, mt, mr, mb),
                };
                let (nl, nb, nr, nt) = (l + sl, bt + sb, r - sr, t - st);
                if nr - nl < 18.0 || nt - nb < 18.0 {
                    return Err(RenderError::Pdfium("the margins leave less than a quarter inch of the page".into()));
                }
                unsafe { b.FPDFPage_SetCropBox(p, nl, nb, nr, nt) };
                Ok(())
            }),
            EditOp::AddImage { page, rect, data } => {
                let doc = self.raw;
                self.with_page(*page, |p| crate::stamp::add_image(b, doc, p, *rect, data))
            }
            EditOp::AddInk { page, rect, strokes, pen, color, filled } => {
                self.with_page(*page, |p| crate::stamp::add_ink(b, p, *rect, strokes, *pen, *color, *filled))
            }
            EditOp::AddSmartText { page, rect, text, look } => {
                let (png, _, _) = crate::smart::render_png(look, text)?;
                let doc = self.raw;
                self.with_page(*page, |p| crate::stamp::add_image(b, doc, p, *rect, &png))
            }
            EditOp::AddHiddenText { page, lines } => {
                let doc = self.raw;
                self.with_page(*page, |p| add_hidden_text(b, doc, p, lines))
            }
            EditOp::AddShapes { page, shapes } => self.with_page(*page, |p| crate::draw::add_shapes(b, p, shapes)),
            EditOp::AddStamp { page, rect, stamp } => {
                let doc = self.raw;
                self.with_page(*page, |p| crate::draw::add_stamp(b, doc, p, *rect, stamp))
            }
            EditOp::Batch { ops } => {
                if ops.is_empty() {
                    return Err(RenderError::Pdfium("nothing to do".into()));
                }
                for op in ops {
                    self.run(op)?;
                }
                Ok(())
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

/// [`EditOp::AddText`] in an installed font: shaped for its script and
/// written as real text with the font embedded (see [`crate::writing`]).
#[allow(clippy::too_many_arguments)]
fn add_font_text(
    b: &dyn PdfiumLibraryBindings,
    doc: FPDF_DOCUMENT,
    p: FPDF_PAGE,
    (x, y): (f32, f32),
    text: &str,
    face: &crate::smart::FontSource,
    size: f32,
    color: [u8; 3],
) -> Result<()> {
    if !(1.0..=500.0).contains(&size) {
        return Err(RenderError::Pdfium("text size must be between 1 and 500 points".into()));
    }
    if text.trim().is_empty() {
        return Err(RenderError::Pdfium("there is no text to add".into()));
    }
    let t = crate::writing::typeset(face, text, size)?;
    crate::writing::place(b, doc, p, &t, color, (x, y), 1.0)?;
    if unsafe { b.FPDFPage_GenerateContent(p) } == 0 {
        return Err(RenderError::Pdfium("could not write the page".into()));
    }
    Ok(())
}

/// Size of the hidden text and where its baseline sits, as fractions of the
/// line box's height. A reader's boxes reach a little past the letters, so
/// the text is set somewhat smaller than the box and about centred in it.
const HIDDEN_SIZE: f32 = 0.8;
const HIDDEN_BASELINE: f32 = 0.78;
/// The gap left between words of the text layer, as a share of its size.
const HIDDEN_WORD_GAP: f32 = 0.5;

/// Adds the lines of [`EditOp::AddHiddenText`] to page `p`: invisible
/// (render mode 3) Helvetica, each line stretched along its box.
fn add_hidden_text(b: &dyn PdfiumLibraryBindings, doc: FPDF_DOCUMENT, p: FPDF_PAGE, lines: &[HiddenLine]) -> Result<()> {
    let geom = Geom::of(b, p);
    let f = unsafe { b.FPDFText_LoadStandardFont(doc, StdFont::Sans.pdf_name()) };
    if f.is_null() {
        return Err(RenderError::Pdfium("could not load the font Helvetica".into()));
    }
    let mut added = 0;
    for line in lines {
        // Only letters the standard font can write; anything else would come
        // back as the wrong letter when the text is copied.
        let text: String = line.text.chars().map(|c| if c.is_whitespace() || crate::glyphs::win_ansi(c).is_some() { c } else { ' ' }).collect();
        let text = text.trim();
        if text.is_empty() || !(line.width > 0.5 && line.height > 0.5) || !line.angle.is_finite() {
            continue;
        }
        let size = (line.height * HIDDEN_SIZE).clamp(1.0, 500.0);
        let (sin, cos) = line.angle.sin_cos();
        // Along the line and across it (down), as shown.
        let along = (cos, sin);
        let down = (-sin, cos);
        let base = (line.x + down.0 * line.height * HIDDEN_BASELINE, line.y + down.1 * line.height * HIDDEN_BASELINE);
        let o = geom.to_pdf(base.0, base.1);
        let r = geom.to_pdf(base.0 + along.0, base.1 + along.1);
        let u = geom.to_pdf(base.0 - down.0, base.1 - down.1);
        let (rx, ry) = (r.0 - o.0, r.1 - o.1);
        let (ux, uy) = (u.0 - o.0, u.1 - o.1);
        // One object per word, spread along the line in proportion to the
        // words' widths, with a clear gap between them, so that readers
        // which find words by their spacing (search, copy, other viewers)
        // see the same words the reader did.
        let plain = FS_MATRIX { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };
        let words: Vec<(&str, f32)> = text.split_whitespace().map(|w| (w, measure(b, doc, f, size, &plain, (1.0, 0.0), w))).collect();
        let gap = size * HIDDEN_WORD_GAP;
        let natural: f32 = words.iter().map(|w| w.1).sum::<f32>() + gap * (words.len() as f32 - 1.0);
        if natural <= 0.0 {
            continue;
        }
        let stretch = line.width / natural;
        let mut at = 0.0;
        for (i, (word, w)) in words.iter().enumerate() {
            let start = (base.0 + along.0 * at * stretch, base.1 + along.1 * at * stretch);
            at += w + gap;
            let o = geom.to_pdf(start.0, start.1);
            let m = FS_MATRIX { a: rx * stretch, b: ry * stretch, c: ux, d: uy, e: o.0, f: o.1 };
            let obj = unsafe { b.FPDFPageObj_CreateTextObj(doc, f, size) };
            if obj.is_null() {
                continue;
            }
            // A space after each word but the last, for readers that copy
            // the letters as they are.
            let wide = if i + 1 < words.len() { utf16z(&format!("{word} ")) } else { utf16z(word) };
            unsafe {
                b.FPDFText_SetText(obj, wide.as_ptr());
                b.FPDFTextObj_SetTextRenderMode(obj, TEXT_INVISIBLE as FPDF_TEXT_RENDERMODE);
                b.FPDFPageObj_SetFillColor(obj, 0, 0, 0, 255);
                b.FPDFPageObj_SetMatrix(obj, &m);
                b.FPDFPage_InsertObject(p, obj);
            }
        }
        added += 1;
    }
    unsafe { b.FPDFFont_Close(f) };
    if added == 0 {
        return Err(RenderError::Pdfium("there is no text to add".into()));
    }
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

/// Renders the shown-page area `area` into a new w × h BGRA bitmap on white,
/// so that the bitmap spans the area exactly (no rounding of its edges). The
/// caller destroys it. With `grid`, the area's pixels line up one to one with
/// that picture's own pixels, and they are copied unchanged.
fn render_exact(b: &dyn PdfiumLibraryBindings, p: FPDF_PAGE, area: PageRect, w: c_int, h: c_int, grid: Option<&PixelGrid>) -> Result<FPDF_BITMAP> {
    let bitmap = unsafe { b.FPDFBitmap_Create(w, h, 1) };
    if bitmap.is_null() {
        return Err(RenderError::Pdfium("not enough memory to copy that area".into()));
    }
    let (sx, sy) = (w as f32 / area.w, h as f32 / area.h);
    // The page is first laid out as shown, in points from its top-left corner.
    let mut m = FS_MATRIX { a: sx, b: 0.0, c: 0.0, d: sy, e: -area.x * sx, f: -area.y * sy };
    if let Some(g) = grid {
        // PDFium draws a picture over the whole pixels its corners touch, so
        // a corner landing a hair past a pixel edge (rounding) stretches the
        // picture by a pixel. Pull its corners a fiftieth of a pixel inside
        // whole pixel edges; every pixel then maps onto exactly one.
        let fit = |lo: f32, hi: f32, at: f32, s: f32| {
            let (l, r) = (((lo - at) * s).round(), ((lo + hi - at) * s).round());
            let a = (r - l - 0.04) / hi;
            (a, l + 0.02 - lo * a)
        };
        (m.a, m.e) = fit(g.img.x, g.img.w, area.x, sx);
        (m.d, m.f) = fit(g.img.y, g.img.h, area.y, sy);
    }
    let clip = FS_RECTF { left: 0.0, top: 0.0, right: w as f32, bottom: h as f32 };
    let flags = RENDER_ANNOT | if grid.is_some() { RENDER_NO_SMOOTH_IMAGE } else { 0 };
    unsafe {
        b.FPDFBitmap_FillRect(bitmap, 0, 0, w, h, 0xFFFF_FFFF);
        b.FPDF_RenderPageBitmapWithMatrix(bitmap, p, &m, &clip, flags);
    }
    Ok(bitmap)
}

/// Renders the shown-page area `area` at about `scale` pixels per point (the
/// pixel grid spans the area exactly). The caller destroys the bitmap.
fn render_area(b: &dyn PdfiumLibraryBindings, p: FPDF_PAGE, area: PageRect, scale: f32) -> Result<(FPDF_BITMAP, c_int, c_int)> {
    let (w, h) = ((area.w * scale).round().max(1.0) as c_int, (area.h * scale).round().max(1.0) as c_int);
    Ok((render_exact(b, p, area, w, h, None)?, w, h))
}

/// Makes an image object showing `bitmap` stretched over the shown-page
/// area `dest`. It is not on the page yet. Takes over the bitmap.
fn image_over(b: &dyn PdfiumLibraryBindings, doc: FPDF_DOCUMENT, geom: &Geom, bitmap: FPDF_BITMAP, dest: PageRect) -> Result<FPDF_PAGEOBJECT> {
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
    unsafe { b.FPDFPageObj_SetMatrix(img, &m) };
    Ok(img)
}

/// A picture's pixel grid on the shown page: the corner of one pixel and the
/// size of a pixel, in points.
#[derive(Clone, Copy, Debug)]
struct PixelGrid {
    ox: f32,
    oy: f32,
    px: f32,
    py: f32,
    /// The whole picture, shown.
    img: PageRect,
}

impl PixelGrid {
    fn snap_x(&self, x: f32) -> f32 {
        self.ox + ((x - self.ox) / self.px).round() * self.px
    }

    fn snap_y(&self, y: f32) -> f32 {
        self.oy + ((y - self.oy) / self.py).round() * self.py
    }

    /// `r` moved and sized to whole pixels of the grid (at least one).
    fn snap(&self, r: PageRect) -> PageRect {
        let (x0, y0) = (self.snap_x(r.x), self.snap_y(r.y));
        let x1 = self.snap_x(r.x + r.w).max(x0 + self.px);
        let y1 = self.snap_y(r.y + r.h).max(y0 + self.py);
        PageRect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
    }

    /// Pixels across and down `r`, once snapped.
    fn count(&self, r: PageRect) -> (c_int, c_int) {
        ((r.w / self.px).round().max(1.0) as c_int, (r.h / self.py).round().max(1.0) as c_int)
    }
}

/// Shown point of PDF user-space point (x, y).
fn shown_point(geom: &Geom, x: f32, y: f32) -> (f32, f32) {
    geom.rot.to_display(geom.w0, geom.h0, x, geom.h0 - y)
}

/// The pixel grid of the finest upright picture on the page that lies under
/// `area` (a scan, say), if there is one. Copying on that grid, one pixel to
/// one, keeps its pixels exactly as they are.
fn picture_grid(b: &dyn PdfiumLibraryBindings, p: FPDF_PAGE, geom: &Geom, area: PageRect) -> Option<PixelGrid> {
    let mut best: Option<PixelGrid> = None;
    let n = unsafe { b.FPDFPage_CountObjects(p) };
    for i in 0..n {
        let o = unsafe { b.FPDFPage_GetObject(p, i) };
        if o.is_null() || unsafe { b.FPDFPageObj_GetType(o) } != PAGEOBJ_IMAGE {
            continue;
        }
        let (mut l, mut bt, mut r, mut t) = (0f32, 0f32, 0f32, 0f32);
        if unsafe { b.FPDFPageObj_GetBounds(o, &mut l, &mut bt, &mut r, &mut t) } == 0 {
            continue;
        }
        let s = geom.rect_from_pdf(l, bt, r, t);
        if s.x >= area.x + area.w || s.y >= area.y + area.h || s.x + s.w <= area.x || s.y + s.h <= area.y {
            continue;
        }
        let (mut pw, mut ph) = (0u32, 0u32);
        let mut m = FS_MATRIX { a: 0.0, b: 0.0, c: 0.0, d: 0.0, e: 0.0, f: 0.0 };
        if unsafe { b.FPDFImageObj_GetImagePixelSize(o, &mut pw, &mut ph) } == 0 || pw == 0 || ph == 0 || unsafe { b.FPDFPageObj_GetMatrix(o, &mut m) } == 0 {
            continue;
        }
        // Image space is a unit square; pixel (0, 0) sits at its top-left.
        let corner = shown_point(geom, m.c + m.e, m.d + m.f);
        let along = shown_point(geom, m.a + m.c + m.e, m.b + m.d + m.f);
        let down = shown_point(geom, m.e, m.f);
        let (ax, ay) = (along.0 - corner.0, along.1 - corner.1);
        let (dx, dy) = (down.0 - corner.0, down.1 - corner.1);
        let flat = |v: f32, len: f32| v.abs() <= len * 1e-3;
        let (px, py) = if flat(ay, ax.abs()) && flat(dx, dy.abs()) {
            (ax.abs() / pw as f32, dy.abs() / ph as f32)
        } else if flat(ax, ay.abs()) && flat(dy, dx.abs()) {
            (dx.abs() / ph as f32, ay.abs() / pw as f32)
        } else {
            continue; // turned at an angle: no grid to line up with
        };
        if !(0.01..=4.0).contains(&px) || !(0.01..=4.0).contains(&py) {
            continue;
        }
        if best.is_none_or(|g| px * py < g.px * g.py) {
            let (xs, ys) = ([corner.0, along.0, down.0], [corner.1, along.1, down.1]);
            let (x0, y0) = (xs.iter().copied().fold(f32::MAX, f32::min), ys.iter().copied().fold(f32::MAX, f32::min));
            let (x1, y1) = (xs.iter().copied().fold(f32::MIN, f32::max), ys.iter().copied().fold(f32::MIN, f32::max));
            best = Some(PixelGrid { ox: corner.0, oy: corner.1, px, py, img: PageRect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 } });
        }
    }
    best
}

/// Pixels per point to use for an area with no picture under it, and the
/// largest picture to make, in pixels.
const VECTOR_SCALE: f32 = 8.0;
const COPY_MAX_PIXELS: f32 = 16_000_000.0;

/// About `want` pixels per point, lowered if an area of `w` × `h` points
/// would need more pixels than we allow.
fn budget_scale(want: f32, w: f32, h: f32) -> f32 {
    want.min((COPY_MAX_PIXELS / (w * h).max(1.0)).sqrt())
}

#[allow(clippy::too_many_arguments)]
fn copy_area(
    b: &dyn PdfiumLibraryBindings,
    doc: FPDF_DOCUMENT,
    p: FPDF_PAGE,
    index: c_int,
    shape: &AreaShape,
    source: PageRect,
    dest: PageRect,
    feather: f32,
    redact: bool,
) -> Result<()> {
    if source.w < 0.5 || source.h < 0.5 || dest.w < 0.5 || dest.h < 0.5 {
        return Err(RenderError::Pdfium("the area is too small".into()));
    }
    let geom = Geom::of(b, p);
    let (kx, ky) = (dest.w / source.w, dest.h / source.h);
    if let Some(g) = picture_grid(b, p, &geom, source) {
        let (w, h) = g.count(g.snap(source));
        if (w as f32) * (h as f32) <= COPY_MAX_PIXELS {
            // Take whole pixels of the picture, one to one, and put them back
            // on the same grid when the size is unchanged, so they line up
            // with the pixels around them.
            let src = g.snap(source);
            let mut dst = PageRect { x: dest.x + (src.x - source.x) * kx, y: dest.y + (src.y - source.y) * ky, w: src.w * kx, h: src.h * ky };
            if (kx - 1.0).abs() < 0.01 && (ky - 1.0).abs() < 0.01 {
                dst = PageRect { x: g.snap_x(dst.x), y: g.snap_y(dst.y), w: src.w, h: src.h };
            }
            let bitmap = render_exact(b, p, src, w, h, Some(&g))?;
            return place_patch(b, doc, p, &geom, shape, dst, (bitmap, w, h), feather / g.px, redact);
        }
    }
    // Drawn content: copy the drawing itself where we can.
    if !redact && copy_vector(b, doc, p, index, &geom, shape, source, dest, feather)? {
        return Ok(());
    }
    // Otherwise enough pixels that the copy stays sharp when zoomed in.
    let scale = budget_scale(VECTOR_SCALE * kx.max(ky).max(1.0), source.w, source.h);
    let (bitmap, w, h) = render_area(b, p, source, scale)?;
    place_patch(b, doc, p, &geom, shape, dest, (bitmap, w, h), feather * w as f32 / source.w, redact)
}

const PAGEOBJ_FORM: c_int = 5;
const FILL_WINDING: c_int = 2;
const ANNOT_LINK: c_int = 2;
const ANNOT_POPUP: c_int = 16;

/// Whether `obj`, or anything inside it if it is a group, is a picture.
fn holds_picture(b: &dyn PdfiumLibraryBindings, obj: FPDF_PAGEOBJECT, depth: u32) -> bool {
    match unsafe { b.FPDFPageObj_GetType(obj) } {
        PAGEOBJ_IMAGE => true,
        PAGEOBJ_FORM if depth < 8 => {
            let n = unsafe { b.FPDFFormObj_CountObjects(obj) }.max(0);
            (0..n).any(|i| {
                let o = unsafe { b.FPDFFormObj_GetObject(obj, i as c_ulong) };
                !o.is_null() && holds_picture(b, o, depth + 1)
            })
        }
        _ => false,
    }
}

/// `r` on the shown page as a PDF user-space box: (left, bottom, right, top).
fn pdf_box(geom: &Geom, r: PageRect) -> (f32, f32, f32, f32) {
    let (ax, ay) = geom.to_pdf(r.x, r.y);
    let (bx, by) = geom.to_pdf(r.x + r.w, r.y + r.h);
    (ax.min(bx), ay.min(by), ax.max(bx), ay.max(by))
}

/// Copies `source` to `dest` as the page's own drawing, so text stays text
/// and lines stay lines, as sharp as the original at any zoom. Returns false,
/// having changed nothing, where that can't be done faithfully: a page with
/// pictures (the copy would carry a second copy of each), or annotations such
/// as filled-in fields over the area. Those areas are copied as pixels.
#[allow(clippy::too_many_arguments)]
fn copy_vector(
    b: &dyn PdfiumLibraryBindings,
    doc: FPDF_DOCUMENT,
    p: FPDF_PAGE,
    index: c_int,
    geom: &Geom,
    shape: &AreaShape,
    source: PageRect,
    dest: PageRect,
    feather: f32,
) -> Result<bool> {
    let n = unsafe { b.FPDFPage_CountObjects(p) };
    if (0..n).any(|i| {
        let o = unsafe { b.FPDFPage_GetObject(p, i) };
        !o.is_null() && holds_picture(b, o, 0)
    }) {
        return Ok(false);
    }
    let (sl, sb, sr, st) = pdf_box(geom, source);
    for i in 0..unsafe { b.FPDFPage_GetAnnotCount(p) } {
        let a = unsafe { b.FPDFPage_GetAnnot(p, i) };
        if a.is_null() {
            continue;
        }
        let kind = unsafe { b.FPDFAnnot_GetSubtype(a) } as c_int;
        let mut r = FS_RECTF { left: 0.0, bottom: 0.0, right: 0.0, top: 0.0 };
        let got = unsafe { b.FPDFAnnot_GetRect(a, &mut r) } != 0;
        unsafe { b.FPDFPage_CloseAnnot(a) };
        let (l, rt) = (r.left.min(r.right), r.left.max(r.right));
        let (bt, t) = (r.bottom.min(r.top), r.bottom.max(r.top));
        if got && kind != ANNOT_LINK && kind != ANNOT_POPUP && l < sr && rt > sl && bt < st && t > sb {
            return Ok(false);
        }
    }
    let (sw, sh) = (sr - sl, st - sb);
    // Snapshot the page as a group in a scratch document, then put it on a
    // scratch page the size of the source area: a group made from that page
    // shows only what lies inside the area.
    let scratch = unsafe { b.FPDF_CreateNewDocument() };
    if scratch.is_null() {
        return Ok(false);
    }
    let made = (|| {
        let x1 = unsafe { b.FPDF_NewXObjectFromPage(scratch, doc, index) };
        if x1.is_null() {
            return None;
        }
        let whole = unsafe { b.FPDF_NewFormObjectFromXObject(x1) };
        unsafe { b.FPDF_CloseXObject(x1) };
        if whole.is_null() {
            return None;
        }
        let tp = unsafe { b.FPDFPage_New(scratch, 0, sw as f64, sh as f64) };
        if tp.is_null() {
            unsafe { b.FPDFPageObj_Destroy(whole) };
            return None;
        }
        let m = FS_MATRIX { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: -sl, f: -sb };
        let ok = unsafe { b.FPDFPageObj_SetMatrix(whole, &m) } != 0;
        unsafe { b.FPDFPage_InsertObject(tp, whole) };
        let ok = ok && unsafe { b.FPDFPage_GenerateContent(tp) } != 0;
        unsafe { b.FPDF_ClosePage(tp) };
        if !ok {
            return None;
        }
        let x2 = unsafe { b.FPDF_NewXObjectFromPage(doc, scratch, 0) };
        if x2.is_null() {
            return None;
        }
        let part = unsafe { b.FPDF_NewFormObjectFromXObject(x2) };
        unsafe { b.FPDF_CloseXObject(x2) };
        (!part.is_null()).then_some(part)
    })();
    unsafe { b.FPDF_CloseDocument(scratch) };
    let Some(part) = made else { return Ok(false) };

    // For a shape other than a plain rectangle, keep what was at the
    // destination outside the shape: a picture of it, see-through inside.
    let plain = matches!(shape, AreaShape::Rect) && feather < 0.01;
    let frame = if plain {
        None
    } else {
        let scale = budget_scale(VECTOR_SCALE, dest.w, dest.h);
        let made = render_area(b, p, dest, scale).and_then(|(bm, w, h)| {
            unsafe {
                let buf = b.FPDFBitmap_GetBuffer(bm) as *mut u8;
                let stride = b.FPDFBitmap_GetStride(bm) as usize;
                let soft = feather * w as f32 / dest.w;
                for y in 0..h as usize {
                    // SAFETY: the bitmap is h rows of `stride` bytes, 4 bytes a pixel.
                    let row = std::slice::from_raw_parts_mut(buf.add(y * stride), w as usize * 4);
                    for x in 0..w as usize {
                        let inside = shape.coverage(x as f32 + 0.5, y as f32 + 0.5, w as f32, h as f32, soft);
                        row[x * 4 + 3] = ((1.0 - inside) * 255.0).round() as u8;
                    }
                }
            }
            image_over(b, doc, geom, bm, dest)
        });
        match made {
            Ok(img) => Some(img),
            Err(e) => {
                unsafe { b.FPDFPageObj_Destroy(part) };
                return Err(e);
            }
        }
    };
    let (dl, db, dr, dt) = pdf_box(geom, dest);
    let m = FS_MATRIX { a: (dr - dl) / sw, b: 0.0, c: 0.0, d: (dt - db) / sh, e: dl, f: db };
    // The copy brings its paper too: white under it, so it hides what was at
    // the destination just as the source area shows nothing behind it.
    let paper = unsafe { b.FPDFPageObj_CreateNewRect(dl, db, dr - dl, dt - db) };
    unsafe {
        if !paper.is_null() {
            b.FPDFPageObj_SetFillColor(paper, 255, 255, 255, 255);
            b.FPDFPath_SetDrawMode(paper, FILL_WINDING, 0);
            b.FPDFPage_InsertObject(p, paper);
        }
        b.FPDFPageObj_SetMatrix(part, &m);
        b.FPDFPage_InsertObject(p, part);
        if let Some(img) = frame {
            b.FPDFPage_InsertObject(p, img);
        }
    }
    if unsafe { b.FPDFPage_GenerateContent(p) } == 0 {
        return Err(RenderError::Pdfium("could not write the page".into()));
    }
    Ok(true)
}

/// Covers `dest` with `patches` repeated (see [`crate::patch`]), removing
/// what the cover hides.
fn cover_area(
    b: &dyn PdfiumLibraryBindings,
    doc: FPDF_DOCUMENT,
    p: FPDF_PAGE,
    shape: &AreaShape,
    dest: PageRect,
    patches: &[PageRect],
    soft: f32,
) -> Result<()> {
    if dest.w < 0.5 || dest.h < 0.5 || patches.is_empty() || patches.iter().any(|r| r.w < 0.5 || r.h < 0.5) {
        return Err(RenderError::Pdfium("the area or a patch is too small".into()));
    }
    if patches.len() > 16 {
        return Err(RenderError::Pdfium("use at most 16 patches".into()));
    }
    let geom = Geom::of(b, p);
    // On a scan, work in the scan's own pixels so the patches carry its grain
    // unchanged; elsewhere, at a fine fixed scale.
    let grid = picture_grid(b, p, &geom, dest).filter(|g| {
        let (w, h) = g.count(g.snap(dest));
        (w as f32) * (h as f32) <= COPY_MAX_PIXELS
    });
    let (dest, w, h) = match grid {
        Some(g) => {
            let d = g.snap(dest);
            let (w, h) = g.count(d);
            (d, w, h)
        }
        None => {
            let scale = budget_scale(VECTOR_SCALE, dest.w, dest.h);
            (dest, (dest.w * scale).round().max(1.0) as c_int, (dest.h * scale).round().max(1.0) as c_int)
        }
    };
    let (sx, sy) = (w as f32 / dest.w, h as f32 / dest.h);
    let mut pictures: Vec<(usize, usize, Vec<u8>)> = Vec::new();
    for &r in patches {
        // A patch bigger than the area is only used up to the area's size.
        let r = PageRect { w: r.w.min(dest.w), h: r.h.min(dest.h), ..r };
        let (r, pw, ph) = match grid {
            Some(g) => {
                let r = g.snap(r);
                let (pw, ph) = g.count(r);
                (r, pw.min(w), ph.min(h))
            }
            None => (r, (r.w * sx).round().max(1.0) as c_int, (r.h * sy).round().max(1.0) as c_int),
        };
        let r = PageRect { w: pw as f32 / sx, h: ph as f32 / sy, ..r };
        let bm = render_exact(b, p, r, pw, ph, grid.as_ref())?;
        let mut px = vec![0u8; pw as usize * ph as usize * 4];
        unsafe {
            let buf = b.FPDFBitmap_GetBuffer(bm) as *const u8;
            let stride = b.FPDFBitmap_GetStride(bm) as usize;
            for y in 0..ph as usize {
                // SAFETY: the bitmap is ph rows of `stride` bytes, 4 bytes a pixel.
                let row = std::slice::from_raw_parts(buf.add(y * stride), pw as usize * 4);
                px[y * pw as usize * 4..][..pw as usize * 4].copy_from_slice(row);
            }
            b.FPDFBitmap_Destroy(bm);
        }
        pictures.push((pw as usize, ph as usize, px));
    }
    let list: Vec<crate::patch::Patch> = pictures.iter().map(|(w, h, px)| crate::patch::Patch { width: *w, height: *h, pixels: px }).collect();
    let seam = (crate::patch::seam_width(soft) * sx).round() as usize;
    let filled = crate::patch::tile(&list, w as usize, h as usize, seam);
    let bitmap = unsafe { b.FPDFBitmap_Create(w, h, 1) };
    if bitmap.is_null() {
        return Err(RenderError::Pdfium("not enough memory to cover that area".into()));
    }
    unsafe {
        let buf = b.FPDFBitmap_GetBuffer(bitmap) as *mut u8;
        let stride = b.FPDFBitmap_GetStride(bitmap) as usize;
        for y in 0..h as usize {
            // SAFETY: as above.
            let row = std::slice::from_raw_parts_mut(buf.add(y * stride), w as usize * 4);
            row.copy_from_slice(&filled[y * w as usize * 4..][..w as usize * 4]);
        }
    }
    place_patch(b, doc, p, &geom, shape, dest, (bitmap, w, h), soft * sx, true)
}

/// Cuts `shape` out of a w × h BGRA picture (softening its edge by `soft`
/// pixels), optionally removes what it will hide, and places it over
/// `dest`. Takes over the bitmap.
#[allow(clippy::too_many_arguments)]
fn place_patch(
    b: &dyn PdfiumLibraryBindings,
    doc: FPDF_DOCUMENT,
    p: FPDF_PAGE,
    geom: &Geom,
    shape: &AreaShape,
    dest: PageRect,
    (bitmap, w, h): (FPDF_BITMAP, c_int, c_int),
    soft: f32,
    redact: bool,
) -> Result<()> {
    // Cut the shape out: everything outside it becomes see-through. Note the
    // patch's average colour, for wiping pictures under a cover.
    let mut sum = [0f64; 4];
    unsafe {
        let buf = b.FPDFBitmap_GetBuffer(bitmap) as *mut u8;
        let stride = b.FPDFBitmap_GetStride(bitmap) as usize;
        let soft = soft.max(0.0);
        for y in 0..h as usize {
            // SAFETY: the bitmap is h rows of `stride` bytes, 4 bytes a pixel.
            let row = std::slice::from_raw_parts_mut(buf.add(y * stride), w as usize * 4);
            for x in 0..w as usize {
                let cover = shape.coverage(x as f32 + 0.5, y as f32 + 0.5, w as f32, h as f32, soft);
                row[x * 4 + 3] = (cover * 255.0).round() as u8;
                for c in 0..3 {
                    sum[c] += row[x * 4 + c] as f64 * cover as f64;
                }
                sum[3] += cover as f64;
            }
        }
    }
    if redact {
        let n = sum[3].max(1e-9);
        // BGRA order in the bitmap.
        let fill = [(sum[2] / n).round() as u8, (sum[1] / n).round() as u8, (sum[0] / n).round() as u8];
        if let Err(e) = remove_covered(b, doc, p, geom, &Cover { shape, dest, touch: false }, fill) {
            unsafe { b.FPDFBitmap_Destroy(bitmap) };
            return Err(e);
        }
    }
    let img = image_over(b, doc, geom, bitmap, dest)?;
    unsafe { b.FPDFPage_InsertObject(p, img) };
    if unsafe { b.FPDFPage_GenerateContent(p) } == 0 {
        return Err(RenderError::Pdfium("could not write the page".into()));
    }
    Ok(())
}

/// The shaped area a cover hides, on the shown page.
struct Cover<'a> {
    shape: &'a AreaShape,
    dest: PageRect,
    /// Counts a letter as hidden when its box touches the area at all, as
    /// a redaction needs, rather than when the area covers most of it.
    touch: bool,
}

impl Cover<'_> {
    /// Whether shown point (x, y) is inside the shape.
    fn hides(&self, x: f32, y: f32) -> bool {
        let d = self.dest;
        x >= d.x && y >= d.y && x <= d.x + d.w && y <= d.y + d.h && self.shape.coverage(x - d.x, y - d.y, d.w, d.h, 0.0) >= 0.5
    }

    /// Whether a shown box is hidden enough to count: its centre or any of
    /// four points a quarter of the way in from its corners.
    fn hides_box(&self, r: PageRect) -> bool {
        if self.touch {
            let d = self.dest;
            return r.x < d.x + d.w && r.x + r.w > d.x && r.y < d.y + d.h && r.y + r.h > d.y;
        }
        let (qx, qy) = (r.w * 0.25, r.h * 0.25);
        [(r.x + r.w * 0.5, r.y + r.h * 0.5), (r.x + qx, r.y + qy), (r.x + r.w - qx, r.y + qy), (r.x + qx, r.y + r.h - qy), (r.x + r.w - qx, r.y + r.h - qy)]
            .iter()
            .any(|&(x, y)| self.hides(x, y))
    }
}

const PAGEOBJ_IMAGE: c_int = 3;
const TEXT_INVISIBLE: c_int = 3;
const BITMAP_GRAY: c_int = 1;
const BITMAP_BGR: c_int = 2;
const BITMAP_BGRX: c_int = 3;
const BITMAP_BGRA: c_int = 4;

/// One letter of a text object, as the text page reports it.
struct Letter {
    ch: char,
    /// Baseline start, PDF user space.
    origin: (f32, f32),
    /// Tight box on the shown page.
    shown: PageRect,
    hidden: bool,
}

/// Removes from the page what a cover hides, so it can't be found, selected
/// or copied any more: letters under it come out of their text objects
/// (the letters around them stay where they were, one object a letter), and
/// pixels of pictures under it are painted over with `fill`.
fn remove_covered(b: &dyn PdfiumLibraryBindings, doc: FPDF_DOCUMENT, p: FPDF_PAGE, geom: &Geom, cover: &Cover, fill: [u8; 3]) -> Result<()> {
    let count = unsafe { b.FPDFPage_CountObjects(p) };
    let top: Vec<FPDF_PAGEOBJECT> = (0..count).map(|i| unsafe { b.FPDFPage_GetObject(p, i) }).collect();

    // Text: group the page's letters by the object that draws them.
    let tp = unsafe { b.FPDFText_LoadPage(p) };
    if tp.is_null() {
        return Err(RenderError::Pdfium("could not read the page's text".into()));
    }
    let mut groups: Vec<(FPDF_PAGEOBJECT, Vec<Letter>)> = Vec::new();
    let n = unsafe { b.FPDFText_CountChars(tp) };
    for i in 0..n {
        if unsafe { b.FPDFText_IsGenerated(tp, i) } == 1 {
            continue;
        }
        let obj = unsafe { b.FPDFText_GetTextObject(tp, i) };
        if obj.is_null() {
            continue;
        }
        let ch = char::from_u32(unsafe { b.FPDFText_GetUnicode(tp, i) }).unwrap_or('\u{FFFD}');
        let (mut l, mut r, mut bo, mut t) = (0.0, 0.0, 0.0, 0.0);
        let (mut ox, mut oy) = (0.0, 0.0);
        unsafe {
            b.FPDFText_GetCharBox(tp, i, &mut l, &mut r, &mut bo, &mut t);
            b.FPDFText_GetCharOrigin(tp, i, &mut ox, &mut oy);
        }
        let shown = geom.rect_from_pdf(l as f32, bo as f32, r as f32, t as f32);
        let hidden = cover.hides_box(shown);
        let letter = Letter { ch, origin: (ox as f32, oy as f32), shown, hidden };
        match groups.iter_mut().find(|(o, _)| *o == obj) {
            Some((_, v)) => v.push(letter),
            None => groups.push((obj, vec![letter])),
        }
    }
    unsafe { b.FPDFText_ClosePage(tp) };
    groups.retain(|(_, v)| v.iter().any(|l| l.hidden));
    if groups.iter().any(|(o, _)| !top.contains(o)) {
        return Err(RenderError::Pdfium(
            "some of the covered text is inside a grouped part of this page that can't be edited yet, so nothing was changed".into(),
        ));
    }

    // Build every replacement first, so a failure leaves the page as it was.
    // Each object's replacements go where it was in the page's drawing order,
    // which is also the order its text is read and copied in.
    let mut made: Vec<FPDF_PAGEOBJECT> = Vec::new();
    let mut spans: Vec<(usize, std::ops::Range<usize>)> = Vec::new();
    let undo = |made: &[FPDF_PAGEOBJECT]| {
        for &o in made {
            unsafe { b.FPDFPageObj_Destroy(o) };
        }
    };
    for (obj, letters) in &groups {
        let at = top.iter().position(|o| o == obj).unwrap_or(top.len());
        let first = made.len();
        let font = unsafe { b.FPDFTextObj_GetFont(*obj) };
        let mut size = 0.0;
        unsafe { b.FPDFTextObj_GetFontSize(*obj, &mut size) };
        let mut m = FS_MATRIX { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };
        let (mut fr, mut fg, mut fb, mut fa) = (0, 0, 0, 255);
        let (mut sr, mut sg, mut sb, mut sa) = (0, 0, 0, 255);
        let mode = unsafe {
            b.FPDFPageObj_GetMatrix(*obj, &mut m);
            b.FPDFPageObj_GetFillColor(*obj, &mut fr, &mut fg, &mut fb, &mut fa);
            b.FPDFPageObj_GetStrokeColor(*obj, &mut sr, &mut sg, &mut sb, &mut sa);
            b.FPDFTextObj_GetTextRenderMode(*obj)
        };
        for l in letters.iter().filter(|l| !l.hidden && !l.ch.is_whitespace()) {
            // A letter the font can't set again by its character (some
            // embedded fonts) is kept as a small picture of itself instead.
            let as_text = (!font.is_null() && size > 0.0)
                .then(|| unsafe { b.FPDFPageObj_CreateTextObj(doc, font, size) })
                .filter(|o| !o.is_null())
                .and_then(|o| {
                    let wide = utf16z(&l.ch.to_string());
                    let at = FS_MATRIX { e: l.origin.0, f: l.origin.1, ..m };
                    let (mut x0, mut y0, mut x1, mut y1) = (0.0, 0.0, 0.0, 0.0);
                    unsafe {
                        b.FPDFText_SetText(o, wide.as_ptr());
                        b.FPDFPageObj_SetFillColor(o, fr, fg, fb, fa);
                        b.FPDFPageObj_SetStrokeColor(o, sr, sg, sb, sa);
                        b.FPDFTextObj_SetTextRenderMode(o, mode);
                        b.FPDFPageObj_SetMatrix(o, &at);
                        b.FPDFPageObj_GetBounds(o, &mut x0, &mut y0, &mut x1, &mut y1);
                    }
                    let got = geom.rect_from_pdf(x0, y0, x1, y1);
                    let want = l.shown;
                    let fits = want.w.max(want.h) < 0.5
                        || (got.w > 0.0 && (got.x - want.x).abs() < want.w.max(1.0) && (got.w / want.w.max(0.5)) < 3.0 && (want.w / got.w) < 3.0);
                    if fits {
                        Some(o)
                    } else {
                        unsafe { b.FPDFPageObj_Destroy(o) };
                        None
                    }
                });
            let piece = match as_text {
                Some(o) => o,
                None => {
                    let pad = 0.5;
                    let area = PageRect { x: l.shown.x - pad, y: l.shown.y - pad, w: l.shown.w + 2.0 * pad, h: l.shown.h + 2.0 * pad };
                    if mode == TEXT_INVISIBLE || area.w < 1.0 || area.h < 1.0 {
                        continue;
                    }
                    match render_area(b, p, area, COPY_SCALE).and_then(|(bm, _, _)| image_over(b, doc, geom, bm, area)) {
                        Ok(o) => o,
                        Err(e) => {
                            undo(&made);
                            return Err(e);
                        }
                    }
                }
            };
            made.push(piece);
        }
        spans.push((at, first..made.len()));
    }

    // Pictures: paint over the hidden pixels.
    let mut wiped: Vec<(FPDF_PAGEOBJECT, FPDF_BITMAP)> = Vec::new();
    let (dl, db) = geom.to_pdf(cover.dest.x, cover.dest.y + cover.dest.h);
    let (dr, dt) = geom.to_pdf(cover.dest.x + cover.dest.w, cover.dest.y);
    let (dl, dr, db, dt) = (dl.min(dr), dl.max(dr), db.min(dt), db.max(dt));
    for &obj in &top {
        if unsafe { b.FPDFPageObj_GetType(obj) } != PAGEOBJ_IMAGE {
            continue;
        }
        let (mut l, mut bo, mut r, mut t) = (0.0, 0.0, 0.0, 0.0);
        unsafe { b.FPDFPageObj_GetBounds(obj, &mut l, &mut bo, &mut r, &mut t) };
        if r <= dl || l >= dr || t <= db || bo >= dt {
            continue;
        }
        match wipe_image(b, obj, geom, cover, fill) {
            Ok(Some(bm)) => wiped.push((obj, bm)),
            Ok(None) => {}
            Err(e) => {
                undo(&made);
                for (_, bm) in wiped {
                    unsafe { b.FPDFBitmap_Destroy(bm) };
                }
                return Err(e);
            }
        }
    }

    // Apply, last object first so earlier positions stay put: each object's
    // new letters go in right after it, then it comes out (in that order, so
    // its font stays loaded).
    spans.sort_by_key(|s| std::cmp::Reverse(s.0));
    for (at, range) in spans {
        for (k, &o) in made[range].iter().enumerate() {
            unsafe {
                if b.FPDFPage_InsertObjectAtIndex(p, o, at + 1 + k) == 0 {
                    b.FPDFPage_InsertObject(p, o);
                }
            }
        }
        let obj = top[at];
        unsafe {
            if b.FPDFPage_RemoveObject(p, obj) != 0 {
                b.FPDFPageObj_Destroy(obj);
            }
        }
    }
    for (obj, bm) in wiped {
        let ok = unsafe { b.FPDFImageObj_SetBitmap(std::ptr::null_mut(), 0, obj, bm) } != 0;
        unsafe { b.FPDFBitmap_Destroy(bm) };
        if !ok {
            return Err(RenderError::Pdfium("could not change a picture under the area".into()));
        }
    }
    Ok(())
}

const NO_REDACT_ENCRYPTED: &str = "redacting a password-protected PDF isn't supported yet";
const PAGEOBJ_PATH: c_int = 2;
const PAGEOBJ_SHADING: c_int = 4;
const FILL_ALTERNATE: c_int = 1;

/// Redacts `areas` of the page (see [`EditOp::Redact`]).
fn redact(b: &dyn PdfiumLibraryBindings, doc: FPDF_DOCUMENT, p: FPDF_PAGE, areas: &[PageRect], color: [u8; 3]) -> Result<()> {
    let areas: Vec<PageRect> = areas.iter().copied().filter(|a| a.w > 0.0 && a.h > 0.0).collect();
    if areas.is_empty() {
        return Err(RenderError::Pdfium("no area to redact".into()));
    }
    let geom = Geom::of(b, p);
    let inside = |r: PageRect| {
        const SLACK: f32 = 0.5;
        areas.iter().any(|a| r.x >= a.x - SLACK && r.y >= a.y - SLACK && r.x + r.w <= a.x + a.w + SLACK && r.y + r.h <= a.y + a.h + SLACK)
    };
    let touches = |r: PageRect| areas.iter().any(|a| r.x <= a.x + a.w && r.x + r.w >= a.x && r.y <= a.y + a.h && r.y + r.h >= a.y);

    // Whatever lies wholly inside an area comes out whole: drawings,
    // shadings, groups (whose insides can't be edited one by one), pictures
    // and text.
    let count = unsafe { b.FPDFPage_CountObjects(p) };
    for i in (0..count).rev() {
        let o = unsafe { b.FPDFPage_GetObject(p, i) };
        if o.is_null() {
            continue;
        }
        let kind = unsafe { b.FPDFPageObj_GetType(o) };
        if ![PAGEOBJ_TEXT, PAGEOBJ_PATH, PAGEOBJ_IMAGE, PAGEOBJ_SHADING, PAGEOBJ_FORM].contains(&kind) {
            continue;
        }
        let (mut l, mut bo, mut r, mut t) = (0.0, 0.0, 0.0, 0.0);
        if unsafe { b.FPDFPageObj_GetBounds(o, &mut l, &mut bo, &mut r, &mut t) } == 0 {
            continue;
        }
        if inside(geom.rect_from_pdf(l, bo, r, t)) && unsafe { b.FPDFPage_RemoveObject(p, o) } != 0 {
            unsafe { b.FPDFPageObj_Destroy(o) };
        }
    }
    if unsafe { b.FPDFPage_GenerateContent(p) } == 0 {
        return Err(RenderError::Pdfium("could not write the page".into()));
    }

    // Letters that touch an area, and pixels of pictures under it.
    for &dest in &areas {
        remove_covered(b, doc, p, &geom, &Cover { shape: &AreaShape::Rect, dest, touch: true }, color)?;
        if unsafe { b.FPDFPage_GenerateContent(p) } == 0 {
            return Err(RenderError::Pdfium("could not write the page".into()));
        }
    }

    // Annotations that touch an area, with the pop-up windows of those.
    let mut gone: Vec<c_int> = Vec::new();
    for i in 0..unsafe { b.FPDFPage_GetAnnotCount(p) } {
        let a = unsafe { b.FPDFPage_GetAnnot(p, i) };
        if a.is_null() {
            continue;
        }
        let mut r = FS_RECTF { left: 0.0, bottom: 0.0, right: 0.0, top: 0.0 };
        if unsafe { b.FPDFAnnot_GetRect(a, &mut r) } != 0 {
            let shown = geom.rect_from_pdf(r.left.min(r.right), r.bottom.min(r.top), r.left.max(r.right), r.bottom.max(r.top));
            if touches(shown) {
                gone.push(i);
                let pop = unsafe { b.FPDFAnnot_GetLinkedAnnot(a, "Popup") };
                if !pop.is_null() {
                    let k = unsafe { b.FPDFPage_GetAnnotIndex(p, pop) };
                    unsafe { b.FPDFPage_CloseAnnot(pop) };
                    if k >= 0 {
                        gone.push(k);
                    }
                }
            }
        }
        unsafe { b.FPDFPage_CloseAnnot(a) };
    }
    gone.sort_unstable();
    gone.dedup();
    for &i in gone.iter().rev() {
        if unsafe { b.FPDFPage_RemoveAnnot(p, i) } == 0 {
            return Err(RenderError::Pdfium("could not remove an annotation under the area".into()));
        }
    }

    // The boxes.
    for a in &areas {
        let (l, bo, r, t) = pdf_box(&geom, *a);
        let o = unsafe { b.FPDFPageObj_CreateNewRect(l, bo, r - l, t - bo) };
        if o.is_null() {
            return Err(RenderError::Pdfium("could not draw the redaction box".into()));
        }
        unsafe {
            b.FPDFPageObj_SetFillColor(o, color[0] as _, color[1] as _, color[2] as _, 255);
            b.FPDFPath_SetDrawMode(o, FILL_ALTERNATE, 0);
            b.FPDFPage_InsertObject(p, o);
        }
    }
    if unsafe { b.FPDFPage_GenerateContent(p) } == 0 {
        return Err(RenderError::Pdfium("could not write the page".into()));
    }
    Ok(())
}

/// The picture of image object `obj` with every pixel the cover hides
/// painted `fill`, or None when no pixel is hidden.
fn wipe_image(b: &dyn PdfiumLibraryBindings, obj: FPDF_PAGEOBJECT, geom: &Geom, cover: &Cover, fill: [u8; 3]) -> Result<Option<FPDF_BITMAP>> {
    let bm = unsafe { b.FPDFImageObj_GetBitmap(obj) };
    if bm.is_null() {
        return Err(RenderError::Pdfium("could not read a picture under the area".into()));
    }
    let fail = |msg: &str| {
        unsafe { b.FPDFBitmap_Destroy(bm) };
        Err(RenderError::Pdfium(msg.into()))
    };
    let bpp = match unsafe { b.FPDFBitmap_GetFormat(bm) } {
        BITMAP_GRAY => 1,
        BITMAP_BGR => 3,
        BITMAP_BGRX | BITMAP_BGRA => 4,
        _ => return fail("a picture under the area is stored in a way that can't be edited yet"),
    };
    let (w, h) = unsafe { (b.FPDFBitmap_GetWidth(bm), b.FPDFBitmap_GetHeight(bm)) };
    let stride = unsafe { b.FPDFBitmap_GetStride(bm) } as usize;
    let buf = unsafe { b.FPDFBitmap_GetBuffer(bm) } as *mut u8;
    let mut m = FS_MATRIX { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };
    unsafe { b.FPDFPageObj_GetMatrix(obj, &mut m) };
    let det = m.a * m.d - m.b * m.c;
    if w <= 0 || h <= 0 || det.abs() < 1e-9 || buf.is_null() {
        return fail("could not read a picture under the area");
    }
    // Which pixels can be under the cover: the cover's corners in pixel space.
    let to_px = |x: f32, y: f32| {
        let (x, y) = (x - m.e, y - m.f);
        let u = (m.d * x - m.c * y) / det;
        let v = (-m.b * x + m.a * y) / det;
        (u * w as f32, (1.0 - v) * h as f32)
    };
    let d = cover.dest;
    let corners = [(d.x, d.y), (d.x + d.w, d.y), (d.x, d.y + d.h), (d.x + d.w, d.y + d.h)].map(|(x, y)| {
        let (px, py) = geom.to_pdf(x, y);
        to_px(px, py)
    });
    let lo = |i: usize| corners.iter().map(|c| if i == 0 { c.0 } else { c.1 }).fold(f32::MAX, f32::min);
    let hi = |i: usize| corners.iter().map(|c| if i == 0 { c.0 } else { c.1 }).fold(f32::MIN, f32::max);
    let x0 = (lo(0).floor() as i64 - 1).clamp(0, w as i64) as usize;
    let x1 = (hi(0).ceil() as i64 + 1).clamp(0, w as i64) as usize;
    let y0 = (lo(1).floor() as i64 - 1).clamp(0, h as i64) as usize;
    let y1 = (hi(1).ceil() as i64 + 1).clamp(0, h as i64) as usize;
    let grey = ((fill[0] as u32 * 299 + fill[1] as u32 * 587 + fill[2] as u32 * 114) / 1000) as u8;
    let mut any = false;
    for y in y0..y1 {
        // SAFETY: the bitmap is h rows of `stride` bytes, `bpp` bytes a pixel.
        let row = unsafe { std::slice::from_raw_parts_mut(buf.add(y * stride), w as usize * bpp) };
        for x in x0..x1 {
            let (u, v) = ((x as f32 + 0.5) / w as f32, 1.0 - (y as f32 + 0.5) / h as f32);
            let (px, py) = (m.a * u + m.c * v + m.e, m.b * u + m.d * v + m.f);
            let s = geom.rect_from_pdf(px, py, px, py);
            if !cover.hides(s.x, s.y) {
                continue;
            }
            any = true;
            let px = &mut row[x * bpp..x * bpp + bpp];
            if bpp == 1 {
                px[0] = grey;
            } else {
                px[0] = fill[2];
                px[1] = fill[1];
                px[2] = fill[0];
                if bpp == 4 {
                    px[3] = 255;
                }
            }
        }
    }
    if !any {
        unsafe { b.FPDFBitmap_Destroy(bm) };
        return Ok(None);
    }
    Ok(Some(bm))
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
    pub(crate) fn of(b: &dyn PdfiumLibraryBindings, p: FPDF_PAGE) -> Self {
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

/// Writes `bytes` to `path` through a temporary file in the same folder, so
/// a failed write never leaves a half-written file behind.
///
/// The temporary name is unique to this save, so two saves running at once
/// (two windows, or the tests) never write into each other's file. The data is
/// flushed to disk before the swap. On Windows a file that was just written is
/// often held open for a moment by a virus scanner or the search indexer, which
/// makes the swap fail with "access denied"; it is tried again for a short
/// while before giving up.
fn write_atomically(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);

    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "document.pdf".into());
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_file_name(format!(".{name}.{}-{n}.pe-saving", std::process::id()));
    let io = |e: std::io::Error| RenderError::Pdfium(format!("could not write {}: {e}", path.display()));

    let written = std::fs::File::create(&tmp).and_then(|mut f| {
        f.write_all(bytes)?;
        f.sync_all()
    });
    if let Err(e) = written {
        let _ = std::fs::remove_file(&tmp);
        return Err(io(e));
    }

    let mut tries = 0;
    loop {
        match std::fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(_) if cfg!(windows) && tries < 20 => {
                tries += 1;
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            Err(e) => {
                let _ = std::fs::remove_file(&tmp);
                return Err(io(e));
            }
        }
    }
}

/// Page indices (from 0) for a range such as `1-3,5` counted from 1, among
/// `count` pages. An empty range means all of them.
pub(crate) fn parse_range(range: &str, count: usize) -> Result<Vec<usize>> {
    let bad = || RenderError::Pdfium(format!("\"{range}\" isn't a page range like 1-3,5 within 1-{count}"));
    if range.trim().is_empty() {
        return Ok((0..count).collect());
    }
    let mut out = Vec::new();
    for part in range.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (a, z) = match part.split_once('-') {
            Some((a, z)) => (a.trim(), z.trim()),
            None => (part, part),
        };
        let a: usize = a.parse().map_err(|_| bad())?;
        let z: usize = if z.is_empty() { count } else { z.parse().map_err(|_| bad())? };
        if a == 0 || z == 0 || a > count || z > count {
            return Err(bad());
        }
        if a <= z { out.extend(a - 1..z) } else { out.extend((z - 1..a).rev()) }
    }
    if out.is_empty() { Err(bad()) } else { Ok(out) }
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
