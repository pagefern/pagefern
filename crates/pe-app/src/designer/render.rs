//! Renders the template being designed on a background thread: the engine
//! lays it out (marking where each block lands), writes the PDF, and PDFium
//! draws the pages for the preview. Only the newest job runs; older ones
//! waiting in line are dropped.

use super::doc::{PageBoxes, collect_boxes};
use pagefern_render::bundle::Bundle;
use pagefern_render::engine::{Engine, Env};
use pagefern_render::loader::{Cache, Policy};
use pe_render::{RenderService, RgbaImage};
use pe_template::Diag;
use serde_json::Value as J;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// Pages drawn for the preview; the rest are only counted.
pub const MAX_PREVIEW_PAGES: usize = 30;
/// Pixels per PDF point in the preview pictures.
pub const PREVIEW_SCALE: f32 = 1.6;

pub struct Job {
    pub generation: u64,
    pub name: String,
    pub template: J,
    pub files: BTreeMap<String, Arc<Vec<u8>>>,
    pub data: J,
}

pub struct PageView {
    /// Size in points.
    pub width: f32,
    pub height: f32,
    pub image: Option<RgbaImage>,
    pub boxes: PageBoxes,
}

pub struct Output {
    pub generation: u64,
    /// None when the template or data stopped the render; the old pages
    /// stay on screen then.
    pub pages: Option<Vec<PageView>>,
    pub page_count: usize,
    pub problems: Vec<Diag>,
    pub pdf: Option<Vec<u8>>,
    pub took: Duration,
}

pub struct Worker {
    jobs: Sender<Job>,
    pub results: Receiver<Output>,
}

impl Worker {
    pub fn start(svc: Option<RenderService>, ctx: egui::Context) -> Worker {
        let (jobs, rx) = channel::<Job>();
        let (tx, results) = channel();
        std::thread::Builder::new()
            .name("template-preview".into())
            .spawn(move || run(rx, tx, svc, ctx))
            .expect("start the template preview thread");
        Worker { jobs, results }
    }

    pub fn send(&self, job: Job) {
        let _ = self.jobs.send(job);
    }
}

fn run(rx: Receiver<Job>, tx: Sender<Output>, svc: Option<RenderService>, ctx: egui::Context) {
    let cache = Cache::default();
    let policy = Policy::default();
    while let Ok(mut job) = rx.recv() {
        // Typing sends a job per key: wait a moment and take the newest.
        std::thread::sleep(Duration::from_millis(120));
        while let Ok(j) = rx.try_recv() {
            job = j;
        }
        let out = render(job, svc.as_ref(), &policy, &cache);
        if tx.send(out).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

fn render(job: Job, svc: Option<&RenderService>, policy: &Policy, cache: &Cache) -> Output {
    let start = Instant::now();
    let fail = |problems: Vec<Diag>| Output { generation: job.generation, pages: None, page_count: 0, problems, pdf: None, took: start.elapsed() };
    let env = Env { trace: true, ..Env::default() };
    let bundle = Bundle { name: job.name.clone(), template: job.template.clone(), files: job.files.clone() };
    let engine = match Engine::new(bundle, None, &env) {
        Ok(e) => e,
        Err(d) => return fail(d),
    };
    let doc = match engine.layout(&job.data, &env, policy, cache) {
        Ok(d) => d,
        Err(d) => return fail(d),
    };
    let mut problems = doc.warnings.clone();
    let boxes: Vec<(f32, f32, PageBoxes)> = doc.pages.iter().map(|p| (p.width, p.height, collect_boxes(&p.items))).collect();
    let mut plain = doc;
    pe_layout::strip_outlines(&mut plain);
    let pdf = match engine.write(&plain, &env) {
        Ok(p) => p,
        Err(d) => return fail(d),
    };
    let page_count = boxes.len();
    let mut images: Vec<Option<RgbaImage>> = Vec::new();
    match svc {
        Some(svc) => match svc.open_bytes(pdf.clone(), None) {
            Ok(info) => {
                let mut failed = None;
                for i in 0..page_count.min(MAX_PREVIEW_PAGES) {
                    match svc.render_blocking(info.id, i, PREVIEW_SCALE) {
                        Ok(img) => images.push(Some(img)),
                        Err(e) => {
                            failed.get_or_insert(e.to_string());
                            images.push(None);
                        }
                    }
                }
                if let Some(e) = failed {
                    problems.push(Diag::new("W-LAYOUT", "", format!("the preview could not be drawn: {e}")));
                }
                svc.close(info.id);
            }
            Err(e) => problems.push(Diag::new("W-LAYOUT", "", format!("the preview could not be drawn: {e}"))),
        },
        None => problems.push(Diag::new("W-LAYOUT", "", "the PDF engine (PDFium) didn't load, so only block outlines are shown")),
    }
    images.resize_with(page_count.min(MAX_PREVIEW_PAGES), || None);
    let pages = boxes.into_iter().take(MAX_PREVIEW_PAGES).zip(images).map(|((width, height, boxes), image)| PageView { width, height, image, boxes }).collect();
    Output { generation: job.generation, pages: Some(pages), page_count, problems, pdf: Some(pdf), took: start.elapsed() }
}
