//! Application shell: toolbar, sidebar, status bar, dialogs, shortcuts.

use crate::print::{self, PrintJob};
use crate::viewer::{CanvasRequest, Tool, Viewer};
use egui::{Key, KeyboardShortcut, Modifiers, RichText};
use pe_core::{FitMode, RecentFiles, Zoom};
use pe_render::{DocId, DocInfo, EditOp, EditState, HostExe, MarkupKind, PageRect, RenderError, RenderService, SaveMode};
use std::path::PathBuf;

mod certsign;
mod ocr;
mod shrink;
mod pane;
mod shell;
mod sign;
mod smart;

const RECENT_KEY: &str = "recent-files";
const PANE_KEY: &str = "edit-pane";
const SIDEBAR_KEY: &str = "sidebar";
const SIGN_KEY: &str = "saved-signatures";
/// Which version of the Terms of Use was accepted, and when.
const TERMS_KEY: &str = "terms-accepted";
/// The random install number sent with usage counts (see usage.rs).
const INSTALL_KEY: &str = "install-id";

/// Starts the PDF engine in its own process, so a file that crashes PDFium
/// does not take the app down. `PDFEDITOR_IN_PROCESS=1` runs it in the app
/// process instead (useful when debugging the engine).
fn start_engine() -> Result<RenderService, String> {
    let in_process = std::env::var("PDFEDITOR_IN_PROCESS").is_ok_and(|v| v == "1");
    let svc = if in_process {
        RenderService::start(None)
    } else {
        RenderService::start_isolated(None, HostExe::CurrentExe).or_else(|e| {
            log::warn!("separate render process unavailable ({e}); rendering in the app process");
            RenderService::start(None)
        })
    };
    svc.map_err(|e| e.to_string())
}

/// Only web and mail links leave the app.
/// A PDF template: a `.pft` bundle or a `template.json`.
fn is_template(p: &std::path::Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pft")) || p.file_name().is_some_and(|n| n == "template.json")
}

fn openable_uri(uri: &str) -> bool {
    let lower = uri.trim().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("mailto:")
}

struct PrintUi {
    printers: Vec<String>,
    printer: Option<String>,
    copies: u32,
    all_pages: bool,
    range: String,
    fit: bool,
    error: Option<String>,
}

#[derive(PartialEq, Eq, Clone, Copy)]
enum SideTab {
    Thumbnails,
    Outline,
    Signatures,
}

struct NotePrompt {
    page: usize,
    x: f32,
    y: f32,
    text: String,
}

/// What to do once the user has dealt with unsaved changes.
enum AfterConfirm {
    Open(PathBuf, Option<String>),
    Quit,
}

/// A toolbar click, run once the toolbar has finished borrowing the app.
type Action = Box<dyn FnOnce(&mut PdfEditorApp)>;

const HIGHLIGHT: [u8; 4] = [255, 226, 0, 255];
const UNDERLINE: [u8; 4] = [0, 102, 255, 255];
const STRIKE: [u8; 4] = [225, 30, 30, 255];
const NOTE: [u8; 3] = [255, 196, 0];

/// The page operations offered for `page`, as menu entries.
fn page_menu(ui: &mut egui::Ui, page: usize, count: usize, size: (f32, f32)) -> Option<EditOp> {
    let mut op = None;
    if ui.button("Rotate page left").clicked() {
        op = Some(EditOp::RotatePage { page, quarter_turns: -1 });
    }
    if ui.button("Rotate page right").clicked() {
        op = Some(EditOp::RotatePage { page, quarter_turns: 1 });
    }
    ui.separator();
    if ui.add_enabled(page > 0, egui::Button::new("Move page up")).clicked() {
        op = Some(EditOp::MovePage { from: page, to: page - 1 });
    }
    if ui.add_enabled(page + 1 < count, egui::Button::new("Move page down")).clicked() {
        op = Some(EditOp::MovePage { from: page, to: page + 1 });
    }
    if ui.button("Insert blank page after").clicked() {
        op = Some(EditOp::InsertBlankPage { at: page + 1, width: size.0, height: size.1 });
    }
    ui.separator();
    if ui.add_enabled(count > 1, egui::Button::new("Delete page")).clicked() {
        op = Some(EditOp::DeletePage { page });
    }
    if op.is_some() {
        ui.close();
    }
    op
}

struct PasswordPrompt {
    path: PathBuf,
    input: String,
    wrong: bool,
}

#[derive(Default)]
struct SearchUi {
    query: String,
    searched_for: String,
    match_case: bool,
    focus: bool,
}

pub struct PdfEditorApp {
    svc: Result<RenderService, String>,
    viewer: Option<Viewer>,
    error: Option<String>,
    password: Option<PasswordPrompt>,
    /// The full pages sidebar is open; otherwise the page-number strip.
    sidebar: bool,
    side_tab: SideTab,
    /// The page the sidebar last scrolled to, so it follows page changes.
    side_follow: Option<usize>,
    /// The page box in the page-number strip.
    strip_input: String,
    page_input: String,
    search: SearchUi,
    recent: RecentFiles,
    uri_prompt: Option<String>,
    notice: Option<String>,
    /// The certificate signing dialog.
    cert: certsign::CertSign,
    /// The signatures in the open file.
    sigs: certsign::Signatures,
    shrink: shrink::ShrinkDialog,
    ocr: ocr::OcrDialog,
    print_ui: Option<PrintUi>,
    note_prompt: Option<NotePrompt>,
    confirm: Option<AfterConfirm>,
    allow_close: bool,
    /// The edit pane on the right is open.
    edit_pane: bool,
    page_pane: pane::PagePane,
    /// The Terms of Use the person agreed to; until it is the current
    /// version, the window shows only the terms.
    terms: crate::terms::Accepted,
    install_id: String,
    usage: crate::usage::Usage,
    /// The About window is open.
    about: bool,
    /// The Terms of Use window (opened from About) is open.
    terms_window: bool,
    /// The template designer, while it is open; it takes the whole window.
    designer: Option<crate::designer::Designer>,
}

/// How the template designer starts.
pub(crate) enum DesignerStart {
    Blank,
    Sample(&'static str),
    Open,
    OpenFolder,
    /// From the PDF that is open: its pages and form fields.
    FromPdf(std::path::PathBuf),
}

const SC_OPEN: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
const SC_FIND: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::F);
const SC_ZOOM_IN: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Equals);
const SC_ZOOM_IN2: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Plus);
const SC_ZOOM_OUT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Minus);
const SC_ACTUAL: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Num1);
const SC_FIT_PAGE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Num0);
const SC_FIT_WIDTH: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Num2);
const SC_SELECT_ALL: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::A);
const SC_ROTATE_CW: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::R);
const SC_ROTATE_CCW: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::R);
const SC_BACK: KeyboardShortcut = KeyboardShortcut::new(Modifiers::ALT, Key::ArrowLeft);
const SC_PRINT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::P);
const SC_UNDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Z);
const SC_REDO: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::Y);
const SC_REDO2: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::Z);
const SC_SAVE: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::S);
const SC_SAVE_AS: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::S);
const SC_HIGHLIGHT: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::H);

impl PdfEditorApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        crate::fontpick::warm_up();
        crate::open_requests::wake_with(&cc.egui_ctx);
        // The app owns Ctrl +/-/0 for document zoom, not UI scaling.
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        crate::theme::install(&cc.egui_ctx);
        let svc = start_engine();
        let recent = cc.storage.and_then(|s| eframe::get_value::<RecentFiles>(s, RECENT_KEY)).unwrap_or_default();
        let terms = cc.storage.and_then(|s| eframe::get_value::<crate::terms::Accepted>(s, TERMS_KEY)).unwrap_or_default();
        let install_id = cc
            .storage
            .and_then(|s| eframe::get_value::<String>(s, INSTALL_KEY))
            .filter(|id| !id.is_empty())
            .unwrap_or_else(crate::usage::new_install_id);
        // Nothing is counted until the current terms are accepted.
        let usage = if terms.current() {
            let mut u = crate::usage::Usage::start(&install_id);
            u.app_start();
            u
        } else {
            crate::usage::Usage::off()
        };
        Self {
            svc,
            viewer: None,
            error: None,
            password: None,
            sidebar: cc.storage.and_then(|s| eframe::get_value::<bool>(s, SIDEBAR_KEY)).unwrap_or(true),
            side_tab: SideTab::Thumbnails,
            side_follow: None,
            strip_input: String::new(),
            page_input: String::new(),
            search: SearchUi::default(),
            recent,
            uri_prompt: None,
            notice: None,
            cert: Default::default(),
            sigs: Default::default(),
            shrink: Default::default(),
            ocr: Default::default(),
            print_ui: None,
            note_prompt: None,
            confirm: None,
            allow_close: false,
            edit_pane: cc.storage.and_then(|s| eframe::get_value::<bool>(s, PANE_KEY)).unwrap_or(true),
            page_pane: pane::PagePane {
                sign: sign::SignPanel::with_saved(cc.storage.and_then(|s| eframe::get_value::<sign::SavedMarks>(s, SIGN_KEY)).unwrap_or_default()),
                ..Default::default()
            },
            terms,
            install_id,
            usage,
            about: false,
            terms_window: false,
            designer: None,
        }
    }

    /// Opens the template designer: a new template, a built-in sample, or
    /// one picked from disk.
    pub(crate) fn start_designer(&mut self, ctx: &egui::Context, how: DesignerStart) {
        let svc = self.svc.as_ref().ok().cloned();
        let made = match how {
            DesignerStart::Blank => Ok(crate::designer::Designer::blank(svc, ctx)),
            DesignerStart::Sample(folder) => crate::designer::Designer::from_sample(folder, svc, ctx),
            DesignerStart::Open => match rfd::FileDialog::new().set_title("Open a template").add_filter("Pagefern template", &["pft", "json"]).pick_file() {
                Some(p) => crate::designer::Designer::open(&p, svc, ctx),
                None => return,
            },
            DesignerStart::FromPdf(p) => crate::designer::Designer::from_pdf(&p, svc, ctx),
            DesignerStart::OpenFolder => match rfd::FileDialog::new().set_title("Open a template folder (with template.json)").pick_folder() {
                Some(p) => crate::designer::Designer::open(&p, svc, ctx),
                None => return,
            },
        };
        match made {
            Ok(d) => self.designer = Some(d),
            Err(e) => self.error = Some(format!("Could not make or open the template: {e}")),
        }
    }

    fn is_dirty(&self) -> bool {
        self.viewer.as_ref().is_some_and(|v| v.edit.dirty)
    }

    /// Runs an edit, undo or redo and shows the result.
    fn run_edit(&mut self, f: impl FnOnce(&RenderService, DocId) -> Result<(DocInfo, EditState), RenderError>) {
        let (Ok(svc), Some(v)) = (&self.svc, self.viewer.as_mut()) else { return };
        // Start a new generation first, so tiles of the old document that
        // are still queued are dropped.
        let generation = svc.next_generation();
        match f(svc, v.info.id) {
            Ok((info, state)) => {
                v.replace_document(info, state, generation);
                v.edits = svc.edit_history(v.info.id).unwrap_or_default();
                match v.picked {
                    Some(i) if i < v.edits.len() => self.page_pane.draft = Some((i, v.edits[i].clone())),
                    _ => {
                        v.picked = None;
                        self.page_pane.draft = None;
                    }
                }
                self.error = None;
            }
            Err(e) => self.error = Some(format!("That change did not work: {e}")),
        }
    }

    fn edit(&mut self, op: EditOp) {
        self.notice = None;
        self.run_edit(|svc, doc| svc.edit(doc, op));
    }

    /// Applies `op` as a new change, or in place of the earlier change at
    /// `replace` in the history.
    fn edit_or_replace(&mut self, replace: Option<usize>, op: EditOp) {
        match replace {
            Some(index) => self.replace_edit(index, op),
            None => self.edit(op),
        }
    }

    /// Puts `op` in place of the earlier change at `index`, keeping every
    /// later change.
    fn replace_edit(&mut self, index: usize, op: EditOp) {
        self.notice = None;
        self.run_edit(|svc, doc| svc.replace_edit(doc, index, op));
        if self.error.is_none() {
            self.notice = Some(format!("Change {} updated.", index + 1));
        }
    }

    /// Takes the earlier change at `index` out of the document.
    fn remove_edit(&mut self, index: usize) {
        self.notice = None;
        self.run_edit(|svc, doc| svc.remove_edit(doc, index));
        if self.error.is_none() {
            self.notice = Some(format!("Change {} taken out. Undo brings it back.", index + 1));
            if let Some(v) = self.viewer.as_mut() {
                v.picked = None;
            }
            self.page_pane.draft = None;
        }
    }

    /// Opens the earlier change at `index` in the edit pane, and on its
    /// page when it is a copied or covered area.
    fn pick_edit(&mut self, index: usize) {
        let Some(v) = self.viewer.as_mut() else { return };
        let Some(op) = v.edits.get(index).cloned() else { return };
        v.picked = Some(index);
        self.edit_pane = true;
        // A reopened picture is the one placed, paper already cleared or not.
        self.page_pane.picture_original = None;
        if let pe_render::EditOp::AddStamp { stamp, .. } = &op {
            let pp = &mut self.page_pane;
            pp.stamp_color = stamp.color;
            match &stamp.face {
                pe_render::draw::StampFace::Words { text, detail } => {
                    pp.stamp_mark = None;
                    pp.stamp_words = text.clone();
                    pp.stamp_detail_on = !detail.is_empty();
                    if !detail.is_empty() {
                        pp.stamp_detail = detail.clone();
                    }
                }
                face => pp.stamp_mark = Some(face.clone()),
            }
        }
        if !v.reopen_area(index)
            && !v.reopen_place(index)
            && let Some((page, _)) = crate::history::region_now(&v.edits, index)
        {
            v.show_page(page);
        }
        self.page_pane.draft = Some((index, op));
    }

    fn undo(&mut self) {
        if self.viewer.as_ref().is_some_and(|v| v.edit.can_undo) {
            self.run_edit(|svc, doc| svc.undo(doc));
        }
    }

    fn redo(&mut self) {
        if self.viewer.as_ref().is_some_and(|v| v.edit.can_redo) {
            self.run_edit(|svc, doc| svc.redo(doc));
        }
    }

    /// Redact: marks every place the words in the Find box appear.
    fn mark_found(&mut self) {
        let (Ok(svc), Some(v)) = (&self.svc, self.viewer.as_mut()) else { return };
        let q = self.page_pane.redact_find.trim().to_string();
        match svc.search(v.info.id, &q, false) {
            Ok(hits) => {
                let before = v.redact_marks.len();
                for h in &hits {
                    for r in &h.rects {
                        let m = PageRect { x: r.x - 1.0, y: r.y - 1.0, w: r.w + 2.0, h: r.h + 2.0 };
                        if !v.redact_marks.iter().any(|(p, o)| *p == h.page && (o.x - m.x).abs() < 0.5 && (o.y - m.y).abs() < 0.5 && (o.w - m.w).abs() < 0.5) {
                            v.redact_marks.push((h.page, m));
                        }
                    }
                }
                let added = v.redact_marks.len() - before;
                if let Some(h) = hits.first() {
                    v.show_page(h.page);
                }
                self.notice = Some(match hits.len() {
                    0 => format!("“{q}” isn't in the document's text. Scanned pages need Make searchable first."),
                    n => format!("Found “{q}” {n} time{}, {added} new mark{}. Check them, then press Redact marked areas.", if n == 1 { "" } else { "s" }, if added == 1 { "" } else { "s" }),
                });
            }
            Err(e) => self.error = Some(format!("Could not search: {e}")),
        }
    }

    /// Redact: applies the marks, one change per page, with the hidden
    /// information ticked, as one step.
    fn redact_marked(&mut self) {
        let Some(v) = self.viewer.as_mut() else { return };
        let pp = &self.page_pane;
        let color = if pp.redact_white { [255, 255, 255] } else { [0, 0, 0] };
        let marks = std::mem::take(&mut v.redact_marks);
        let mut pages: Vec<usize> = marks.iter().map(|m| m.0).collect();
        pages.sort_unstable();
        pages.dedup();
        let mut ops: Vec<EditOp> = pages
            .iter()
            .map(|&page| EditOp::Redact { page, areas: marks.iter().filter(|m| m.0 == page).map(|m| m.1).collect(), color })
            .collect();
        if pp.redact_details || pp.redact_attachments || pp.redact_scripts {
            ops.push(EditOp::RemoveHiddenInfo { details: pp.redact_details, attachments: pp.redact_attachments, scripts: pp.redact_scripts });
        }
        let n = ops.len();
        let Some(op) = (match n {
            0 => None,
            1 => ops.pop(),
            _ => Some(EditOp::Batch { ops }),
        }) else {
            return;
        };
        self.edit(op);
        if self.error.is_some() {
            if let Some(v) = self.viewer.as_mut() {
                v.redact_marks = marks;
            }
        } else {
            self.notice = Some(if marks.is_empty() {
                "Hidden information will be removed when you save.".to_string()
            } else {
                format!(
                    "Redacted {} area{}. Save to take {} out of the file for good.",
                    marks.len(),
                    if marks.len() == 1 { "" } else { "s" },
                    if marks.len() == 1 { "it" } else { "them" }
                )
            });
        }
    }

    /// Marks up the selected text, one change per page.
    fn markup(&mut self, kind: MarkupKind) {
        let (Ok(svc), Some(v)) = (&self.svc, self.viewer.as_mut()) else { return };
        let lines = v.selection_lines(svc);
        if lines.is_empty() {
            self.notice = Some("Select some text first.".into());
            return;
        }
        let color = match kind {
            MarkupKind::Highlight => HIGHLIGHT,
            MarkupKind::Underline => UNDERLINE,
            MarkupKind::StrikeOut => STRIKE,
        };
        for (page, rects) in lines {
            self.edit(EditOp::Markup { page, kind, rects, color });
        }
    }

    /// Saves the document. Save writes the changes onto the end of the file
    /// (fast, and the original bytes stay as they were); Save As writes a
    /// fresh, compact copy. Returns whether it was saved.
    fn save_doc(&mut self, save_as: bool) -> bool {
        let (Ok(svc), Some(v)) = (&self.svc, self.viewer.as_mut()) else { return false };
        let current = v.info.path.clone();
        let target = match (&current, save_as) {
            (Some(p), false) => Some(p.clone()),
            _ => {
                let name = current
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "document.pdf".into());
                let mut dialog = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_file_name(name);
                if let Some(dir) = current.as_ref().and_then(|p| p.parent()) {
                    dialog = dialog.set_directory(dir);
                }
                dialog.save_file()
            }
        };
        let Some(path) = target else { return false };
        // A full save rewrites the file and breaks digital signatures. An
        // incremental save writes the original bytes plus an update, which
        // is a complete file anywhere, so signed files always save that way.
        // Removed covered content always means a full save (the engine
        // insists), so the old bytes can't keep it.
        let signed = v.info.signature_count;
        let removes = v.edit.removes_content;
        let mode = if (save_as && signed == 0) || removes { SaveMode::Full } else { SaveMode::Incremental };
        match svc.save(v.info.id, &path, mode) {
            Ok(state) => {
                v.edit = state;
                v.info.path = Some(path.clone());
                self.recent.opened(&path);
                if signed > 0 {
                    self.sigs.request(&path);
                }
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                self.notice = Some(if signed > 0 && removes {
                    format!("Saved {name}. Removing covered content rewrote the file, so its signature{} no longer valid", if signed == 1 { " is" } else { "s are" })
                } else if signed > 0 {
                    format!("Saved {name}, keeping its signature{} valid", if signed == 1 { "" } else { "s" })
                } else {
                    format!("Saved {name}")
                });
                self.error = None;
                true
            }
            Err(e) => {
                self.error = Some(format!("Could not save: {e}"));
                false
            }
        }
    }

    /// Notes the current page of the open file in the Recent list.
    fn remember_position(&mut self) {
        if let Some(v) = &self.viewer
            && let Some(path) = &v.info.path
        {
            self.recent.update(path, v.current_page, v.rotation.quarter_turns());
        }
    }

    /// Opens a file, first asking what to do with unsaved changes.
    fn open(&mut self, path: PathBuf, password: Option<String>) {
        if self.is_dirty() {
            self.confirm = Some(AfterConfirm::Open(path, password));
            return;
        }
        self.open_now(path, password);
    }

    fn open_now(&mut self, path: PathBuf, password: Option<String>) {
        let Ok(svc) = &self.svc else { return };
        // A new generation drops tiles of the old document still queued, and
        // the new view must ask under it: the renderer ignores requests from
        // generations it has moved past.
        let generation = svc.next_generation();
        match svc.open_file(&path, password) {
            Ok(info) => {
                if let Some(v) = &self.viewer
                    && let Some(p) = &v.info.path
                {
                    self.recent.update(p, v.current_page, v.rotation.quarter_turns());
                }
                if let Some(old) = self.viewer.take() {
                    svc.close(old.info.id);
                }
                // Outline-first documents open on the outline tab.
                self.side_tab = if info.outline.is_empty() { SideTab::Thumbnails } else { SideTab::Outline };
                if info.signature_count > 0 {
                    self.sigs.request(&path);
                } else {
                    self.sigs.clear();
                }
                let mut viewer = Viewer::new(info, generation);
                if let Some(r) = self.recent.get(&path) {
                    for _ in 0..r.rotation % 4 {
                        viewer.rotate(true);
                    }
                    if r.page > 0 && r.page < viewer.page_count() {
                        viewer.restore_page = Some(r.page);
                    }
                }
                self.recent.opened(&path);
                self.viewer = Some(viewer);
                self.page_pane.smart.reset();
                self.notice = None;
                self.page_input = "1".into();
                self.search.searched_for.clear();
                self.error = None;
                self.password = None;
            }
            Err(RenderError::PasswordRequired) => {
                self.password = Some(PasswordPrompt { path, input: String::new(), wrong: false });
            }
            Err(RenderError::WrongPassword) => {
                self.password = Some(PasswordPrompt { path, input: String::new(), wrong: true });
            }
            Err(e) => {
                if !path.exists() {
                    self.recent.remove(&path);
                }
                self.error = Some(format!("Could not open {}: {e}", path.display()));
            }
        }
    }

    fn copy_selection(&mut self, ctx: &egui::Context) {
        let (Ok(svc), Some(v)) = (&self.svc, self.viewer.as_mut()) else { return };
        let text = v.selected_text(svc);
        if !text.is_empty() {
            let n = text.chars().count();
            ctx.copy_text(text);
            self.notice = Some(format!("Copied {n} characters"));
        }
    }

    fn open_print_dialog(&mut self) {
        let Some(v) = &self.viewer else { return };
        if v.info.path.is_none() {
            self.error = Some("This document has no file on disk to print.".into());
            return;
        }
        let page = v.current_page + 1;
        self.print_ui = Some(PrintUi {
            printers: print::printers(),
            printer: None,
            copies: 1,
            all_pages: true,
            range: page.to_string(),
            fit: true,
            error: None,
        });
    }

    fn open_dialog(&mut self) {
        if let Some(path) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).pick_file() {
            self.open(path, None);
        }
    }

    fn run_search(&mut self) {
        let (Ok(svc), Some(v)) = (&self.svc, self.viewer.as_mut()) else { return };
        let q = self.search.query.trim().to_owned();
        if q.is_empty() {
            v.search_hits.clear();
            v.search_current = None;
            self.search.searched_for.clear();
            return;
        }
        if q == self.search.searched_for && !v.search_hits.is_empty() {
            // Same query again: step to the next hit.
            let next = v.search_current.map(|i| (i + 1) % v.search_hits.len()).unwrap_or(0);
            v.reveal_hit(next);
            return;
        }
        match svc.search(v.info.id, &q, self.search.match_case) {
            Ok(hits) => {
                v.search_hits = hits;
                v.search_current = None;
                self.search.searched_for = q;
                // Start from the first hit at or after the current page.
                let start = v.search_hits.iter().position(|h| h.page >= v.current_page).unwrap_or(0);
                if !v.search_hits.is_empty() {
                    v.reveal_hit(start);
                }
            }
            Err(e) => self.error = Some(format!("Search failed: {e}")),
        }
    }

    fn step_search(&mut self, forward: bool) {
        let Some(v) = self.viewer.as_mut() else { return };
        let n = v.search_hits.len();
        if n == 0 {
            return;
        }
        let i = match (v.search_current, forward) {
            (Some(i), true) => (i + 1) % n,
            (Some(i), false) => (i + n - 1) % n,
            (None, _) => 0,
        };
        v.reveal_hit(i);
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.input_mut(|i| i.consume_shortcut(&SC_OPEN)) {
            self.open_dialog();
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SC_FIND)) {
            self.search.focus = true;
        }
        let typing = ctx.egui_wants_keyboard_input();
        if self.viewer.is_some() && ctx.input_mut(|i| i.consume_shortcut(&SC_PRINT)) {
            self.open_print_dialog();
        }
        if self.viewer.is_some() {
            if ctx.input_mut(|i| i.consume_shortcut(&SC_SAVE_AS)) {
                self.save_doc(true);
            }
            if ctx.input_mut(|i| i.consume_shortcut(&SC_SAVE)) {
                self.save_doc(false);
            }
            if !typing {
                if ctx.input_mut(|i| i.consume_shortcut(&SC_REDO2) || i.consume_shortcut(&SC_REDO)) {
                    self.redo();
                }
                if ctx.input_mut(|i| i.consume_shortcut(&SC_UNDO)) {
                    self.undo();
                }
                if ctx.input_mut(|i| i.consume_shortcut(&SC_HIGHLIGHT)) {
                    self.markup(MarkupKind::Highlight);
                }
            }
        }
        // Ctrl+C reaches egui as a Copy event rather than a key press.
        if !typing && ctx.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy))) {
            self.copy_selection(ctx);
        }
        let Some(v) = self.viewer.as_mut() else { return };
        if ctx.input_mut(|i| i.consume_shortcut(&SC_ROTATE_CCW)) {
            v.rotate(false);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SC_ROTATE_CW)) {
            v.rotate(true);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SC_BACK)) {
            v.go_back();
        }
        if !typing && ctx.input_mut(|i| i.consume_shortcut(&SC_SELECT_ALL)) {
            v.select_all();
        }
        if !typing && ctx.input(|i| i.key_pressed(Key::Escape)) {
            // The first Esc drops what is open; the next leaves the tool.
            if !v.cancel_open_edit() {
                v.selection = None;
                v.set_tool(Tool::Select);
            }
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SC_ZOOM_IN) || i.consume_shortcut(&SC_ZOOM_IN2)) {
            v.zoom_in(None);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SC_ZOOM_OUT)) {
            v.zoom_out(None);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SC_ACTUAL)) {
            v.set_zoom(Zoom { factor: 1.0, fit: FitMode::None }, None);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SC_FIT_PAGE)) {
            v.set_fit(FitMode::Page);
        }
        if ctx.input_mut(|i| i.consume_shortcut(&SC_FIT_WIDTH)) {
            v.set_fit(FitMode::Width);
        }
        if typing {
            return;
        }
        let (next, prev, home, end) = ctx.input(|i| {
            (
                i.key_pressed(Key::PageDown) || (i.key_pressed(Key::ArrowRight) && i.modifiers.is_none()),
                i.key_pressed(Key::PageUp) || (i.key_pressed(Key::ArrowLeft) && i.modifiers.is_none()),
                i.key_pressed(Key::Home),
                i.key_pressed(Key::End),
            )
        });
        if next {
            v.next_page();
        }
        if prev {
            v.prev_page();
        }
        if home {
            v.go_to_page(0);
        }
        if end {
            v.go_to_page(usize::MAX);
        }
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if let Some(e) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, e);
                return;
            }
            if let Some(n) = &self.notice {
                ui.label(n);
                ui.separator();
            }
            match &self.viewer {
                Some(v) => {
                    let name = v
                        .info
                        .path
                        .as_ref()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    let changes = if v.edit.dirty { "  ·  unsaved changes" } else { "" };
                    ui.label(format!("{name}  ·  page {} of {}  ·  {}%{changes}", v.current_page + 1, v.page_count(), v.zoom.percent()));
                    if !self.sigs.list.is_empty() {
                        let n = self.sigs.list.len();
                        let (glyph, text, color) = if self.sigs.any_bad() {
                            (crate::theme::icon::SEAL_WARNING, "signature problem".to_owned(), ui.visuals().error_fg_color)
                        } else {
                            (crate::theme::icon::SEAL_CHECK, if n == 1 { "signed".to_owned() } else { format!("{n} signatures") }, ui.visuals().hyperlink_color)
                        };
                        let r = ui.add(egui::Button::new(RichText::new(format!("{glyph} {text}")).color(color).small()).frame_when_inactive(false));
                        if r.on_hover_text("Show the signatures").clicked() {
                            self.side_tab = SideTab::Signatures;
                            self.sidebar = true;
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let s = v.stats;
                        let (thumbs, thumb_bytes) = v.thumb_memory();
                        let mut text = format!(
                            "tiles {} ({:.0} MB) · thumbnails {thumbs} ({:.0} MB) · rendering {}",
                            s.tiles_cached,
                            s.tile_mb,
                            thumb_bytes as f64 / 1048576.0,
                            s.in_flight
                        );
                        if let Ok(svc) = &self.svc {
                            let restarts = svc.restart_count();
                            if restarts > 0 {
                                text.push_str(&format!(" · engine restarted {restarts}×"));
                            }
                            if !svc.is_isolated() {
                                text.push_str(" · in-process engine");
                            }
                        }
                        if !v.failed_pages.is_empty() {
                            text.push_str(&format!(" · {} page(s) not shown", v.failed_pages.len()));
                        }
                        ui.label(RichText::new(text).small().weak());
                    });
                }
                None => {
                    ui.label("Open a PDF with Ctrl+O, the Open button, or by dropping a file on the window.");
                }
            }
        });
    }

    fn password_dialog(&mut self, ctx: &egui::Context) {
        let mut submit = None;
        let mut cancel = false;
        if let Some(p) = &mut self.password {
            egui::Window::new("Password required")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                .show(ctx, |ui| {
                    let name = p.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    ui.label(format!("{name} is protected. Enter its password to open it."));
                    if p.wrong {
                        ui.colored_label(ui.visuals().error_fg_color, "That password is not correct.");
                    }
                    let r = ui.add(egui::TextEdit::singleline(&mut p.input).password(true).desired_width(260.0));
                    r.request_focus();
                    ui.horizontal(|ui| {
                        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                        if ui.button("Open").clicked() || enter {
                            submit = Some((p.path.clone(), p.input.clone()));
                        }
                        if ui.button("Cancel").clicked() {
                            cancel = true;
                        }
                    });
                });
        }
        if cancel {
            self.password = None;
        }
        if let Some((path, pw)) = submit {
            self.open_now(path, Some(pw));
        }
    }
}

impl eframe::App for PdfEditorApp {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.remember_position();
        eframe::set_value(storage, RECENT_KEY, &self.recent);
        eframe::set_value(storage, PANE_KEY, &self.edit_pane);
        eframe::set_value(storage, SIDEBAR_KEY, &self.sidebar);
        eframe::set_value(storage, SIGN_KEY, &self.page_pane.sign.saved);
        eframe::set_value(storage, TERMS_KEY, &self.terms);
        eframe::set_value(storage, INSTALL_KEY, &self.install_id);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        // The Terms of Use come first: nothing else is shown (and files from
        // the command line wait) until they are accepted.
        if !self.terms.current() {
            match crate::terms::gate(ui, !self.terms.version.is_empty()) {
                Some(crate::terms::Choice::Agree) => {
                    self.terms = crate::terms::Accepted::now();
                    if let Some(storage) = frame.storage_mut() {
                        eframe::set_value(storage, TERMS_KEY, &self.terms);
                        eframe::set_value(storage, INSTALL_KEY, &self.install_id);
                        storage.flush();
                    }
                    self.usage = crate::usage::Usage::start(&self.install_id);
                    self.usage.app_start();
                }
                Some(crate::terms::Choice::Quit) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                None => {}
            }
            return;
        }

        // The template designer takes the whole window while it is open.
        if let Some(d) = self.designer.as_mut() {
            // A PDF with unsaved edits behind the designer: close the
            // designer and ask about the PDF as usual.
            if ctx.input(|i| i.viewport().close_requested()) && !d.is_dirty() && self.viewer.as_ref().is_some_and(|v| v.edit.dirty) && !self.allow_close {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.designer = None;
                self.confirm = Some(AfterConfirm::Quit);
                return;
            }
            if let crate::designer::Action::Close = d.ui(ui) {
                self.designer = None;
                ctx.request_repaint();
            }
            return;
        }

        // Files from the command line or, on macOS, from Finder. Pagefern
        // shows one document at a time, so the first one opens.
        let mut asked = crate::open_requests::take();
        // A template (.pft or template.json) opens in the designer.
        if let Some(i) = asked.iter().position(|p| is_template(p)) {
            let p = asked.remove(i);
            let svc = self.svc.as_ref().ok().cloned();
            match crate::designer::Designer::open(&p, svc, &ctx) {
                Ok(d) => {
                    self.designer = Some(d);
                    return;
                }
                Err(e) => self.error = Some(format!("Could not open the template: {e}")),
            }
        }
        if let Some(p) = asked.first() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.open(p.clone(), None);
            if asked.len() > 1 && self.confirm.is_none() {
                self.notice = Some(format!("Opened {}. Pagefern shows one file at a time; open the other {} from Open or Recent.", shrink::file_name(p), asked.len() - 1));
            }
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| { let p = f.path(); (!p.as_os_str().is_empty()).then(|| p.to_path_buf()) }).collect());
        if let Some(p) = dropped.into_iter().next() {
            // A picture dropped on an open document is added to it; anything
            // else is opened.
            match self.viewer.as_mut() {
                _ if is_template(&p) => {
                    let svc = self.svc.as_ref().ok().cloned();
                    match crate::designer::Designer::open(&p, svc, &ctx) {
                        Ok(d) => self.designer = Some(d),
                        Err(e) => self.error = Some(format!("Could not open the template: {e}")),
                    }
                }
                Some(v) if pane::is_picture(&p) => {
                    if let Err(e) = pane::start_picture(&mut self.page_pane, v, &p) {
                        self.error = Some(e);
                    }
                }
                _ => self.open(p, None),
            }
        }

        // Deliver finished tiles to the viewer.
        if let (Ok(svc), Some(v)) = (&self.svc, self.viewer.as_mut()) {
            for r in svc.results().try_iter() {
                v.accept(&ctx, r);
            }
        }

        self.poll_signatures(&ctx);
        self.poll_shrink();
        self.poll_ocr();

        // Closing the window with unsaved changes asks first.
        if ctx.input(|i| i.viewport().close_requested()) && self.is_dirty() && !self.allow_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm = Some(AfterConfirm::Quit);
        }

        let title = match &self.viewer {
            Some(v) => {
                let name = v.info.path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
                let t = v.info.title.clone().or(name).unwrap_or_default();
                let mark = if v.edit.dirty { "● " } else { "" };
                format!("{mark}{t} - {}", crate::PRODUCT_NAME)
            }
            None => crate::PRODUCT_NAME.into(),
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));

        self.shortcuts(&ctx);

        let bar = egui::Frame::new().fill(ui.visuals().panel_fill).inner_margin(egui::Margin::symmetric(10, 6));
        egui::Panel::top("toolbar").frame(bar).show(ui, |ui| self.toolbar(ui));
        egui::Panel::bottom("status").frame(bar.inner_margin(egui::Margin::symmetric(12, 4))).show(ui, |ui| self.status_bar(ui));

        if self.svc.is_err() {
            egui::CentralPanel::default().show(ui, |ui| self.no_engine(ui));
            return;
        }

        if let Some(v) = self.viewer.as_mut() {
            v.keys_for_open_edit(ui.ctx());
        }
        if self.viewer.is_some() {
            let side = crate::theme::panel_frame(ui);
            let strip = side.inner_margin(egui::Margin::symmetric(4, 8));
            // The panels keep the width they're dragged to, and egui saves it
            // between launches. The ids changed when the panels stopped
            // widening by themselves, so widths saved while they did are
            // dropped once.
            if self.sidebar {
                egui::Panel::left("sidebar-2").frame(side).default_size(230.0).size_range(150.0..=420.0).show(ui, |ui| crate::theme::fixed_width(ui, |ui| self.sidebar(ui)));
            } else {
                egui::Panel::left("page-strip").frame(strip).resizable(false).exact_size(shell::STRIP_W).show(ui, |ui| self.page_strip(ui));
            }
            if self.edit_pane {
                egui::Panel::right("edit-pane-2").frame(side).default_size(330.0).size_range(250.0..=460.0).show(ui, |ui| crate::theme::fixed_width(ui, |ui| self.edit_pane(ui)));
            } else {
                egui::Panel::right("edit-strip").frame(strip).resizable(false).exact_size(shell::STRIP_W).show(ui, |ui| self.edit_strip(ui));
            }
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(ui.visuals().extreme_bg_color))
            .show(ui, |ui| {
                if let (Ok(svc), Some(v)) = (&self.svc, self.viewer.as_mut()) {
                    v.show_canvas(ui, svc);
                    match v.request.take() {
                        Some(CanvasRequest::OpenUri(u)) if openable_uri(&u) => self.uri_prompt = Some(u),
                        Some(CanvasRequest::OpenUri(_)) | Some(CanvasRequest::Unsupported) => {
                            self.notice = Some("Pagefern only opens web and mail links.".into());
                        }
                        Some(CanvasRequest::PlaceNote { page, x, y }) => {
                            v.set_tool(Tool::Select);
                            self.note_prompt = Some(NotePrompt { page, x, y, text: String::new() });
                        }
                        Some(CanvasRequest::SetField { page, index, value }) => {
                            self.edit(EditOp::SetField { page, index, value });
                        }
                        Some(CanvasRequest::ReplaceText { page, index, text }) => {
                            self.edit(EditOp::ReplaceText { page, index, text });
                        }
                        Some(CanvasRequest::ReplaceParagraph { page, indices, text }) => {
                            self.edit(EditOp::ReplaceParagraph { page, indices, text });
                        }
                        Some(CanvasRequest::AddText { page, x, y, text, font, size, color, face }) => {
                            self.edit(EditOp::AddText { page, x, y, text, font, size, color, face });
                        }
                        Some(CanvasRequest::CopyArea { page, shape, source, dest, replace }) => {
                            self.edit_or_replace(replace, EditOp::CopyArea { page, shape, source, dest, feather: 0.0, redact: false });
                        }
                        Some(CanvasRequest::CoverArea { page, shape, dest, patches, soft, replace }) => {
                            self.edit_or_replace(replace, EditOp::CoverArea { page, shape, dest, patches, soft });
                        }
                        Some(CanvasRequest::Place { op, replace }) => self.edit_or_replace(replace, op),
                        Some(CanvasRequest::Erase { index }) => self.remove_edit(index),
                        Some(CanvasRequest::PickEdit { index }) => self.pick_edit(index),
                        Some(CanvasRequest::SmartSample { page, rect }) => {
                            self.page_pane.smart.pick(svc, v.info.id, page, rect, ui.ctx());
                            self.edit_pane = true;
                        }
                        None => {}
                    }
                } else {
                    self.welcome(ui);
                }
            });

        self.finish_apply(&ctx);
        self.password_dialog(&ctx);
        self.uri_dialog(&ctx);
        self.print_dialog(&ctx);
        self.note_dialog(&ctx);
        self.cert_dialog(&ctx);
        self.shrink_dialog(&ctx);
        self.ocr_dialog(&ctx);
        self.confirm_dialog(&ctx);
        self.about_window(&ctx);
        self.count_usage();
    }
}

impl PdfEditorApp {
    fn welcome(&mut self, ui: &mut egui::Ui) {
        let mut pick = None;
        let mut design = false;
        ui.vertical_centered(|ui| {
            ui.add_space(ui.available_height() * 0.25);
            ui.label(RichText::new("Drop a PDF here, or press Ctrl+O").size(18.0).weak());
            if !self.recent.files.is_empty() {
                ui.add_space(16.0);
                ui.label(RichText::new("Recent").strong());
                for f in self.recent.files.iter().take(8) {
                    let name = f.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let label = if f.page > 0 { format!("{name}  (page {})", f.page + 1) } else { name };
                    if ui.link(label).on_hover_text(f.path.display().to_string()).clicked() {
                        pick = Some(f.path.clone());
                    }
                }
            }
            ui.add_space(24.0);
            if ui.link("Or design a PDF template filled from JSON data").on_hover_text("Invoices, statements, certificates: Templates > New template").clicked() {
                design = true;
            }
        });
        if design {
            let ctx = ui.ctx().clone();
            self.start_designer(&ctx, DesignerStart::Blank);
        }
        if let Some(p) = pick {
            self.open(p, None);
        }
    }

    fn uri_dialog(&mut self, ctx: &egui::Context) {
        let Some(uri) = self.uri_prompt.clone() else { return };
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("open-link")).show(ctx, |ui| {
            ui.set_max_width(420.0);
            ui.heading("Open this link?");
            ui.add_space(4.0);
            ui.label("The document wants to open this address in your browser:");
            ui.add(egui::Label::new(RichText::new(&uri).monospace()).wrap());
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Open link").clicked() {
                    if let Err(e) = open::that_detached(&uri) {
                        self.error = Some(format!("Could not open the link: {e}"));
                    }
                    close = true;
                }
                if ui.button("Cancel").clicked() {
                    close = true;
                }
            });
        });
        if close || modal.should_close() {
            self.uri_prompt = None;
        }
    }

    fn print_dialog(&mut self, ctx: &egui::Context) {
        let Some(pu) = self.print_ui.as_mut() else { return };
        let Some(v) = &self.viewer else {
            self.print_ui = None;
            return;
        };
        let Some(path) = v.info.path.clone() else {
            self.print_ui = None;
            return;
        };
        let count = v.page_count();
        let dirty = v.edit.dirty;
        let mut send = false;
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("print")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.heading("Print");
            ui.add_space(6.0);
            egui::Grid::new("print-grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                ui.label("Printer");
                let current = pu.printer.clone().unwrap_or_else(|| "Default printer".into());
                egui::ComboBox::from_id_salt("printer").selected_text(current).show_ui(ui, |ui| {
                    ui.selectable_value(&mut pu.printer, None, "Default printer");
                    for p in &pu.printers {
                        ui.selectable_value(&mut pu.printer, Some(p.clone()), p);
                    }
                });
                ui.end_row();
                ui.label("Copies");
                ui.add(egui::DragValue::new(&mut pu.copies).range(1..=99));
                ui.end_row();
                ui.label("Pages");
                ui.vertical(|ui| {
                    ui.radio_value(&mut pu.all_pages, true, format!("All {count}"));
                    ui.add_enabled_ui(print::SUPPORTS_PAGE_RANGES, |ui| {
                        ui.horizontal(|ui| {
                            ui.radio_value(&mut pu.all_pages, false, "Pages");
                            let r = ui.add(egui::TextEdit::singleline(&mut pu.range).desired_width(120.0).hint_text("e.g. 1-3, 7"));
                            if r.changed() {
                                pu.all_pages = false;
                            }
                        });
                    });
                    if !print::SUPPORTS_PAGE_RANGES {
                        ui.label(RichText::new("Windows prints every page through your PDF program.").small().weak());
                    }
                });
                ui.end_row();
                ui.label("");
                ui.checkbox(&mut pu.fit, "Shrink to fit the paper");
                ui.end_row();
            });
            if dirty {
                ui.label(RichText::new("Unsaved changes are not printed. Save first to include them.").small());
            }
            if let Some(e) = &pu.error {
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                send = ui.button("Print").clicked();
                close = ui.button("Cancel").clicked();
            });
        });
        if send {
            let pages = if pu.all_pages {
                Ok(None)
            } else {
                pe_core::pages::parse_ranges(&pu.range, count).map(|r| Some(pe_core::pages::format_ranges(&r)))
            };
            match pages {
                Err(e) => pu.error = Some(format!("Pages: {e}")),
                Ok(pages) => {
                    let job = PrintJob { printer: pu.printer.clone(), copies: pu.copies, pages, fit_to_page: pu.fit };
                    match print::print(&path, &job) {
                        Ok(msg) => {
                            self.notice = Some(msg);
                            self.print_ui = None;
                        }
                        Err(e) => pu.error = Some(e),
                    }
                }
            }
        } else if close || modal.should_close() {
            self.print_ui = None;
        }
    }

    fn note_dialog(&mut self, ctx: &egui::Context) {
        let Some(np) = self.note_prompt.as_mut() else { return };
        let mut add = false;
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("note")).show(ctx, |ui| {
            ui.set_width(340.0);
            ui.heading(format!("Note on page {}", np.page + 1));
            ui.add_space(4.0);
            let r = ui.add(egui::TextEdit::multiline(&mut np.text).desired_rows(4).desired_width(f32::INFINITY).hint_text("Write the note"));
            r.request_focus();
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                add = ui.add_enabled(!np.text.trim().is_empty(), egui::Button::new("Add note")).clicked();
                close = ui.button("Cancel").clicked();
            });
        });
        if add {
            let NotePrompt { page, x, y, text } = self.note_prompt.take().expect("checked above");
            self.edit(EditOp::Note { page, x, y, text: text.trim().to_owned(), color: NOTE });
        } else if close || modal.should_close() {
            self.note_prompt = None;
        }
    }

    fn confirm_dialog(&mut self, ctx: &egui::Context) {
        if self.confirm.is_none() {
            return;
        }
        let name = self
            .viewer
            .as_ref()
            .and_then(|v| v.info.path.as_ref())
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "this document".into());
        let mut choice = None;
        let modal = egui::Modal::new(egui::Id::unique("unsaved")).show(ctx, |ui| {
            ui.set_width(360.0);
            ui.heading(format!("Save changes to {name}?"));
            ui.add_space(4.0);
            ui.label("Your changes are lost if you don't save them.");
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
        if choice == 2 || (choice == 0 && !self.save_doc(false)) {
            self.confirm = None;
            return;
        }
        match self.confirm.take() {
            Some(AfterConfirm::Open(path, password)) => self.open_now(path, password),
            Some(AfterConfirm::Quit) => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            None => {}
        }
    }

    fn no_engine(&self, ui: &mut egui::Ui) {
        let err = self.svc.as_ref().err().cloned().unwrap_or_default();
        ui.vertical_centered(|ui| {
            ui.add_space(60.0);
            ui.heading("PDFium was not found");
            ui.add_space(8.0);
            ui.label("Pagefern renders with Google's PDFium library, which ships as a separate file.");
            ui.label("Run bash scripts/fetch-pdfium.sh (or scripts\\fetch-pdfium.ps1 on Windows) from the project folder,");
            ui.label(format!("or set {} to the library file or its folder, then start Pagefern again.", pe_render::PDFIUM_ENV_VAR));
            ui.add_space(8.0);
            ui.label(RichText::new(err).small().weak());
        });
    }
}
