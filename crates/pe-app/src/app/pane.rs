//! The edit pane on the right: the editing tools in groups ("Edit content"
//! and "Edit page"), with the chosen tool's own options under them.

use super::sign::SignPanel;
use super::smart::SmartPanel;
use super::{Action, PdfEditorApp};
use crate::area::{AreaMode, ShapeKind};
use crate::place::{Stamp, StampKind};
use std::sync::Arc;
use crate::viewer::{AreaCommand, Tool};
use egui::RichText;
use pe_render::{EditOp, FieldValue, MarkupKind, RenderService, StdFont};

/// What the edit pane remembers between frames.
pub struct PagePane {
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

/// Every tool, in the order the pane and the toolbar list them.
pub(super) const TOOLS: [Tool; 9] = [
    Tool::Select,
    Tool::Note,
    Tool::EditText,
    Tool::AddText,
    Tool::Image,
    Tool::Sign,
    Tool::SmartText,
    Tool::Area(AreaMode::Copy),
    Tool::Area(AreaMode::Cover),
];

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

/// A full-width button that shows whether its tool is on.
fn tool_button(ui: &mut egui::Ui, on: bool, label: &str, tip: &str) -> bool {
    // Leave room for the scroll bar, which floats over the content.
    let w = ui.available_width() - 8.0;
    ui.add_sized([w, 24.0], egui::Button::selectable(on, label)).on_hover_text(tip).clicked()
}

/// Buttons of equal width across the pane.
fn row(ui: &mut egui::Ui, buttons: &[(&str, bool, &str)]) -> Option<usize> {
    let mut hit = None;
    let n = buttons.len().max(1) as f32;
    let gap = ui.spacing().item_spacing.x;
    let w = ((ui.available_width() - 8.0 - gap * (n - 1.0)) / n).max(20.0);
    ui.horizontal(|ui| {
        for (i, (label, enabled, tip)) in buttons.iter().enumerate() {
            if ui.add_enabled(*enabled, egui::Button::new(*label).min_size(egui::vec2(w, 22.0))).on_hover_text(*tip).clicked() {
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
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(4.0);
            egui::CollapsingHeader::new(RichText::new("Edit content").strong()).default_open(true).show(ui, |ui| {
                self.content_group(ui, &mut action);
            });
            ui.add_space(6.0);
            egui::CollapsingHeader::new(RichText::new("Edit page").strong()).default_open(true).show(ui, |ui| {
                self.page_group(ui, &mut action);
            });
            ui.add_space(6.0);
            let n = self.viewer.as_ref().map_or(0, |v| v.edits.len());
            egui::CollapsingHeader::new(RichText::new(format!("Edit history ({n})")).strong())
                .id_salt("edit-history")
                .default_open(true)
                .show(ui, |ui| self.history_group(ui, &mut action));
        });
        if let Some(f) = action {
            f(self);
        }
    }

    fn content_group(&mut self, ui: &mut egui::Ui, action: &mut Option<Action>) {
        let Some(v) = self.viewer.as_mut() else { return };
        let has_sel = v.selection.is_some_and(|s| !s.is_empty());
        let mut tool = v.tool;

        let tools: [(Tool, &str, &str); 9] = [
            (Tool::Select, "🖱 Select", "Select text, follow links and fill in form fields"),
            (Tool::Note, "🗒 Note", "Click a page to add a note there"),
            (Tool::EditText, "✏ Edit text", "Click a paragraph or line of the page's own text to change it, keeping its font"),
            (Tool::AddText, "🔤 Add text", "Click a page and type new text there"),
            (Tool::Image, "🖼 Add picture", "Put a photo, logo or other PNG or JPEG picture on the page"),
            (Tool::Sign, "✍ Sign", "Draw, type or pick a picture of your signature or initials and place it on the page"),
            (Tool::SmartText, "✨ Smart text", "Pick some of the page's text, then type new words that match its font and how clear or blurry it is"),
            (Tool::Area(AreaMode::Copy), "⧉ Copy area", "Draw around part of a page, then place and resize the copy"),
            (Tool::Area(AreaMode::Cover), "🩹 Cover area", "Draw around something to hide, then cover it with clean background"),
        ];
        for (t, label, tip) in tools {
            if tool_button(ui, tool == t, label, tip) {
                tool = t;
            }
        }

        ui.add_space(4.0);
        ui.label(RichText::new("Mark selected text").small());
        let tip = if has_sel { "Marks the selected text" } else { "Select text first" };
        match row(ui, &[("🖍 Highlight", has_sel, tip), ("U̲ Underline", has_sel, tip), ("S̶ Strike", has_sel, tip)]) {
            Some(0) => *action = Some(Box::new(|a| a.markup(MarkupKind::Highlight))),
            Some(1) => *action = Some(Box::new(|a| a.markup(MarkupKind::Underline))),
            Some(2) => *action = Some(Box::new(|a| a.markup(MarkupKind::StrikeOut))),
            _ => {}
        }

        v.set_tool(tool);
        if tool == Tool::Select {
            return;
        }
        ui.add_space(6.0);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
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
                                    if ui.add_enabled(s.patches < crate::area::MAX_PATCHES, egui::Button::new("+ Patch")).clicked() {
                                        v.area_command = Some(AreaCommand::AddPatch);
                                    }
                                    if ui.add_enabled(s.patches > 1, egui::Button::new("− Patch")).clicked() {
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
            if ui.small_button("Done with this tool").clicked() {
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

        ui.label(RichText::new("Turn").small());
        match row(ui, &[("⟲ Left", true, "Turn this page a quarter turn left"), ("⟳ Right", true, "Turn this page a quarter turn right")]) {
            Some(0) => op = Some(EditOp::RotatePage { page, quarter_turns: -1 }),
            Some(1) => op = Some(EditOp::RotatePage { page, quarter_turns: 1 }),
            _ => {}
        }
        let all = |q: i32| EditOp::Batch { ops: (0..count).map(|p| EditOp::RotatePage { page: p, quarter_turns: q }).collect() };
        match row(ui, &[("⟲ All pages", true, "Turn every page left, as one change"), ("⟳ All pages", true, "Turn every page right, as one change")]) {
            Some(0) => op = Some(all(-1)),
            Some(1) => op = Some(all(1)),
            _ => {}
        }

        ui.label(RichText::new("Order").small());
        match row(ui, &[("⏶ Up", page > 0, "Move this page one place earlier"), ("⏷ Down", page + 1 < count, "Move this page one place later")]) {
            Some(0) => op = Some(EditOp::MovePage { from: page, to: page - 1 }),
            Some(1) => op = Some(EditOp::MovePage { from: page, to: page + 1 }),
            _ => {}
        }
        match row(ui, &[("⏮ To start", page > 0, "Make this the first page"), ("⏭ To end", page + 1 < count, "Make this the last page")]) {
            Some(0) => op = Some(EditOp::MovePage { from: page, to: 0 }),
            Some(1) => op = Some(EditOp::MovePage { from: page, to: count - 1 }),
            _ => {}
        }

        ui.label(RichText::new("Add").small());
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
            ui.add(egui::TextEdit::singleline(&mut pp.insert_range).hint_text("all, or 1-3,5").desired_width(ui.available_width()));
        });
        if row(ui, &[("Insert from a PDF…", true, "Pick a PDF file; its pages (or the ones listed above) go in after this page")]).is_some()
            && let Some(path) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).pick_file()
        {
            op = Some(EditOp::InsertPages { at: page + 1, path, pages: pp.insert_range.trim().to_string(), password: None });
        }

        ui.label(RichText::new("Crop margins (pt)").small());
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

        ui.label(RichText::new("Remove").small());
        if row(ui, &[("🗑 Delete this page", count > 1, "Delete the page shown (Undo brings it back)")]).is_some() {
            op = Some(EditOp::DeletePage { page });
        }
        ui.horizontal(|ui| {
            ui.label("Pages");
            ui.add(egui::TextEdit::singleline(&mut pp.delete_range).hint_text("e.g. 2,4-6").desired_width(ui.available_width()));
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

        ui.label(RichText::new("Save pages as a new PDF").small());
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
        egui::ScrollArea::vertical().id_salt("history-list").max_height(220.0).show(ui, |ui| {
            for (i, op) in v.edits.iter().enumerate().rev() {
                let label = format!("{}. {}", i + 1, crate::history::describe(op));
                let w = ui.available_width() - 8.0;
                let r = ui.add_sized([w, 20.0], egui::Button::selectable(picked == Some(i), label).truncate());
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
        ui.add_space(6.0);
        egui::Frame::group(ui.style()).show(ui, |ui| {
            ui.set_width(ui.available_width());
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
