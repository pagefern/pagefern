//! The edit pane on the right: save controls on top, then tabs for the
//! page's content (the tools, with the chosen tool's own options), the page
//! itself, and the edit history.

use super::sign::SignPanel;
use super::smart::SmartPanel;
use super::{Action, PdfEditorApp};
use crate::area::{AreaMode, ShapeKind};
use crate::place::{Stamp, StampKind};
use crate::theme::{self, icon, space};
use std::sync::Arc;
use crate::viewer::{AreaCommand, Tool};
use egui::RichText;
use pe_render::{EditOp, FieldValue, MarkupKind, RenderService, StdFont};

/// The edit pane's tabs.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum PaneTab {
    #[default]
    Content,
    Page,
    History,
}

/// What the edit pane remembers between frames.
pub struct PagePane {
    /// The tab on show.
    pub tab: PaneTab,
    /// Pages to take from another file (empty: all).
    pub insert_range: String,
    /// Margins for cropping: left, top, right, bottom, in points.
    pub crop: [f32; 4],
    /// Pages to delete in one go.
    pub delete_range: String,
    /// Pages to save as a new file.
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
}

impl Default for PagePane {
    fn default() -> Self {
        Self {
            tab: PaneTab::Content,
            insert_range: String::new(),
            crop: [36.0; 4],
            delete_range: String::new(),
            extract_range: String::new(),
            draft: None,
            sign: SignPanel::default(),
            smart: SmartPanel::default(),
            picture_clear: false,
            picture_original: None,
        }
    }
}

/// What a tool is called.
pub(super) fn tool_name(t: Tool) -> &'static str {
    match t {
        Tool::Select => "Select",
        Tool::Note => "Note",
        Tool::EditText => "Edit text",
        Tool::AddText => "Add text",
        Tool::Area(AreaMode::Copy) => "Copy area",
        Tool::Area(AreaMode::Cover) => "Cover area",
        Tool::Image => "Add picture",
        Tool::Sign => "Sign",
        Tool::SmartText => "Smart text",
    }
}

/// Every tool with its icon, name and what it does.
pub(super) fn tool_list() -> [(Tool, &'static str, &'static str, &'static str); 9] {
    [
        (Tool::Select, icon::CURSOR, "Select", "Select text, follow links and fill in form fields"),
        (Tool::Note, icon::NOTE, "Note", "Click a page to add a note there"),
        (Tool::EditText, icon::PENCIL_SIMPLE_LINE, "Edit text", "Click a paragraph or line of the page's own text to change it, keeping its font"),
        (Tool::AddText, icon::TEXT_T, "Add text", "Click a page and type new text there"),
        (Tool::Image, icon::IMAGE, "Add picture", "Put a photo, logo or other PNG or JPEG picture on the page"),
        (Tool::Sign, icon::SIGNATURE, "Sign", "Draw, type or pick a picture of your signature or initials and place it on the page"),
        (Tool::SmartText, icon::SPARKLE, "Smart text", "Pick some of the page's text, then type new words that match its font and how clear or blurry it is"),
        (Tool::Area(AreaMode::Copy), icon::COPY, "Copy area", "Draw around part of a page, then place and resize the copy"),
        (Tool::Area(AreaMode::Cover), icon::BANDAIDS, "Cover area", "Draw around something to hide, then cover it with clean background"),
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

/// Place and Cancel for the picture or signature being placed.
fn place_buttons(ui: &mut egui::Ui, v: &mut crate::viewer::Viewer, label: &str) {
    match row(ui, &[(label, true, "Enter"), ("Cancel", true, "Esc")]) {
        Some(0) => v.place_command = Some(AreaCommand::Place),
        Some(1) => v.place_command = Some(AreaCommand::Cancel),
        _ => {}
    }
}

fn hint(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).weak()).selectable(false).wrap());
}

impl PdfEditorApp {
    pub(super) fn edit_pane(&mut self, ui: &mut egui::Ui) {
        let mut action: Option<Action> = None;
        self.pane_header(ui, &mut action);
        ui.add_space(space::S);
        let n = self.viewer.as_ref().map_or(0, |v| v.edits.len());
        let history = if n == 0 { "History".to_string() } else { format!("History {n}") };
        theme::tabs(
            ui,
            &mut self.page_pane.tab,
            &[
                (PaneTab::Content, icon::PENCIL_SIMPLE, "Content".to_string()),
                (PaneTab::Page, icon::FILE, "Page".to_string()),
                (PaneTab::History, icon::CLOCK_COUNTER_CLOCKWISE, history),
            ],
        );
        ui.add_space(space::S);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            match self.page_pane.tab {
                PaneTab::Content => self.content_group(ui, &mut action),
                PaneTab::Page => self.page_group(ui, &mut action),
                PaneTab::History => self.history_group(ui, &mut action),
            }
            ui.add_space(space::L);
        });
        if let Some(f) = action {
            f(self);
        }
    }

    fn content_group(&mut self, ui: &mut egui::Ui, action: &mut Option<Action>) {
        let Some(v) = self.viewer.as_mut() else { return };
        let has_sel = v.selection.is_some_and(|s| !s.is_empty());
        let mut tool = v.tool;

        theme::section(ui, "Tools");
        ui.spacing_mut().item_spacing.y = 2.0;
        for (t, glyph, label, tip) in tool_list() {
            if theme::tool_row(ui, tool == t, glyph, label, tip) {
                tool = t;
            }
        }
        ui.spacing_mut().item_spacing.y = space::S;

        theme::section(ui, "Mark selected text");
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

        v.set_tool(tool);
        if tool == Tool::Select {
            return;
        }
        ui.add_space(space::M);
        theme::card(ui, |ui| {
            ui.label(RichText::new(format!("{} options", tool_name(tool))).strong());
            match tool {
                Tool::Select => {}
                Tool::Note => hint(ui, "Click the page where the note should go, then type it."),
                Tool::EditText => hint(
                    ui,
                    "Click a paragraph or a line of the page's own text. It opens for editing in its own font; Enter or clicking away applies it.",
                ),
                Tool::AddText => {
                    hint(ui, "Click the page where the text should start, then type.");
                    egui::ComboBox::from_id_salt("pane-font").selected_text(v.text_font.label()).show_ui(ui, |ui| {
                        for f in StdFont::ALL {
                            ui.selectable_value(&mut v.text_font, f, f.label());
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut v.text_size).range(4.0..=144.0).speed(0.25).suffix(" pt"));
                        ui.label("size");
                        ui.color_edit_button_srgb(&mut v.text_color);
                        ui.label("colour");
                    });
                }
                Tool::Image => {
                    let placing = v.placing() == Some(StampKind::Picture);
                    if !placing {
                        hint(ui, "Choose a PNG or JPEG picture. It appears on the page in view, to drag into place and resize.");
                    }
                    if ui.button(if placing { "Choose another picture…" } else { "Choose picture…" }).clicked()
                        && let Some(path) = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg"]).pick_file()
                        && let Err(e) = start_picture(&mut self.page_pane, v, &path)
                    {
                        self.error = Some(e);
                    }
                    // A picture reopened from the edit history has no file
                    // to go back to, so its paper can't be changed.
                    let can_clear = !placing || self.page_pane.picture_original.is_some();
                    let clear = ui
                        .add_enabled(can_clear, egui::Checkbox::new(&mut self.page_pane.picture_clear, "Make white paper see-through"))
                        .on_hover_text("For a photo or scan of a signature, stamp or logo on paper: clears the paper and keeps the ink");
                    if clear.changed()
                        && placing
                        && let Some(data) = self.page_pane.picture_original.clone()
                    {
                        match picture_stamp(&data, self.page_pane.picture_clear) {
                            Ok((stamp, _)) => {
                                if let Some(pl) = v.placer_mut() {
                                    pl.set_stamp(stamp);
                                }
                            }
                            Err(e) => self.error = Some(format!("Could not change the picture: {e}")),
                        }
                    }
                    if placing {
                        hint(ui, "Drag the picture into place, or click where it should go. Its corners resize it; hold Shift to stretch.");
                        place_buttons(ui, v, "Place picture");
                    }
                }
                Tool::Sign => {
                    hint(ui, "This puts your signature on the page as it looks on paper. It is not a certificate signature.");
                    if let Some((stamp, kind, height)) = self.page_pane.sign.ui(ui) {
                        v.start_place(stamp, kind, height, SignPanel::max_width());
                    }
                    if let Some(kind) = v.placing() {
                        ui.add_space(4.0);
                        hint(ui, &format!("Drag the {} into place, or click where it should go. Its corners resize it.", kind.noun()));
                        place_buttons(ui, v, &format!("Place {}", kind.noun()));
                    }
                    theme::section(ui, "Certificate signature");
                    hint(ui, "Proves who signed and shows if the file changes later. Needs a .p12 or .pfx certificate file.");
                    if ui.button(format!("{} Sign with a certificate…", icon::CERTIFICATE)).clicked() {
                        *action = Some(Box::new(|a| a.cert.open = true));
                    }
                }
                Tool::SmartText => {
                    self.page_pane.smart.ui(ui, v);
                    if v.placing() == Some(StampKind::Text) {
                        ui.add_space(4.0);
                        hint(ui, "Drag the text anywhere, or click where it should go. Its corners make it bigger or smaller.");
                        place_buttons(ui, v, "Place text");
                    }
                }
                Tool::Area(mode) => {
                    let status = v.area_status();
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
                    match status {
                        None => hint(
                            ui,
                            if mode == AreaMode::Copy {
                                "Draw around the part of the page to copy. Zoom in first to make the outline exact."
                            } else {
                                "Draw around what to hide. Zoom in first to make the outline exact."
                            },
                        ),
                        Some(s) if !s.ready => hint(ui, "Finish drawing the outline."),
                        Some(s) => {
                            if mode == AreaMode::Cover {
                                hint(ui, "Drag each orange patch onto clean background. Smaller patches repeat to fill the area; several patches are mixed.");
                                ui.horizontal(|ui| {
                                    ui.label(format!("{} patch{}", s.patches, if s.patches == 1 { "" } else { "es" }));
                                    if ui.add_enabled(s.patches < crate::area::MAX_PATCHES, egui::Button::new(format!("{} Patch", crate::theme::icon::PLUS))).clicked() {
                                        v.area_command = Some(AreaCommand::AddPatch);
                                    }
                                    if ui.add_enabled(s.patches > 1, egui::Button::new(format!("{} Patch", crate::theme::icon::MINUS))).clicked() {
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
                        }
                    }
                }
            }
            ui.add_space(space::XS);
            if ui.add(egui::Button::new(format!("{} Done with this tool", icon::CHECK)).frame_when_inactive(false)).clicked() {
                v.set_tool(Tool::Select);
            }
        });
    }

    fn page_group(&mut self, ui: &mut egui::Ui, action: &mut Option<Action>) {
        let Some(v) = self.viewer.as_mut() else { return };
        let count = v.page_count();
        let page = v.current_page.min(count.saturating_sub(1));
        let size = v.page_size(page);
        let pp = &mut self.page_pane;
        let mut op: Option<EditOp> = None;

        ui.horizontal(|ui| {
            ui.label("Page");
            let mut shown = page + 1;
            if ui.add(egui::DragValue::new(&mut shown).range(1..=count.max(1))).changed() {
                v.go_to_page(shown - 1);
            }
            ui.label(format!("of {count}"));
        });
        hint(ui, "These act on the page shown here; change it to work on another page.");

        theme::section(ui, "Turn");
        let (l, r) = (format!("{} Left", icon::ARROW_COUNTER_CLOCKWISE), format!("{} Right", icon::ARROW_CLOCKWISE));
        match row(ui, &[(&l, true, "Turn this page a quarter turn left"), (&r, true, "Turn this page a quarter turn right")]) {
            Some(0) => op = Some(EditOp::RotatePage { page, quarter_turns: -1 }),
            Some(1) => op = Some(EditOp::RotatePage { page, quarter_turns: 1 }),
            _ => {}
        }
        let all = |q: i32| EditOp::Batch { ops: (0..count).map(|p| EditOp::RotatePage { page: p, quarter_turns: q }).collect() };
        let (l, r) = (format!("{} All pages", icon::ARROW_COUNTER_CLOCKWISE), format!("{} All pages", icon::ARROW_CLOCKWISE));
        match row(ui, &[(&l, true, "Turn every page left, as one change"), (&r, true, "Turn every page right, as one change")]) {
            Some(0) => op = Some(all(-1)),
            Some(1) => op = Some(all(1)),
            _ => {}
        }

        theme::section(ui, "Order");
        let (u, d) = (format!("{} Up", icon::ARROW_UP), format!("{} Down", icon::ARROW_DOWN));
        match row(ui, &[(&u, page > 0, "Move this page one place earlier"), (&d, page + 1 < count, "Move this page one place later")]) {
            Some(0) => op = Some(EditOp::MovePage { from: page, to: page - 1 }),
            Some(1) => op = Some(EditOp::MovePage { from: page, to: page + 1 }),
            _ => {}
        }
        let (u, d) = (format!("{} To start", icon::ARROW_LINE_UP), format!("{} To end", icon::ARROW_LINE_DOWN));
        match row(ui, &[(&u, page > 0, "Make this the first page"), (&d, page + 1 < count, "Make this the last page")]) {
            Some(0) => op = Some(EditOp::MovePage { from: page, to: 0 }),
            Some(1) => op = Some(EditOp::MovePage { from: page, to: count - 1 }),
            _ => {}
        }

        theme::section(ui, "Add");
        match row(ui, &[("Blank before", true, "Add an empty page of this size before it"), ("Blank after", true, "Add an empty page of this size after it")]) {
            Some(0) => op = Some(EditOp::InsertBlankPage { at: page, width: size.0, height: size.1 }),
            Some(1) => op = Some(EditOp::InsertBlankPage { at: page + 1, width: size.0, height: size.1 }),
            _ => {}
        }
        if row(ui, &[("Duplicate this page", true, "Add a copy of this page right after it")]).is_some() {
            op = Some(EditOp::DuplicatePage { page });
        }
        ui.horizontal(|ui| {
            ui.label("Pages");
            ui.add(egui::TextEdit::singleline(&mut pp.insert_range).hint_text("all, or 1-3,5").desired_width(ui.available_width() - 16.0));
        });
        if row(ui, &[("Insert from a PDF…", true, "Pick a PDF file; its pages (or the ones listed above) go in after this page")]).is_some()
            && let Some(path) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).pick_file()
        {
            op = Some(EditOp::InsertPages { at: page + 1, path, pages: pp.insert_range.trim().to_string(), password: None });
        }

        theme::section(ui, "Crop margins (pt)");
        egui::Grid::new("pane-crop").num_columns(4).spacing([6.0, 4.0]).show(ui, |ui| {
            for (i, name) in ["left", "top", "right", "bottom"].iter().enumerate() {
                ui.add(egui::DragValue::new(&mut pp.crop[i]).range(0.0..=2000.0).speed(0.5));
                ui.label(*name);
                if i % 2 == 1 {
                    ui.end_row();
                }
            }
        });
        let crop = pp.crop;
        match row(ui, &[("Crop page", true, "Hide these margins on this page"), ("Crop all", true, "Hide these margins on every page, as one change")]) {
            Some(0) => op = Some(EditOp::CropPage { page, margins: crop }),
            Some(1) => op = Some(EditOp::Batch { ops: (0..count).map(|p| EditOp::CropPage { page: p, margins: crop }).collect() }),
            _ => {}
        }
        if row(ui, &[("Show whole page again", true, "Remove this page's crop")]).is_some() {
            op = Some(EditOp::CropPage { page, margins: [0.0; 4] });
        }

        theme::section(ui, "Remove");
        let del = format!("{} Delete this page", icon::TRASH);
        if row(ui, &[(&del, count > 1, "Delete the page shown (Undo brings it back)")]).is_some() {
            op = Some(EditOp::DeletePage { page });
        }
        ui.horizontal(|ui| {
            ui.label("Pages");
            ui.add(egui::TextEdit::singleline(&mut pp.delete_range).hint_text("e.g. 2,4-6").desired_width(ui.available_width() - 16.0));
        });
        if row(ui, &[("Delete these pages", !pp.delete_range.trim().is_empty(), "Delete every page listed, as one change")]).is_some() {
            match RenderService::page_range(&pp.delete_range, count) {
                Ok(mut list) => {
                    list.sort_unstable();
                    list.dedup();
                    if list.len() >= count {
                        self.error = Some("A PDF needs at least one page, so not every page can be deleted.".into());
                    } else {
                        op = Some(EditOp::Batch { ops: list.into_iter().rev().map(|p| EditOp::DeletePage { page: p }).collect() });
                        pp.delete_range.clear();
                    }
                }
                Err(e) => self.error = Some(e.to_string()),
            }
        }

        theme::section(ui, "File size");
        hint(ui, "Scanned pages are big pictures. Store them again at the size they're shown, for a much smaller file.");
        let small = format!("{} Make the file smaller…", icon::ARROWS_IN_SIMPLE);
        if row(ui, &[(&small, true, "Save a smaller copy of this document")]).is_some() {
            *action = Some(Box::new(|a| a.shrink.open = true));
        }

        theme::section(ui, "Save pages as a new PDF");
        ui.horizontal(|ui| {
            ui.label("Pages");
            ui.add(egui::TextEdit::singleline(&mut pp.extract_range).hint_text("this page, or 1-3,5").desired_width(ui.available_width()));
        });
        if row(ui, &[("Save as new PDF…", true, "Save the listed pages, with your changes, as a separate file; this document stays as it is")]).is_some() {
            let range = pp.extract_range.trim().to_string();
            let pages = if range.is_empty() { Ok(vec![page]) } else { RenderService::page_range(&range, count) };
            match pages {
                Ok(pages) => {
                    let stem = v.info.path.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "document".into());
                    let what = if range.is_empty() { format!("page {}", page + 1) } else { format!("pages {range}") };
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
                Err(e) => self.error = Some(e.to_string()),
            }
        }

        if let Some(op) = op {
            *action = Some(Box::new(move |a| a.edit(op)));
        }
    }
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
        EditOp::AddText { text, font, size, color, x, y, .. } => {
            text_box(ui, text);
            egui::ComboBox::from_id_salt("draft-font").selected_text(font.label()).show_ui(ui, |ui| {
                for f in StdFont::ALL {
                    ui.selectable_value(font, f, f.label());
                }
            });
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
        EditOp::DeletePage { .. } | EditOp::DuplicatePage { .. } | EditOp::Batch { .. } => {
            hint(ui, "Nothing to adjust here; you can take it out.");
            false
        }
    }
}
