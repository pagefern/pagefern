//! The designer's panels: toolbar, block tree, data tree, properties,
//! page preview and problems.

use super::doc::{self, DataKind, DataNode};
use super::{Designer, LeftTab, Payload};
use crate::theme::{self, icon, space};
use egui::{Color32, RichText, Sense, Stroke, Ui, Vec2};
use serde_json::{Value as J, json};

/// What a click in the block tree asks for; applied after the tree is drawn.
enum TreeAct {
    Select(String),
    Move { from: String, list: String, index: usize },
    Data { node: DataNode, at: Option<String>, into: Option<String> },
    Add { list: String, index: Option<usize>, kind: &'static str },
    Duplicate(String),
    Shift(String, isize),
    Delete(String),
    FullWidth(String, bool),
    Wrap(String, &'static str),
    Unwrap(String),
}

pub fn kind_icon(t: &str) -> &'static str {
    match t {
        "text" => icon::TEXT_T,
        "paragraph" => icon::PARAGRAPH,
        "table" => icon::TABLE,
        "list" => icon::LIST_BULLETS,
        "repeat" => icon::REPEAT,
        "row" => icon::COLUMNS,
        "group" => icon::SQUARE,
        "grid" => icon::GRID_FOUR,
        "image" => icon::IMAGE,
        "summary" => icon::CALCULATOR,
        "if" | "switch" => icon::GIT_BRANCH,
        "qr" => icon::QR_CODE,
        "barcode" => icon::BARCODE,
        "signature" => icon::SEAL_CHECK,
        "rule" => icon::MINUS,
        "spacer" => icon::ARROWS_VERTICAL,
        "page_break" => icon::SCISSORS,
        _ => icon::SQUARE,
    }
}

fn data_icon(k: DataKind) -> &'static str {
    match k {
        DataKind::Value => icon::TEXT_T,
        DataKind::Object => icon::BRACKETS_CURLY,
        DataKind::Rows => icon::TABLE,
        DataKind::Values => icon::LIST_BULLETS,
    }
}

/// The add-a-block menu's entries. Returns the kind picked.
fn kind_menu(ui: &mut Ui) -> Option<&'static str> {
    let mut picked = None;
    for (kind, name, what) in doc::KINDS {
        if ui.button((RichText::new(kind_icon(kind)).size(15.0), *name)).on_hover_text(*what).clicked() {
            picked = Some(*kind);
            ui.close();
        }
    }
    picked
}

/// A colour swatch that opens a picker, and a button to go back to the
/// default. Returns a change: `Some(None)` for the default, or the new
/// colour as `#rrggbb`. A colour that is not `#rrggbb` (data, a name) is
/// shown as text and can only be reset here.
fn color_button(ui: &mut Ui, cur: Option<&str>) -> Option<Option<String>> {
    let mut out = None;
    let parsed = cur.and_then(|c| Color32::from_hex(c).ok());
    match (cur, parsed) {
        (Some(c), None) if c.starts_with('@') => {
            ui.label(RichText::new(format!("theme colour: {}", &c[1..])).small()).on_hover_text("Set by the template's theme. Pick a colour here to override it for this block.");
            let mut x = Color32::from_gray(0x80);
            if egui::color_picker::color_edit_button_srgba(ui, &mut x, egui::color_picker::Alpha::Opaque).changed() {
                out = Some(Some(format!("#{:02x}{:02x}{:02x}", x.r(), x.g(), x.b())));
            }
        }
        (Some(c), None) => {
            ui.label(RichText::new(c).monospace().small());
        }
        _ => {
            let mut c = parsed.unwrap_or(Color32::from_gray(0x1f));
            if egui::color_picker::color_edit_button_srgba(ui, &mut c, egui::color_picker::Alpha::Opaque).changed() {
                out = Some(Some(format!("#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())));
            }
            if cur.is_none() {
                ui.label(RichText::new("default").small().weak());
            }
        }
    }
    if cur.is_some() && ui.small_button("Reset").on_hover_text("Use the default colour").clicked() {
        out = Some(None);
    }
    out
}

fn accent(ui: &Ui) -> Color32 {
    ui.visuals().hyperlink_color
}

impl Designer {
    // ---- Toolbar ---------------------------------------------------------

    /// Returns true when Close is pressed.
    pub(super) fn toolbar(&mut self, ui: &mut Ui) -> bool {
        let mut close = false;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::XS;
            if theme::labelled(ui, true, icon::ARROW_LEFT, "PDFs", "Close the template designer").clicked() {
                close = true;
            }
            ui.separator();
            let mark = if self.dirty { "● " } else { "" };
            ui.label(RichText::new(format!("{mark}{}", self.title())).strong());
            ui.separator();
            if theme::icon_button_enabled(ui, self.history.can_undo() || self.pending.is_open(), icon::ARROW_COUNTER_CLOCKWISE, "Undo (Ctrl+Z)").clicked() {
                self.undo();
            }
            if theme::icon_button_enabled(ui, self.history.can_redo(), icon::ARROW_CLOCKWISE, "Redo (Ctrl+Y)").clicked() {
                self.redo();
            }
            let add = ui.menu_button((RichText::new(icon::PLUS).size(theme::ICON_SIZE), "Add"), kind_menu);
            if let Some(Some(k)) = add.inner {
                self.add_block(k);
            }
            add.response.on_hover_text("Add a block after the selected one");
            ui.separator();

            let samples = self.samples();
            if samples.len() > 1 {
                let shown = samples.get(self.sample).map(|s| s.0.clone()).unwrap_or_default();
                let mut pick = self.sample;
                egui::ComboBox::from_id_salt("designer-sample").selected_text(shown).show_ui(ui, |ui| {
                    for (i, (name, _)) in samples.iter().enumerate() {
                        ui.selectable_value(&mut pick, i, name);
                    }
                });
                if pick != self.sample {
                    self.sample = pick;
                    self.data_text = None;
                    self.refresh();
                }
            }
            if theme::icon_toggle(ui, self.stress, icon::STACK, "See the pages with 20 times as many list items, to check page breaks").clicked() {
                self.stress = !self.stress;
                self.refresh();
            }
            if theme::icon_toggle(ui, self.outlines, icon::BOUNDING_BOX, "Show block outlines on the pages").clicked() {
                self.outlines = !self.outlines;
            }
            ui.separator();
            if theme::icon_button(ui, icon::MAGNIFYING_GLASS_MINUS, "Zoom out").clicked() {
                self.fit_width = false;
                self.zoom = (self.zoom / 1.2).max(0.25);
            }
            ui.label(format!("{:.0}%", self.zoom * 100.0));
            if theme::icon_button(ui, icon::MAGNIFYING_GLASS_PLUS, "Zoom in").clicked() {
                self.fit_width = false;
                self.zoom = (self.zoom * 1.2).min(4.0);
            }
            if theme::icon_toggle(ui, self.fit_width, icon::ARROWS_OUT_LINE_HORIZONTAL, "Fit the page width").clicked() {
                self.fit_width = !self.fit_width;
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let more = ui.menu_button(RichText::new(icon::DOTS_THREE).size(theme::ICON_SIZE), |ui| {
                    if ui.button((icon::FLOPPY_DISK, " Save as .pft…")).clicked() {
                        self.save(true);
                        ui.close();
                    }
                    if ui.button((icon::FOLDER_OPEN, " Save into a folder…")).on_hover_text("template.json and its files, for git").clicked() {
                        self.ask_folder();
                        ui.close();
                    }
                    ui.separator();
                    if ui.button((icon::FILE_PDF, " Save the PDF…")).on_hover_text("The PDF made from the sample data").clicked() {
                        self.export_pdf();
                        ui.close();
                    }
                    if ui.button((icon::CODE, " Template JSON…")).clicked() {
                        self.commit();
                        self.code = Some(serde_json::to_string_pretty(&self.tpl).unwrap_or_default());
                        self.code_error = None;
                        ui.close();
                    }
                });
                more.response.on_hover_text("More");
                if theme::primary(ui, true, icon::FLOPPY_DISK, "Save", "Save the template (Ctrl+S)").clicked() {
                    self.save(false);
                }
                let status = if self.rendering {
                    "Updating…".to_owned()
                } else if self.page_count > 0 {
                    let s = if self.page_count == 1 { "" } else { "s" };
                    format!("{} page{s} · {} ms", self.page_count, self.took.as_millis())
                } else {
                    String::new()
                };
                ui.label(RichText::new(status).weak());
            });
        });
        close
    }

    // ---- Left: blocks and data -------------------------------------------

    pub(super) fn left_panel(&mut self, ui: &mut Ui) {
        self.tree_hover.replace(None);
        let tabs = [(LeftTab::Blocks, icon::TREE_STRUCTURE, "Blocks".to_owned()), (LeftTab::Data, icon::DATABASE, "Data".to_owned())];
        theme::tabs(ui, &mut self.left, &tabs);
        ui.add_space(space::S);
        match self.left {
            LeftTab::Blocks => self.block_tree(ui),
            LeftTab::Data => self.data_panel(ui),
        }
    }

    fn block_tree(&mut self, ui: &mut Ui) {
        let tpl = self.tpl.clone();
        let mut acts = Vec::new();
        egui::ScrollArea::vertical().id_salt("designer-blocks").auto_shrink(false).show(ui, |ui| {
            for (name, list) in doc::sections(&tpl) {
                egui::CollapsingHeader::new(RichText::new(&name).strong()).id_salt(("section", &list)).default_open(true).show(ui, |ui| {
                    self.tree_list(ui, &tpl, &list, &mut acts);
                });
            }
        });
        for a in acts {
            self.tree_act(a);
        }
    }

    fn tree_list(&self, ui: &mut Ui, tpl: &J, list: &str, acts: &mut Vec<TreeAct>) {
        let n = doc::get(tpl, list).and_then(J::as_array).map(Vec::len).unwrap_or(0);
        for i in 0..n {
            let path = format!("{list}[{i}]");
            let Some(b) = doc::get(tpl, &path) else { continue };
            let t = b.get("type").and_then(J::as_str).unwrap_or("");
            let on = self.selected.as_deref() == Some(path.as_str());
            let w = ui.available_width() - space::M;
            // The row takes clicks (select), right clicks (menu) and drags
            // (move); its buttons sit on top of it.
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 24.0), Sense::click_and_drag());
            resp.dnd_set_drag_payload(Payload::Block(path.clone()));
            let over = ui.rect_contains_pointer(rect) && !egui::DragAndDrop::has_any_payload(ui.ctx());
            if over {
                self.tree_hover.replace(Some(path.clone()));
            }
            let lit = on || over || self.hover.as_deref() == Some(path.as_str());
            let vis = ui.visuals();
            if on {
                ui.painter().rect_filled(rect, 4.0, vis.selection.bg_fill);
            } else if lit {
                ui.painter().rect_filled(rect, 4.0, vis.widgets.hovered.weak_bg_fill);
            }
            let fg = if on { vis.selection.stroke.color } else { vis.text_color() };
            let tools = if on || over { 52.0 } else { 0.0 };
            let left = rect.left() + space::S;
            ui.painter().text(egui::pos2(left, rect.center().y), egui::Align2::LEFT_CENTER, kind_icon(t), egui::FontId::proportional(15.0), fg);
            let title = doc::block_title(b);
            let room = (rect.right() - tools - left - 22.0).max(10.0);
            let mut job = egui::text::LayoutJob::simple_singleline(title, egui::TextStyle::Body.resolve(ui.style()), fg);
            job.wrap = egui::text::TextWrapping::truncate_at_width(room);
            let galley = ui.painter().layout_job(job);
            ui.painter().galley(egui::pos2(left + 22.0, rect.center().y - galley.size().y / 2.0), galley, fg);
            if on && self.tree_scroll.get() {
                resp.scroll_to_me(Some(egui::Align::Center));
                self.tree_scroll.set(false);
            }
            if tools > 0.0 {
                let bar = egui::Rect::from_min_max(egui::pos2(rect.right() - tools, rect.top()), rect.max);
                ui.scope_builder(egui::UiBuilder::new().max_rect(bar).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let small = |icon: &str| egui::Button::new(RichText::new(icon).size(14.0)).frame_when_inactive(false).min_size(Vec2::splat(22.0));
                    if ui.add(small(icon::TRASH)).on_hover_text("Delete").clicked() {
                        acts.push(TreeAct::Delete(path.clone()));
                    }
                    let more = ui.menu_button(RichText::new(icon::DOTS_THREE).size(14.0), |ui| self.block_menu(ui, tpl, list, i, n, acts));
                    let more = more.response.on_hover_text("More");
                    if more.clicked() && !on {
                        acts.push(TreeAct::Select(path.clone()));
                    }
                });
            }
            if resp.clicked() {
                acts.push(TreeAct::Select(path.clone()));
            }
            if resp.secondary_clicked() && !on {
                acts.push(TreeAct::Select(path.clone()));
            }
            if let Some(p) = resp.dnd_hover_payload::<Payload>() {
                let y = if matches!(&*p, Payload::Data(_)) { rect.bottom() } else { rect.top() };
                ui.painter().hline(rect.x_range(), y, Stroke::new(2.0, accent(ui)));
            }
            if let Some(p) = resp.dnd_release_payload::<Payload>() {
                match &*p {
                    Payload::Block(from) if *from != path => acts.push(TreeAct::Move { from: from.clone(), list: list.to_owned(), index: i }),
                    Payload::Data(node) => acts.push(TreeAct::Data { node: node.clone(), at: Some(path.clone()), into: None }),
                    _ => {}
                }
            }
            resp.context_menu(|ui| self.block_menu(ui, tpl, list, i, n, acts));
            let kids = doc::child_lists(b, &path);
            if !kids.is_empty() {
                ui.indent(("kids", &path), |ui| {
                    for (label, child) in kids {
                        if !label.is_empty() {
                            ui.label(RichText::new(label).small().weak());
                        }
                        self.tree_list(ui, tpl, &child, acts);
                    }
                });
            }
        }
        // The end of the list: drop here, or add a block.
        let add = ui.horizontal(|ui| {
            let r = ui.menu_button(RichText::new(format!("{}  Add", icon::PLUS)).small().weak(), kind_menu);
            if let Some(Some(k)) = r.inner {
                acts.push(TreeAct::Add { list: list.to_owned(), index: None, kind: k });
            }
            r.response
        });
        let zone = add.response.union(add.inner);
        if zone.dnd_hover_payload::<Payload>().is_some() {
            ui.painter().hline(zone.rect.x_range(), zone.rect.top(), Stroke::new(2.0, accent(ui)));
        }
        if let Some(p) = zone.dnd_release_payload::<Payload>() {
            match &*p {
                Payload::Block(from) => acts.push(TreeAct::Move { from: from.clone(), list: list.to_owned(), index: n }),
                Payload::Data(node) => acts.push(TreeAct::Data { node: node.clone(), at: None, into: Some(list.to_owned()) }),
            }
        }
    }

    /// What can be done to one block, from its row's menu and right click.
    fn block_menu(&self, ui: &mut Ui, tpl: &J, list: &str, i: usize, n: usize, acts: &mut Vec<TreeAct>) {
        let path = format!("{list}[{i}]");
        let Some(b) = doc::get(tpl, &path) else { return };
        ui.menu_button((icon::PLUS, " Add after"), |ui| {
            if let Some(k) = kind_menu(ui) {
                acts.push(TreeAct::Add { list: list.to_owned(), index: Some(i + 1), kind: k });
            }
        });
        if let Some(inner) = doc::inner_list(tpl, &path) {
            ui.menu_button((icon::ARROW_LINE_RIGHT, " Add inside"), |ui| {
                if let Some(k) = kind_menu(ui) {
                    acts.push(TreeAct::Add { list: inner.clone(), index: None, kind: k });
                }
            });
        }
        if ui.button((icon::COPY, " Duplicate")).clicked() {
            acts.push(TreeAct::Duplicate(path.clone()));
            ui.close();
        }
        if ui.add_enabled(i > 0, egui::Button::new((icon::ARROW_UP, " Move up"))).clicked() {
            acts.push(TreeAct::Shift(path.clone(), -1));
            ui.close();
        }
        if ui.add_enabled(i + 1 < n, egui::Button::new((icon::ARROW_DOWN, " Move down"))).clicked() {
            acts.push(TreeAct::Shift(path.clone(), 1));
            ui.close();
        }
        ui.separator();
        let full = b.get("width").and_then(J::as_str) == Some("100%");
        let label = if full { " Natural width" } else { " Full width" };
        if ui.button((icon::ARROWS_OUT_LINE_HORIZONTAL, label)).on_hover_text("Fit the block to the width of the page or the column it is in").clicked() {
            acts.push(TreeAct::FullWidth(path.clone(), !full));
            ui.close();
        }
        ui.menu_button((icon::BOUNDING_BOX, " Wrap in"), |ui| {
            for (kind, name) in doc::WRAPS {
                if ui.button((RichText::new(kind_icon(kind)).size(15.0), *name)).clicked() {
                    acts.push(TreeAct::Wrap(path.clone(), kind));
                    ui.close();
                }
            }
        });
        if doc::can_unwrap(b) && ui.button((icon::ARROW_SQUARE_OUT, " Take the blocks out")).on_hover_text("Put the blocks inside it in its place").clicked() {
            acts.push(TreeAct::Unwrap(path.clone()));
            ui.close();
        }
        ui.separator();
        if ui.button((icon::TRASH, " Delete")).clicked() {
            acts.push(TreeAct::Delete(path.clone()));
            ui.close();
        }
    }

    fn tree_act(&mut self, a: TreeAct) {
        match a {
            TreeAct::Select(p) => {
                self.scroll_to = Some(p.clone());
                self.select(Some(p));
            }
            TreeAct::Move { from, list, index } => {
                if let Some(p) = self.act(|t| doc::move_to(t, &from, &list, index)) {
                    self.select(Some(p));
                } else {
                    self.notice = Some("A block can't go inside itself.".into());
                }
            }
            TreeAct::Data { node, at, into } => match (at, into) {
                (Some(at), _) => self.drop_data(&node, Some(&at)),
                (None, Some(list)) => {
                    // The end of a list: bind fields to the loop around it.
                    let item = doc::loops_around(&self.tpl, &format!("{list}[0]")).last().map(|l| l.1.clone());
                    if node.path.starts_with("@.") && item.is_none() {
                        self.notice = Some(format!("{} is a field of each item in a list. Drop it on a table, or inside a list or repeat that goes over that list.", node.name));
                        return;
                    }
                    let b = doc::block_for(&node, item.as_deref());
                    if let Some(p) = self.act(|t| doc::insert(t, &list, None, b)) {
                        self.select(Some(p));
                    }
                }
                (None, None) => self.drop_data(&node, None),
            },
            TreeAct::Add { list, index, kind } => {
                let b = self.starter_block(kind);
                if let Some(p) = self.act(|t| doc::insert(t, &list, index, b)) {
                    self.scroll_to = Some(p.clone());
                    self.select(Some(p));
                }
            }
            TreeAct::Duplicate(p) => {
                self.select(Some(p));
                self.duplicate_selected();
            }
            TreeAct::Shift(p, by) => {
                self.select(Some(p));
                self.shift_selected(by);
            }
            TreeAct::Delete(p) => {
                self.select(Some(p));
                self.delete_selected();
            }
            TreeAct::FullWidth(p, on) => {
                self.act(|t| doc::set_key(t, &p, "width", on.then(|| json!("100%"))));
                self.select(Some(p));
            }
            TreeAct::Wrap(p, kind) => {
                if let Some(np) = self.act(|t| doc::wrap(t, &p, kind)) {
                    self.select(Some(np));
                }
            }
            TreeAct::Unwrap(p) => {
                self.select(None);
                if let Some(np) = self.act(|t| doc::unwrap(t, &p)) {
                    let np = doc::get(&self.tpl, &np).is_some().then_some(np);
                    self.select(np);
                }
            }
        }
    }

    fn data_panel(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Drag a value onto the page or the block list. A list becomes a table; a field of a list's items becomes a column when dropped on its table.").small().weak());
        ui.add_space(space::XS);
        ui.horizontal(|ui| {
            if ui.button("Edit sample data").on_hover_text("The JSON the preview is made from").clicked() {
                self.data_text = Some(match self.data() {
                    Ok(v) => serde_json::to_string_pretty(&v).unwrap_or_default(),
                    Err(_) => "{}".into(),
                });
                self.data_error = None;
            }
            if ui.button("Load JSON…").on_hover_text("Add a JSON file as sample data").clicked()
                && let Some(p) = rfd::FileDialog::new().add_filter("JSON", &["json"]).pick_file()
            {
                self.load_sample(&p);
            }
        });
        if let Some(e) = &self.data_error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        if let Some(mut text) = self.data_text.take() {
            let mut keep = true;
            ui.horizontal(|ui| {
                if ui.button("Apply").clicked() {
                    match serde_json::from_str::<J>(&text) {
                        Ok(v) => {
                            self.set_data(&v);
                            keep = false;
                        }
                        Err(e) => self.data_error = Some(format!("Not valid JSON: {e}")),
                    }
                }
                if ui.button("Cancel").clicked() {
                    keep = false;
                    self.data_error = None;
                }
            });
            egui::ScrollArea::vertical().id_salt("designer-data-text").max_height(ui.available_height() * 0.6).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut text).code_editor().desired_width(f32::INFINITY).desired_rows(14));
            });
            if keep {
                self.data_text = Some(text);
            }
            ui.separator();
        }
        let nodes = self.data().map(|d| doc::data_tree(&d)).unwrap_or_default();
        let mut add = None;
        egui::ScrollArea::vertical().id_salt("designer-data").auto_shrink(false).show(ui, |ui| {
            for n in &nodes {
                data_node(ui, n, &mut add);
            }
            if nodes.is_empty() {
                ui.label(RichText::new("No sample data yet. Edit sample data or load a JSON file.").weak());
            }
        });
        if let Some(n) = add {
            let at = self.selected.clone();
            self.drop_data(&n, at.as_deref());
        }
    }

    // ---- Right: properties ---------------------------------------------------

    pub(super) fn props_panel(&mut self, ui: &mut Ui) {
        egui::ScrollArea::vertical().id_salt("designer-props").auto_shrink(false).show(ui, |ui| {
            let sel = self.selected.clone().filter(|s| doc::get(&self.tpl, s).is_some_and(J::is_object));
            match sel {
                Some(path) => self.block_props(ui, &path),
                None => self.document_props(ui),
            }
        });
    }

    fn block_props(&mut self, ui: &mut Ui, path: &str) {
        let b = doc::get(&self.tpl, path).cloned().unwrap_or(J::Null);
        let t = b.get("type").and_then(J::as_str).unwrap_or("").to_owned();
        ui.horizontal(|ui| {
            ui.label(RichText::new(kind_icon(&t)).size(18.0));
            ui.label(RichText::new(doc::kind_name(&t)).strong().size(16.0));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::icon_button(ui, icon::TRASH, "Delete (Del)").clicked() {
                    self.delete_selected();
                }
                if theme::icon_button(ui, icon::ARROW_DOWN, "Move down (Alt+Down)").clicked() {
                    self.shift_selected(1);
                }
                if theme::icon_button(ui, icon::ARROW_UP, "Move up (Alt+Up)").clicked() {
                    self.shift_selected(-1);
                }
                if theme::icon_button(ui, icon::COPY, "Duplicate (Ctrl+D)").clicked() {
                    self.duplicate_selected();
                }
            });
        });
        if doc::get(&self.tpl, path).is_none() {
            return;
        }
        ui.label(RichText::new(path).small().weak());
        let loops = doc::loops_around(&self.tpl, path);
        if !loops.is_empty() {
            let s: Vec<String> = loops.iter().map(|(each, name)| format!("{name} (each of {each})")).collect();
            ui.label(RichText::new(format!("Inside a loop: {}", s.join(", "))).small().weak());
        }
        ui.add_space(space::S);

        match t.as_str() {
            "text" => self.text_field(ui, path, "text", "Text", 3, true),
            "paragraph" => self.text_field(ui, path, "text", "Text", 8, true),
            "table" => self.table_props(ui, path, &b),
            "list" => {
                self.each_fields(ui, path);
                self.text_field(ui, path, "text", "Each item shows", 2, false);
                self.choice(ui, path, "marker", "Marker", &[("bullet", "Bullet"), ("dash", "Dash"), ("number", "1. 2. 3."), ("letter", "a. b. c."), ("roman", "i. ii. iii."), ("check", "Check"), ("none", "None")]);
            }
            "repeat" => {
                self.each_fields(ui, path);
                self.length(ui, path, "gap", "Gap", false);
            }
            "row" => self.row_props(ui, path, &b),
            "group" => self.length(ui, path, "gap", "Gap", false),
            "grid" => self.grid_props(ui, path, &b),
            "image" => {
                self.text_field(ui, path, "src", "Picture", 1, true);
                if ui.button("Choose a picture…").on_hover_text("Adds the file to the template").clicked()
                    && let Some(p) = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg", "gif", "webp", "svg", "bmp"]).pick_file()
                {
                    match self.add_picture(&p) {
                        Ok(rel) => {
                            self.act(|t| doc::set_key(t, path, "src", Some(J::String(rel))));
                        }
                        Err(e) => self.notice = Some(format!("Could not add the picture: {e}")),
                    }
                }
                self.choice(ui, path, "fit", "Fit", &[("contain", "Fit inside"), ("cover", "Fill and crop"), ("fill", "Stretch"), ("none", "Natural size")]);
                self.choice(ui, path, "missing", "When missing", &[("error", "Stop with an error"), ("placeholder", "Show a placeholder"), ("hide", "Leave it out")]);
                self.text_field(ui, path, "alt", "Description", 1, false);
            }
            "summary" => self.summary_props(ui, path, &b),
            "if" => {
                self.text_field(ui, path, "test", "Show when", 1, true);
                ui.label(RichText::new("An expression, like invoice.status == 'paid'. Its blocks are under Then and Else in the tree.").small().weak());
            }
            "switch" => self.text_field(ui, path, "value", "Choose by", 1, true),
            "qr" => self.text_field(ui, path, "value", "Value", 2, true),
            "barcode" => {
                self.text_field(ui, path, "value", "Value", 1, true);
                self.choice(
                    ui,
                    path,
                    "symbology",
                    "Kind",
                    &[("code128", "Code 128 (any text)"), ("code39", "Code 39 (letters, digits)"), ("ean13", "EAN-13 (12 or 13 digits)"), ("upca", "UPC-A (11 or 12 digits)"), ("itf14", "ITF-14 (13 or 14 digits)")],
                );
                let mut on = doc::get(&self.tpl, path).and_then(|o| o.get("show_text")).and_then(J::as_bool).unwrap_or(true);
                if ui.checkbox(&mut on, "Print the value under the bars").changed() {
                    self.act(|t| doc::set_key(t, path, "show_text", (!on).then_some(J::Bool(false))));
                }
            }
            "signature" => {
                self.text_field(ui, path, "name", "Field name", 1, true);
                self.text_field(ui, path, "reason", "Reason", 1, true);
                self.text_field(ui, path, "location", "Place", 1, true);
                ui.label(
                    RichText::new("pagefern-render --sign signs the first field (or --sign-field NAME) with a certificate. Without one, the field stays empty for the reader to sign.")
                        .small()
                        .weak(),
                );
            }
            "spacer" => self.length(ui, path, "height", "Height", false),
            _ => {}
        }

        theme::group(ui, "designer-size", "Size and place", true, |ui| self.size_props(ui, path, &b));
        theme::group(ui, "designer-style", "Text style", true, |ui| self.text_style_props(ui, path));
        theme::group(ui, "designer-box", "Box", false, |ui| self.box_props(ui, path, &b));
        theme::group(ui, "designer-flow", "Name, showing and pages", false, |ui| {
            self.text_field(ui, path, "label", "Name in the tree", 1, false);
            self.text_field(ui, path, "when", "Show only when", 1, false);
            self.check(ui, path, "keep_together", "Keep on one page");
            self.check(ui, path, "keep_with_next", "Keep with the next block");
            let mut brk = b.get("break_before").and_then(J::as_str) == Some("page");
            if ui.checkbox(&mut brk, "Start on a new page").changed() {
                self.act(|t| doc::set_key(t, path, "break_before", brk.then(|| json!("page"))));
            }
        });
        theme::group(ui, "designer-json", "JSON", false, |ui| self.block_json(ui, path));
    }

    fn block_json(&mut self, ui: &mut Ui, path: &str) {
        let current = doc::get(&self.tpl, path).map(|b| serde_json::to_string_pretty(b).unwrap_or_default()).unwrap_or_default();
        let mut text = match &self.block_text {
            Some((p, t)) if p == path => t.clone(),
            _ => current.clone(),
        };
        if let Some(e) = &self.block_error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        let r = ui.add(egui::TextEdit::multiline(&mut text).code_editor().desired_width(f32::INFINITY).desired_rows(8));
        if r.changed() {
            self.block_text = Some((path.to_owned(), text.clone()));
        }
        let edited = self.block_text.as_ref().is_some_and(|(p, t)| p == path && *t != current);
        ui.horizontal(|ui| {
            if ui.add_enabled(edited, egui::Button::new("Apply")).clicked() {
                match serde_json::from_str::<J>(&text) {
                    Ok(v) if v.get("type").is_some_and(J::is_string) => {
                        self.block_error = None;
                        self.act(|t| {
                            if let Some(slot) = doc::get_mut(t, path) {
                                *slot = v;
                            }
                        });
                    }
                    Ok(_) => self.block_error = Some("A block is an object with a \"type\".".into()),
                    Err(e) => self.block_error = Some(format!("Not valid JSON: {e}")),
                }
            }
            if ui.add_enabled(edited, egui::Button::new("Undo changes")).clicked() {
                self.block_text = None;
                self.block_error = None;
            }
        });
    }

    fn each_fields(&mut self, ui: &mut Ui, path: &str) {
        let lists: Vec<String> = self.data().map(|d| doc::data_tree(&d)).unwrap_or_default().into_iter().flat_map(|n| list_paths(&n)).collect();
        // The list picker sits beside the label, so the field keeps the
        // panel's width.
        ui.horizontal(|ui| {
            ui.label(RichText::new("For each item of").small());
            if !lists.is_empty() {
                ui.menu_button(RichText::new(format!("{} pick", icon::CARET_DOWN)).small(), |ui| {
                    for l in &lists {
                        if ui.button(l).clicked() {
                            let item = doc::singular(l.rsplit('.').next().unwrap_or(l));
                            self.act(|t| {
                                doc::set_key(t, path, "each", Some(J::String(l.clone())));
                                doc::set_key(t, path, "as", Some(J::String(item)));
                            });
                            ui.close();
                        }
                    }
                })
                .response
                .on_hover_text("Lists in the sample data");
            }
        });
        self.text_field(ui, path, "each", "", 1, true);
        self.text_field(ui, path, "as", "Call each item", 1, false);
    }

    fn table_props(&mut self, ui: &mut Ui, path: &str, b: &J) {
        self.each_fields(ui, path);
        self.choice(ui, path, "grid", "Lines", &[("rows", "Between rows"), ("all", "All cells"), ("outer", "Outside only"), ("header", "Under the header"), ("none", "None")]);
        let mut repeat = b.get("header").and_then(|h| h.get("repeat")).and_then(J::as_bool).unwrap_or(true);
        if ui.checkbox(&mut repeat, "Repeat the header on each page").changed() {
            self.act(|t| {
                if let Some(blk) = doc::get_mut(t, path) {
                    if !blk.get("header").is_some_and(J::is_object) {
                        blk["header"] = json!({});
                    }
                    blk["header"]["repeat"] = J::Bool(repeat);
                }
            });
        }
        theme::section(ui, "COLUMNS");
        let n = b.get("columns").and_then(J::as_array).map(Vec::len).unwrap_or(0);
        for i in 0..n {
            let cp = format!("{path}.columns[{i}]");
            theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Column {}", i + 1)).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::icon_button(ui, icon::TRASH, "Remove the column").clicked() {
                            self.act(|t| doc::remove(t, &cp));
                        }
                        if theme::icon_button_enabled(ui, i + 1 < n, icon::ARROW_RIGHT, "Move right").clicked() {
                            self.act(|t| doc::shift(t, &cp, 1));
                        }
                        if theme::icon_button_enabled(ui, i > 0, icon::ARROW_LEFT, "Move left").clicked() {
                            self.act(|t| doc::shift(t, &cp, -1));
                        }
                    });
                });
                if doc::get(&self.tpl, &cp).is_none() {
                    return;
                }
                self.text_field(ui, &cp, "header", "Header", 1, false);
                if doc::get(&self.tpl, &cp).is_some_and(|c| c.get("blocks").is_some()) {
                    ui.label(RichText::new("Each cell holds blocks; edit them in the tree on the left.").small().weak());
                } else {
                    self.text_field(ui, &cp, "cell", "Cell", 1, false);
                }
                ui.horizontal(|ui| {
                    self.length(ui, &cp, "width", "Width", false);
                    self.choice(ui, &cp, "align", "Align", &[("left", "Left"), ("center", "Centre"), ("right", "Right")]);
                });
            });
            ui.add_space(space::XS);
        }
        if ui.button((icon::PLUS, " Add a column")).clicked() {
            let item = b.get("as").and_then(J::as_str).unwrap_or("item").to_owned();
            self.act(|t| doc::insert(t, &format!("{path}.columns"), None, json!({ "header": "New", "cell": format!("{{{{ {item} }}}}") })));
        }
        ui.label(RichText::new("Tip: drag a field of the list from Data onto the table to add it as a column.").small().weak());
    }

    fn row_props(&mut self, ui: &mut Ui, path: &str, b: &J) {
        self.length(ui, path, "gap", "Gap between columns", false);
        theme::section(ui, "COLUMNS");
        let n = b.get("columns").and_then(J::as_array).map(Vec::len).unwrap_or(0);
        for i in 0..n {
            let cp = format!("{path}.columns[{i}]");
            ui.horizontal(|ui| {
                ui.label(format!("{}", i + 1));
                self.length(ui, &cp, "width", "Width", false);
                if theme::icon_button(ui, icon::TRASH, "Remove the column and its blocks").clicked() {
                    self.act(|t| doc::remove(t, &cp));
                }
            });
        }
        ui.label(RichText::new("A width in points, a share like 2fr, or empty to share the room.").small().weak());
        if ui.button((icon::PLUS, " Add a column")).clicked() {
            self.act(|t| doc::insert(t, &format!("{path}.columns"), None, json!({ "blocks": [ { "type": "text", "text": "Text" } ] })));
        }
    }

    fn summary_props(&mut self, ui: &mut Ui, path: &str, b: &J) {
        theme::section(ui, "LINES");
        let n = b.get("lines").and_then(J::as_array).map(Vec::len).unwrap_or(0);
        for i in 0..n {
            let lp = format!("{path}.lines[{i}]");
            theme::card(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Line {}", i + 1)).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::icon_button(ui, icon::TRASH, "Remove the line").clicked() {
                            self.act(|t| doc::remove(t, &lp));
                        }
                    });
                });
                if doc::get(&self.tpl, &lp).is_none() {
                    return;
                }
                self.text_field(ui, &lp, "label", "Label", 1, true);
                self.text_field(ui, &lp, "value", "Amount", 1, true);
                self.text_field(ui, &lp, "when", "Show only when", 1, false);
            });
            ui.add_space(space::XS);
        }
        if ui.button((icon::PLUS, " Add a line")).clicked() {
            self.act(|t| doc::insert(t, &format!("{path}.lines"), None, json!({ "label": "Label", "value": "0" })));
        }
    }

    fn document_props(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Document").strong().size(16.0));
        ui.label(RichText::new("Nothing is selected. Click a block on the page or in the tree to edit it.").small().weak());
        ui.add_space(space::S);
        self.text_field(ui, "", "name", "Name", 1, false);
        self.text_field(ui, "", "description", "Description", 2, false);
        ui.horizontal(|ui| {
            self.choice(ui, "", "locale", "Language and numbers", &[("en-IN", "English (India)"), ("en-US", "English (US)"), ("en-GB", "English (UK)"), ("de-DE", "German"), ("fr-FR", "French"), ("ar-AE", "Arabic (UAE)"), ("hi-IN", "Hindi")]);
        });
        self.text_field(ui, "", "currency", "Currency", 1, false);
        let looks = pe_template::theme::list(&self.tpl);
        if !looks.is_empty() {
            let owned: Vec<(String, String)> = looks.iter().map(|l| (l.key.clone(), l.label.clone())).collect();
            let opts: Vec<(&str, &str)> = owned.iter().map(|(k, l)| (k.as_str(), l.as_str())).collect();
            ui.horizontal(|ui| self.choice(ui, "", "theme", "Theme", &opts));
            let cur = pe_template::theme::chosen(&self.tpl);
            let cur = cur.as_deref().unwrap_or(&looks[0].key);
            if let Some(d) = looks.iter().find(|l| l.key == cur).map(|l| l.description.clone()).filter(|d| !d.is_empty()) {
                ui.label(RichText::new(d).small().weak());
            }
            ui.label(RichText::new("The theme changes colours, fonts and styling. The data stays the same.").small().weak());
        }
        theme::group(ui, "designer-page", "Page", true, |ui| {
            if !self.tpl.get("page").is_some_and(J::is_object) {
                self.act(|t| t["page"] = json!({ "size": "A4" }));
            }
            self.choice(ui, "page", "size", "Size", &[("A4", "A4"), ("A5", "A5"), ("A3", "A3"), ("A6", "A6"), ("Letter", "Letter"), ("Legal", "Legal"), ("Tabloid", "Tabloid"), ("B5", "B5"), ("Executive", "Executive")]);
            self.choice(ui, "page", "orientation", "Orientation", &[("portrait", "Portrait"), ("landscape", "Landscape")]);
            self.length(ui, "page", "margin", "Margins", true);
            ui.label(RichText::new("Points: one number for all sides, or top right bottom left. 72 points is an inch.").small().weak());
            ui.add_space(space::S);
            ui.horizontal_wrapped(|ui| {
                if ui.button((icon::PLUS, " Header")).on_hover_text("Blocks at the top of every page").clicked() {
                    self.add_band("headers", json!({ "on": "all", "height": 24, "blocks": [ { "type": "text", "text": "{{ title ?? 'Header' }}", "style": { "size": 8 } } ] }));
                }
                if ui.button((icon::PLUS, " Footer")).on_hover_text("Blocks at the bottom of every page").clicked() {
                    self.add_band("footers", json!({ "on": "all", "height": 18, "blocks": [ { "type": "text", "text": "Page {{ $page }} of {{ $pages }}", "style": { "size": 8, "align": "right" } } ] }));
                }
                if ui.button((icon::PLUS, " Watermark")).on_hover_text("Text placed at a fixed spot, over or under the page").clicked() {
                    self.add_band("fixed", json!({ "on": "all", "layer": "under", "at": { "x": 120, "y": 360, "w": 360, "h": 80 }, "rotate": -30, "opacity": 0.12, "blocks": [ { "type": "text", "text": "DRAFT", "style": { "size": 64, "weight": "bold", "align": "center" } } ] }));
                }
            });
        });
        theme::group(ui, "designer-files", "Files in the template", false, |ui| {
            let names: Vec<(String, usize)> = self.files.iter().map(|(k, v)| (k.clone(), v.len())).collect();
            if names.is_empty() {
                ui.label(RichText::new("None yet. Pictures you choose are added here.").weak());
            }
            for (k, len) in names {
                ui.horizontal(|ui| {
                    ui.label(&k);
                    ui.label(RichText::new(format!("{:.1} KB", len as f32 / 1024.0)).weak());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if theme::icon_button(ui, icon::TRASH, "Remove the file from the template").clicked() {
                            self.files.remove(&k);
                            self.touched();
                        }
                    });
                });
            }
        });
    }

    fn add_band(&mut self, key: &str, band: J) {
        let list = format!("page.{key}");
        if let Some(p) = self.act(|t| doc::insert(t, &list, None, band)) {
            let first = format!("{p}.blocks[0]");
            self.select(Some(first));
        }
    }

    // ---- Fields ------------------------------------------------------------

    /// A text field for `key` of the object at `path`. Empty removes the key
    /// unless it is `required`.
    fn text_field(&mut self, ui: &mut Ui, path: &str, key: &str, label: &str, rows: usize, required: bool) {
        let cur = doc::get(&self.tpl, path).and_then(|o| o.get(key)).cloned();
        let mut text = match &cur {
            Some(J::String(s)) => s.clone(),
            Some(J::Null) | None => String::new(),
            Some(other) => other.to_string(),
        };
        let editable = matches!(cur, None | Some(J::String(_)) | Some(J::Null));
        ui.vertical(|ui| {
            if !label.is_empty() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(label).small());
                    if (rows > 1 && key != "description") || key == "text" || key == "cell" || key == "value" {
                        let fields = self.insertable(path);
                        if !fields.is_empty() {
                            let r = ui.menu_button(RichText::new(format!("{} data", icon::PLUS)).small(), |ui| {
                                let mut pick = None;
                                egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                                    for f in &fields {
                                        if ui.button(f).clicked() {
                                            pick = Some(f.clone());
                                            ui.close();
                                        }
                                    }
                                });
                                pick
                            });
                            if let Some(Some(f)) = r.inner {
                                let mut t = text.clone();
                                if !t.is_empty() && !t.ends_with(' ') && !t.ends_with('\n') {
                                    t.push(' ');
                                }
                                t.push_str(&format!("{{{{ {f} }}}}"));
                                self.act(|tpl| doc::set_key(tpl, path, key, Some(J::String(t))));
                            }
                            r.response.on_hover_text("Put a value from the data here");
                        }
                    }
                });
            }
            let w = ui.available_width() - space::M;
            let edit = if rows > 1 { egui::TextEdit::multiline(&mut text).desired_rows(rows) } else { egui::TextEdit::singleline(&mut text) };
            let r = ui.add_enabled(editable, edit.desired_width(w));
            if !editable {
                r.on_disabled_hover_text("This value is not plain text; edit it in JSON below.");
            } else if r.changed() {
                let v = if text.is_empty() && !required { None } else { Some(J::String(text.clone())) };
                self.typing(|t| {
                    doc::set_key(t, path, key, v);
                });
            }
        });
    }

    /// The expressions that can go in a field of the block at `path`: the
    /// sample data's values, the fields of the items of loops around it,
    /// and page numbers.
    fn insertable(&self, path: &str) -> Vec<String> {
        let Ok(data) = self.data() else { return Vec::new() };
        let tree = doc::data_tree(&data);
        let mut out = Vec::new();
        let mut loops = doc::loops_around(&self.tpl, path);
        if let Some(b) = doc::get(&self.tpl, path)
            && matches!(b.get("type").and_then(J::as_str), Some("table" | "list"))
            && let Some(each) = b.get("each").and_then(J::as_str)
        {
            loops.push((each.to_owned(), b.get("as").and_then(J::as_str).unwrap_or("item").to_owned()));
        }
        // A column of a table is inside the table's loop too.
        if let Some(i) = path.find(".columns[")
            && let Some(b) = doc::get(&self.tpl, &path[..i])
            && b.get("type").and_then(J::as_str) == Some("table")
            && let Some(each) = b.get("each").and_then(J::as_str)
        {
            loops.push((each.to_owned(), b.get("as").and_then(J::as_str).unwrap_or("item").to_owned()));
        }
        for (each, name) in loops.iter().rev() {
            if let Some(n) = find_node(&tree, each) {
                for c in &n.children {
                    if let Some(f) = c.path.strip_prefix("@.") {
                        out.push(format!("{name}.{f}"));
                    }
                }
            }
            out.push(name.clone());
            out.push("$number".into());
        }
        fn values(nodes: &[DataNode], out: &mut Vec<String>) {
            for n in nodes {
                match n.kind {
                    DataKind::Value => out.push(n.path.clone()),
                    DataKind::Object => values(&n.children, out),
                    _ => {}
                }
            }
        }
        values(&tree, &mut out);
        out.extend(["$page", "$pages", "$render.date"].map(String::from));
        out.dedup();
        out
    }

    /// A length, or margins when `edges`. What's typed is kept as typed
    /// while the field has focus, and written when it reads as a value.
    fn length(&mut self, ui: &mut Ui, path: &str, key: &str, label: &str, edges: bool) {
        let id = format!("{path}#{key}");
        let cur = doc::show_value(doc::get(&self.tpl, path).and_then(|o| o.get(key)));
        let mut text = self.bufs.get(&id).cloned().unwrap_or(cur);
        ui.vertical(|ui| {
            ui.label(RichText::new(label).small());
            let w = if edges { ui.available_width() - space::M } else { 96.0 };
            let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(w).hint_text(if edges { "0" } else { "auto" }));
            if r.changed() {
                self.bufs.insert(id.clone(), text.clone());
                let v = if edges { doc::parse_edges(&text) } else { doc::parse_length(&text) };
                if v.is_some() || text.trim().is_empty() {
                    self.typing(|t| {
                        doc::set_key(t, path, key, v);
                    });
                }
            }
            if r.lost_focus() {
                self.bufs.remove(&id);
            }
        });
    }

    fn choice(&mut self, ui: &mut Ui, path: &str, key: &str, label: &str, options: &[(&str, &str)]) {
        let cur = doc::get(&self.tpl, path).and_then(|o| o.get(key)).and_then(J::as_str).map(str::to_owned);
        let shown = match &cur {
            Some(v) => options.iter().find(|o| o.0 == v).map(|o| o.1.to_owned()).unwrap_or_else(|| v.clone()),
            None => "Default".to_owned(),
        };
        let mut pick: Option<Option<String>> = None;
        ui.vertical(|ui| {
            ui.label(RichText::new(label).small());
            egui::ComboBox::from_id_salt(("designer-choice", path, key)).selected_text(shown).show_ui(ui, |ui| {
                if ui.selectable_label(cur.is_none(), "Default").clicked() {
                    pick = Some(None);
                }
                for (v, name) in options {
                    if ui.selectable_label(cur.as_deref() == Some(*v), *name).clicked() {
                        pick = Some(Some(v.to_string()));
                    }
                }
            });
        });
        if let Some(p) = pick {
            self.act(|t| doc::set_key(t, path, key, p.map(J::String)));
        }
    }

    fn check(&mut self, ui: &mut Ui, path: &str, key: &str, label: &str) {
        let mut on = doc::get(&self.tpl, path).and_then(|o| o.get(key)).and_then(J::as_bool).unwrap_or(false);
        if ui.checkbox(&mut on, label).changed() {
            self.act(|t| doc::set_key(t, path, key, on.then_some(J::Bool(true))));
        }
    }

    fn grid_props(&mut self, ui: &mut Ui, path: &str, b: &J) {
        let mut n = b.get("columns").and_then(J::as_u64).unwrap_or(2) as u32;
        ui.horizontal(|ui| {
            ui.label("Cells to a line");
            if ui.add(egui::DragValue::new(&mut n).range(1..=12)).changed() {
                self.typing(|t| {
                    doc::set_key(t, path, "columns", Some(json!(n)));
                });
            }
        });
        ui.horizontal(|ui| {
            self.length(ui, path, "gap", "Gap across", false);
            self.length(ui, path, "row_gap", "Gap down", false);
        });
        ui.label(RichText::new("Blocks fill the cells left to right, then the next line. Add blocks inside it from the tree.").small().weak());
    }

    /// Width, height, where it sits across, and the room around it.
    fn size_props(&mut self, ui: &mut Ui, path: &str, b: &J) {
        let width = b.get("width");
        let full = width.and_then(J::as_str) == Some("100%");
        let custom = width.is_some() && !full;
        ui.label(RichText::new("Width").small());
        ui.horizontal(|ui| {
            let mut pick = None;
            if ui.selectable_label(width.is_none(), "Auto").on_hover_text("As wide as it needs, up to the room it has").clicked() {
                pick = Some(None);
            }
            if ui.selectable_label(full, "Full width").on_hover_text("The whole width of the page or the column it is in").clicked() {
                pick = Some(Some(json!("100%")));
            }
            if ui.selectable_label(custom, "Set").on_hover_text("Points, mm or a share like 50%").clicked() && !custom {
                pick = Some(Some(json!("50%")));
            }
            if let Some(v) = pick {
                self.act(|t| doc::set_key(t, path, "width", v));
            }
        });
        if custom {
            ui.horizontal(|ui| {
                self.length(ui, path, "width", "Width (120, 40mm or 50%)", false);
                for pct in ["25%", "33%", "50%", "75%"] {
                    if ui.small_button(pct).clicked() {
                        self.act(|t| doc::set_key(t, path, "width", Some(json!(pct))));
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            self.length(ui, path, "height", "Height", false);
            self.length(ui, path, "min_height", "At least", false);
        });
        ui.label(RichText::new("Place across").small());
        ui.horizontal(|ui| {
            let cur = b.get("align").and_then(J::as_str).unwrap_or("left");
            for (v, ic, tip) in [("left", icon::TEXT_ALIGN_LEFT, "Left"), ("center", icon::TEXT_ALIGN_CENTER, "Centre"), ("right", icon::TEXT_ALIGN_RIGHT, "Right")] {
                if ui.selectable_label(cur == v, RichText::new(ic).size(15.0)).on_hover_text(tip).clicked() {
                    self.act(|t| doc::set_key(t, path, "align", (v != "left").then(|| json!(v))));
                }
            }
        });
        ui.label(RichText::new("Place across matters when the block is narrower than the room it has.").small().weak());
        self.length(ui, path, "margin", "Space outside (margin)", true);
        self.length(ui, path, "padding", "Space inside (padding)", true);
        ui.label(RichText::new("One number for all sides, or top right bottom left.").small().weak());
    }

    /// The block's own font settings, on top of a named style.
    fn text_style_props(&mut self, ui: &mut Ui, path: &str) {
        self.style_choice(ui, path);
        let (name, own) = doc::style_parts(doc::get(&self.tpl, path).and_then(|o| o.get("style")));
        let mut own2 = own.clone();
        let mut typed = false;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new("Font").small());
                let cur = own.get("font").and_then(J::as_str).unwrap_or("").to_owned();
                egui::ComboBox::from_id_salt(("designer-font", path)).width(90.0).selected_text(if cur.is_empty() { "Default".to_owned() } else { cur.clone() }).show_ui(ui, |ui| {
                    for (v, label) in [("", "Default"), ("Sans", "Sans"), ("Serif", "Serif"), ("Mono", "Mono")] {
                        if ui.selectable_label(cur == v, label).clicked() {
                            if v.is_empty() {
                                own2.remove("font");
                            } else {
                                own2.insert("font".into(), json!(v));
                            }
                        }
                    }
                });
            });
            ui.vertical(|ui| {
                ui.label(RichText::new("Size").small());
                let id = format!("{path}#style.size");
                let cur = own.get("size").map(|v| doc::show_value(Some(v))).unwrap_or_default();
                let mut text = self.bufs.get(&id).cloned().unwrap_or(cur);
                let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(64.0).hint_text("default"));
                if r.changed() {
                    self.bufs.insert(id.clone(), text.clone());
                    match text.trim().parse::<f64>() {
                        Ok(n) if n > 0.0 && n <= 400.0 => {
                            own2.insert("size".into(), json!(n));
                            typed = true;
                        }
                        _ if text.trim().is_empty() => {
                            own2.remove("size");
                            typed = true;
                        }
                        _ => {}
                    }
                }
                if r.lost_focus() {
                    self.bufs.remove(&id);
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            let bold = matches!(own.get("weight"), Some(J::String(w)) if w == "bold") || own.get("weight").and_then(J::as_u64).is_some_and(|w| w >= 600);
            if ui.selectable_label(bold, RichText::new(icon::TEXT_B).size(15.0)).on_hover_text("Bold").clicked() {
                if bold {
                    own2.remove("weight");
                } else {
                    own2.insert("weight".into(), json!("bold"));
                }
            }
            for (key, ic, tip) in [("italic", icon::TEXT_ITALIC, "Italic"), ("underline", icon::TEXT_UNDERLINE, "Underline")] {
                let on = own.get(key).and_then(J::as_bool).unwrap_or(false);
                if ui.selectable_label(on, RichText::new(ic).size(15.0)).on_hover_text(tip).clicked() {
                    if on {
                        own2.remove(key);
                    } else {
                        own2.insert(key.into(), json!(true));
                    }
                }
            }
            ui.separator();
            let cur = own.get("align").and_then(J::as_str).unwrap_or("");
            for (v, ic, tip) in [("left", icon::TEXT_ALIGN_LEFT, "Text left"), ("center", icon::TEXT_ALIGN_CENTER, "Text centred"), ("right", icon::TEXT_ALIGN_RIGHT, "Text right"), ("justify", icon::TEXT_ALIGN_JUSTIFY, "Text justified")] {
                if ui.selectable_label(cur == v, RichText::new(ic).size(15.0)).on_hover_text(tip).clicked() {
                    if cur == v {
                        own2.remove("align");
                    } else {
                        own2.insert("align".into(), json!(v));
                    }
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Colour");
            if let Some(c) = color_button(ui, own.get("color").and_then(J::as_str)) {
                match c {
                    Some(hex) => own2.insert("color".into(), json!(hex)),
                    None => own2.remove("color"),
                };
                typed = true;
            }
        });
        if own2 != own {
            let v = doc::style_value(name, own2);
            if typed {
                self.typing(|t| {
                    doc::set_key(t, path, "style", v);
                });
            } else {
                self.act(|t| doc::set_key(t, path, "style", v));
            }
        }
    }

    /// Background and border.
    fn box_props(&mut self, ui: &mut Ui, path: &str, b: &J) {
        ui.horizontal(|ui| {
            ui.label("Background");
            if let Some(c) = color_button(ui, b.get("background").and_then(J::as_str)) {
                self.typing(|t| {
                    doc::set_key(t, path, "background", c.map(J::String));
                });
            }
        });
        let border = b.get("border").and_then(J::as_object).cloned();
        let mut on = border.is_some();
        if ui.checkbox(&mut on, "Border").changed() {
            self.act(|t| doc::set_key(t, path, "border", on.then(|| json!({ "width": 0.6, "color": "#d0d7de" }))));
            return;
        }
        let Some(mut br) = border else { return };
        let before = br.clone();
        ui.horizontal(|ui| {
            let mut w = br.get("width").and_then(J::as_f64).unwrap_or(1.0);
            ui.label("Width");
            if ui.add(egui::DragValue::new(&mut w).range(0.0..=20.0).speed(0.1).max_decimals(2)).changed() {
                br.insert("width".into(), json!(w));
            }
            let mut r = br.get("radius").and_then(J::as_f64).unwrap_or(0.0);
            ui.label("Corners");
            if ui.add(egui::DragValue::new(&mut r).range(0.0..=60.0).speed(0.2).max_decimals(1)).changed() {
                if r > 0.0 {
                    br.insert("radius".into(), json!(r));
                } else {
                    br.remove("radius");
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Colour");
            if let Some(c) = color_button(ui, br.get("color").and_then(J::as_str)) {
                match c {
                    Some(hex) => br.insert("color".into(), json!(hex)),
                    None => br.remove("color"),
                };
            }
            let cur = br.get("style").and_then(J::as_str).unwrap_or("solid").to_owned();
            egui::ComboBox::from_id_salt(("designer-border-style", path)).width(80.0).selected_text(&cur).show_ui(ui, |ui| {
                for v in ["solid", "dashed", "dotted"] {
                    if ui.selectable_label(cur == v, v).clicked() {
                        if v == "solid" {
                            br.remove("style");
                        } else {
                            br.insert("style".into(), json!(v));
                        }
                    }
                }
            });
        });
        ui.horizontal(|ui| {
            ui.label("Sides");
            let sides = br.get("sides").and_then(J::as_str).unwrap_or("all").to_owned();
            let has = |c: char| sides == "all" || sides.contains(c);
            let mut set = String::new();
            let mut changed = false;
            for (c, name) in [('t', "Top"), ('r', "Right"), ('b', "Bottom"), ('l', "Left")] {
                let mut on = has(c);
                if ui.checkbox(&mut on, name).changed() {
                    changed = true;
                }
                if on {
                    set.push(c);
                }
            }
            if changed {
                match set.as_str() {
                    "trbl" => br.remove("sides"),
                    "" => br.insert("sides".into(), json!("none")),
                    s => br.insert("sides".into(), json!(s)),
                };
            }
        });
        if br != before {
            self.typing(|t| {
                doc::set_key(t, path, "border", Some(J::Object(br)));
            });
        }
    }

    fn style_choice(&mut self, ui: &mut Ui, path: &str) {
        let names: Vec<String> = self.tpl.get("styles").and_then(J::as_object).map(|m| m.keys().filter(|k| *k != "base").cloned().collect()).unwrap_or_default();
        let (cur, own) = doc::style_parts(doc::get(&self.tpl, path).and_then(|o| o.get("style")));
        let mut pick: Option<Option<String>> = None;
        ui.horizontal(|ui| {
            ui.label("Named style");
            egui::ComboBox::from_id_salt(("designer-style", path)).selected_text(cur.clone().unwrap_or_else(|| "None".to_owned())).show_ui(ui, |ui| {
                if ui.selectable_label(cur.is_none(), "None").clicked() {
                    pick = Some(None);
                }
                for n in &names {
                    if ui.selectable_label(cur.as_deref() == Some(n.as_str()), n).clicked() {
                        pick = Some(Some(n.clone()));
                    }
                }
            });
        });
        if let Some(p) = pick {
            self.act(|t| doc::set_key(t, path, "style", doc::style_value(p, own)));
        }
    }

    // ---- Centre: the pages ---------------------------------------------------

    pub(super) fn canvas(&mut self, ui: &mut Ui) {
        if self.pages.is_empty() {
            ui.centered_and_justified(|ui| {
                let msg = if self.rendering { "Making the preview…" } else { "No pages yet. The problems below say what stopped the preview." };
                ui.label(RichText::new(msg).weak());
            });
            return;
        }
        let widest = self.pages.iter().map(|p| p.width).fold(1.0, f32::max);
        if self.fit_width {
            self.zoom = ((ui.available_width() - 48.0) / widest).clamp(0.25, 4.0);
        }
        let zoom_delta = ui.input(|i| if i.modifiers.command { i.zoom_delta() } else { 1.0 });
        if zoom_delta != 1.0 && ui.rect_contains_pointer(ui.max_rect()) {
            self.fit_width = false;
            self.zoom = (self.zoom * zoom_delta).clamp(0.25, 4.0);
        }
        let z = self.zoom;
        let mut hover = None;
        let mut click: Option<Option<String>> = None;
        let mut drop: Option<(doc::DataNode, Option<String>)> = None;
        let mut scrolled = false;
        let ac = accent(ui);
        let mut pages = egui::ScrollArea::both().id_salt("designer-pages").auto_shrink(false);
        // egui keeps scroll positions between runs; a template opens at its top.
        if self.at_top.replace(false) {
            pages = pages.scroll_offset(Vec2::ZERO);
        }
        pages.show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(space::L);
                for (i, page) in self.pages.iter().enumerate() {
                    ui.label(RichText::new(format!("Page {} of {}", i + 1, self.page_count)).small().weak());
                    let size = Vec2::new(page.width * z, page.height * z);
                    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                    let painter = ui.painter_at(rect);
                    painter.rect_filled(rect, 0.0, Color32::WHITE);
                    match &page.texture {
                        Some(t) => {
                            painter.image(t.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                        }
                        None => {
                            painter.text(rect.center(), egui::Align2::CENTER_CENTER, "The preview needs PDFium", egui::FontId::proportional(14.0), Color32::GRAY);
                        }
                    }
                    let to_screen = |r: &doc::Rect| egui::Rect::from_min_size(rect.min + Vec2::new(r.x * z, r.y * z), Vec2::new(r.w * z, r.h * z));
                    let pointer = resp.hover_pos().map(|p| ((p.x - rect.min.x) / z, (p.y - rect.min.y) / z));
                    let under = pointer.and_then(|(x, y)| doc::hit(&page.boxes, x, y)).map(str::to_owned);
                    if self.outlines {
                        for rs in page.boxes.values() {
                            for r in rs {
                                painter.rect_stroke(to_screen(r), 0.0, Stroke::new(0.5, ac.gamma_multiply(0.25)), egui::StrokeKind::Inside);
                            }
                        }
                    }
                    let tree_hover = self.tree_hover.borrow().clone();
                    let lit = under.as_ref().or(tree_hover.as_ref());
                    if let Some(h) = lit
                        && let Some(rs) = page.boxes.get(h)
                    {
                        for r in rs {
                            painter.rect_stroke(to_screen(r), 1.0, Stroke::new(1.0, ac.gamma_multiply(0.8)), egui::StrokeKind::Outside);
                        }
                    }
                    if let Some(s) = &self.selected {
                        for (p, rs) in &page.boxes {
                            if p == s {
                                for r in rs {
                                    let sr = to_screen(r);
                                    painter.rect_filled(sr, 1.0, ac.gamma_multiply(0.10));
                                    painter.rect_stroke(sr, 1.0, Stroke::new(1.8, ac), egui::StrokeKind::Outside);
                                    if self.scroll_to.as_deref() == Some(s.as_str()) && !scrolled {
                                        ui.scroll_to_rect(sr, Some(egui::Align::Center));
                                        scrolled = true;
                                    }
                                }
                            }
                        }
                    }
                    if let Some(u) = &under {
                        hover = Some(u.clone());
                        if !egui::DragAndDrop::has_any_payload(ui.ctx())
                            && let Some(b) = doc::get(&self.tpl, u)
                        {
                            resp.clone().on_hover_text(doc::block_title(b));
                        }
                    }
                    if resp.clicked() {
                        click = Some(under.clone());
                    }
                    if let Some(p) = resp.dnd_release_payload::<Payload>()
                        && let Payload::Data(n) = &*p
                    {
                        drop = Some((n.clone(), under.clone()));
                    }
                    ui.add_space(space::L);
                }
                if self.page_count > self.pages.len() {
                    ui.label(RichText::new(format!("Only the first {} pages are shown; the PDF has {}.", self.pages.len(), self.page_count)).weak());
                    ui.add_space(space::L);
                }
            });
        });
        if scrolled {
            self.scroll_to = None;
        }
        self.hover = hover;
        if let Some(c) = click {
            self.tree_scroll.set(c.is_some());
            self.select(c);
        }
        if let Some((n, at)) = drop {
            self.drop_data(&n, at.as_deref());
        }
    }

    // ---- Bottom: problems ------------------------------------------------------

    pub(super) fn problems_panel(&mut self, ui: &mut Ui) {
        let mut pick = None;
        ui.horizontal(|ui| {
            let errors = self.problems.iter().filter(|d| d.code.starts_with('E')).count();
            let warnings = self.problems.len() - errors;
            let head = match (errors, warnings) {
                (0, 0) => "No problems".to_owned(),
                (e, w) => format!("{e} error{}, {w} warning{}", if e == 1 { "" } else { "s" }, if w == 1 { "" } else { "s" }),
            };
            ui.label(RichText::new(head).strong());
            if let Some(n) = self.notice.clone() {
                ui.separator();
                ui.label(n);
                if ui.small_button("OK").clicked() {
                    self.notice = None;
                }
            }
        });
        if self.problems.is_empty() {
            return;
        }
        egui::ScrollArea::vertical().id_salt("designer-problems").auto_shrink(false).show(ui, |ui| {
            for d in &self.problems {
                let err = d.code.starts_with('E');
                let (glyph, color) = if err { (icon::X_CIRCLE, ui.visuals().error_fg_color) } else { (icon::WARNING, ui.visuals().warn_fg_color) };
                let r = ui.horizontal(|ui| {
                    ui.label(RichText::new(glyph).color(color));
                    let r = ui.add(egui::Label::new(&d.message).sense(Sense::click()));
                    if !d.path.is_empty() {
                        ui.label(RichText::new(&d.path).small().weak());
                    }
                    r
                });
                if r.inner.clicked() {
                    pick = doc::block_at(&self.tpl, &d.path);
                }
            }
        });
        if let Some(p) = pick {
            self.scroll_to = Some(p.clone());
            self.select(Some(p));
        }
    }
}

/// A node of the data tree: drag it, or press + to add it after the
/// selected block.
fn data_node(ui: &mut Ui, n: &DataNode, add: &mut Option<DataNode>) {
    let row = |ui: &mut Ui, add: &mut Option<DataNode>| {
        // The add button comes first so a long value can't push it out of view.
        ui.horizontal(|ui| {
            if ui.small_button(icon::PLUS).on_hover_text("Add after the selected block").clicked() {
                *add = Some(n.clone());
            }
            ui.dnd_drag_source(egui::Id::unique(("data-node", &n.path)), Payload::Data(n.clone()), |ui| {
                ui.label(RichText::new(data_icon(n.kind)).size(14.0));
                ui.label(&n.name);
                ui.add(egui::Label::new(RichText::new(&n.peek).small().weak()).truncate());
            })
            .response
            .on_hover_text(format!("{}\nDrag onto the page or the block list", n.path));
        });
    };
    if n.children.is_empty() {
        row(ui, add);
    } else {
        let id = ui.make_persistent_id(("data-open", &n.path));
        egui::collapsing_header::CollapsingState::load_with_default_open(ui.ctx(), id, true)
            .show_header(ui, |ui| row(ui, add))
            .body(|ui| {
                for c in &n.children {
                    data_node(ui, c, add);
                }
            });
    }
}

/// The paths of lists in the data, for "for each".
fn list_paths(n: &DataNode) -> Vec<String> {
    let mut out = Vec::new();
    if matches!(n.kind, DataKind::Rows | DataKind::Values) && !n.path.starts_with('@') {
        out.push(n.path.clone());
    }
    if n.kind == DataKind::Object {
        for c in &n.children {
            out.extend(list_paths(c));
        }
    }
    out
}

fn find_node<'a>(nodes: &'a [DataNode], path: &str) -> Option<&'a DataNode> {
    for n in nodes {
        if n.path == path {
            return Some(n);
        }
        if n.kind == DataKind::Object
            && let Some(f) = find_node(&n.children, path)
        {
            return Some(f);
        }
    }
    None
}
