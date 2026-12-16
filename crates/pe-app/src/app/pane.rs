//! The edit pane on the right.
//!
//! With nothing open it shows tabs: the tools, grouped by what they work
//! on; the page actions, grouped the same way; and the edit history. Picking
//! a tool or a page action gives the whole pane to it: a bar on top names
//! it, with Close, Undo, Redo and Apply, and its options sit below in
//! groups that fold open or shut.

use super::sign::SignPanel;
use super::smart::SmartPanel;
use super::{Action, PdfEditorApp};
use crate::area::{AreaMode, ShapeKind};
use crate::place::{Stamp, StampKind};
use crate::theme::{self, BarPress, ViewBar, icon, space};
use crate::viewer::{AreaCommand, Tool};
use egui::RichText;
use pe_render::draw::{self, RubberStamp, StampFace};
use pe_render::{EditOp, FieldValue, MarkupKind, RenderService};
use std::path::PathBuf;
use std::sync::Arc;

/// The edit pane's tabs.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum PaneTab {
    #[default]
    Content,
    Page,
    History,
}

/// Something to do to pages that has details to fill in before it's
/// applied.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PageAction {
    Turn,
    Crop,
    Move,
    Delete,
    AddBlank,
    Duplicate,
    Insert,
    Extract,
}

/// Which pages a page action works on.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Scope {
    #[default]
    This,
    All,
    Listed,
}

/// Where pages from another file go.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum InsertAt {
    Before,
    #[default]
    After,
    End,
}

/// What the edit pane remembers between frames.
pub struct PagePane {
    /// The tab on show.
    pub tab: PaneTab,
    /// The tool that has the pane, if one does.
    pub open_tool: Option<Tool>,
    /// The page action that has the pane, if one does.
    pub page_action: Option<PageAction>,
    /// Whether text was selected last frame.
    pub had_selection: bool,
    /// Frames left to save once what Apply put on the page is in: Apply
    /// first places what is being placed, then saves.
    pub save_after_place: u8,
    /// Turn: quarter turns (-1 left, 1 right, 2 half), which pages, and the
    /// list when listed.
    pub turn_q: i32,
    pub turn_scope: Scope,
    pub turn_range: String,
    /// Move: where to, counted from 1.
    pub move_to: usize,
    /// Delete: this page or the listed ones.
    pub delete_scope: Scope,
    pub delete_range: String,
    /// A blank page: after this page (or before), and its size in points.
    pub blank_after: bool,
    pub blank_size: [f32; 2],
    /// Pages from another file: the file, which of its pages (empty: all)
    /// and where they go.
    pub insert_path: Option<PathBuf>,
    pub insert_range: String,
    pub insert_at: InsertAt,
    /// Margins for cropping: left, top, right, bottom, in points, and
    /// whether every page is cropped.
    pub crop: [f32; 4],
    pub crop_all: bool,
    /// Pages to save as a new file.
    pub extract_scope: Scope,
    pub extract_range: String,
    /// The earlier change open for changing: its place in the history and
    /// the change as being edited.
    pub draft: Option<(usize, EditOp)>,
    /// The Sign tool's panel.
    pub sign: SignPanel,
    /// The Smart text tool's panel.
    pub smart: SmartPanel,
    /// Clear the paper around a picture being added.
    pub picture_clear: bool,
    /// The picture being placed, as read from its file.
    pub picture_original: Option<Arc<Vec<u8>>>,
    /// Redact: the words to find and mark, white boxes instead of black,
    /// and which hidden information to remove too.
    pub redact_find: String,
    pub redact_white: bool,
    pub redact_details: bool,
    pub redact_attachments: bool,
    pub redact_scripts: bool,
    /// Stamp: its words (or mark), colour and optional second line.
    pub stamp_words: String,
    pub stamp_mark: Option<StampFace>,
    pub stamp_color: [u8; 3],
    pub stamp_detail_on: bool,
    pub stamp_detail: String,
}

impl Default for PagePane {
    fn default() -> Self {
        Self {
            tab: PaneTab::Content,
            open_tool: None,
            page_action: None,
            had_selection: false,
            save_after_place: 0,
            turn_q: 1,
            turn_scope: Scope::This,
            turn_range: String::new(),
            move_to: 1,
            delete_scope: Scope::This,
            delete_range: String::new(),
            blank_after: true,
            blank_size: [612.0, 792.0],
            insert_path: None,
            insert_range: String::new(),
            insert_at: InsertAt::After,
            crop: [36.0; 4],
            crop_all: false,
            extract_scope: Scope::This,
            extract_range: String::new(),
            draft: None,
            sign: SignPanel::default(),
            smart: SmartPanel::default(),
            picture_clear: false,
            picture_original: None,
            redact_find: String::new(),
            redact_white: false,
            redact_details: true,
            redact_attachments: false,
            redact_scripts: false,
            stamp_words: "APPROVED".into(),
            stamp_mark: None,
            stamp_color: draw::STAMP_GREEN,
            stamp_detail_on: false,
            stamp_detail: crate::terms::today_label(),
        }
    }
}

/// A tool's icon, name and what it does.
fn tool_info(t: Tool) -> (&'static str, &'static str, &'static str) {
    tool_list().into_iter().find(|(x, ..)| *x == t).map(|(_, g, l, tip)| (g, l, tip)).unwrap_or((icon::CURSOR, "Select", ""))
}

/// Every tool with its icon, name and what it does.
pub(super) fn tool_list() -> [(Tool, &'static str, &'static str, &'static str); 12] {
    [
        (Tool::Select, icon::CURSOR, "Select", "Select text to highlight, underline or strike it; follow links and fill in form fields"),
        (Tool::Note, icon::NOTE, "Note", "Click a page to add a note there"),
        (Tool::EditText, icon::PENCIL_SIMPLE_LINE, "Edit text", "Click a paragraph or line of the page's own text to change it, keeping its font"),
        (Tool::AddText, icon::TEXT_T, "Add text", "Click a page and type new text there"),
        (Tool::Image, icon::IMAGE, "Add picture", "Put a photo, logo or other PNG or JPEG picture on the page"),
        (Tool::Sign, icon::SIGNATURE, "Sign", "Draw, type or pick a picture of your signature or initials and place it on the page"),
        (Tool::SmartText, icon::SPARKLE, "Smart text", "Pick some of the page's text, then type new words that match its font and how clear or blurry it is"),
        (Tool::Area(AreaMode::Copy), icon::COPY, "Copy area", "Draw around part of a page, then place and resize the copy"),
        (Tool::Area(AreaMode::Cover), icon::BANDAIDS, "Cover area", "Draw around something to hide, then cover it with clean background"),
        (Tool::Redact, icon::EYE_SLASH, "Redact", "Black out text, pictures and anything else in an area for good, so it can't be found, copied or recovered"),
        (Tool::Draw, icon::SCRIBBLE, "Draw", "Draw freehand, highlight, or add lines, arrows, boxes and ovals"),
        (Tool::Stamp, icon::STAMP, "Stamp", "Put a stamp such as APPROVED or PAID, or a check mark or cross, on the page"),
    ]
}

/// The tools as the pane lists them: in groups of what they work on.
fn tool_groups() -> [(&'static str, &'static [Tool]); 5] {
    [
        ("Select and mark", &[Tool::Select]),
        ("Text", &[Tool::EditText, Tool::AddText, Tool::SmartText, Tool::Note]),
        ("Pictures and signatures", &[Tool::Image, Tool::Sign]),
        ("Draw and stamp", &[Tool::Draw, Tool::Stamp]),
        ("Copy, cover and redact", &[Tool::Area(AreaMode::Copy), Tool::Area(AreaMode::Cover), Tool::Redact]),
    ]
}

/// One entry in the Pages tab's list.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PageEntry {
    Detail(PageAction),
    Ocr,
    Shrink,
    Certificate,
}

/// A page action's icon, name and what it does.
fn page_entry_info(e: PageEntry) -> (&'static str, &'static str, &'static str) {
    match e {
        PageEntry::Detail(PageAction::Turn) => (icon::ARROW_CLOCKWISE, "Turn pages", "Turn this page, every page or the ones you list"),
        PageEntry::Detail(PageAction::Crop) => (icon::CROP, "Crop margins", "Hide the edges of this page or every page"),
        PageEntry::Detail(PageAction::Move) => (icon::ARROWS_DOWN_UP, "Move this page", "Put this page somewhere else in the document"),
        PageEntry::Detail(PageAction::Delete) => (icon::TRASH, "Delete pages", "Delete this page or the ones you list (Undo brings them back)"),
        PageEntry::Detail(PageAction::AddBlank) => (icon::FILE_PLUS, "Blank page", "Add an empty page before or after this one"),
        PageEntry::Detail(PageAction::Duplicate) => (icon::COPY_SIMPLE, "Copy of this page", "Add a copy of this page right after it"),
        PageEntry::Detail(PageAction::Insert) => (icon::FILES, "Pages from another PDF", "Bring in pages from another PDF file"),
        PageEntry::Detail(PageAction::Extract) => (icon::EXPORT, "Save pages as a new PDF", "Save some pages, with your changes, as a separate file"),
        PageEntry::Ocr => (icon::SCAN, "Make searchable", "Read the words in scanned pages, offline, so you can search, select and copy them"),
        PageEntry::Shrink => (icon::ARROWS_IN_SIMPLE, "Compress", "Store scanned pages again at the size they're shown, for a much smaller copy"),
        PageEntry::Certificate => (icon::CERTIFICATE, "Sign with a certificate", "Sign the file with a .p12 or .pfx certificate, which shows if it changes later"),
    }
}

/// The Pages tab's list, in groups.
fn page_groups() -> [(&'static str, &'static [PageEntry]); 4] {
    use PageAction::*;
    [
        ("Turn and crop", &[PageEntry::Detail(Turn), PageEntry::Detail(Crop)]),
        ("Arrange", &[PageEntry::Detail(Move), PageEntry::Detail(Delete)]),
        ("Add pages", &[PageEntry::Detail(AddBlank), PageEntry::Detail(Duplicate), PageEntry::Detail(Insert)]),
        ("Document", &[PageEntry::Detail(Extract), PageEntry::Ocr, PageEntry::Shrink, PageEntry::Certificate]),
    ]
}

/// Buttons of equal width across the pane.
fn row(ui: &mut egui::Ui, buttons: &[(&str, bool, &str)]) -> Option<usize> {
    let mut hit = None;
    let n = buttons.len().max(1) as f32;
    let gap = ui.spacing().item_spacing.x;
    let w = ((ui.available_width() - 8.0 - gap * (n - 1.0)) / n).max(20.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().button_padding.x = 6.0;
        for (i, (label, enabled, tip)) in buttons.iter().enumerate() {
            let button = egui::Button::new(*label).truncate();
            let size = egui::vec2(w, theme::BUTTON_H - 2.0);
            let resp = ui.add_enabled_ui(*enabled, |ui| ui.add_sized(size, button)).inner;
            if resp.on_hover_text(*tip).on_disabled_hover_text(*tip).clicked() {
                hit = Some(i);
            }
        }
    });
    hit
}

/// The picture in `data` (its paper cleared when `clear`), and how high it
/// lands: its size at 150 dpi, at least an inch.
fn picture_stamp(data: &Arc<Vec<u8>>, clear: bool) -> Result<(Stamp, f32), pe_render::RenderError> {
    let data = if clear { Arc::new(pe_render::stamp::clear_background(data)?) } else { data.clone() };
    let (w, h) = pe_render::stamp::picture_size(&data)?;
    let height = (h as f32 * 72.0 / 150.0).max(72.0);
    Ok((Stamp::Picture { data, aspect: w as f32 / h as f32 }, height))
}

/// Reads the picture at `path` and puts it on the page in view to place, or
/// swaps it into the picture already being placed.
pub(super) fn start_picture(pp: &mut PagePane, v: &mut crate::viewer::Viewer, path: &std::path::Path) -> Result<(), String> {
    let data = Arc::new(std::fs::read(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?);
    let (stamp, height) = picture_stamp(&data, pp.picture_clear).map_err(|e| format!("Could not use that picture: {e}"))?;
    pp.picture_original = Some(data);
    if v.tool != Tool::Image {
        v.set_tool(Tool::Image);
    }
    if v.placing() == Some(StampKind::Picture)
        && let Some(pl) = v.placer_mut()
    {
        pl.set_stamp(stamp);
    } else {
        v.start_place(stamp, StampKind::Picture, height, 0.5);
    }
    Ok(())
}

/// Whether `path` names a picture the Add picture tool takes.
pub(super) fn is_picture(path: &std::path::Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| ["png", "jpg", "jpeg"].contains(&e.to_ascii_lowercase().as_str()))
}

/// The stamp the Stamp options describe, and how high it lands.
fn pane_stamp(pp: &PagePane) -> (RubberStamp, f32) {
    match &pp.stamp_mark {
        Some(face) => (RubberStamp { face: face.clone(), color: pp.stamp_color }, 26.0),
        None => {
            let detail = if pp.stamp_detail_on { pp.stamp_detail.as_str() } else { "" };
            let height = if detail.trim().is_empty() { 40.0 } else { 52.0 };
            (RubberStamp::words(&pp.stamp_words, detail, pp.stamp_color), height)
        }
    }
}

/// Place and Cancel for the picture or signature being placed.
fn place_buttons(ui: &mut egui::Ui, v: &mut crate::viewer::Viewer, label: &str) {
    match row(ui, &[(label, true, "Enter"), ("Cancel", true, "Esc")]) {
        Some(0) => v.place_command = Some(AreaCommand::Place),
        Some(1) => v.place_command = Some(AreaCommand::Cancel),
        _ => {}
    }
}

/// A check box whose box shows when it is empty too, on a group's
/// raised background.
fn tick(ui: &mut egui::Ui, value: &mut bool, label: &str) {
    ui.scope(|ui| {
        let line = ui.visuals().widgets.noninteractive.bg_stroke;
        ui.visuals_mut().widgets.inactive.bg_stroke = line;
        ui.checkbox(value, label);
    });
}

fn hint(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).weak()).selectable(false).wrap());
}

/// Radio buttons, one per line, for which pages an action works on.
fn scope_choice(ui: &mut egui::Ui, scope: &mut Scope, choices: &[(Scope, String)], range: Option<&mut String>) {
    pick_one(ui, scope, choices);
    if *scope == Scope::Listed
        && let Some(range) = range
    {
        ui.add(egui::TextEdit::singleline(range).hint_text("e.g. 2,4-6").desired_width(ui.available_width() - space::M));
    }
}

/// Choices side by side, the one picked lit.
fn pick_one<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, choices: &[(T, String)]) {
    ui.horizontal_wrapped(|ui| {
        for (v, label) in choices {
            ui.selectable_value(value, *v, label.as_str());
        }
    });
}

/// The pages `scope` names, counted from 0.
fn scope_pages(scope: Scope, range: &str, page: usize, count: usize) -> Result<Vec<usize>, String> {
    match scope {
        Scope::This => Ok(vec![page]),
        Scope::All => Ok((0..count).collect()),
        Scope::Listed => {
            let mut list = RenderService::page_range(range, count).map_err(|e| e.to_string())?;
            list.sort_unstable();
            list.dedup();
            Ok(list)
        }
    }
}

impl PdfEditorApp {
    pub(super) fn edit_pane(&mut self, ui: &mut egui::Ui) {
        let mut action: Option<Action> = None;
        self.follow_tool();
        if let Some(tool) = self.page_pane.open_tool {
            self.tool_view(ui, tool, &mut action);
        } else if let (PaneTab::Page, Some(pa)) = (self.page_pane.tab, self.page_pane.page_action) {
            self.page_action_view(ui, pa, &mut action);
        } else {
            self.pane_header(ui, &mut action);
            ui.add_space(space::S);
            let n = self.viewer.as_ref().map_or(0, |v| v.edits.len());
            let history = if n == 0 { "History".to_string() } else { format!("History {n}") };
            theme::tabs(
                ui,
                &mut self.page_pane.tab,
                &[
                    (PaneTab::Content, icon::PENCIL_SIMPLE, "Tools".to_string()),
                    (PaneTab::Page, icon::FILE, "Pages".to_string()),
                    (PaneTab::History, icon::CLOCK_COUNTER_CLOCKWISE, history),
                ],
            );
            ui.add_space(space::S);
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                match self.page_pane.tab {
                    PaneTab::Content => self.tool_list_view(ui),
                    PaneTab::Page => self.page_list_view(ui, &mut action),
                    PaneTab::History => self.history_group(ui, &mut action),
                }
                ui.add_space(space::L);
            });
        }
        if let Some(f) = action {
            f(self);
        }
    }

    /// Keeps the tool that has the pane in step with the tool in use, which
    /// the folded strip, shortcuts and the page can change too. Selecting
    /// text opens the Select tool, where marking it is.
    fn follow_tool(&mut self) {
        let Some(v) = self.viewer.as_ref() else { return };
        let pp = &mut self.page_pane;
        match pp.open_tool {
            Some(t) if t == v.tool => {}
            _ if v.tool != Tool::Select => pp.open_tool = Some(v.tool),
            Some(_) => pp.open_tool = None,
            None => {}
        }
        let has_sel = v.selection.is_some_and(|s| !s.is_empty());
        if has_sel && !pp.had_selection && pp.open_tool.is_none() && pp.tab == PaneTab::Content {
            pp.open_tool = Some(Tool::Select);
        }
        pp.had_selection = has_sel;
    }

    /// Counts the tool or page action that has the pane, and the Compress
    /// and certificate dialogs, by name only (see usage.rs). Each name is
    /// sent at most once a session.
    pub(super) fn count_usage(&mut self) {
        if let Some(t) = self.page_pane.open_tool {
            self.usage.tool(tool_info(t).1);
        }
        if let Some(pa) = self.page_pane.page_action {
            self.usage.action(page_entry_info(PageEntry::Detail(pa)).1);
        }
        if self.ocr.open {
            self.usage.action(page_entry_info(PageEntry::Ocr).1);
        }
        if self.shrink.open {
            self.usage.action(page_entry_info(PageEntry::Shrink).1);
        }
        if self.cert.open {
            self.usage.action(page_entry_info(PageEntry::Certificate).1);
        }
        if self.print_ui.is_some() {
            self.usage.action("Print");
        }
    }

    /// Opens `tool` and gives it the pane.
    fn open_tool(&mut self, tool: Tool) {
        if let Some(v) = self.viewer.as_mut() {
            v.set_tool(tool);
            // The stamp last picked is ready to click onto the page.
            if tool == Tool::Stamp {
                let (stamp, height) = pane_stamp(&self.page_pane);
                v.stamp_armed = stamp.problem().is_none().then_some((stamp, height));
            }
        }
        self.page_pane.open_tool = Some(tool);
    }

    /// Closes the tool that has the pane, dropping anything half placed,
    /// and goes back to the list.
    fn close_tool(&mut self) {
        if self.page_pane.draft.is_some() {
            self.close_draft();
        }
        if let Some(v) = self.viewer.as_mut() {
            v.set_tool(Tool::Select);
        }
        self.page_pane.open_tool = None;
    }

    /// Apply in a tool: puts on the page what is being placed, then saves.
    fn apply_tool(&mut self) {
        if self.viewer.as_ref().is_some_and(|v| v.tool == Tool::Redact) {
            if self.viewer.as_ref().is_some_and(|v| !v.redact_marks.is_empty()) {
                self.redact_marked();
            }
            if self.error.is_none() && self.viewer.as_ref().is_some_and(|v| v.edit.dirty) {
                self.save_doc(false);
            }
            return;
        }
        let Some(v) = self.viewer.as_mut() else { return };
        if v.placing().is_some() {
            v.place_command = Some(AreaCommand::Place);
        }
        if v.area_status().is_some_and(|s| s.ready) {
            v.area_command = Some(AreaCommand::Place);
        }
        if v.has_open_edit() {
            // Placing happens as the page is drawn, and an open text box
            // applies when it loses focus, so wait a few frames.
            self.page_pane.save_after_place = 4;
        } else {
            self.save_doc(false);
        }
    }

    /// Saves once what Apply placed is in, or says what is still open.
    pub(super) fn finish_apply(&mut self, ctx: &egui::Context) {
        if self.page_pane.save_after_place == 0 {
            return;
        }
        let open = self.viewer.as_ref().is_some_and(|v| v.has_open_edit());
        if !open {
            self.page_pane.save_after_place = 0;
            self.save_doc(false);
            return;
        }
        self.page_pane.save_after_place -= 1;
        if self.page_pane.save_after_place == 0 {
            self.notice = Some("Finish what is open on the page first (draw the whole outline, or press Enter in the text), then press Apply.".into());
        } else {
            ctx.request_repaint();
        }
    }

    /// The tools, in groups. Picking one gives it the pane.
    fn tool_list_view(&mut self, ui: &mut egui::Ui) {
        let Some(v) = self.viewer.as_ref() else { return };
        let current = v.tool;
        let mut pick = None;
        for (title, tools) in tool_groups() {
            theme::section(ui, title);
            ui.spacing_mut().item_spacing.y = 2.0;
            for &t in tools {
                let (glyph, label, tip) = tool_info(t);
                if theme::tool_row(ui, current == t && t != Tool::Select, glyph, label, tip) {
                    pick = Some(t);
                }
            }
            ui.spacing_mut().item_spacing.y = space::S;
        }
        if let Some(t) = pick {
            self.open_tool(t);
        }
    }

    /// A tool with the whole pane: its bar, then its options in groups.
    fn tool_view(&mut self, ui: &mut egui::Ui, tool: Tool, action: &mut Option<Action>) {
        let Some(v) = self.viewer.as_ref() else { return };
        let (glyph, label, _) = tool_info(tool);
        let open = v.has_open_edit();
        let dirty = v.edit.dirty;
        let apply_tip = if open {
            "Put what you're adding on the page, then save the changes into this file (Ctrl+S)"
        } else if dirty {
            "Save the changes into this file (Ctrl+S)"
        } else {
            "Nothing to save yet"
        };
        let close_tip = format!("Close {label} and go back to the tools");
        let bar = ViewBar { icon: glyph, title: label, close_tip: &close_tip, can_undo: v.edit.can_undo, can_redo: v.edit.can_redo, apply: open || dirty, apply_tip };
        match bar.show(ui) {
            Some(BarPress::Close) => *action = Some(Box::new(|a| a.close_tool())),
            Some(BarPress::Undo) => *action = Some(Box::new(|a| a.undo())),
            Some(BarPress::Redo) => *action = Some(Box::new(|a| a.redo())),
            Some(BarPress::Apply) => *action = Some(Box::new(|a| a.apply_tool())),
            None => {}
        }
        ui.add_space(space::S);
        egui::ScrollArea::vertical().id_salt("tool-view").auto_shrink([false, false]).show(ui, |ui| {
            self.tool_options(ui, tool, action);
            if self.page_pane.draft.is_some() {
                self.draft_card(ui, action);
            }
            ui.add_space(space::L);
        });
    }

    /// A tool's options, in groups.
    fn tool_options(&mut self, ui: &mut egui::Ui, tool: Tool, action: &mut Option<Action>) {
        let Some(v) = self.viewer.as_mut() else { return };
        match tool {
            Tool::Select => {
                let has_sel = v.selection.is_some_and(|s| !s.is_empty());
                theme::group(ui, "select-mark", "Mark selected text", true, |ui| {
                    if !has_sel {
                        hint(ui, "Drag across the page's text to select it, then pick how to mark it.");
                    }
                    let tip = if has_sel { "Marks the selected text" } else { "Select text first" };
                    let (hl, ul, st) = (
                        format!("{} Highlight", icon::HIGHLIGHTER),
                        format!("{} Underline", icon::TEXT_UNDERLINE),
                        format!("{} Strike", icon::TEXT_STRIKETHROUGH),
                    );
                    match row(ui, &[(&hl, has_sel, tip), (&ul, has_sel, tip), (&st, has_sel, tip)]) {
                        Some(0) => *action = Some(Box::new(|a| a.markup(MarkupKind::Highlight))),
                        Some(1) => *action = Some(Box::new(|a| a.markup(MarkupKind::Underline))),
                        Some(2) => *action = Some(Box::new(|a| a.markup(MarkupKind::StrikeOut))),
                        _ => {}
                    }
                });
                theme::group(ui, "select-links", "Links and form fields", false, |ui| {
                    hint(ui, "Click a link to open it; you're asked first. Click a form field to type in it, tick it or pick an option.");
                });
            }
            Tool::Note => {
                theme::card(ui, |ui| hint(ui, "Click the page where the note should go, then type it."));
            }
            Tool::EditText => {
                theme::card(ui, |ui| {
                    hint(ui, "Click a paragraph or a line of the page's own text. It opens for editing in its own font; Enter or clicking away applies it.")
                });
            }
            Tool::AddText => {
                theme::card(ui, |ui| hint(ui, "Click the page where the text should start, then type."));
                ui.add_space(space::XS);
                theme::group(ui, "addtext-font", "Font", true, |ui| {
                    crate::fontpick::menu(ui, "pane-font", &mut v.text_font, &mut v.text_face, ui.available_width() - 8.0);
                    hint(ui, "The standard fonts have Western European letters. For Hindi, Tamil, Malayalam, Arabic, Chinese and other scripts, pick an installed font, or just type and one that has the letters is picked.");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut v.text_size).range(4.0..=144.0).speed(0.25).suffix(" pt"));
                        ui.label("size");
                        ui.color_edit_button_srgb(&mut v.text_color);
                        ui.label("colour");
                    });
                });
            }
            Tool::Image => {
                let placing = v.placing() == Some(StampKind::Picture);
                let pp = &mut self.page_pane;
                let error = &mut self.error;
                theme::group(ui, "image-pick", "Picture", true, |ui| {
                    if !placing {
                        hint(ui, "Choose a PNG or JPEG picture. It appears on the page in view, to drag into place and resize.");
                    }
                    if ui.button(if placing { "Choose another picture…" } else { "Choose picture…" }).clicked()
                        && let Some(path) = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg"]).pick_file()
                        && let Err(e) = start_picture(pp, v, &path)
                    {
                        *error = Some(e);
                    }
                    // A picture reopened from the edit history has no file
                    // to go back to, so its paper can't be changed.
                    let can_clear = !placing || pp.picture_original.is_some();
                    let clear = ui
                        .add_enabled(can_clear, egui::Checkbox::new(&mut pp.picture_clear, "Make white paper see-through"))
                        .on_hover_text("For a photo or scan of a signature, stamp or logo on paper: clears the paper and keeps the ink");
                    if clear.changed()
                        && placing
                        && let Some(data) = pp.picture_original.clone()
                    {
                        match picture_stamp(&data, pp.picture_clear) {
                            Ok((stamp, _)) => {
                                if let Some(pl) = v.placer_mut() {
                                    pl.set_stamp(stamp);
                                }
                            }
                            Err(e) => *error = Some(format!("Could not change the picture: {e}")),
                        }
                    }
                });
                if v.placing() == Some(StampKind::Picture) {
                    theme::group(ui, "image-place", "Place it", true, |ui| {
                        hint(ui, "Drag the picture into place, or click where it should go. Its corners resize it; hold Shift to stretch.");
                        place_buttons(ui, v, "Place picture");
                    });
                }
            }
            Tool::Sign => {
                let sign = &mut self.page_pane.sign;
                theme::group(ui, "sign-mark", "Signature or initials", true, |ui| {
                    hint(ui, "This puts your signature on the page as it looks on paper. It is not a certificate signature.");
                    if let Some((stamp, kind, height)) = sign.ui(ui) {
                        v.start_place(stamp, kind, height, SignPanel::max_width());
                    }
                });
                if let Some(kind) = v.placing() {
                    theme::group(ui, "sign-place", "Place it", true, |ui| {
                        hint(ui, &format!("Drag the {} into place, or click where it should go. Its corners resize it.", kind.noun()));
                        place_buttons(ui, v, &format!("Place {}", kind.noun()));
                    });
                }
                theme::group(ui, "sign-cert", "Certificate signature", false, |ui| {
                    hint(ui, "Proves who signed and shows if the file changes later. Needs a .p12 or .pfx certificate file.");
                    if ui.button(format!("{} Sign with a certificate…", icon::CERTIFICATE)).clicked() {
                        *action = Some(Box::new(|a| a.cert.open = true));
                    }
                });
            }
            Tool::SmartText => {
                self.page_pane.smart.ui(ui, v);
                if v.placing() == Some(StampKind::Text) {
                    theme::group(ui, "smart-place", "Place it", true, |ui| {
                        hint(ui, "Drag the text anywhere, or click where it should go. Its corners make it bigger or smaller.");
                        place_buttons(ui, v, "Place text");
                    });
                }
            }
            Tool::Redact => {
                let marks = v.redact_marks.len();
                let pages = {
                    let mut p: Vec<usize> = v.redact_marks.iter().map(|m| m.0).collect();
                    p.sort_unstable();
                    p.dedup();
                    p.len()
                };
                theme::group(ui, "redact-mark", "Mark what to remove", true, |ui| {
                    hint(ui, "Drag over anything on the page to mark it: words, pictures, signatures, numbers. Click a mark to drop it.");
                    if marks > 0 {
                        ui.label(format!(
                            "{marks} area{} marked on {pages} page{}",
                            if marks == 1 { "" } else { "s" },
                            if pages == 1 { "" } else { "s" }
                        ));
                        if row(ui, &[("Clear marks", true, "Drop every mark")]) == Some(0) {
                            v.redact_marks.clear();
                        }
                    }
                });
                let pp = &mut self.page_pane;
                theme::group(ui, "redact-find", "Find and mark", true, |ui| {
                    hint(ui, "Marks every place a word, name or number appears, on every page.");
                    let resp = ui.add(egui::TextEdit::singleline(&mut pp.redact_find).hint_text("e.g. a name or account number").desired_width(ui.available_width() - space::M));
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let can = !pp.redact_find.trim().is_empty();
                    if (row(ui, &[("Mark all", can, "Mark every match in the document")]) == Some(0) || (enter && can)) && action.is_none() {
                        *action = Some(Box::new(|a| a.mark_found()));
                    }
                });
                theme::group(ui, "redact-look", "Box colour", true, |ui| {
                    pick_one(ui, &mut pp.redact_white, &[(false, "Black".to_string()), (true, "White".to_string())]);
                });
                theme::group(ui, "redact-hidden", "Also remove", true, |ui| {
                    tick(ui, &mut pp.redact_details, "Title, author and other document details");
                    tick(ui, &mut pp.redact_attachments, "Attached files");
                    tick(ui, &mut pp.redact_scripts, "Scripts and actions that run by themselves");
                });
                theme::group(ui, "redact-apply", "Redact", true, |ui| {
                    hint(ui, "What you mark is taken out of the file when you save, and can't be brought back from it. Use Save as to keep the original.");
                    let hidden = pp.redact_details || pp.redact_attachments || pp.redact_scripts;
                    let label = if marks > 0 { "Redact marked areas" } else { "Remove hidden information" };
                    let can = marks > 0 || hidden;
                    let tip = if can { "Apply now; Undo brings it back until you save" } else { "Mark an area or tick something to remove" };
                    if row(ui, &[(label, can, tip)]) == Some(0) {
                        *action = Some(Box::new(|a| a.redact_marked()));
                    }
                });
            }
            Tool::Draw => {
                let sk = &mut v.sketch;
                theme::group(ui, "draw-mode", "Draw with", true, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for m in crate::sketch::DrawMode::ALL {
                            if ui.selectable_label(sk.mode == m, format!("{} {}", m.icon(), m.label())).clicked() && sk.mode != m {
                                sk.cancel();
                                sk.mode = m;
                            }
                        }
                    });
                });
                let mode = sk.mode;
                if mode == crate::sketch::DrawMode::Eraser {
                    theme::card(ui, |ui| hint(ui, "Click a line or shape you drew to take it out. Undo brings it back."));
                } else {
                    let st = sk.style_mut();
                    theme::group(ui, "draw-look", "Look", true, |ui| {
                        ui.horizontal(|ui| {
                            ui.color_edit_button_srgb(&mut st.color);
                            ui.label("colour");
                            ui.add(egui::DragValue::new(&mut st.width).range(0.25..=72.0).speed(0.1).suffix(" pt"));
                            ui.label("thickness");
                        });
                        ui.add(
                            egui::Slider::new(&mut st.opacity, 0.05..=1.0)
                                .text("opacity")
                                .custom_formatter(|n, _| format!("{:.0}%", n * 100.0))
                                .custom_parser(|t| t.trim().trim_end_matches('%').parse::<f64>().ok().map(|n| n / 100.0)),
                        );
                        if mode.dashable() {
                            tick(ui, &mut st.dashed, "Dashed line");
                        }
                        if mode.fillable() {
                            ui.horizontal(|ui| {
                                let mut on = st.fill.is_some();
                                tick(ui, &mut on, "Fill inside");
                                if on != st.fill.is_some() {
                                    st.fill = on.then_some(st.fill.unwrap_or(st.color));
                                }
                                if let Some(f) = &mut st.fill {
                                    ui.color_edit_button_srgb(f);
                                }
                            });
                        }
                    });
                    theme::card(ui, |ui| {
                        hint(
                            ui,
                            match mode {
                                crate::sketch::DrawMode::Pen | crate::sketch::DrawMode::Highlighter => {
                                    "Drag on the page to draw. Hold Shift for a straight stroke. Each stroke is one Undo step."
                                }
                                crate::sketch::DrawMode::Line | crate::sketch::DrawMode::Arrow => {
                                    "Drag from where it starts to where it ends. Hold Shift to keep it level, upright or at 45°."
                                }
                                _ => "Drag from one corner to the other. Hold Shift for a square or circle.",
                            },
                        )
                    });
                }
            }
            Tool::Stamp => {
                let pp = &mut self.page_pane;
                let mut changed = false;
                theme::group(ui, "stamp-pick", "Stamp", true, |ui| {
                    hint(ui, "Click the page to put the stamp there, or pick another. A picked stamp appears on the page to drag into place.");
                    ui.horizontal_wrapped(|ui| {
                        for (text, color) in draw::STAMP_PRESETS {
                            let on = pp.stamp_mark.is_none() && pp.stamp_words == *text;
                            if ui.selectable_label(on, *text).clicked() {
                                pp.stamp_words = (*text).to_string();
                                pp.stamp_mark = None;
                                pp.stamp_color = *color;
                                changed = true;
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        let resp = ui.add(egui::TextEdit::singleline(&mut pp.stamp_words).hint_text("Your own words").desired_width(ui.available_width() - 70.0));
                        if resp.changed() {
                            pp.stamp_mark = None;
                        }
                        if ui.button("Use").on_hover_text("Make a stamp of these words").clicked() || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                            pp.stamp_mark = None;
                            changed = true;
                        }
                    });
                    ui.horizontal(|ui| {
                        for (face, glyph, label) in [(StampFace::Check, icon::CHECK, "Check"), (StampFace::Cross, icon::X, "Cross"), (StampFace::Dot, icon::DOT, "Dot")] {
                            if ui.selectable_label(pp.stamp_mark.as_ref() == Some(&face), format!("{glyph} {label}")).clicked() {
                                pp.stamp_mark = Some(face);
                                changed = true;
                            }
                        }
                    });
                });
                theme::group(ui, "stamp-colour", "Colour", true, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for (c, name) in [(draw::STAMP_GREEN, "Green"), (draw::STAMP_RED, "Red"), (draw::STAMP_BLUE, "Blue"), (draw::STAMP_GREY, "Grey")] {
                            if ui.selectable_label(pp.stamp_color == c, name).clicked() {
                                pp.stamp_color = c;
                                changed = true;
                            }
                        }
                        changed |= ui.color_edit_button_srgb(&mut pp.stamp_color).changed();
                    });
                });
                if pp.stamp_mark.is_none() {
                    theme::group(ui, "stamp-detail", "Second line", false, |ui| {
                        let was = pp.stamp_detail_on;
                        tick(ui, &mut pp.stamp_detail_on, "Add a smaller line, such as a name and date");
                        changed |= was != pp.stamp_detail_on;
                        if pp.stamp_detail_on {
                            let resp = ui.add(egui::TextEdit::singleline(&mut pp.stamp_detail).desired_width(ui.available_width() - space::M));
                            changed |= resp.changed();
                        }
                    });
                }
                let (stamp, height) = pane_stamp(pp);
                let problem = stamp.problem();
                if let Some(p) = &problem {
                    theme::card(ui, |ui| hint(ui, &format!("This stamp can't be used: {p}.")));
                }
                if changed && problem.is_none() {
                    v.stamp_armed = Some((stamp.clone(), height));
                    if v.placing() == Some(StampKind::Stamp)
                        && let Some(pl) = v.placer_mut()
                    {
                        // Between words and a mark the usual size changes too.
                        let was_mark = matches!(&pl.stamp, Stamp::Rubber { stamp } if !matches!(stamp.face, StampFace::Words { .. }));
                        pl.set_stamp(Stamp::Rubber { stamp });
                        if was_mark != pp.stamp_mark.is_some() {
                            pl.set_height(height);
                        }
                    } else {
                        v.start_place(Stamp::Rubber { stamp }, StampKind::Stamp, height, 0.8);
                    }
                }
                if v.placing() == Some(StampKind::Stamp) {
                    theme::group(ui, "stamp-place", "Place it", true, |ui| {
                        hint(ui, "Drag the stamp into place, or click where it should go. Its corners resize it.");
                        place_buttons(ui, v, "Place stamp");
                    });
                }
            }
            Tool::Area(mode) => {
                theme::group(ui, "area-outline", "Outline", true, |ui| {
                    let mut shape = v.area_shape;
                    egui::ComboBox::from_id_salt("pane-shape").selected_text(shape.label()).show_ui(ui, |ui| {
                        for k in ShapeKind::ALL {
                            ui.selectable_value(&mut shape, k, k.label());
                        }
                    });
                    if shape != v.area_shape {
                        v.set_area_shape(shape);
                    }
                    if mode == AreaMode::Cover {
                        ui.add(egui::Slider::new(&mut v.area_feather, 0.0..=12.0).text("smoothing").suffix(" pt"))
                            .on_hover_text("How far the cover's edge and the seams between repeated patches blend in");
                    }
                    match v.area_status() {
                        None => hint(
                            ui,
                            if mode == AreaMode::Copy {
                                "Draw around the part of the page to copy. Zoom in first to make the outline exact."
                            } else {
                                "Draw around what to hide. Zoom in first to make the outline exact."
                            },
                        ),
                        Some(s) if !s.ready => hint(ui, "Finish drawing the outline."),
                        Some(_) => {}
                    }
                });
                if let Some(s) = v.area_status().filter(|s| s.ready) {
                    let title = if mode == AreaMode::Copy { "Place the copy" } else { "Patches" };
                    theme::group(ui, "area-place", title, true, |ui| {
                        if mode == AreaMode::Cover {
                            hint(ui, "Drag each orange patch onto clean background. Smaller patches repeat to fill the area; several patches are mixed.");
                            ui.horizontal(|ui| {
                                ui.label(format!("{} patch{}", s.patches, if s.patches == 1 { "" } else { "es" }));
                                if ui.add_enabled(s.patches < crate::area::MAX_PATCHES, egui::Button::new(format!("{} Patch", icon::PLUS))).clicked() {
                                    v.area_command = Some(AreaCommand::AddPatch);
                                }
                                if ui.add_enabled(s.patches > 1, egui::Button::new(format!("{} Patch", icon::MINUS))).clicked() {
                                    v.area_command = Some(AreaCommand::RemovePatch);
                                }
                            });
                        } else {
                            hint(ui, "Drag the orange copy into place. Its corners resize it; hold Shift to stretch.");
                        }
                        let label = if mode == AreaMode::Copy { "Place copy" } else { "Cover" };
                        match row(ui, &[(label, true, "Enter"), ("Cancel", true, "Esc")]) {
                            Some(0) => v.area_command = Some(AreaCommand::Place),
                            Some(1) => v.area_command = Some(AreaCommand::Cancel),
                            _ => {}
                        }
                    });
                }
            }
        }
    }

    /// The Pages tab: the page these work on, then the actions in groups.
    fn page_list_view(&mut self, ui: &mut egui::Ui, action: &mut Option<Action>) {
        let Some(v) = self.viewer.as_mut() else { return };
        let count = v.page_count();
        let page = v.current_page.min(count.saturating_sub(1));
        let size = v.page_size(page);
        page_picker(ui, v, page, count);
        let mut pick = None;
        for (title, entries) in page_groups() {
            theme::section(ui, title);
            ui.spacing_mut().item_spacing.y = 2.0;
            for &e in entries {
                let (glyph, label, tip) = page_entry_info(e);
                if theme::action_row(ui, glyph, label, tip) {
                    pick = Some(e);
                }
            }
            ui.spacing_mut().item_spacing.y = space::S;
        }
        let pp = &mut self.page_pane;
        match pick {
            Some(PageEntry::Detail(pa)) => {
                pp.page_action = Some(pa);
                pp.move_to = page + 1;
                pp.blank_size = [size.0, size.1];
            }
            Some(PageEntry::Ocr) => *action = Some(Box::new(|a| a.ocr.open = true)),
            Some(PageEntry::Shrink) => *action = Some(Box::new(|a| a.shrink.open = true)),
            Some(PageEntry::Certificate) => *action = Some(Box::new(|a| a.cert.open = true)),
            None => {}
        }
    }

    /// A page action with the whole pane: its bar, the page it works on,
    /// then its details. Apply does it.
    fn page_action_view(&mut self, ui: &mut egui::Ui, pa: PageAction, action: &mut Option<Action>) {
        let Some(v) = self.viewer.as_mut() else { return };
        let count = v.page_count();
        let page = v.current_page.min(count.saturating_sub(1));
        let size = v.page_size(page);
        let (glyph, label, _) = page_entry_info(PageEntry::Detail(pa));
        let pp = &mut self.page_pane;

        let ready = match pa {
            PageAction::Move => pp.move_to.clamp(1, count.max(1)) != page + 1,
            PageAction::Delete => match pp.delete_scope {
                Scope::Listed => !pp.delete_range.trim().is_empty(),
                _ => count > 1,
            },
            PageAction::Insert => pp.insert_path.is_some(),
            PageAction::Turn if pp.turn_scope == Scope::Listed => !pp.turn_range.trim().is_empty(),
            PageAction::Extract if pp.extract_scope == Scope::Listed => !pp.extract_range.trim().is_empty(),
            _ => true,
        };
        let apply_tip = match pa {
            PageAction::Extract => "Choose where to save the new PDF",
            PageAction::Move if !ready => "Pick another place first",
            PageAction::Delete if !ready => "A PDF needs at least one page",
            PageAction::Insert if !ready => "Choose a PDF first",
            _ => "Make this change (Undo takes it back)",
        };
        let bar = ViewBar {
            icon: glyph,
            title: label,
            close_tip: "Back to the page actions",
            can_undo: v.edit.can_undo,
            can_redo: v.edit.can_redo,
            apply: ready,
            apply_tip,
        };
        let press = bar.show(ui);
        ui.add_space(space::S);

        egui::ScrollArea::vertical().id_salt("page-action").auto_shrink([false, false]).show(ui, |ui| {
            theme::card(ui, |ui| page_picker(ui, v, page, count));
            ui.add_space(space::XS);
            match pa {
                PageAction::Turn => {
                    theme::group(ui, "turn-way", "Which way", true, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.selectable_value(&mut pp.turn_q, -1, format!("{} Left", icon::ARROW_COUNTER_CLOCKWISE));
                            ui.selectable_value(&mut pp.turn_q, 1, format!("{} Right", icon::ARROW_CLOCKWISE));
                            ui.selectable_value(&mut pp.turn_q, 2, "Half turn");
                        });
                    });
                    theme::group(ui, "turn-pages", "Pages", true, |ui| {
                        let choices = [(Scope::This, format!("This page ({})", page + 1)), (Scope::All, "Every page".into()), (Scope::Listed, "These pages".into())];
                        scope_choice(ui, &mut pp.turn_scope, &choices, Some(&mut pp.turn_range));
                    });
                }
                PageAction::Crop => {
                    theme::group(ui, "crop-margins", "Margins (pt)", true, |ui| {
                        egui::Grid::new("pane-crop").num_columns(4).spacing([6.0, 4.0]).show(ui, |ui| {
                            for (i, name) in ["left", "top", "right", "bottom"].iter().enumerate() {
                                ui.add(egui::DragValue::new(&mut pp.crop[i]).range(0.0..=2000.0).speed(0.5));
                                ui.label(*name);
                                if i % 2 == 1 {
                                    ui.end_row();
                                }
                            }
                        });
                        if ui.small_button("Set all to 0").on_hover_text("With every margin at 0, Apply shows the whole page again").clicked() {
                            pp.crop = [0.0; 4];
                        }
                    });
                    theme::group(ui, "crop-pages", "Pages", true, |ui| {
                        pick_one(ui, &mut pp.crop_all, &[(false, format!("This page ({})", page + 1)), (true, "Every page".into())]);
                    });
                }
                PageAction::Move => {
                    theme::group(ui, "move-where", "Where to", true, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(format!("Page {} goes to place", page + 1));
                            ui.add(egui::DragValue::new(&mut pp.move_to).range(1..=count.max(1)));
                        });
                        let (s, e, u, d) = (
                            format!("{} Start", icon::ARROW_LINE_UP),
                            format!("{} Earlier", icon::ARROW_UP),
                            format!("{} Later", icon::ARROW_DOWN),
                            format!("{} End", icon::ARROW_LINE_DOWN),
                        );
                        match row(ui, &[(&s, page > 0, "The first page"), (&e, page > 0, "One place earlier")]) {
                            Some(0) => pp.move_to = 1,
                            Some(1) => pp.move_to = page,
                            _ => {}
                        }
                        match row(ui, &[(&u, page + 1 < count, "One place later"), (&d, page + 1 < count, "The last page")]) {
                            Some(0) => pp.move_to = page + 2,
                            Some(1) => pp.move_to = count,
                            _ => {}
                        }
                    });
                }
                PageAction::Delete => {
                    theme::group(ui, "delete-pages", "Pages", true, |ui| {
                        let choices = [(Scope::This, format!("This page ({})", page + 1)), (Scope::Listed, "These pages".into())];
                        scope_choice(ui, &mut pp.delete_scope, &choices, Some(&mut pp.delete_range));
                        hint(ui, "Undo brings them back.");
                    });
                }
                PageAction::AddBlank => {
                    theme::group(ui, "blank-where", "Where", true, |ui| {
                        pick_one(ui, &mut pp.blank_after, &[(false, format!("Before page {}", page + 1)), (true, format!("After page {}", page + 1))]);
                    });
                    theme::group(ui, "blank-size", "Size (pt)", false, |ui| {
                        ui.horizontal(|ui| {
                            ui.add(egui::DragValue::new(&mut pp.blank_size[0]).range(36.0..=5000.0));
                            ui.label("×");
                            ui.add(egui::DragValue::new(&mut pp.blank_size[1]).range(36.0..=5000.0));
                        });
                        if ui.small_button(format!("Same as page {}", page + 1)).clicked() {
                            pp.blank_size = [size.0, size.1];
                        }
                    });
                }
                PageAction::Duplicate => {
                    theme::card(ui, |ui| hint(ui, &format!("Adds a copy of page {} right after it.", page + 1)));
                }
                PageAction::Insert => {
                    theme::group(ui, "insert-file", "File", true, |ui| {
                        let name = pp.insert_path.as_ref().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned());
                        if let Some(n) = &name {
                            ui.add(egui::Label::new(RichText::new(n).strong()).truncate());
                        }
                        if ui.button(if name.is_some() { "Choose another PDF…" } else { "Choose a PDF…" }).clicked()
                            && let Some(path) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).pick_file()
                        {
                            pp.insert_path = Some(path);
                        }
                    });
                    theme::group(ui, "insert-pages", "Its pages", true, |ui| {
                        ui.add(egui::TextEdit::singleline(&mut pp.insert_range).hint_text("all, or 1-3,5").desired_width(ui.available_width() - space::M));
                    });
                    theme::group(ui, "insert-where", "Where they go", true, |ui| {
                        let choices = [(InsertAt::Before, format!("Before page {}", page + 1)), (InsertAt::After, format!("After page {}", page + 1)), (InsertAt::End, "At the end".into())];
                        pick_one(ui, &mut pp.insert_at, &choices);
                    });
                }
                PageAction::Extract => {
                    theme::group(ui, "extract-pages", "Pages", true, |ui| {
                        let choices = [(Scope::This, format!("This page ({})", page + 1)), (Scope::All, "Every page".into()), (Scope::Listed, "These pages".into())];
                        scope_choice(ui, &mut pp.extract_scope, &choices, Some(&mut pp.extract_range));
                        hint(ui, "The new file has your changes; this document stays as it is.");
                    });
                }
            }
            ui.add_space(space::L);
        });

        match press {
            Some(BarPress::Close) => pp.page_action = None,
            Some(BarPress::Undo) => *action = Some(Box::new(|a| a.undo())),
            Some(BarPress::Redo) => *action = Some(Box::new(|a| a.redo())),
            Some(BarPress::Apply) => match page_action_op(pp, pa, page, count) {
                Ok(Some(op)) => {
                    if pa == PageAction::Delete {
                        pp.page_action = None;
                        pp.delete_range.clear();
                    }
                    *action = Some(Box::new(move |a| a.edit(op)));
                }
                Ok(None) => {
                    if pa == PageAction::Extract {
                        match scope_pages(pp.extract_scope, &pp.extract_range, page, count) {
                            Ok(pages) => {
                                let stem = v.info.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "document".into());
                                let what = match pp.extract_scope {
                                    Scope::This => format!("page {}", page + 1),
                                    Scope::All => "all pages".into(),
                                    Scope::Listed => format!("pages {}", pp.extract_range.trim()),
                                };
                                let name = format!("{stem} ({}).pdf", what.replace(',', " "));
                                let doc = v.info.id;
                                if let Some(path) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_file_name(&name).save_file() {
                                    *action = Some(Box::new(move |a| {
                                        let Ok(svc) = &a.svc else { return };
                                        let n = pages.len();
                                        match svc.save_pages(doc, pages, &path) {
                                            Ok(()) => {
                                                let file = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
                                                a.notice = Some(format!("Saved {n} page{} as {file}.", if n == 1 { "" } else { "s" }));
                                            }
                                            Err(e) => a.error = Some(format!("Could not save the pages: {e}")),
                                        }
                                    }));
                                }
                            }
                            Err(e) => self.error = Some(e),
                        }
                    }
                }
                Err(e) => self.error = Some(e),
            },
            None => {}
        }
    }
}

/// "Page [n] of N": the page that page actions work on.
fn page_picker(ui: &mut egui::Ui, v: &mut crate::viewer::Viewer, page: usize, count: usize) {
    ui.horizontal(|ui| {
        ui.label("Page");
        let mut shown = page + 1;
        if ui.add(egui::DragValue::new(&mut shown).range(1..=count.max(1))).changed() {
            v.go_to_page(shown - 1);
        }
        ui.label(format!("of {count}"));
    });
}

/// The change a page action's details describe. `None` for an action that
/// isn't a change to this document (saving pages as a new file).
fn page_action_op(pp: &PagePane, pa: PageAction, page: usize, count: usize) -> Result<Option<EditOp>, String> {
    let one_or_batch = |mut ops: Vec<EditOp>| if ops.len() == 1 { ops.remove(0) } else { EditOp::Batch { ops } };
    Ok(Some(match pa {
        PageAction::Turn => {
            let pages = scope_pages(pp.turn_scope, &pp.turn_range, page, count)?;
            one_or_batch(pages.into_iter().map(|p| EditOp::RotatePage { page: p, quarter_turns: pp.turn_q }).collect())
        }
        PageAction::Crop => {
            let pages: Vec<usize> = if pp.crop_all { (0..count).collect() } else { vec![page] };
            one_or_batch(pages.into_iter().map(|p| EditOp::CropPage { page: p, margins: pp.crop }).collect())
        }
        PageAction::Move => EditOp::MovePage { from: page, to: pp.move_to.clamp(1, count.max(1)) - 1 },
        PageAction::Delete => {
            let pages = scope_pages(pp.delete_scope, &pp.delete_range, page, count)?;
            if pages.len() >= count {
                return Err("A PDF needs at least one page, so not every page can be deleted.".into());
            }
            // Last first, so the earlier ones keep their numbers.
            one_or_batch(pages.into_iter().rev().map(|p| EditOp::DeletePage { page: p }).collect())
        }
        PageAction::AddBlank => EditOp::InsertBlankPage { at: if pp.blank_after { page + 1 } else { page }, width: pp.blank_size[0], height: pp.blank_size[1] },
        PageAction::Duplicate => EditOp::DuplicatePage { page },
        PageAction::Insert => {
            let Some(path) = pp.insert_path.clone() else { return Err("Choose a PDF first.".into()) };
            let at = match pp.insert_at {
                InsertAt::Before => page,
                InsertAt::After => page + 1,
                InsertAt::End => count,
            };
            EditOp::InsertPages { at, path, pages: pp.insert_range.trim().to_string(), password: None }
        }
        PageAction::Extract => return Ok(None),
    }))
}


impl PdfEditorApp {
    fn history_group(&mut self, ui: &mut egui::Ui, action: &mut Option<Action>) {
        let Some(v) = self.viewer.as_mut() else { return };
        if v.edits.is_empty() {
            hint(ui, "Your changes are listed here as you make them. Pick one, or click it on the page, to change it or take it out.");
            return;
        }
        hint(ui, "Pick a change, or click it on the page, to change it and apply it again. Later changes stay as they are.");
        let picked = self.page_pane.draft.as_ref().map(|(i, _)| *i);
        egui::ScrollArea::vertical().id_salt("history-list").max_height(320.0).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            for (i, op) in v.edits.iter().enumerate().rev() {
                let label = format!("{}. {}", i + 1, crate::history::describe(op));
                let w = ui.available_width() - space::M;
                let r = ui.add(
                    egui::Button::selectable(picked == Some(i), (label, egui::Atom::grow()))
                        .truncate()
                        .frame_when_inactive(false)
                        .min_size(egui::vec2(w, theme::BUTTON_H - 4.0)),
                );
                if r.clicked() {
                    *action = Some(Box::new(move |a| {
                        if picked == Some(i) {
                            a.close_draft();
                        } else {
                            a.pick_edit(i);
                        }
                    }));
                }
            }
        });

        self.draft_card(ui, action);
    }

    /// The earlier change open for changing, with Apply, Take out and Close.
    fn draft_card(&mut self, ui: &mut egui::Ui, action: &mut Option<Action>) {
        let Some(v) = self.viewer.as_mut() else { return };
        let Some((index, draft)) = self.page_pane.draft.as_mut() else { return };
        let index = *index;
        let reopened = v.area_is_reopened();
        ui.add_space(space::M);
        theme::card(ui, |ui| {
            ui.label(RichText::new(format!("Change {}", index + 1)).strong());
            let editable = draft_fields(ui, draft, v.page_count(), reopened);
            let mut buttons: Vec<(&str, bool, &str)> = Vec::new();
            if editable {
                buttons.push(("Apply", true, "Rebuild the document with this change as edited; later changes stay"));
            }
            buttons.push(("Take out", true, "Remove this change; later changes stay (Undo brings it back)"));
            buttons.push(("Close", true, "Close without changing anything"));
            let hit = row(ui, &buttons);
            let op = draft.clone();
            match hit.map(|k| buttons[k].0) {
                Some("Apply") => *action = Some(Box::new(move |a| a.replace_edit(index, op))),
                Some("Take out") => *action = Some(Box::new(move |a| a.remove_edit(index))),
                Some("Close") => *action = Some(Box::new(|a| a.close_draft())),
                _ => {}
            }
        });
    }

    fn close_draft(&mut self) {
        self.page_pane.draft = None;
        if let Some(v) = self.viewer.as_mut() {
            v.picked = None;
            if v.area_is_reopened() {
                v.cancel_open_edit();
            }
        }
    }
}

/// The fields of an earlier change that can be changed in the pane.
/// Returns false when the change has nothing to change, only to take out.
fn draft_fields(ui: &mut egui::Ui, op: &mut EditOp, pages: usize, reopened: bool) -> bool {
    let text_box = |ui: &mut egui::Ui, t: &mut String| {
        ui.add(egui::TextEdit::multiline(t).desired_rows(3).desired_width(ui.available_width()));
    };
    let rgb = |ui: &mut egui::Ui, c: &mut [u8; 3]| {
        ui.horizontal(|ui| {
            ui.color_edit_button_srgb(c);
            ui.label("colour");
        });
    };
    match op {
        EditOp::AddText { text, font, size, color, x, y, face, .. } => {
            text_box(ui, text);
            crate::fontpick::menu(ui, "draft-font", font, face, ui.available_width() - 8.0);
            let choice = crate::fontpick::choose(text, *font, face.as_ref());
            if let Some(problem) = &choice.problem {
                ui.colored_label(ui.visuals().warn_fg_color, problem);
            } else if choice.note.is_some() {
                // The font picked for the letters goes with the change.
                if let Some(note) = &choice.note {
                    hint(ui, note);
                }
                *face = choice.face;
            }
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(size).range(4.0..=144.0).speed(0.25).suffix(" pt"));
                ui.label("size");
                ui.color_edit_button_srgb(color);
                ui.label("colour");
            });
            ui.horizontal(|ui| {
                ui.label("at");
                ui.add(egui::DragValue::new(x).speed(0.5).max_decimals(1).prefix("x "));
                ui.add(egui::DragValue::new(y).speed(0.5).max_decimals(1).prefix("y "));
            });
            true
        }
        EditOp::ReplaceText { text, .. } | EditOp::ReplaceParagraph { text, .. } => {
            hint(ui, "The new wording, in the original's font:");
            text_box(ui, text);
            true
        }
        EditOp::Note { text, color, .. } => {
            text_box(ui, text);
            rgb(ui, color);
            true
        }
        EditOp::Markup { kind, color, .. } => {
            ui.horizontal(|ui| {
                for (k, name) in [(MarkupKind::Highlight, "Highlight"), (MarkupKind::Underline, "Underline"), (MarkupKind::StrikeOut, "Strike")] {
                    ui.selectable_value(kind, k, name);
                }
            });
            let mut c = [color[0], color[1], color[2]];
            rgb(ui, &mut c);
            color[..3].copy_from_slice(&c);
            true
        }
        EditOp::SetField { value, .. } => match value {
            FieldValue::Text(t) => {
                text_box(ui, t);
                true
            }
            FieldValue::Checked(c) => {
                ui.checkbox(c, "ticked");
                true
            }
            FieldValue::Choice(i) => {
                let mut shown = *i + 1;
                ui.horizontal(|ui| {
                    ui.label("option");
                    ui.add(egui::DragValue::new(&mut shown).range(1..=999));
                });
                *i = shown - 1;
                true
            }
        },
        EditOp::RotatePage { quarter_turns, .. } => {
            ui.horizontal(|ui| {
                ui.selectable_value(quarter_turns, -1, "Left");
                ui.selectable_value(quarter_turns, 1, "Right");
                ui.selectable_value(quarter_turns, 2, "Half turn");
            });
            true
        }
        EditOp::MovePage { to, .. } => {
            let mut shown = *to + 1;
            ui.horizontal(|ui| {
                ui.label("to page");
                ui.add(egui::DragValue::new(&mut shown).range(1..=pages.max(1)));
            });
            *to = shown - 1;
            true
        }
        EditOp::InsertBlankPage { width, height, .. } => {
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(width).range(36.0..=5000.0).suffix(" pt"));
                ui.label("×");
                ui.add(egui::DragValue::new(height).range(36.0..=5000.0).suffix(" pt"));
            });
            true
        }
        EditOp::CropPage { margins, .. } => {
            egui::Grid::new("draft-crop").num_columns(4).show(ui, |ui| {
                for (i, name) in ["left", "top", "right", "bottom"].iter().enumerate() {
                    ui.add(egui::DragValue::new(&mut margins[i]).range(0.0..=2000.0).speed(0.5));
                    ui.label(*name);
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
            true
        }
        EditOp::InsertPages { pages: range, .. } => {
            ui.horizontal(|ui| {
                ui.label("pages");
                ui.add(egui::TextEdit::singleline(range).hint_text("all, or 1-3,5"));
            });
            true
        }
        EditOp::CoverArea { soft, .. } => {
            if reopened {
                hint(ui, "It is open on the page: move or resize the blue area and the patches there, then press Cover (or Apply here).");
            }
            ui.add(egui::Slider::new(soft, 0.0..=12.0).text("smoothing").suffix(" pt"));
            true
        }
        EditOp::AddImage { .. } | EditOp::AddInk { .. } | EditOp::AddSmartText { .. } => {
            if reopened {
                hint(ui, "It is open on the page: move or resize it there (and change a signature's ink on its bar, or smart text's words and look in Smart text options), then press Place.");
            }
            false
        }
        EditOp::CopyArea { .. } => {
            if reopened {
                hint(ui, "It is open on the page: move or resize it there, then press Place copy.");
            }
            false
        }
        EditOp::AddStamp { .. } => {
            if reopened {
                hint(ui, "It is open on the page: move or resize it there, change its words or colour in the Stamp options, then press Place stamp.");
            }
            false
        }
        EditOp::AddShapes { shapes, .. } => {
            let Some(first) = shapes.first().cloned() else { return false };
            let (mut color, mut width) = (first.color, first.width);
            ui.horizontal(|ui| {
                ui.color_edit_button_srgb(&mut color);
                ui.label("colour");
                ui.add(egui::DragValue::new(&mut width).range(0.25..=72.0).speed(0.1).suffix(" pt"));
                ui.label("thickness");
            });
            for s in shapes.iter_mut() {
                s.color = color;
                s.width = width;
            }
            true
        }
        EditOp::AddHiddenText { .. } => {
            hint(ui, "The words read from the scan, as invisible text. Nothing to adjust here; you can take it out.");
            false
        }
        EditOp::Redact { .. } | EditOp::RemoveHiddenInfo { .. } => {
            hint(ui, "Nothing to adjust here; until you save, you can take it out.");
            false
        }
        EditOp::DeletePage { .. } | EditOp::DuplicatePage { .. } | EditOp::Batch { .. } => {
            hint(ui, "Nothing to adjust here; you can take it out.");
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turning_every_page_is_one_change() {
        let pp = PagePane { turn_scope: Scope::All, turn_q: -1, ..Default::default() };
        let Ok(Some(EditOp::Batch { ops })) = page_action_op(&pp, PageAction::Turn, 0, 3) else { panic!("expected a batch") };
        assert_eq!(ops.len(), 3);
        let pp = PagePane { turn_scope: Scope::This, turn_q: 2, ..Default::default() };
        assert!(matches!(page_action_op(&pp, PageAction::Turn, 1, 3), Ok(Some(EditOp::RotatePage { page: 1, quarter_turns: 2 }))));
    }

    #[test]
    fn deleting_keeps_at_least_one_page_and_goes_from_the_back() {
        let pp = PagePane { delete_scope: Scope::Listed, delete_range: "1-3".into(), ..Default::default() };
        assert!(page_action_op(&pp, PageAction::Delete, 0, 3).is_err());
        let pp = PagePane { delete_scope: Scope::Listed, delete_range: "3,1".into(), ..Default::default() };
        let Ok(Some(EditOp::Batch { ops })) = page_action_op(&pp, PageAction::Delete, 0, 4) else { panic!("expected a batch") };
        assert!(matches!(ops[..], [EditOp::DeletePage { page: 2 }, EditOp::DeletePage { page: 0 }]));
    }

    #[test]
    fn moving_and_adding_go_where_the_details_say() {
        let pp = PagePane { move_to: 1, ..Default::default() };
        assert!(matches!(page_action_op(&pp, PageAction::Move, 2, 4), Ok(Some(EditOp::MovePage { from: 2, to: 0 }))));
        let pp = PagePane { blank_after: false, blank_size: [100.0, 200.0], ..Default::default() };
        assert!(matches!(page_action_op(&pp, PageAction::AddBlank, 2, 4), Ok(Some(EditOp::InsertBlankPage { at: 2, .. }))));
        let pp = PagePane { insert_path: Some("x.pdf".into()), insert_at: InsertAt::End, ..Default::default() };
        assert!(matches!(page_action_op(&pp, PageAction::Insert, 0, 4), Ok(Some(EditOp::InsertPages { at: 4, .. }))));
        assert!(page_action_op(&PagePane::default(), PageAction::Insert, 0, 4).is_err());
        assert!(matches!(page_action_op(&PagePane::default(), PageAction::Extract, 0, 4), Ok(None)));
    }

    #[test]
    fn every_tool_is_listed_once_in_the_groups() {
        let grouped: Vec<Tool> = tool_groups().iter().flat_map(|(_, t)| t.iter().copied()).collect();
        assert_eq!(grouped.len(), tool_list().len());
        for (t, ..) in tool_list() {
            assert_eq!(grouped.iter().filter(|g| **g == t).count(), 1);
        }
    }
}
