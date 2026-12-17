//! The template designer: build a PDF template (the JSON format that
//! pagefern-render reads) on screen, with a live preview of the pages made
//! from sample data. Clicking a block on a page selects it; the tree on the
//! left shows every block; the panel on the right edits the selected one.
//! Data from the sample input can be dragged onto the page or the tree.

pub mod doc;
mod panels;
mod render;

use doc::{History, PageBoxes};
use pagefern_render::bundle::Bundle;
use pe_render::RenderService;
use pe_template::Diag;
use serde_json::{Value as J, json};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

include!(concat!(env!("OUT_DIR"), "/samples.rs"));

/// A template's files by path.
type Files = BTreeMap<String, Arc<Vec<u8>>>;

/// What the app should do after a frame of the designer.
pub enum Action {
    None,
    Close,
}

/// Where the template is saved.
#[derive(Clone, Debug, PartialEq)]
enum Place {
    /// Not saved yet: Save asks where.
    New,
    /// A `.pft` bundle.
    Pft(PathBuf),
    /// A folder holding `template.json` and its files.
    Folder(PathBuf),
}

/// Something being dragged: a block from the tree or a value from the data.
#[derive(Clone, Debug)]
enum Payload {
    Block(String),
    Data(doc::DataNode),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LeftTab {
    Blocks,
    Data,
}

/// A page of the preview, ready to draw.
struct Page {
    width: f32,
    height: f32,
    texture: Option<egui::TextureHandle>,
    boxes: PageBoxes,
}

pub struct Designer {
    tpl: J,
    files: BTreeMap<String, Arc<Vec<u8>>>,
    name: String,
    place: Place,
    history: History,
    /// The template before the edit being typed, until the field is left.
    pending: Option<J>,
    dirty: bool,
    /// The template and files as last opened or saved, so undoing back to
    /// them clears the unsaved mark. `None` for one that was never saved.
    saved: Option<(J, Files)>,
    selected: Option<String>,
    hover: Option<String>,
    /// The block whose row in the tree is under the pointer, to light it
    /// on the page.
    tree_hover: std::cell::RefCell<Option<String>>,
    left: LeftTab,
    sample: usize,
    stress: bool,
    outlines: bool,
    zoom: f32,
    fit_width: bool,
    /// Text being typed into fields whose value is not plain text
    /// (lengths, margins), by field id, while the field has focus.
    bufs: HashMap<String, String>,
    /// The whole template as JSON text, while the code window is open.
    code: Option<String>,
    code_error: Option<String>,
    /// The sample input as JSON text, while it is being edited.
    data_text: Option<String>,
    data_error: Option<String>,
    /// The raw JSON of the selected block, while it is being edited.
    block_text: Option<(String, String)>,
    block_error: Option<String>,
    notice: Option<String>,
    problems: Vec<Diag>,
    pages: Vec<Page>,
    page_count: usize,
    took: Duration,
    pdf: Option<Vec<u8>>,
    worker: render::Worker,
    generation: u64,
    shown: u64,
    rendering: bool,
    /// Asking whether to save before closing the designer or the app.
    confirm: Option<Leave>,
    allow_quit: bool,
    scroll_to: Option<String>,
    /// Bring the selected block into view in the tree (after a click on the page).
    tree_scroll: std::cell::Cell<bool>,
    /// Show the first page on the next frame (set when the designer opens).
    at_top: std::cell::Cell<bool>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Leave {
    Designer,
    App,
}

/// The names of the built-in samples, for menus: (folder, template name).
pub fn sample_names() -> Vec<(&'static str, String)> {
    SAMPLES
        .iter()
        .map(|(folder, files)| {
            let name = files
                .iter()
                .find(|(p, _)| *p == "template.json")
                .and_then(|(_, b)| serde_json::from_slice::<J>(b).ok())
                .and_then(|t| t.get("name").and_then(J::as_str).map(str::to_owned))
                .unwrap_or_else(|| folder.to_string());
            (*folder, name)
        })
        .collect()
}

/// The starter data for a new template.
fn starter_input() -> J {
    json!({
        "title": "Quotation",
        "customer": { "name": "Asha Traders", "city": "Kochi" },
        "items": [
            { "name": "Frozen prawns 1 kg", "qty": 4, "price": "420.00" },
            { "name": "Seer fish steaks", "qty": 2, "price": "780.50" },
            { "name": "Crab meat 500 g", "qty": 1, "price": "650.00" }
        ]
    })
}

impl Designer {
    fn with(tpl: J, files: BTreeMap<String, Arc<Vec<u8>>>, name: String, place: Place, svc: Option<RenderService>, ctx: &egui::Context) -> Designer {
        let saved = Some((tpl.clone(), files.clone()));
        let mut d = Designer {
            saved,
            tpl,
            files,
            name,
            place,
            history: History::default(),
            pending: None,
            dirty: false,
            selected: None,
            hover: None,
            tree_hover: Default::default(),
            left: LeftTab::Blocks,
            sample: 0,
            stress: false,
            outlines: true,
            zoom: 1.0,
            fit_width: true,
            bufs: HashMap::new(),
            code: None,
            code_error: None,
            data_text: None,
            data_error: None,
            block_text: None,
            block_error: None,
            notice: None,
            problems: Vec::new(),
            pages: Vec::new(),
            page_count: 0,
            took: Duration::ZERO,
            pdf: None,
            worker: render::Worker::start(svc, ctx.clone()),
            generation: 0,
            shown: 0,
            rendering: false,
            confirm: None,
            allow_quit: false,
            scroll_to: None,
            tree_scroll: std::cell::Cell::new(false),
            at_top: std::cell::Cell::new(true),
        };
        d.refresh();
        d
    }

    /// A new template with a title and starter data.
    pub fn blank(svc: Option<RenderService>, ctx: &egui::Context) -> Designer {
        let mut files = BTreeMap::new();
        files.insert("input.json".to_owned(), Arc::new(serde_json::to_vec_pretty(&starter_input()).unwrap_or_default()));
        let mut d = Designer::with(doc::blank_template(), files, "New template".into(), Place::New, svc, ctx);
        d.saved = None;
        d.dirty = true;
        d
    }

    /// A copy of one of the built-in samples.
    pub fn from_sample(folder: &str, svc: Option<RenderService>, ctx: &egui::Context) -> Result<Designer, String> {
        let (_, list) = SAMPLES.iter().find(|(f, _)| *f == folder).ok_or("no such sample")?;
        let mut tpl = None;
        let mut files = BTreeMap::new();
        for (path, bytes) in list.iter() {
            if *path == "template.json" {
                tpl = Some(serde_json::from_slice::<J>(bytes).map_err(|e| e.to_string())?);
            } else {
                files.insert(path.to_string(), Arc::new(bytes.to_vec()));
            }
        }
        let tpl = tpl.ok_or("the sample has no template.json")?;
        let mut d = Designer::with(tpl, files, folder.to_owned(), Place::New, svc, ctx);
        d.saved = None;
        d.dirty = true;
        Ok(d)
    }

    /// A template made from a PDF: its pages as the background and its
    /// form fields as data fields (see pagefern_render::import).
    pub fn from_pdf(path: &Path, svc: Option<RenderService>, ctx: &egui::Context) -> Result<Designer, String> {
        let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let file = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let im = pagefern_render::import::from_pdf(&data, &file)?;
        let b = im.bundle;
        let mut d = Designer::with(b.template, b.files, b.name, Place::New, svc, ctx);
        d.saved = None;
        d.dirty = true;
        let made = match im.fields {
            0 => format!("Made a template from {file}: its pages are the background. It has no form fields, so add text where the data goes."),
            1 => format!("Made a template from {file}: its pages are the background and its form field is filled from the data."),
            n => format!("Made a template from {file}: its pages are the background and its {n} form fields are filled from the data."),
        };
        let notes: Vec<&str> = im.notes.iter().map(String::as_str).filter(|n| !n.contains("no form fields")).collect();
        d.notice = Some(if notes.is_empty() { made } else { format!("{made} Note: {}.", notes.join("; ")) });
        Ok(d)
    }

    /// A `.pft` file, a folder with `template.json`, or a `template.json`.
    pub fn open(path: &Path, svc: Option<RenderService>, ctx: &egui::Context) -> Result<Designer, String> {
        let b = Bundle::load(path)?;
        let place = if path.is_dir() {
            Place::Folder(path.to_owned())
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) {
            Place::Folder(path.parent().map(Path::to_owned).unwrap_or_default())
        } else {
            Place::Pft(path.to_owned())
        };
        Ok(Designer::with(b.template, b.files, b.name, place, svc, ctx))
    }

    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    fn title(&self) -> String {
        self.tpl.get("name").and_then(J::as_str).filter(|s| !s.is_empty()).map(str::to_owned).unwrap_or_else(|| self.name.clone())
    }

    // ---- Sample data -------------------------------------------------

    /// The samples the template names: (name, file).
    fn samples(&self) -> Vec<(String, String)> {
        match self.tpl.get("data").and_then(|d| d.get("samples")) {
            Some(J::Object(m)) => m.iter().filter_map(|(k, v)| v.as_str().map(|f| (k.clone(), f.to_owned()))).collect(),
            Some(J::Array(a)) => a.iter().filter_map(J::as_str).map(|f| (f.trim_end_matches(".json").to_owned(), f.to_owned())).collect(),
            Some(J::String(f)) => vec![(f.trim_end_matches(".json").to_owned(), f.clone())],
            _ => Vec::new(),
        }
    }

    fn sample_file(&self) -> Option<String> {
        let s = self.samples();
        s.get(self.sample.min(s.len().saturating_sub(1))).map(|(_, f)| f.clone())
    }

    /// The sample input in use, or an empty object.
    fn data(&self) -> Result<J, String> {
        let Some(f) = self.sample_file() else { return Ok(json!({})) };
        let key = pagefern_render::bundle::clean(&f).unwrap_or(f.clone());
        let bytes = self.files.get(&key).ok_or_else(|| format!("the sample {f} is not in the template's files"))?;
        serde_json::from_slice(bytes).map_err(|e| format!("{f}: {e}"))
    }

    fn set_data(&mut self, v: &J) {
        let f = match self.sample_file() {
            Some(f) => f,
            None => {
                let before = self.tpl.clone();
                let mut t = self.tpl.clone();
                if !t.get("data").is_some_and(J::is_object) {
                    t["data"] = json!({});
                }
                t["data"]["samples"] = json!({ "sample": "input.json" });
                self.tpl = t;
                self.history.push(before);
                "input.json".to_owned()
            }
        };
        let key = pagefern_render::bundle::clean(&f).unwrap_or(f);
        self.files.insert(key, Arc::new(serde_json::to_vec_pretty(v).unwrap_or_default()));
        self.touched();
    }

    // ---- Edits ---------------------------------------------------------

    /// Something changed: mark unsaved and render again.
    fn touched(&mut self) {
        self.dirty = self.differs();
        self.refresh();
    }

    /// Whether the template or its files differ from what was last saved.
    fn differs(&self) -> bool {
        let Some((tpl, files)) = &self.saved else { return true };
        *tpl != self.tpl || files.len() != self.files.len() || files.iter().zip(&self.files).any(|((ka, a), (kb, b))| ka != kb || !Arc::ptr_eq(a, b))
    }

    /// Ends the edit being typed, as one step to undo.
    fn commit(&mut self) {
        if let Some(b) = self.pending.take()
            && b != self.tpl
        {
            self.history.push(b);
        }
    }

    /// One edit, undone in one step.
    fn act<R>(&mut self, f: impl FnOnce(&mut J) -> R) -> R {
        self.commit();
        let before = self.tpl.clone();
        let r = f(&mut self.tpl);
        if before != self.tpl {
            self.history.push(before);
            self.block_text = None;
            self.touched();
        }
        r
    }

    /// Part of an edit being typed: undone together once the field is left.
    fn typing(&mut self, f: impl FnOnce(&mut J)) {
        if self.pending.is_none() {
            self.pending = Some(self.tpl.clone());
        }
        f(&mut self.tpl);
        self.touched();
    }

    fn undo(&mut self) {
        self.commit();
        if self.history.undo(&mut self.tpl) {
            self.after_jump();
        }
    }

    fn redo(&mut self) {
        self.commit();
        if self.history.redo(&mut self.tpl) {
            self.after_jump();
        }
    }

    fn after_jump(&mut self) {
        self.block_text = None;
        self.bufs.clear();
        if let Some(s) = &self.selected
            && doc::get(&self.tpl, s).is_none()
        {
            self.selected = None;
        }
        self.touched();
    }

    fn select(&mut self, path: Option<String>) {
        if self.selected != path {
            self.commit();
            self.selected = path;
            self.block_text = None;
            self.bufs.clear();
        }
    }

    /// Where a new block goes: after the selected one, or at the end of the
    /// body.
    fn insert_point(&self) -> (String, Option<usize>) {
        if let Some(s) = &self.selected
            && let Some((list, i)) = doc::split_last(s)
        {
            return (list, Some(i + 1));
        }
        ("body".into(), None)
    }

    /// A new block of `kind`, started from the first list in the sample data.
    fn starter_block(&self, kind: &str) -> J {
        let node = self.first_list_node();
        match (kind, &node) {
            // A table of the first list of records starts with a column per field.
            ("table", Some(n)) if n.kind == doc::DataKind::Rows => doc::block_for(n, None),
            _ => doc::new_block(kind, node.as_ref().map(|n| n.path.as_str())),
        }
    }

    fn add_block(&mut self, kind: &str) {
        let b = self.starter_block(kind);
        let (at, i) = self.insert_point();
        let path = self.act(|t| doc::insert(t, &at, i, b));
        if let Some(p) = path {
            self.select(Some(p.clone()));
            self.scroll_to = Some(p);
        }
    }

    /// The first list of rows in the sample data, to start tables from.
    fn first_list_node(&self) -> Option<doc::DataNode> {
        let data = self.data().ok()?;
        fn find(nodes: Vec<doc::DataNode>) -> Option<doc::DataNode> {
            for n in nodes {
                match n.kind {
                    doc::DataKind::Rows | doc::DataKind::Values => return Some(n),
                    doc::DataKind::Object => {
                        if let Some(f) = find(n.children) {
                            return Some(f);
                        }
                    }
                    _ => {}
                }
            }
            None
        }
        find(doc::data_tree(&data))
    }

    fn delete_selected(&mut self) {
        let Some(s) = self.selected.clone() else { return };
        if self.act(|t| doc::remove(t, &s)).is_some() {
            self.selected = None;
        }
    }

    fn duplicate_selected(&mut self) {
        let Some(s) = self.selected.clone() else { return };
        if let Some(p) = self.act(|t| doc::duplicate(t, &s)) {
            self.select(Some(p));
        }
    }

    fn shift_selected(&mut self, by: isize) {
        let Some(s) = self.selected.clone() else { return };
        if let Some(p) = self.act(|t| doc::shift(t, &s, by)) {
            self.selected = Some(p);
        }
    }

    /// A value from the data dropped at a block (or nowhere: the end of the
    /// body). A field of a list's items dropped on a table becomes a column.
    fn drop_data(&mut self, node: &doc::DataNode, at: Option<&str>) {
        let target = at.and_then(|p| doc::block_at(&self.tpl, p));
        if node.path.starts_with("@.") {
            if let Some(tp) = &target
                && let Some(b) = doc::get(&self.tpl, tp)
                && b.get("type").and_then(J::as_str) == Some("table")
            {
                let item = b.get("as").and_then(J::as_str).unwrap_or("item").to_owned();
                if let Some(col) = doc::column_for(node, &item) {
                    let tp = tp.clone();
                    self.act(|t| doc::insert(t, &format!("{tp}.columns"), None, col));
                    self.select(Some(tp));
                    return;
                }
            }
            let loops = target.as_deref().map(|p| doc::loops_around(&self.tpl, &format!("{p}.x[0]"))).unwrap_or_default();
            let Some((_, item)) = loops.last() else {
                self.notice = Some(format!("{} is a field of each item in a list. Drop it on a table, or inside a list or repeat that goes over that list.", node.name));
                return;
            };
            let b = doc::block_for(node, Some(item));
            self.insert_near(target.as_deref(), b);
            return;
        }
        let b = doc::block_for(node, None);
        self.insert_near(target.as_deref(), b);
    }

    /// Puts a block after `at`, or at the end of the body.
    fn insert_near(&mut self, at: Option<&str>, b: J) {
        let (list, i) = match at.and_then(doc::split_last) {
            Some((l, i)) => (l, Some(i + 1)),
            None => ("body".into(), None),
        };
        if let Some(p) = self.act(|t| doc::insert(t, &list, i, b)) {
            self.select(Some(p));
        }
    }

    // ---- Rendering -----------------------------------------------------

    fn refresh(&mut self) {
        self.generation += 1;
        self.rendering = true;
        let data = match self.data() {
            Ok(d) => {
                self.data_error = None;
                if self.stress { pagefern_render::engine::repeat_lists(&d, 20) } else { d }
            }
            Err(e) => {
                self.data_error = Some(e);
                json!({})
            }
        };
        self.worker.send(render::Job { generation: self.generation, name: self.name.clone(), template: self.tpl.clone(), files: self.files.clone(), data });
    }

    fn take_results(&mut self, ctx: &egui::Context) {
        while let Ok(out) = self.worker.results.try_recv() {
            if out.generation < self.shown {
                continue;
            }
            self.shown = out.generation;
            self.rendering = out.generation != self.generation;
            self.problems = out.problems;
            self.took = out.took;
            if let Some(pages) = out.pages {
                self.page_count = out.page_count;
                self.pdf = out.pdf;
                self.pages = pages
                    .into_iter()
                    .enumerate()
                    .map(|(i, p)| Page {
                        width: p.width,
                        height: p.height,
                        texture: p.image.map(|img| {
                            let c = egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.pixels);
                            ctx.load_texture(format!("template-page-{i}"), c, egui::TextureOptions::LINEAR)
                        }),
                        boxes: p.boxes,
                    })
                    .collect();
            }
        }
    }

    // ---- Files -----------------------------------------------------------

    /// Saves where the template came from, or asks where. Returns whether
    /// it was saved.
    fn save(&mut self, ask: bool) -> bool {
        self.commit();
        let place = if ask || self.place == Place::New { self.ask_place() } else { Some(self.place.clone()) };
        let Some(place) = place else { return false };
        let r = match &place {
            Place::Pft(p) => Bundle { name: self.name.clone(), template: self.tpl.clone(), files: self.files.clone() }.to_zip().and_then(|z| std::fs::write(p, z).map_err(|e| e.to_string())),
            Place::Folder(dir) => self.write_folder(dir),
            Place::New => return false,
        };
        match r {
            Ok(()) => {
                if let Place::Pft(p) | Place::Folder(p) = &place {
                    self.name = p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| self.name.clone());
                    self.notice = Some(format!("Saved to {}", p.display()));
                }
                self.place = place;
                self.saved = Some((self.tpl.clone(), self.files.clone()));
                self.dirty = false;
                true
            }
            Err(e) => {
                self.notice = Some(format!("Could not save: {e}"));
                false
            }
        }
    }

    fn ask_place(&self) -> Option<Place> {
        let stem: String = self.title().chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
        rfd::FileDialog::new().set_title("Save template").add_filter("Pagefern template", &["pft"]).set_file_name(format!("{}.pft", stem.trim_matches('-'))).save_file().map(|p| {
            if p.extension().is_none() { Place::Pft(p.with_extension("pft")) } else { Place::Pft(p) }
        })
    }

    fn ask_folder(&mut self) -> bool {
        let Some(dir) = rfd::FileDialog::new().set_title("Save template into a folder").pick_folder() else { return false };
        let place = Place::Folder(dir);
        let old = std::mem::replace(&mut self.place, place);
        if self.save(false) {
            true
        } else {
            self.place = old;
            false
        }
    }

    fn write_folder(&self, dir: &Path) -> Result<(), String> {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let text = serde_json::to_string_pretty(&self.tpl).map_err(|e| e.to_string())? + "\n";
        std::fs::write(dir.join("template.json"), text).map_err(|e| format!("template.json: {e}"))?;
        for (rel, bytes) in &self.files {
            let Some(rel) = pagefern_render::bundle::clean(rel) else { continue };
            let p = dir.join(&rel);
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("{rel}: {e}"))?;
            }
            std::fs::write(&p, bytes.as_slice()).map_err(|e| format!("{rel}: {e}"))?;
        }
        Ok(())
    }

    fn export_pdf(&mut self) {
        let Some(pdf) = self.pdf.clone() else {
            self.notice = Some("Fix the problems below first: there is no PDF to save yet.".into());
            return;
        };
        let stem: String = self.title().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
        if let Some(p) = rfd::FileDialog::new().set_title("Save the PDF made from the sample data").add_filter("PDF", &["pdf"]).set_file_name(format!("{}.pdf", stem.trim_matches('-'))).save_file() {
            match std::fs::write(&p, pdf) {
                Ok(()) => self.notice = Some(format!("Saved the PDF to {}", p.display())),
                Err(e) => self.notice = Some(format!("Could not save the PDF: {e}")),
            }
        }
    }

    /// Adds a picture file to the template and returns its path inside it.
    fn add_picture(&mut self, path: &Path) -> Result<String, String> {
        let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > pagefern_render::bundle::MAX_FILE {
            return Err("the picture is too large".into());
        }
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "picture".into());
        let name: String = name.chars().map(|c| if c.is_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '-' }).collect();
        let mut rel = format!("assets/{name}");
        let mut n = 2;
        while self.files.get(&rel).is_some_and(|b| b.as_slice() != bytes.as_slice()) {
            rel = format!("assets/{n}-{name}");
            n += 1;
        }
        self.files.insert(rel.clone(), Arc::new(bytes));
        self.dirty = self.differs();
        Ok(rel)
    }

    /// Reads a JSON file as a new sample input and switches to it.
    fn load_sample(&mut self, path: &Path) {
        let v = match std::fs::read(path).map_err(|e| e.to_string()).and_then(|b| serde_json::from_slice::<J>(&b).map_err(|e| e.to_string())) {
            Ok(v) => v,
            Err(e) => {
                self.notice = Some(format!("Could not read {}: {e}", path.display()));
                return;
            }
        };
        let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "data".into());
        let stem: String = stem.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
        let file = format!("samples/{stem}.json");
        self.files.insert(file.clone(), Arc::new(serde_json::to_vec_pretty(&v).unwrap_or_default()));
        self.act(|t| {
            if !t.get("data").is_some_and(J::is_object) {
                t["data"] = json!({});
            }
            let samples = match t["data"].get("samples") {
                Some(J::Object(m)) => J::Object(m.clone()),
                Some(J::String(f)) => json!({ "sample": f }),
                Some(J::Array(a)) => J::Object(a.iter().filter_map(J::as_str).map(|f| (f.trim_end_matches(".json").to_owned(), J::String(f.to_owned()))).collect()),
                _ => json!({}),
            };
            t["data"]["samples"] = samples;
            t["data"]["samples"][stem.as_str()] = J::String(file.clone());
        });
        if let Some(i) = self.samples().iter().position(|(_, f)| *f == file) {
            self.sample = i;
        }
        self.data_text = None;
        self.touched();
    }

    // ---- The screen --------------------------------------------------------

    pub fn ui(&mut self, ui: &mut egui::Ui) -> Action {
        let ctx = ui.ctx().clone();
        self.take_results(&ctx);

        let mark = if self.dirty { "● " } else { "" };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(format!("{mark}{} - Template designer - {}", self.title(), crate::PRODUCT_NAME)));

        if ctx.input(|i| i.viewport().close_requested()) && self.dirty && !self.allow_quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm = Some(Leave::App);
        }

        let mut action = Action::None;
        self.keys(&ctx);
        self.dropped_files(&ctx);

        let bar = egui::Frame::new().fill(ui.visuals().panel_fill).inner_margin(egui::Margin::symmetric(10, 6));
        egui::Panel::top("designer-toolbar").frame(bar).show(ui, |ui| {
            if self.toolbar(ui) {
                self.leave(Leave::Designer, &mut action);
            }
        });
        let side = crate::theme::panel_frame(ui);
        // One line while all is well; room for the list once there are problems.
        if self.problems.is_empty() && self.notice.is_none() {
            egui::Panel::bottom("designer-status").frame(side).resizable(false).show(ui, |ui| self.problems_panel(ui));
        } else {
            egui::Panel::bottom("designer-problems").frame(side).resizable(true).default_size(110.0).size_range(40.0..=320.0).show(ui, |ui| self.problems_panel(ui));
        }
        egui::Panel::left("designer-tree").frame(side).default_size(260.0).size_range(180.0..=460.0).show(ui, |ui| crate::theme::fixed_width(ui, |ui| self.left_panel(ui)));
        egui::Panel::right("designer-props").frame(side).default_size(330.0).size_range(260.0..=520.0).show(ui, |ui| crate::theme::fixed_width(ui, |ui| self.props_panel(ui)));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(ui.visuals().extreme_bg_color)).show(ui, |ui| self.canvas(ui));

        self.code_window(&ctx);
        self.confirm_dialog(&ctx, &mut action);
        // A field that lost focus ends its edit.
        if self.pending.is_some() && ctx.memory(|m| m.focused().is_none()) {
            self.commit();
        }
        action
    }

    fn leave(&mut self, why: Leave, action: &mut Action) {
        if self.dirty {
            self.confirm = Some(why);
        } else {
            *action = Action::Close;
        }
    }

    /// Keyboard shortcuts. Undo, redo and the block keys work only while
    /// no field is being typed in, so they don't take the field's keys.
    fn keys(&mut self, ctx: &egui::Context) {
        use egui::{Key, KeyboardShortcut, Modifiers};
        let typing = ctx.memory(|m| m.focused().is_some());
        let sc = |m: Modifiers, k: Key| KeyboardShortcut::new(m, k);
        let shift = Modifiers::COMMAND.plus(Modifiers::SHIFT);
        if ctx.input_mut(|i| i.consume_shortcut(&sc(shift, Key::S))) {
            self.save(true);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&sc(Modifiers::COMMAND, Key::S))) {
            self.save(false);
        }
        if typing {
            return;
        }
        if ctx.input_mut(|i| i.consume_shortcut(&sc(shift, Key::Z)) || i.consume_shortcut(&sc(Modifiers::COMMAND, Key::Y))) {
            self.redo();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&sc(Modifiers::COMMAND, Key::Z))) {
            self.undo();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&sc(Modifiers::COMMAND, Key::D))) {
            self.duplicate_selected();
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Delete) || i.consume_key(Modifiers::NONE, Key::Backspace)) {
            self.delete_selected();
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::ArrowUp)) {
            self.shift_selected(-1);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::ArrowDown)) {
            self.shift_selected(1);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            self.select(None);
        }
    }

    /// Pictures dropped on the window are added to the template; a JSON
    /// file becomes a sample input.
    fn dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| { let p = f.path(); (!p.as_os_str().is_empty()).then(|| p.to_path_buf()) }).collect());
        for p in dropped {
            let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            match ext.as_str() {
                "json" => self.load_sample(&p),
                "png" | "jpg" | "jpeg" | "gif" | "webp" | "svg" | "bmp" => match self.add_picture(&p) {
                    Ok(rel) => {
                        let mut b = doc::new_block("image", None);
                        b["src"] = J::String(rel);
                        let at = self.selected.clone();
                        self.insert_near(at.as_deref(), b);
                    }
                    Err(e) => self.notice = Some(format!("Could not add {}: {e}", p.display())),
                },
                _ => self.notice = Some("Drop a picture to add it, or a JSON file to use as sample data.".into()),
            }
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context, action: &mut Action) {
        let Some(why) = self.confirm else { return };
        let mut choice = None;
        let title = self.title();
        let modal = egui::Modal::new(egui::Id::unique("designer-unsaved")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading(format!("Save changes to {title}?"));
            ui.add_space(4.0);
            ui.label("Your changes to the template are lost if you don't save them.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Save").clicked() {
                    choice = Some(0);
                }
                if ui.button("Don't save").clicked() {
                    choice = Some(1);
                }
                if ui.button("Cancel").clicked() {
                    choice = Some(2);
                }
            });
        });
        if choice.is_none() && modal.should_close() {
            choice = Some(2);
        }
        let Some(choice) = choice else { return };
        self.confirm = None;
        if choice == 2 || (choice == 0 && !self.save(false)) {
            return;
        }
        match why {
            Leave::Designer => *action = Action::Close,
            Leave::App => {
                self.allow_quit = true;
                self.dirty = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn code_window(&mut self, ctx: &egui::Context) {
        let Some(mut text) = self.code.take() else { return };
        let mut open = true;
        let mut apply = false;
        egui::Window::new("Template JSON").open(&mut open).default_size([640.0, 560.0]).show(ctx, |ui| {
            ui.label(egui::RichText::new("The whole template. Edit it here and press Apply; the preview updates.").weak());
            if let Some(e) = &self.code_error {
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
            ui.horizontal(|ui| {
                if ui.button("Apply").clicked() {
                    apply = true;
                }
                if ui.button("Copy").clicked() {
                    ui.ctx().copy_text(text.clone());
                }
            });
            egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut text).code_editor().desired_width(f32::INFINITY).desired_rows(30));
            });
        });
        if apply {
            match serde_json::from_str::<J>(&text) {
                Ok(v) if v.is_object() => {
                    self.code_error = None;
                    self.act(|t| *t = v);
                    if let Some(s) = &self.selected
                        && doc::get(&self.tpl, s).is_none()
                    {
                        self.selected = None;
                    }
                }
                Ok(_) => self.code_error = Some("A template is a JSON object: { ... }".into()),
                Err(e) => self.code_error = Some(format!("Not valid JSON: {e}")),
            }
        }
        if open {
            self.code = Some(text);
        } else {
            self.code_error = None;
        }
    }
}
