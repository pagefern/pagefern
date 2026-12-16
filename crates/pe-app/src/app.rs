//! Application shell: toolbar, sidebar, status bar, dialogs, shortcuts.

use crate::print::{self, PrintJob};
use crate::viewer::{CanvasRequest, Tool, Viewer, THUMB_W};
use egui::{Key, KeyboardShortcut, Modifiers, RichText};
use pe_core::{FitMode, LayoutMode, RecentFiles, Zoom};
use pe_render::{DocId, DocInfo, EditOp, EditState, HostExe, MarkupKind, RenderError, RenderService, SaveMode};
use std::path::PathBuf;

mod pane;
mod sign;
mod smart;

const RECENT_KEY: &str = "recent-files";
const PANE_KEY: &str = "edit-pane";
const SIGN_KEY: &str = "saved-signatures";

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
    sidebar: bool,
    side_tab: SideTab,
    page_input: String,
    search: SearchUi,
    pending_open: Option<PathBuf>,
    recent: RecentFiles,
    uri_prompt: Option<String>,
    notice: Option<String>,
    print_ui: Option<PrintUi>,
    note_prompt: Option<NotePrompt>,
    confirm: Option<AfterConfirm>,
    allow_close: bool,
    /// The edit pane on the right is open.
    edit_pane: bool,
    page_pane: pane::PagePane,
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
    pub fn new(cc: &eframe::CreationContext<'_>, initial: Option<PathBuf>) -> Self {
        // The app owns Ctrl +/-/0 for document zoom, not UI scaling.
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let svc = start_engine();
        let recent = cc.storage.and_then(|s| eframe::get_value::<RecentFiles>(s, RECENT_KEY)).unwrap_or_default();
        Self {
            svc,
            viewer: None,
            error: None,
            password: None,
            sidebar: true,
            side_tab: SideTab::Thumbnails,
            page_input: String::new(),
            search: SearchUi::default(),
            pending_open: initial,
            recent,
            uri_prompt: None,
            notice: None,
            print_ui: None,
            note_prompt: None,
            confirm: None,
            allow_close: false,
            edit_pane: cc.storage.and_then(|s| eframe::get_value::<bool>(s, PANE_KEY)).unwrap_or(true),
            page_pane: pane::PagePane {
                sign: sign::SignPanel::with_saved(cc.storage.and_then(|s| eframe::get_value::<sign::SavedMarks>(s, SIGN_KEY)).unwrap_or_default()),
                ..Default::default()
            },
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
                let mut viewer = Viewer::new(info);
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

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui.button("📂 Open").on_hover_text("Open a PDF (Ctrl+O)").clicked() {
                self.open_dialog();
            }
            let mut pick = None;
            ui.add_enabled_ui(!self.recent.files.is_empty(), |ui| {
                ui.menu_button("Recent", |ui| {
                    for f in &self.recent.files {
                        let name = f.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        if ui.button(name).on_hover_text(f.path.display().to_string()).clicked() {
                            pick = Some(f.path.clone());
                            ui.close();
                        }
                    }
                    ui.separator();
                    if ui.button("Clear list").clicked() {
                        self.recent.files.clear();
                        ui.close();
                    }
                });
            });
            if let Some(p) = pick {
                self.open(p, None);
            }
            ui.toggle_value(&mut self.sidebar, "☰").on_hover_text("Show or hide the sidebar");
            ui.separator();

            let has_doc = self.viewer.is_some();
            ui.add_enabled_ui(has_doc, |ui| {
                let mut print_clicked = false;
                if let Some(v) = self.viewer.as_mut() {
                    if ui.add_enabled(v.can_go_back(), egui::Button::new("⮨")).on_hover_text("Back to where you were before following a link (Alt+Left)").clicked() {
                        v.go_back();
                    }
                    if ui.button("⏶").on_hover_text("Previous page (PgUp)").clicked() {
                        v.prev_page();
                    }
                    if ui.button("⏷").on_hover_text("Next page (PgDn)").clicked() {
                        v.next_page();
                    }
                    let resp = ui.add(egui::TextEdit::singleline(&mut self.page_input).desired_width(44.0));
                    if !resp.has_focus() {
                        self.page_input = (v.current_page + 1).to_string();
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
                        && let Ok(n) = self.page_input.trim().parse::<usize>() {
                            v.go_to_page(n.max(1) - 1);
                        }
                    ui.label(format!("/ {}", v.page_count()));
                    ui.separator();

                    if ui.button("−").on_hover_text("Zoom out (Ctrl+-)").clicked() {
                        v.zoom_out(None);
                    }
                    let mut pct = v.zoom.percent().to_string();
                    let r = ui.add(egui::TextEdit::singleline(&mut pct).desired_width(44.0));
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
                        && let Ok(p) = pct.trim().trim_end_matches('%').parse::<f32>() {
                            let mut z = v.zoom;
                            z.set(p / 100.0);
                            v.set_zoom(z, None);
                        }
                    ui.label("%");
                    if ui.button("+").on_hover_text("Zoom in (Ctrl++)").clicked() {
                        v.zoom_in(None);
                    }
                    let fit = v.zoom.fit;
                    if ui.selectable_label(fit == FitMode::Width, "Fit width").on_hover_text("Ctrl+2").clicked() {
                        v.set_fit(FitMode::Width);
                    }
                    if ui.selectable_label(fit == FitMode::Page, "Fit page").on_hover_text("Ctrl+0").clicked() {
                        v.set_fit(FitMode::Page);
                    }
                    if ui.selectable_label(fit == FitMode::None && v.zoom.percent() == 100, "100%").on_hover_text("Ctrl+1").clicked() {
                        v.set_zoom(Zoom { factor: 1.0, fit: FitMode::None }, None);
                    }
                    ui.separator();
                    let facing = v.mode == LayoutMode::Facing;
                    if ui.selectable_label(facing, "Two pages").on_hover_text("Facing pages, like a book").clicked() {
                        v.set_mode(if facing { LayoutMode::Continuous } else { LayoutMode::Facing });
                    }
                    ui.separator();
                    if ui.button("⟲").on_hover_text("Rotate the view left (Ctrl+Shift+R). The file is not changed.").clicked() {
                        v.rotate(false);
                    }
                    if ui.button("⟳").on_hover_text("Rotate the view right (Ctrl+R). The file is not changed.").clicked() {
                        v.rotate(true);
                    }
                    ui.separator();
                    print_clicked = ui.button("🖶 Print").on_hover_text("Print (Ctrl+P)").clicked();
                }
                if print_clicked {
                    self.open_print_dialog();
                }
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_enabled_ui(has_doc, |ui| {
                    ui.toggle_value(&mut self.search.match_case, "Aa").on_hover_text("Match case");
                    let mut step: Option<bool> = None;
                    if ui.button("▼").on_hover_text("Next match").clicked() {
                        step = Some(true);
                    }
                    if ui.button("▲").on_hover_text("Previous match").clicked() {
                        step = Some(false);
                    }
                    if let Some(v) = &self.viewer
                        && !self.search.searched_for.is_empty() {
                            let n = v.search_hits.len();
                            let cur = v.search_current.map(|i| i + 1).unwrap_or(0);
                            ui.label(if n == 0 { "no matches".to_string() } else { format!("{cur} of {n}") });
                        }
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.search.query)
                            .hint_text("Find (Ctrl+F)")
                            .desired_width(180.0),
                    );
                    if self.search.focus {
                        resp.request_focus();
                        self.search.focus = false;
                    }
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        self.run_search();
                        resp.request_focus();
                    }
                    if let Some(f) = step {
                        if self.search.query.trim() != self.search.searched_for {
                            self.run_search();
                        } else {
                            self.step_search(f);
                        }
                    }
                });
            });
        });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let (Ok(svc), Some(v)) = (&self.svc, self.viewer.as_mut()) else {
            ui.label("No document");
            return;
        };
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.side_tab, SideTab::Thumbnails, "Pages");
            ui.add_enabled_ui(!v.info.outline.is_empty(), |ui| {
                ui.selectable_value(&mut self.side_tab, SideTab::Outline, "Bookmarks");
            });
        });
        ui.separator();
        match self.side_tab {
            SideTab::Thumbnails => {
                let ppp = ui.ctx().pixels_per_point();
                let width = (THUMB_W / ppp).min(ui.available_width() - 24.0).max(40.0);
                let row_h = width * 1.35 + 28.0;
                let n = v.page_count();
                let current = v.current_page;
                let mut clicked = None;
                let mut page_op = None;
                let mut shown = Vec::new();
                egui::ScrollArea::vertical().id_salt("thumbs").auto_shrink(false).show_rows(ui, row_h, n, |ui, range| {
                    for p in range {
                        shown.push(p);
                        ui.vertical_centered(|ui| {
                            let h = (width * v.page_aspect(p)).min(width * 1.35);
                            let w = h / v.page_aspect(p);
                            let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::click());
                            let painter = ui.painter();
                            painter.rect_filled(rect, 0.0, egui::Color32::WHITE);
                            if let Some(t) = v.thumbnail(p) {
                                painter.image(t.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                            }
                            let stroke = if p == current {
                                egui::Stroke::new(3.0, ui.visuals().selection.bg_fill)
                            } else {
                                egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color)
                            };
                            painter.rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Outside);
                            if resp.clicked() {
                                clicked = Some(p);
                            }
                            let size = v.page_size(p);
                            resp.context_menu(|ui| {
                                if let Some(op) = page_menu(ui, p, n, size) {
                                    page_op = Some(op);
                                }
                            });
                            ui.label(RichText::new(format!("{}", p + 1)).small());
                            let used = h + 4.0 + ui.text_style_height(&egui::TextStyle::Small);
                            ui.add_space((row_h - used - ui.spacing().item_spacing.y * 2.0).max(0.0));
                        });
                    }
                });
                v.want_thumbs(shown, svc);
                if let Some(p) = clicked {
                    v.go_to_page(p);
                }
                if let Some(op) = page_op {
                    self.edit(op);
                }
            }
            SideTab::Outline => {
                let mut target = None;
                egui::ScrollArea::vertical().id_salt("outline").auto_shrink(false).show(ui, |ui| {
                    for item in &v.info.outline {
                        ui.horizontal(|ui| {
                            ui.add_space(item.depth as f32 * 14.0);
                            let label = if item.title.is_empty() { "(untitled)" } else { item.title.as_str() };
                            let r = ui.add(egui::Button::new(label).frame(false));
                            if r.clicked() {
                                target = item.page;
                            }
                            if let Some(p) = item.page {
                                r.on_hover_text(format!("Page {}", p + 1));
                            }
                        });
                    }
                });
                if let Some(p) = target {
                    v.go_to_page(p);
                }
            }
        }
    }

    fn status_bar(&self, ui: &mut egui::Ui) {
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
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let s = v.stats;
                        let mut text = format!("tiles {} ({:.0} MB) · rendering {}", s.tiles_cached, s.tile_mb, s.in_flight);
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
        eframe::set_value(storage, SIGN_KEY, &self.page_pane.sign.saved);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        if let Some(p) = self.pending_open.take() {
            self.open(p, None);
        }
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| { let p = f.path(); (!p.as_os_str().is_empty()).then(|| p.to_path_buf()) }).collect());
        if let Some(p) = dropped.into_iter().next() {
            // A picture dropped on an open document is added to it; anything
            // else is opened.
            match self.viewer.as_mut() {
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

        egui::Panel::top("toolbar").show(ui, |ui| {
            ui.add_space(3.0);
            self.toolbar(ui);
            ui.add_space(2.0);
        });
        if self.viewer.is_some() {
            egui::Panel::top("edit-toolbar").show(ui, |ui| {
                ui.add_space(2.0);
                ui.horizontal(|ui| self.edit_toolbar(ui));
                ui.add_space(2.0);
            });
        }
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));

        if self.svc.is_err() {
            egui::CentralPanel::default().show(ui, |ui| self.no_engine(ui));
            return;
        }

        if let Some(v) = self.viewer.as_mut() {
            v.keys_for_open_edit(ui.ctx());
        }
        if self.sidebar && self.viewer.is_some() {
            egui::Panel::left("sidebar").default_size(220.0).show(ui, |ui| self.sidebar(ui));
        }
        if self.edit_pane && self.viewer.is_some() {
            egui::Panel::right("edit-pane").default_size(250.0).size_range(200.0..=420.0).show(ui, |ui| self.edit_pane(ui));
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
                        Some(CanvasRequest::AddText { page, x, y, text, font, size, color }) => {
                            self.edit(EditOp::AddText { page, x, y, text, font, size, color });
                        }
                        Some(CanvasRequest::CopyArea { page, shape, source, dest, replace }) => {
                            self.edit_or_replace(replace, EditOp::CopyArea { page, shape, source, dest, feather: 0.0, redact: false });
                        }
                        Some(CanvasRequest::CoverArea { page, shape, dest, patches, soft, replace }) => {
                            self.edit_or_replace(replace, EditOp::CoverArea { page, shape, dest, patches, soft });
                        }
                        Some(CanvasRequest::Place { op, replace }) => self.edit_or_replace(replace, op),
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

        self.password_dialog(&ctx);
        self.uri_dialog(&ctx);
        self.print_dialog(&ctx);
        self.note_dialog(&ctx);
        self.confirm_dialog(&ctx);
    }
}

impl PdfEditorApp {
    fn welcome(&mut self, ui: &mut egui::Ui) {
        let mut pick = None;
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
        });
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

    fn edit_toolbar(&mut self, ui: &mut egui::Ui) {
        let Some(v) = self.viewer.as_mut() else { return };
        let (can_undo, can_redo, dirty) = (v.edit.can_undo, v.edit.can_redo, v.edit.dirty);
        let has_sel = v.selection.is_some_and(|s| !s.is_empty());
        let mut tool = v.tool;
        let mut action: Option<Action> = None;

        if ui.add_enabled(can_undo, egui::Button::new("↶")).on_hover_text("Undo (Ctrl+Z)").clicked() {
            action = Some(Box::new(|a| a.undo()));
        }
        if ui.add_enabled(can_redo, egui::Button::new("↷")).on_hover_text("Redo (Ctrl+Y)").clicked() {
            action = Some(Box::new(|a| a.redo()));
        }
        let save_tip = if dirty { "Save the changes into this file (Ctrl+S)" } else { "No unsaved changes" };
        if ui.add_enabled(dirty, egui::Button::new("💾 Save")).on_hover_text(save_tip).clicked() {
            action = Some(Box::new(|a| {
                a.save_doc(false);
            }));
        }
        if ui.button("Save as…").on_hover_text("Save a fresh, compact copy (Ctrl+Shift+S)").clicked() {
            action = Some(Box::new(|a| {
                a.save_doc(true);
            }));
        }
        ui.separator();
        let sel_tip = |t: &str| if has_sel { t.to_string() } else { format!("{t}: select text first") };
        if ui.add_enabled(has_sel, egui::Button::new("🖍 Highlight")).on_hover_text(sel_tip("Highlight the selected text (Ctrl+Shift+H)")).clicked() {
            action = Some(Box::new(|a| a.markup(MarkupKind::Highlight)));
        }
        ui.separator();
        ui.label("Tool");
        egui::ComboBox::from_id_salt("tool-pick").selected_text(pane::tool_name(tool)).show_ui(ui, |ui| {
            for t in pane::TOOLS {
                ui.selectable_value(&mut tool, t, pane::tool_name(t));
            }
        }).response.on_hover_text("What a click on the page does (Esc goes back to Select). The edit pane has each tool's options.");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label = if self.edit_pane { "Edit pane ▸" } else { "◂ Edit pane" };
            if ui.selectable_label(self.edit_pane, label).on_hover_text("Show or hide the editing tools on the right").clicked() {
                self.edit_pane = !self.edit_pane;
            }
        });
        if let Some(v) = self.viewer.as_mut() {
            v.set_tool(tool);
        }
        if let Some(f) = action {
            f(self);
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
