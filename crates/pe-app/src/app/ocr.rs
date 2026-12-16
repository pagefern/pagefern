//! "Make searchable": reads the words in scanned pages, offline, in the
//! background, and adds them under the pictures as invisible text.

use super::PdfEditorApp;
use crate::theme::{self, icon, space};
use egui::RichText;
use pe_render::{DocId, EditOp, PageRenderer};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

/// Which pages to read.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
enum Pages {
    #[default]
    All,
    This,
}

enum Msg {
    Progress(usize, usize),
    Done(Result<Outcome, String>),
}

/// What a finished job found.
#[derive(Default)]
struct Outcome {
    /// One edit per page that had text to add.
    ops: Vec<EditOp>,
    /// Pages left alone because they have text already.
    skipped: usize,
    /// Pages read where no words were found.
    blank: usize,
    stopped: bool,
}

struct Job {
    rx: mpsc::Receiver<Msg>,
    stop: Arc<AtomicBool>,
    done: usize,
    total: usize,
}

pub(super) struct OcrDialog {
    pub open: bool,
    pages: Pages,
    skip_text: bool,
    job: Option<Job>,
    error: Option<String>,
}

impl Default for OcrDialog {
    fn default() -> Self {
        OcrDialog { open: false, pages: Pages::All, skip_text: true, job: None, error: None }
    }
}

/// One page to read: its number, size in points, and whether it has text.
struct PageJob {
    page: usize,
    width: f32,
    height: f32,
    has_text: bool,
}

/// Reads `pages` in the background, sending progress and then the edits.
fn read_pages(renderer: PageRenderer, doc: DocId, pages: Vec<PageJob>, skip_text: bool, stop: Arc<AtomicBool>, tx: mpsc::Sender<Msg>, ctx: egui::Context) {
    let send = |m: Msg| {
        let _ = tx.send(m);
        ctx.request_repaint();
    };
    let reader = match pe_ocr::Reader::new() {
        Ok(r) => r,
        Err(e) => return send(Msg::Done(Err(e.to_string()))),
    };
    let mut out = Outcome::default();
    let total = pages.len();
    for (k, p) in pages.into_iter().enumerate() {
        if stop.load(Ordering::Relaxed) {
            out.stopped = true;
            break;
        }
        send(Msg::Progress(k, total));
        if skip_text && p.has_text {
            out.skipped += 1;
            continue;
        }
        let scale = pe_ocr::scale_for(p.width, p.height);
        let lines = match renderer.render(doc, p.page, scale) {
            Ok(img) => reader.read_rendered(&img).map_err(|e| e.to_string()),
            Err(e) => Err(format!("Could not show page {}: {e}", p.page + 1)),
        };
        match lines {
            Ok(lines) => match pe_ocr::text_layer(p.page, &lines, scale) {
                Some(op) => out.ops.push(op),
                None => out.blank += 1,
            },
            Err(e) => return send(Msg::Done(Err(e))),
        }
    }
    send(Msg::Done(Ok(out)));
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}

impl PdfEditorApp {
    fn start_ocr(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let (Ok(svc), Some(v)) = (&self.svc, self.viewer.as_ref()) else { return Err("Open a document first".into()) };
        let list: Vec<usize> = match self.ocr.pages {
            Pages::All => (0..v.info.page_count).collect(),
            Pages::This => vec![v.current_page],
        };
        let mut pages = Vec::with_capacity(list.len());
        for page in list {
            let has_text = pe_ocr::has_text(&svc.page_text(v.info.id, page).map_err(|e| e.to_string())?);
            let size = v.info.page_sizes.get(page).ok_or("That page is no longer in the document")?;
            pages.push(PageJob { page, width: size.width, height: size.height, has_text });
        }
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let total = pages.len();
        let (renderer, doc, skip, stop2, ctx) = (svc.page_renderer(), v.info.id, self.ocr.skip_text, stop.clone(), ctx.clone());
        std::thread::Builder::new()
            .name("read-pages".into())
            .spawn(move || read_pages(renderer, doc, pages, skip, stop2, tx, ctx))
            .map_err(|e| format!("Could not start reading: {e}"))?;
        self.ocr.job = Some(Job { rx, stop, done: 0, total });
        Ok(())
    }

    /// Takes progress and the result of a running job.
    pub(super) fn poll_ocr(&mut self) {
        let Some(job) = self.ocr.job.as_mut() else { return };
        let mut done = None;
        while let Ok(msg) = job.rx.try_recv() {
            match msg {
                Msg::Progress(d, t) => (job.done, job.total) = (d, t),
                Msg::Done(r) => done = Some(r),
            }
        }
        let Some(result) = done else { return };
        self.ocr.job = None;
        match result {
            Err(e) => self.ocr.error = Some(e),
            Ok(out) if out.ops.is_empty() => {
                self.ocr.error = Some(if out.stopped {
                    "Stopped before any words were found. Nothing was changed.".into()
                } else if out.skipped > 0 && out.blank == 0 {
                    "Every page already has text, so there was nothing to read. Untick \"Skip pages that already have text\" to read them anyway.".into()
                } else {
                    "No words were found. Pagefern reads typed or printed text; handwriting and very faint scans may not read.".into()
                });
            }
            Ok(out) => {
                let n = out.ops.len();
                let op = if n == 1 { out.ops.into_iter().next().expect("one") } else { EditOp::Batch { ops: out.ops } };
                self.edit(op);
                if self.error.is_none() {
                    let mut msg = format!("Made {} searchable. Save to keep it.", plural(n, "page", "pages"));
                    if out.skipped > 0 {
                        msg.push_str(&format!(" {} already had text.", plural(out.skipped, "page", "pages")));
                    }
                    if out.stopped {
                        msg.push_str(" Stopped before the end.");
                    }
                    self.notice = Some(msg);
                    self.ocr.open = false;
                    self.ocr.error = None;
                }
            }
        }
    }

    pub(super) fn ocr_dialog(&mut self, ctx: &egui::Context) {
        if !self.ocr.open {
            return;
        }
        let Some(v) = self.viewer.as_ref() else {
            self.ocr.open = false;
            return;
        };
        let (count, current, signed) = (v.info.page_count, v.current_page, v.info.signature_count);
        let mut go = false;
        let mut close = false;
        let mut stop = false;
        let s = &mut self.ocr;
        let running = s.job.is_some();
        let modal = egui::Modal::new(egui::Id::unique("make-searchable")).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.heading(format!("{} Make searchable", icon::SCAN));
            ui.add_space(space::XS);
            ui.label(
                RichText::new(
                    "Pagefern reads the words in scanned pages, here on this computer, and puts them under the picture as invisible text. You can then search, select and copy them; the pages look exactly the same.",
                )
                .small()
                .weak(),
            );
            ui.add_space(space::M);
            ui.add_enabled_ui(!running, |ui| {
                theme::tabs(
                    ui,
                    &mut s.pages,
                    &[(Pages::All, icon::FILES, format!("All {count} pages")), (Pages::This, icon::FILE, format!("Page {}", current + 1))],
                );
                ui.add_space(space::S);
                ui.checkbox(&mut s.skip_text, "Skip pages that already have text");
            });
            ui.add_space(space::S);
            ui.label(
                RichText::new("Reads typed and printed English and other Latin-alphabet languages, and Chinese. Accented Western European letters are kept; other letters aren't added yet.")
                    .small()
                    .weak(),
            );
            if signed > 0 {
                ui.add_space(space::S);
                ui.colored_label(ui.visuals().warn_fg_color, "This file is signed. Adding the text is a change after signing, which the signature check will show.");
            }
            ui.add_space(space::M);
            if let Some(job) = &s.job {
                let text = if job.total == 0 { "Starting the reader…".to_owned() } else { format!("Reading page {} of {}", (job.done + 1).min(job.total), job.total) };
                let frac = if job.total == 0 { 0.0 } else { job.done as f32 / job.total as f32 };
                ui.add(egui::ProgressBar::new(frac).text(text).animate(true));
                ui.add_space(space::S);
            }
            ui.horizontal(|ui| {
                if theme::primary(ui, !running, icon::SCAN, "Make searchable", "Read the pages and add their words as invisible text; Undo takes it out again").clicked() {
                    go = true;
                }
                if running {
                    stop = ui.button("Stop").on_hover_text("Stop after this page and keep what was read").clicked();
                } else {
                    close = ui.button("Cancel").clicked();
                }
            });
            if let Some(e) = &s.error {
                ui.add_space(space::S);
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
        });
        if stop {
            if let Some(job) = &self.ocr.job {
                job.stop.store(true, Ordering::Relaxed);
            }
        } else if go {
            self.ocr.error = None;
            if let Err(e) = self.start_ocr(ctx) {
                self.ocr.error = Some(e);
            }
        } else if close || (modal.should_close() && !running) {
            self.ocr.open = false;
            self.ocr.error = None;
        }
    }
}
