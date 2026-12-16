//! The render worker. Owns the PDFium instance and every document handle.
//! Runs on a thread, either in the app's process or inside the isolated host.

use crate::edit::{Geom, Session};
use crate::library::find_pdfium_library;
use crate::protocol::{Busy, Call, Reply, Source};
use crate::{
    Comment, DocId, FieldKind, FormField, DocInfo, EditState, Link, LinkTarget, OutlineItem, PageRect, PageSize, RenderError, Result,
    RgbaImage, SearchHit, TextChar, TextRun, Paragraph, TileKey, TileResult,
};
use crossbeam_channel::{Receiver, Sender};
use pdfium_render::prelude::*;
use pe_core::Rotation;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};

/// How many loaded pages to keep open. Loading a page parses its content
/// stream, so tiles of the same page reuse one handle.
const PAGE_CACHE: usize = 12;

pub(crate) enum Msg {
    Call { id: u64, call: Call, reply: Sender<(u64, Reply)> },
    Close { doc: DocId },
    Tiles { handle: u64, keys: Vec<TileKey>, generation: u64, results: Sender<TileResult> },
    Generation { handle: u64, generation: u64 },
}

/// Extra behaviour used by the isolated host.
#[derive(Default)]
pub(crate) struct Hooks {
    /// Told what the worker is about to do, so a crash can be attributed.
    pub busy: Option<Box<dyn Fn(Busy) + Send>>,
    /// Whether the crash test calls may really abort the process.
    pub allow_crash: bool,
}

struct TileJob {
    handle: u64,
    key: TileKey,
    generation: u64,
    results: Sender<TileResult>,
}

struct OpenDoc<'a> {
    doc: PdfDocument<'a>,
    sizes: Vec<PageSize>,
    path: Option<PathBuf>,
    /// Where the document came from, kept so an edit session can start
    /// from the original bytes. `None` once the session has taken them.
    source: Option<Source>,
    password: Option<String>,
    /// Present once the document has been edited or saved.
    session: Option<Session<'a>>,
}

struct State<'a> {
    pdfium: &'a Pdfium,
    docs: HashMap<DocId, OpenDoc<'a>>,
    /// Most recently used last.
    pages: VecDeque<((DocId, usize), PdfPage<'a>)>,
    next_id: u64,
    crash_on_page: Option<usize>,
    allow_crash: bool,
}

pub(crate) fn run(library: Option<PathBuf>, rx: Receiver<Msg>, ready: Sender<Result<()>>, hooks: Hooks) {
    let lib = library.or_else(find_pdfium_library);
    let bindings = match &lib {
        Some(p) => Pdfium::bind_to_library(p),
        None => Pdfium::bind_to_system_library(),
    };
    let bindings = match bindings {
        Ok(b) => b,
        Err(e) => {
            let where_ = lib
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| "the system library path".into());
            let _ = ready.send(Err(RenderError::Library(format!("{e:?} (looked in {where_})"))));
            return;
        }
    };
    let pdfium = Pdfium::new(bindings);
    let _ = ready.send(Ok(()));

    let mut st = State {
        pdfium: &pdfium,
        docs: HashMap::new(),
        pages: VecDeque::new(),
        next_id: 1,
        crash_on_page: None,
        allow_crash: hooks.allow_crash,
    };
    let mut queue: VecDeque<TileJob> = VecDeque::new();
    let mut generations: HashMap<u64, u64> = HashMap::new();
    let busy = |b: Busy| {
        if let Some(f) = &hooks.busy {
            f(b);
        }
    };

    loop {
        // Handle every waiting message before rendering the next tile, so
        // blocking calls and fresh tile requests are never stuck behind a
        // long queue of stale tiles.
        let msg = if queue.is_empty() {
            match rx.recv() {
                Ok(m) => Some(m),
                Err(_) => break,
            }
        } else {
            rx.try_recv().ok()
        };

        if let Some(msg) = msg {
            match msg {
                Msg::Call { id, call, reply } => {
                    busy(Busy::Call(id));
                    let _ = reply.send((id, st.handle(call)));
                }
                Msg::Close { doc } => {
                    st.pages.retain(|((d, _), _)| *d != doc);
                    st.docs.remove(&doc);
                    queue.retain(|j| j.key.doc != doc);
                }
                Msg::Generation { handle, generation } => {
                    let g = generations.entry(handle).or_insert(0);
                    *g = (*g).max(generation);
                    queue.retain(|j| j.handle != handle || j.generation >= *g);
                }
                Msg::Tiles { handle, keys, generation, results } => {
                    // Newest request first: push to the front in reverse so
                    // the first key ends up at the head of the queue.
                    for key in keys.into_iter().rev() {
                        queue.push_front(TileJob { handle, key, generation, results: results.clone() });
                    }
                }
            }
            continue;
        }

        if let Some(job) = queue.pop_front() {
            if job.generation < generations.get(&job.handle).copied().unwrap_or(0) {
                continue; // stale: the view has moved on
            }
            busy(Busy::Tile { handle: job.handle, key: job.key });
            if st.allow_crash && st.crash_on_page == Some(job.key.page) {
                std::process::abort();
            }
            let image = st.render_tile(&job.key).map_err(|e| e.to_string());
            let _ = job.results.send(TileResult { key: job.key, generation: job.generation, image });
        }
    }
}

fn pdfium_err(e: PdfiumError) -> RenderError {
    RenderError::Pdfium(format!("{e:?}"))
}

fn render_rotation(r: Rotation) -> PdfPageRenderRotation {
    match r.quarter_turns() {
        1 => PdfPageRenderRotation::Degrees90,
        2 => PdfPageRenderRotation::Degrees180,
        3 => PdfPageRenderRotation::Degrees270,
        _ => PdfPageRenderRotation::None,
    }
}

impl<'a> State<'a> {
    fn handle(&mut self, call: Call) -> Reply {
        let result = match call {
            Call::Open { source, password, id } => self.open(source, password.as_deref(), id).map(Reply::Opened),
            Call::PageText { doc, page } => self.page_text(doc, page).map(Reply::Text),
            Call::Search { doc, query, match_case } => self.search(doc, &query, match_case).map(Reply::Hits),
            Call::RenderPage { doc, page, scale, rotation } => {
                self.render_page(doc, page, scale, Rotation::from_quarter_turns(rotation as i32)).map(Reply::Image)
            }
            Call::PageChars { doc, page } => self.page_chars(doc, page).map(Reply::Chars),
            Call::PageLinks { doc, page } => self.page_links(doc, page).map(Reply::Links),
            Call::PageComments { doc, page } => self.page_comments(doc, page).map(Reply::Comments),
            Call::PageFields { doc, page } => self.page_fields(doc, page).map(Reply::Fields),
            Call::PageTextRuns { doc, page } => self.page_text_runs(doc, page).map(Reply::TextRuns),
            Call::PageParagraphs { doc, page } => self.page_paragraphs(doc, page).map(Reply::Paragraphs),
            Call::RenderArea { doc, page, rect, scale } => self.render_area(doc, page, rect, scale).map(Reply::Image),
            Call::SampleInfo { doc, page, rect } => self.sample_info(doc, page, rect).map(Reply::Sample),
            Call::MissingGlyphs { doc, page, index, text } => self.missing_glyphs(doc, page, index, &text).map(Reply::Missing),
            Call::Edit { doc, op } => self.edit(doc, |s| s.apply(op)),
            Call::Undo { doc } => self.edit(doc, |s| s.undo().map(|_| ())),
            Call::Redo { doc } => self.edit(doc, |s| s.redo().map(|_| ())),
            Call::ReplaceEdit { doc, index, op } => self.edit(doc, |s| s.replace(index, op)),
            Call::RemoveEdit { doc, index } => self.edit(doc, |s| s.remove(index)),
            Call::History { doc } => self
                .docs
                .get(&doc)
                .ok_or(RenderError::UnknownDocument)
                .map(|d| Reply::History(d.session.as_ref().map(|s| s.history().to_vec()).unwrap_or_default())),
            Call::Save { doc, path, mode } => self.save(doc, &path, mode).map(Reply::Saved),
            Call::SavePages { doc, pages, path } => self.session(doc).and_then(|s| s.save_pages(&pages, &path)).map(|_| Reply::Done),
            Call::Ping => Ok(Reply::Pong),
            Call::Crash => {
                if self.allow_crash {
                    std::process::abort();
                }
                Err(RenderError::Pdfium("crash test call ignored in process".into()))
            }
            Call::ArmCrashOnPage(p) => {
                self.crash_on_page = Some(p);
                Ok(Reply::Done)
            }
        };
        result.unwrap_or_else(Reply::Err)
    }

    fn open(&mut self, source: Source, password: Option<&str>, id: Option<DocId>) -> Result<DocInfo> {
        let (doc, path) = match &source {
            Source::File(p) => (self.pdfium.load_pdf_from_file(p, password), Some(p.clone())),
            Source::Bytes(b) => (self.pdfium.load_pdf_from_byte_vec(b.clone(), password), None),
        };
        let doc = doc.map_err(|e| load_err(e, password))?;
        let id = match id {
            Some(id) => {
                self.next_id = self.next_id.max(id.0 + 1);
                id
            }
            None => {
                let id = DocId(self.next_id);
                self.next_id += 1;
                id
            }
        };
        let info = doc_info(id, path.clone(), &doc)?;
        let open = OpenDoc {
            doc,
            sizes: info.page_sizes.clone(),
            path,
            source: Some(source),
            password: password.map(str::to_owned),
            session: None,
        };
        self.docs.insert(id, open);
        Ok(info)
    }

    /// The edit session of a document, started on first use.
    fn session(&mut self, doc: DocId) -> Result<&mut Session<'a>> {
        let bindings = self.pdfium.bindings();
        let d = self.docs.get_mut(&doc).ok_or(RenderError::UnknownDocument)?;
        if d.session.is_none() {
            let bytes = match d.source.take() {
                Some(Source::Bytes(b)) => b,
                Some(Source::File(p)) => std::fs::read(&p).map_err(|e| {
                    d.source = Some(Source::File(p.clone()));
                    RenderError::Pdfium(format!("could not read {} again for editing: {e}", p.display()))
                })?,
                None => return Err(RenderError::Pdfium("the document's original data is gone".into())),
            };
            // From here on the viewer reads from memory too, so the file on
            // disk is no longer held open and can be replaced by a save
            // (Windows refuses to replace an open file).
            let copy = self.pdfium.load_pdf_from_byte_vec(bytes.clone(), d.password.as_deref());
            d.session = Some(Session::new(bindings, bytes, d.password.clone())?);
            if let Ok(copy) = copy {
                d.doc = copy;
                self.pages.retain(|((id, _), _)| *id != doc);
            }
        }
        let d = self.docs.get_mut(&doc).ok_or(RenderError::UnknownDocument)?;
        Ok(d.session.as_mut().expect("just set"))
    }

    /// Runs a change on the edit session, then swaps the viewer's copy of the
    /// document for the edited one.
    fn edit(&mut self, doc: DocId, f: impl FnOnce(&mut Session<'a>) -> Result<()>) -> Result<Reply> {
        let session = self.session(doc)?;
        let changed = f(session);
        // Refresh even after a failure: an undo whose replay failed part way
        // has still changed the document.
        let (bytes, state, password) = (session.snapshot()?, session.state(), session.password().map(str::to_owned));
        let fresh = self.pdfium.load_pdf_from_byte_vec(bytes, password.as_deref()).map_err(pdfium_err)?;
        self.pages.retain(|((d, _), _)| *d != doc);
        let d = self.docs.get_mut(&doc).ok_or(RenderError::UnknownDocument)?;
        let info = doc_info(doc, d.path.clone(), &fresh)?;
        d.doc = fresh;
        d.sizes = info.page_sizes.clone();
        changed?;
        Ok(Reply::Edited(info, state))
    }

    fn save(&mut self, doc: DocId, path: &Path, mode: crate::SaveMode) -> Result<EditState> {
        let session = self.session(doc)?;
        session.save(path, mode)?;
        Ok(session.state())
    }

    /// Returns a loaded page, from the cache when possible.
    fn page(&mut self, doc: DocId, page: usize) -> Result<&PdfPage<'a>> {
        let key = (doc, page);
        if let Some(pos) = self.pages.iter().position(|(k, _)| *k == key) {
            let entry = self.pages.remove(pos).expect("position is valid");
            self.pages.push_back(entry);
        } else {
            let d = self.docs.get(&doc).ok_or(RenderError::UnknownDocument)?;
            if page >= d.sizes.len() {
                return Err(RenderError::PageOutOfRange(page));
            }
            let p = d.doc.pages().get(page as PdfPageIndex).map_err(pdfium_err)?;
            if self.pages.len() >= PAGE_CACHE {
                self.pages.pop_front();
            }
            self.pages.push_back((key, p));
        }
        Ok(&self.pages.back().expect("just pushed").1)
    }

    fn page_size(&self, doc: DocId, page: usize) -> Result<PageSize> {
        let d = self.docs.get(&doc).ok_or(RenderError::UnknownDocument)?;
        d.sizes.get(page).copied().ok_or(RenderError::PageOutOfRange(page))
    }

    /// Maps PDF user space to the page as shown, using the page's /Rotate.
    fn geom(&mut self, doc: DocId, page: usize) -> Result<Geom> {
        let size = self.page_size(doc, page)?;
        let p = self.page(doc, page)?;
        let rot = match p.rotation() {
            Ok(PdfPageRenderRotation::Degrees90) => 1,
            Ok(PdfPageRenderRotation::Degrees180) => 2,
            Ok(PdfPageRenderRotation::Degrees270) => 3,
            _ => 0,
        };
        Ok(Geom::new(Rotation::from_quarter_turns(rot), size.width, size.height))
    }

    fn page_text(&mut self, doc: DocId, page: usize) -> Result<String> {
        // Built from the characters rather than `all()`, which clips to the
        // page box as shown and so loses text on rotated pages.
        let p = self.page(doc, page)?;
        let text = p.text().map_err(pdfium_err)?;
        Ok(text.chars().iter().filter_map(|c| c.unicode_char()).collect())
    }

    fn page_chars(&mut self, doc: DocId, page: usize) -> Result<Vec<TextChar>> {
        let g = self.geom(doc, page)?;
        let p = self.page(doc, page)?;
        let text = p.text().map_err(pdfium_err)?;
        let chars = text.chars();
        let mut out = Vec::with_capacity(chars.len());
        for c in chars.iter() {
            let rect = c
                .loose_bounds()
                .or_else(|_| c.tight_bounds())
                .map(|b| shown(&g, b))
                .unwrap_or(PageRect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 });
            out.push(TextChar {
                ch: c.unicode_char().unwrap_or('\u{FFFD}'),
                rect,
                generated: c.is_generated().unwrap_or(false),
            });
        }
        Ok(out)
    }

    fn page_links(&mut self, doc: DocId, page: usize) -> Result<Vec<Link>> {
        let g = self.geom(doc, page)?;
        let sizes = self.docs.get(&doc).ok_or(RenderError::UnknownDocument)?.sizes.clone();
        let p = self.page(doc, page)?;
        let mut out = Vec::new();
        for link in p.links().iter() {
            let Ok(rect) = link.rect() else { continue };
            let rect = shown(&g, rect);
            let mut target = LinkTarget::Unsupported;
            if let Some(action) = link.action() {
                if let Some(uri) = action.as_uri_action() {
                    if let Ok(u) = uri.uri() {
                        target = LinkTarget::Uri(u);
                    }
                } else if let Some(local) = action.as_local_destination_action()
                    && let Ok(dest) = local.destination() {
                        target = page_target(&dest, &sizes);
                    }
            } else if let Some(dest) = link.destination() {
                target = page_target(&dest, &sizes);
            }
            out.push(Link { rect, target });
        }
        Ok(out)
    }

    fn page_comments(&mut self, doc: DocId, page: usize) -> Result<Vec<Comment>> {
        let g = self.geom(doc, page)?;
        let p = self.page(doc, page)?;
        let mut out = Vec::new();
        for annot in p.annotations().iter() {
            use PdfPageAnnotationType as T;
            let kind = match annot.annotation_type() {
                T::Text => "Text",
                T::FreeText => "FreeText",
                T::Highlight => "Highlight",
                T::Underline => "Underline",
                T::Squiggly => "Squiggly",
                T::Strikeout => "StrikeOut",
                T::Square => "Square",
                T::Circle => "Circle",
                T::Ink => "Ink",
                T::Stamp => "Stamp",
                T::Polygon => "Polygon",
                T::Polyline => "PolyLine",
                T::Line => "Line",
                T::Caret => "Caret",
                T::FileAttachment => "FileAttachment",
                _ => continue,
            };
            let text = annot.contents().unwrap_or_default();
            if text.trim().is_empty() {
                continue;
            }
            let Ok(rect) = annot.bounds() else { continue };
            let author = annot.creator().filter(|a| !a.trim().is_empty());
            out.push(Comment { rect: shown(&g, rect), kind: kind.to_owned(), text, author });
        }
        Ok(out)
    }

    fn missing_glyphs(&mut self, doc: DocId, page: usize, index: usize, text: &str) -> Result<String> {
        let p = self.page(doc, page)?;
        let objects = p.objects();
        let obj = objects.get(index).map_err(|e| RenderError::Pdfium(format!("no object {index} on page {}: {e:?}", page + 1)))?;
        let t = obj.as_text_object().ok_or_else(|| RenderError::Pdfium(format!("object {index} on page {} is not text", page + 1)))?;
        let font = t.font();
        if !font.is_embedded().unwrap_or(false) {
            return Ok(String::new());
        }
        let wanted = |c: &char| !c.is_whitespace();
        // Best: ask the font program itself which letters it has.
        let data: Vec<u8> = font.data().unwrap_or_default();
        if let Some(has) = glyph_lookup(&data) {
            let mut missing: Vec<char> = text.chars().filter(wanted).filter(|c| !has(*c)).collect();
            missing.dedup();
            return Ok(missing.into_iter().collect());
        }
        // Otherwise: letters already drawn in this font on the page are safe.
        let name = font.name();
        let mut seen = String::new();
        for o in objects.iter() {
            if let Some(other) = o.as_text_object()
                && other.font().name() == name
            {
                seen.push_str(&other.text());
            }
        }
        let mut missing: Vec<char> = text.chars().filter(wanted).filter(|c| !seen.contains(*c)).collect();
        missing.sort_unstable();
        missing.dedup();
        Ok(missing.into_iter().collect())
    }

    fn render_area(&mut self, doc: DocId, page: usize, rect: PageRect, scale: f32) -> Result<RgbaImage> {
        let (w, h) = self.display_pixels(doc, page, scale, Rotation::NONE)?;
        let x0 = ((rect.x * scale).floor().max(0.0) as u32).min(w.saturating_sub(1));
        let y0 = ((rect.y * scale).floor().max(0.0) as u32).min(h.saturating_sub(1));
        let tw = ((rect.w * scale).ceil().max(1.0) as u32).min(w - x0).min(4096);
        let th = ((rect.h * scale).ceil().max(1.0) as u32).min(h - y0).min(4096);
        self.render_region(doc, page, Rotation::NONE, w, h, x0, y0, tw, th)
    }

    /// What lies under a sample: text objects (with their fonts) and the
    /// resolution of a scanned picture.
    fn sample_info(&mut self, doc: DocId, page: usize, rect: PageRect) -> Result<crate::smart::SampleInfo> {
        let g = self.geom(doc, page)?;
        let p = self.page(doc, page)?;
        let overlap = |r: PageRect| {
            let w = (r.x + r.w).min(rect.x + rect.w) - r.x.max(rect.x);
            let h = (r.y + r.h).min(rect.y + rect.h) - r.y.max(rect.y);
            if w <= 0.0 || h <= 0.0 { 0.0 } else { w * h / (r.w * r.h).max(1e-3) }
        };
        let mut info = crate::smart::SampleInfo::default();
        let mut best_area = 0.0f32;
        for obj in p.objects().iter() {
            let Ok(q) = obj.bounds() else { continue };
            let r = shown(&g, q.to_rect());
            if let Some(t) = obj.as_text_object() {
                let text = t.text();
                if text.trim().is_empty() || overlap(r) < 0.5 || info.runs.len() >= 64 {
                    continue;
                }
                let font = t.font();
                let embedded = font.is_embedded().unwrap_or(false);
                // One copy of each font program is enough.
                let name = strip_subset_tag(font.name());
                let data = if embedded && !info.runs.iter().any(|r: &crate::smart::SampleRun| r.font == name && !r.data.is_empty()) {
                    font.data().ok().filter(|d| d.len() < 16 << 20).unwrap_or_default()
                } else {
                    Vec::new()
                };
                let color = obj.fill_color().map_or([0, 0, 0], |c| [c.red(), c.green(), c.blue()]);
                let visible = t.render_mode() != PdfPageTextRenderMode::Invisible;
                info.runs.push(crate::smart::SampleRun { text, font: name, size: t.scaled_font_size().value, color, data, visible });
            } else if let Some(i) = obj.as_image_object() {
                // The scan: the biggest picture under the sample's middle.
                let (cx, cy) = (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0);
                if cx < r.x || cy < r.y || cx > r.x + r.w || cy > r.y + r.h || r.w * r.h <= best_area {
                    continue;
                }
                if let (Ok(pw), Ok(ph)) = (i.width(), i.height()) {
                    let dpi = ((pw as f32 * ph as f32) / (r.w * r.h).max(1e-3)).sqrt() * 72.0;
                    if dpi.is_finite() && dpi > 20.0 {
                        best_area = r.w * r.h;
                        info.native_dpi = Some(dpi.min(2400.0));
                    }
                }
            }
        }
        // The words, in reading order, from the page's text layer.
        let chars = self.page_chars(doc, page)?;
        let mut last_y: Option<f32> = None;
        for c in chars {
            let (cx, cy) = (c.rect.x + c.rect.w / 2.0, c.rect.y + c.rect.h / 2.0);
            if c.rect.w <= 0.0 || cx < rect.x || cy < rect.y || cx > rect.x + rect.w || cy > rect.y + rect.h {
                continue;
            }
            if c.ch == '\r' || c.ch == '\n' {
                continue;
            }
            if let Some(y) = last_y
                && (cy - y).abs() > c.rect.h * 0.6
                && !info.text.ends_with('\n')
            {
                info.text.push('\n');
            }
            last_y = Some(cy);
            info.text.push(c.ch);
        }
        Ok(info)
    }

    fn page_paragraphs(&mut self, doc: DocId, page: usize) -> Result<Vec<Paragraph>> {
        let g = self.geom(doc, page)?;
        let p = self.page(doc, page)?;
        let mut pieces = Vec::new();
        for (index, obj) in p.objects().iter().enumerate() {
            let Some(t) = obj.as_text_object() else { continue };
            let text = t.text();
            if text.trim().is_empty() {
                continue;
            }
            let Ok(q) = obj.bounds() else { continue };
            let r = q.to_rect();
            let m = t.matrix().ok();
            let (a, b, c, d, e, f) = m.map_or((1.0, 0.0, 0.0, 1.0, r.left().value, r.bottom().value), |m| {
                (m.a(), m.b(), m.c(), m.d(), m.e(), m.f())
            });
            let font = t.font();
            let color = obj.fill_color().map_or(0, |c| u32::from_be_bytes([c.red(), c.green(), c.blue(), c.alpha()]));
            pieces.push(Piece {
                index,
                text,
                font: strip_subset_tag(font.name()),
                embedded: font.is_embedded().unwrap_or(false),
                size: t.scaled_font_size().value,
                color,
                upright: a > 0.0 && d > 0.0 && b.abs() < 0.01 * a && c.abs() < 0.01 * d,
                x: e,
                y: f,
                left: r.left().value,
                right: r.right().value,
                bottom: r.bottom().value,
                top: r.top().value,
            });
        }
        Ok(group_paragraphs(&pieces)
            .into_iter()
            .map(|lines| {
                let all: Vec<&Piece> = lines.iter().flatten().map(|&i| &pieces[i]).collect();
                let (l, b, r, t) = all.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |acc, p| {
                    (acc.0.min(p.left), acc.1.min(p.bottom), acc.2.max(p.right), acc.3.max(p.top))
                });
                let mut text = String::new();
                for line in &lines {
                    let t = line_text(line.iter().map(|&i| &pieces[i]));
                    if !text.is_empty() && !text.ends_with('-') {
                        text.push(' ');
                    }
                    text.push_str(t.trim());
                }
                let first = all[0];
                Paragraph {
                    indices: all.iter().map(|p| p.index).collect(),
                    rect: shown(&g, PdfRect::new_from_values(b, l, t, r)),
                    text,
                    lines: lines.len(),
                    font: first.font.clone(),
                    size: first.size,
                    embedded: first.embedded,
                }
            })
            .collect())
    }

    fn page_text_runs(&mut self, doc: DocId, page: usize) -> Result<Vec<TextRun>> {
        let g = self.geom(doc, page)?;
        let p = self.page(doc, page)?;
        let mut out = Vec::new();
        for (index, obj) in p.objects().iter().enumerate() {
            let Some(t) = obj.as_text_object() else { continue };
            let text = t.text();
            if text.trim().is_empty() {
                continue;
            }
            let Ok(q) = obj.bounds() else { continue };
            let font = t.font();
            out.push(TextRun {
                index,
                rect: shown(&g, q.to_rect()),
                text,
                font: strip_subset_tag(font.name()),
                size: t.scaled_font_size().value,
                embedded: font.is_embedded().unwrap_or(false),
            });
        }
        Ok(out)
    }

    fn page_fields(&mut self, doc: DocId, page: usize) -> Result<Vec<FormField>> {
        let g = self.geom(doc, page)?;
        let p = self.page(doc, page)?;
        let mut out = Vec::new();
        for (index, annot) in p.annotations().iter().enumerate() {
            let Some(field) = annot.as_form_field() else { continue };
            let Ok(rect) = annot.bounds() else { continue };
            // A check box or radio button is on when its appearance state
            // (/AS) names an on state, whatever that state is called.
            let on = field.appearance_stream().is_some_and(|s| {
                let s = s.trim_start_matches('/');
                !s.is_empty() && s != "Off"
            });
            let mut f = FormField {
                index,
                name: field.name().unwrap_or_default(),
                kind: FieldKind::Unknown,
                rect: shown(&g, rect),
                value: String::new(),
                checked: false,
                options: Vec::new(),
                selected: Vec::new(),
                read_only: field.is_read_only(),
                required: field.is_required(),
            };
            let choices = |opts: &PdfFormFieldOptions<'_>, f: &mut FormField| {
                for (i, o) in opts.iter().enumerate() {
                    f.options.push(o.label().cloned().unwrap_or_default());
                    if o.is_set() {
                        f.selected.push(i);
                    }
                }
            };
            match field {
                PdfFormField::Text(t) => {
                    f.kind = FieldKind::Text { multiline: t.is_multiline(), password: t.is_password() };
                    f.value = t.value().unwrap_or_default();
                }
                PdfFormField::Checkbox(_) => {
                    f.kind = FieldKind::CheckBox;
                    f.checked = on;
                }
                PdfFormField::RadioButton(r) => {
                    f.kind = FieldKind::Radio;
                    f.checked = on;
                    f.value = r.group_value().unwrap_or_default();
                }
                PdfFormField::ComboBox(c) => {
                    f.kind = FieldKind::ComboBox { editable: c.has_editable_text_box() };
                    f.value = c.value().unwrap_or_default();
                    choices(c.options(), &mut f);
                }
                PdfFormField::ListBox(l) => {
                    f.kind = FieldKind::ListBox { multi: l.is_multiselect() };
                    f.value = l.value().unwrap_or_default();
                    choices(l.options(), &mut f);
                }
                PdfFormField::PushButton(_) => f.kind = FieldKind::PushButton,
                PdfFormField::Signature(_) => f.kind = FieldKind::Signature,
                _ => {}
            }
            out.push(f);
        }
        Ok(out)
    }

    fn search(&mut self, doc: DocId, query: &str, match_case: bool) -> Result<Vec<SearchHit>> {
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let count = self.docs.get(&doc).ok_or(RenderError::UnknownDocument)?.sizes.len();
        let opts = PdfSearchOptions::new().match_case(match_case);
        let mut hits = Vec::new();
        for page in 0..count {
            let g = self.geom(doc, page)?;
            let p = self.page(doc, page)?;
            let text = p.text().map_err(pdfium_err)?;
            let search = text.search(query, &opts).map_err(pdfium_err)?;
            while let Some(segments) = search.find_next() {
                let rects = segments.iter().map(|seg| shown(&g, seg.bounds())).collect();
                hits.push(SearchHit { page, rects });
            }
        }
        Ok(hits)
    }

    /// Pixel size of a page drawn at `scale` after view rotation.
    fn display_pixels(&self, doc: DocId, page: usize, scale: f32, rot: Rotation) -> Result<(u32, u32)> {
        let size = self.page_size(doc, page)?;
        let (w, h) = rot.size(size.width, size.height);
        Ok((pe_core::pixel_extent(w, scale), pe_core::pixel_extent(h, scale)))
    }

    fn render_page(&mut self, doc: DocId, page: usize, scale: f32, rot: Rotation) -> Result<RgbaImage> {
        let (w, h) = self.display_pixels(doc, page, scale, rot)?;
        self.render_region(doc, page, rot, w, h, 0, 0, w, h)
    }

    fn render_tile(&mut self, key: &TileKey) -> Result<RgbaImage> {
        let rot = Rotation::from_quarter_turns(key.rotation as i32);
        let (w, h) = self.display_pixels(key.doc, key.page, key.scale(), rot)?;
        let x0 = key.tx * key.tile_px;
        let y0 = key.ty * key.tile_px;
        if x0 >= w || y0 >= h {
            return Err(RenderError::Pdfium("tile outside page".into()));
        }
        let tw = key.tile_px.min(w - x0);
        let th = key.tile_px.min(h - y0);
        self.render_region(key.doc, key.page, rot, w, h, x0, y0, tw, th)
    }

    /// Renders the window `(x0, y0, tw, th)` of the page drawn, after view
    /// rotation, at a full size of `w` x `h` pixels.
    #[allow(clippy::too_many_arguments)]
    fn render_region(
        &mut self,
        doc: DocId,
        page: usize,
        rot: Rotation,
        w: u32,
        h: u32,
        x0: u32,
        y0: u32,
        tw: u32,
        th: u32,
    ) -> Result<RgbaImage> {
        let p = self.page(doc, page)?;
        let mut bitmap =
            PdfBitmap::empty(tw as Pixels, th as Pixels, PdfBitmapFormat::BGRA).map_err(pdfium_err)?;
        let config = PdfRenderConfig::new()
            .set_fixed_size(w as Pixels, h as Pixels)
            .set_origin(-(x0 as Pixels), -(y0 as Pixels))
            .rotate(render_rotation(rot), false)
            .set_format(PdfBitmapFormat::BGRA)
            .clear_before_rendering(true)
            .set_clear_color(PdfColor::WHITE)
            .render_form_data(true)
            .render_annotations(true);
        p.render_into_bitmap_with_config(&mut bitmap, &config).map_err(pdfium_err)?;
        Ok(RgbaImage { width: tw, height: th, pixels: bitmap.as_rgba_bytes() })
    }
}

/// Converts a PDFium rectangle (user space, origin bottom-left, y up) to the
/// page as shown.
fn shown(g: &Geom, b: PdfRect) -> PageRect {
    g.rect_from_pdf(b.left().value, b.bottom().value, b.right().value, b.top().value)
}

fn load_err(e: PdfiumError, password: Option<&str>) -> RenderError {
    match e {
        PdfiumError::PdfiumLibraryInternalError(PdfiumInternalError::PasswordError) => {
            if password.is_some() {
                RenderError::WrongPassword
            } else {
                RenderError::PasswordRequired
            }
        }
        other => pdfium_err(other),
    }
}

fn doc_info(id: DocId, path: Option<PathBuf>, doc: &PdfDocument<'_>) -> Result<DocInfo> {
    let sizes: Vec<PageSize> = doc
        .pages()
        .page_sizes()
        .map_err(pdfium_err)?
        .into_iter()
        .map(|r| PageSize { width: r.width().value, height: r.height().value })
        .collect();
    let title = doc
        .metadata()
        .get(PdfDocumentMetadataTagType::Title)
        .map(|t| t.value().trim().to_owned())
        .filter(|t| !t.is_empty());
    let mut outline = Vec::new();
    if let Some(root) = doc.bookmarks().root() {
        collect_outline(root, 0, &mut outline, 0);
    }
    let signature_count = usize::from(doc.signatures().len());
    let has_form = doc.form().is_some_and(|f| f.form_type() != PdfFormType::None);
    Ok(DocInfo { id, path, page_count: sizes.len(), page_sizes: sizes, title, outline, signature_count, has_form })
}

fn page_target(dest: &PdfDestination<'_>, sizes: &[PageSize]) -> LinkTarget {
    let Ok(index) = dest.page_index() else { return LinkTarget::Unsupported };
    let page = index as usize;
    let height = sizes.get(page).map(|s| s.height).unwrap_or(0.0);
    let y = match dest.view_settings() {
        Ok(PdfDestinationViewSettings::SpecificCoordinatesAndZoom(_, y, _)) => y,
        Ok(PdfDestinationViewSettings::FitPageHorizontallyToWindow(y)) => y,
        Ok(PdfDestinationViewSettings::FitBoundsHorizontallyToWindow(y)) => y,
        _ => None,
    };
    let top = y.map(|y| (height - y.value).clamp(0.0, height));
    LinkTarget::Page { page, top }
}

fn collect_outline(node: PdfBookmark<'_>, depth: usize, out: &mut Vec<OutlineItem>, guard: usize) {
    // Walk siblings iteratively and children recursively; the guard stops
    // malformed, cyclic outlines from running forever.
    let mut cur = Some(node);
    let mut steps = 0usize;
    while let Some(b) = cur {
        if out.len() > 10_000 || guard > 64 || steps > 10_000 {
            return;
        }
        steps += 1;
        let page = b.destination().and_then(|d| d.page_index().ok()).map(|i| i as usize);
        out.push(OutlineItem { title: b.title().unwrap_or_default(), page, depth });
        if let Some(child) = b.first_child() {
            collect_outline(child, depth + 1, out, guard + 1);
        }
        cur = b.next_sibling();
    }
}

/// Drops the "ABCDEF+" tag that marks a font subset, if PDFium left it on.
fn strip_subset_tag(name: String) -> String {
    let b = name.as_bytes();
    if b.len() > 7 && b[6] == b'+' && b[..6].iter().all(u8::is_ascii_uppercase) { name[7..].to_owned() } else { name }
}

/// From an embedded TrueType or OpenType font, a test for whether it can
/// draw a letter. `None` when the program can't be read or has no usable
/// character map (common in subset CID fonts).
fn glyph_lookup(data: &[u8]) -> Option<impl Fn(char) -> bool + '_> {
    let face = ttf_parser::Face::parse(data, 0).ok()?;
    let cmap = face.tables().cmap?;
    let tables: Vec<_> = cmap.subtables.into_iter().collect();
    if tables.is_empty() {
        return None;
    }
    let unicode = tables.iter().any(|t| t.is_unicode());
    Some(move |c: char| {
        if unicode {
            return tables.iter().filter(|t| t.is_unicode()).any(|t| t.glyph_index(u32::from(c)).is_some_and(|g| g.0 != 0));
        }
        // Symbolic fonts map single-byte codes (sometimes shifted to 0xF000).
        let Some(code) = crate::glyphs::win_ansi(c) else { return false };
        tables.iter().any(|t| {
            [code, 0xF000 + code].into_iter().any(|k| t.glyph_index(k).is_some_and(|g| g.0 != 0))
        })
    })
}


/// A text object, as the paragraph finder sees it (PDF space, y up).
struct Piece {
    index: usize,
    text: String,
    font: String,
    embedded: bool,
    size: f32,
    color: u32,
    /// Drawn left to right, not turned or mirrored.
    upright: bool,
    /// Where its baseline starts.
    x: f32,
    y: f32,
    left: f32,
    right: f32,
    bottom: f32,
    top: f32,
}

impl Piece {
    fn same_style(&self, o: &Piece) -> bool {
        self.upright && o.upright && self.font == o.font && self.color == o.color && (self.size - o.size).abs() <= 0.05 * self.size.max(1.0)
    }
}

/// The text of one line, with a space where its pieces have a gap.
fn line_text<'a>(pieces: impl Iterator<Item = &'a Piece>) -> String {
    let mut out = String::new();
    let mut prev: Option<&Piece> = None;
    for p in pieces {
        if let Some(q) = prev
            && p.left - q.right > 0.15 * p.size
            && !out.ends_with(' ')
            && !p.text.starts_with(' ')
        {
            out.push(' ');
        }
        out.push_str(&p.text);
        prev = Some(p);
    }
    out
}

/// Groups text objects (in page order) into paragraphs of lines: pieces in
/// one style on one baseline, next to each other, make a line; lines in one
/// style, evenly spaced and starting at the same place (the first may be
/// indented) make a paragraph.
fn group_paragraphs(pieces: &[Piece]) -> Vec<Vec<Vec<usize>>> {
    let mut lines: Vec<Vec<usize>> = Vec::new();
    for (i, p) in pieces.iter().enumerate() {
        if let Some(line) = lines.last_mut() {
            let q = &pieces[*line.last().unwrap()];
            let gap = p.left - q.right;
            if p.same_style(q) && (p.y - q.y).abs() < 0.2 * p.size && gap > -0.5 * p.size && gap < 1.5 * p.size {
                line.push(i);
                continue;
            }
        }
        lines.push(vec![i]);
    }
    let mut paras: Vec<Vec<Vec<usize>>> = Vec::new();
    for line in lines {
        let l = &pieces[line[0]];
        let start = |ln: &Vec<usize>| ln.iter().map(|&i| pieces[i].x).fold(f32::MAX, f32::min);
        let join = paras.last().is_some_and(|para| {
            let last = para.last().unwrap();
            let q = &pieces[last[0]];
            if !l.same_style(q) {
                return false;
            }
            let step = q.y - l.y;
            if step < 0.9 * l.size || step > 2.2 * l.size {
                return false;
            }
            if para.len() >= 2 {
                let prev_step = pieces[para[para.len() - 2][0]].y - q.y;
                (step - prev_step).abs() < 0.25 * l.size && (start(&line) - start(&para[1])).abs() < 0.5 * l.size
            } else {
                let s = start(&line);
                let qs = start(last);
                s <= qs + 0.5 * l.size && s >= qs - 4.0 * l.size
            }
        });
        match paras.last_mut() {
            Some(para) if join => para.push(line),
            _ => paras.push(vec![line]),
        }
    }
    paras
}

#[cfg(test)]
mod paragraph_tests {
    use super::*;

    fn piece(index: usize, text: &str, x: f32, y: f32, size: f32) -> Piece {
        let w = text.len() as f32 * size * 0.5;
        Piece {
            index,
            text: text.into(),
            font: "Helvetica".into(),
            embedded: false,
            size,
            color: 255,
            upright: true,
            x,
            y,
            left: x,
            right: x + w,
            bottom: y - 0.2 * size,
            top: y + 0.8 * size,
        }
    }

    #[test]
    fn lines_and_paragraphs_are_found() {
        let pieces = vec![
            piece(0, "Heading", 72.0, 720.0, 18.0),
            piece(1, "First line of a", 90.0, 690.0, 12.0),
            piece(2, "paragraph", 90.0 + 15.0 * 6.0 + 3.0, 690.0, 12.0),
            piece(3, "second line", 72.0, 675.6, 12.0),
            piece(4, "third line", 72.0, 661.2, 12.0),
            piece(5, "Far below", 72.0, 500.0, 12.0),
        ];
        let paras = group_paragraphs(&pieces);
        assert_eq!(paras, vec![vec![vec![0]], vec![vec![1, 2], vec![3], vec![4]], vec![vec![5]]]);
        assert_eq!(line_text(paras[1][0].iter().map(|&i| &pieces[i])), "First line of a paragraph");
    }
}
