//! The frame around the document: the toolbar, the pages sidebar on the
//! left (full, or a strip of page numbers), and the save and edit controls
//! on the right (the edit pane's header, or a strip of icons).

use super::{page_menu, pane, Action, DesignerStart, PdfEditorApp, SideTab};
use crate::theme::{self, icon, space};
use crate::viewer::{Tool, Viewer};
use egui::{Key, RichText};
use pe_core::{FitMode, LayoutMode, Zoom};

/// Width of the page-number strip and of the edit icons strip.
pub(super) const STRIP_W: f32 = 58.0;
/// Height of one page number in the strip.
const STRIP_ROW: f32 = 28.0;

/// The scroll offset that puts row `index` of `count` rows of `row_h` in
/// the middle of a view `view_h` high.
fn centred_offset(index: usize, row_h: f32, view_h: f32) -> f32 {
    (index as f32 * row_h - (view_h - row_h) / 2.0).max(0.0)
}

impl PdfEditorApp {
    /// The Templates menu: design a PDF template that turns JSON data into
    /// documents (see the designer module).
    fn templates_menu(&mut self, ui: &mut egui::Ui) {
        let mut start = None;
        ui.menu_button((RichText::new(icon::LAYOUT).size(theme::ICON_SIZE), "Templates"), |ui| {
            if ui.button((icon::FILE_PLUS, " New template")).on_hover_text("Design a PDF made from JSON data, like an invoice").clicked() {
                start = Some(DesignerStart::Blank);
                ui.close();
            }
            ui.menu_button((icon::BOOKS, " Start from an example"), |ui| {
                for (folder, name) in crate::designer::sample_names() {
                    if ui.button(name).clicked() {
                        start = Some(DesignerStart::Sample(folder));
                        ui.close();
                    }
                }
            });
            let open_pdf = self.viewer.as_ref().and_then(|v| v.info.path.clone());
            let dirty = self.is_dirty();
            let tip = match (&open_pdf, dirty) {
                (None, _) => "Open a PDF first: its pages become the background and its form fields become data fields",
                (Some(_), true) => "Uses the PDF as last saved: its pages become the background and its form fields become data fields",
                (Some(_), false) => "Its pages become the background and its form fields become data fields",
            };
            if ui.add_enabled(open_pdf.is_some(), egui::Button::new((icon::FILE_PDF, " Make a template from this PDF"))).on_hover_text(tip).on_disabled_hover_text(tip).clicked()
                && let Some(p) = open_pdf
            {
                start = Some(DesignerStart::FromPdf(p));
                ui.close();
            }
            ui.separator();
            if ui.button((icon::FOLDER_OPEN, " Open template…")).on_hover_text("A .pft file or a template.json").clicked() {
                start = Some(DesignerStart::Open);
                ui.close();
            }
            if ui.button((icon::FOLDER_OPEN, " Open template folder…")).clicked() {
                start = Some(DesignerStart::OpenFolder);
                ui.close();
            }
        })
        .response
        .on_hover_text("Design PDF templates filled from JSON data");
        if let Some(s) = start {
            let ctx = ui.ctx().clone();
            self.start_designer(&ctx, s);
        }
    }

    pub(super) fn toolbar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::XS;
            if theme::labelled(ui, true, icon::FOLDER_OPEN, "Open", "Open a PDF (Ctrl+O)").clicked() {
                self.open_dialog();
            }
            let mut pick = None;
            ui.add_enabled_ui(!self.recent.files.is_empty(), |ui| {
                ui.menu_button(RichText::new(icon::CLOCK_COUNTER_CLOCKWISE).size(theme::ICON_SIZE), |ui| {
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
                })
                .response
                .on_hover_text("Recent files");
            });
            if let Some(p) = pick {
                self.open(p, None);
            }
            self.templates_menu(ui);
            gap(ui);

            let mut print_clicked = false;
            if let Some(v) = self.viewer.as_mut() {
                if theme::icon_button_enabled(ui, v.can_go_back(), icon::ARROW_U_UP_LEFT, "Back to where you were before following a link (Alt+Left)").clicked() {
                    v.go_back();
                }
                if theme::icon_button(ui, icon::CARET_UP, "Previous page (PgUp)").clicked() {
                    v.prev_page();
                }
                if theme::icon_button(ui, icon::CARET_DOWN, "Next page (PgDn)").clicked() {
                    v.next_page();
                }
                page_box(ui, v, &mut self.page_input, page_box_width(v.page_count()).max(40.0));
                ui.label(RichText::new(format!("of {}", v.page_count())).weak());
                gap(ui);

                if theme::icon_button(ui, icon::MAGNIFYING_GLASS_MINUS, "Zoom out (Ctrl+-)").clicked() {
                    v.zoom_out(None);
                }
                let mut pct = format!("{}%", v.zoom.percent());
                let r = ui.add(egui::TextEdit::singleline(&mut pct).desired_width(58.0).align(egui::Align2::CENTER_CENTER));
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
                    && let Ok(p) = pct.trim().trim_end_matches('%').trim().parse::<f32>()
                {
                    let mut z = v.zoom;
                    z.set(p / 100.0);
                    v.set_zoom(z, None);
                }
                if theme::icon_button(ui, icon::MAGNIFYING_GLASS_PLUS, "Zoom in (Ctrl++)").clicked() {
                    v.zoom_in(None);
                }
                let fit = v.zoom.fit;
                if theme::icon_toggle(ui, fit == FitMode::Width, icon::ARROWS_OUT_LINE_HORIZONTAL, "Fit width (Ctrl+2)").clicked() {
                    v.set_fit(FitMode::Width);
                }
                if theme::icon_toggle(ui, fit == FitMode::Page, icon::CORNERS_OUT, "Fit page (Ctrl+0)").clicked() {
                    v.set_fit(FitMode::Page);
                }
                let actual = fit == FitMode::None && v.zoom.percent() == 100;
                if ui
                    .add(egui::Button::selectable(actual, "1:1").frame_when_inactive(actual).min_size(egui::Vec2::splat(theme::BUTTON_H)))
                    .on_hover_text("Actual size, 100% (Ctrl+1)")
                    .clicked()
                {
                    v.set_zoom(Zoom { factor: 1.0, fit: FitMode::None }, None);
                }
                gap(ui);
                let facing = v.mode == LayoutMode::Facing;
                if theme::icon_toggle(ui, facing, icon::BOOK_OPEN, "Two pages side by side, like a book").clicked() {
                    v.set_mode(if facing { LayoutMode::Continuous } else { LayoutMode::Facing });
                }
                if theme::icon_button(ui, icon::ARROW_COUNTER_CLOCKWISE, "Turn the view left (Ctrl+Shift+R). The file is not changed.").clicked() {
                    v.rotate(false);
                }
                if theme::icon_button(ui, icon::ARROW_CLOCKWISE, "Turn the view right (Ctrl+R). The file is not changed.").clicked() {
                    v.rotate(true);
                }
                gap(ui);
                print_clicked = theme::icon_button(ui, icon::PRINTER, "Print (Ctrl+P)").clicked();
            }
            if print_clicked {
                self.open_print_dialog();
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                theme::theme_button(ui);
                if theme::icon_button(ui, icon::INFO, "About Pagefern, and the Terms of Use").clicked() {
                    self.about = true;
                }
                if self.viewer.is_none() {
                    return;
                }
                gap(ui);
                let on = self.search.match_case;
                if ui
                    .add(egui::Button::selectable(on, "Aa").frame_when_inactive(on).min_size(egui::Vec2::splat(theme::BUTTON_H)))
                    .on_hover_text("Match case")
                    .clicked()
                {
                    self.search.match_case = !on;
                }
                let mut step: Option<bool> = None;
                if theme::icon_button(ui, icon::CARET_DOWN, "Next match (Enter)").clicked() {
                    step = Some(true);
                }
                if theme::icon_button(ui, icon::CARET_UP, "Previous match").clicked() {
                    step = Some(false);
                }
                if let Some(v) = &self.viewer
                    && !self.search.searched_for.is_empty()
                {
                    let n = v.search_hits.len();
                    let cur = v.search_current.map(|i| i + 1).unwrap_or(0);
                    ui.label(RichText::new(if n == 0 { "no matches".to_string() } else { format!("{cur} of {n}") }).weak());
                }
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.search.query)
                        .hint_text(format!("{}  Find (Ctrl+F)", icon::MAGNIFYING_GLASS))
                        .desired_width(200.0)
                        .margin(egui::Margin::symmetric(8, 5)),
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
    }

    /// The pages sidebar, with its tabs and the button that folds it into
    /// the page-number strip.
    pub(super) fn sidebar(&mut self, ui: &mut egui::Ui) {
        let (Ok(svc), Some(v)) = (&self.svc, self.viewer.as_mut()) else {
            return;
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::XS;
            let mut tab = self.side_tab;
            let mut choices = vec![(SideTab::Thumbnails, icon::FILES, "Pages".to_string())];
            if !v.info.outline.is_empty() {
                choices.push((SideTab::Outline, icon::LIST_BULLETS, "Bookmarks".to_string()));
            }
            if self.sigs.shown() {
                choices.push((SideTab::Signatures, icon::SEAL_CHECK, "Signed".to_string()));
            }
            if theme::tabs_and_button(ui, &mut tab, &choices, icon::SIDEBAR_SIMPLE, "Fold the sidebar to page numbers") {
                self.sidebar = false;
            }
            self.side_tab = tab;
        });
        ui.add_space(space::S);
        let follow = self.side_follow != Some(v.current_page);
        self.side_follow = Some(v.current_page);
        match self.side_tab {
            SideTab::Thumbnails => {
                let ppp = ui.ctx().pixels_per_point();
                // Leave room for the scroll bar, which floats over the content.
                let width = (ui.available_width() - space::XL).max(40.0);
                v.set_thumb_px((width * ppp).round() as u32);
                // A4 and Letter pages fill the width; taller pages are kept
                // to this height and narrower.
                let max_h = width * 1.42;
                let label_h = ui.text_style_height(&egui::TextStyle::Small) + space::S;
                let row_h = max_h + label_h + space::M;
                let n = v.page_count();
                let current = v.current_page;
                let mut clicked = None;
                let mut page_op = None;
                let mut shown = Vec::new();
                let mut area = egui::ScrollArea::vertical().id_salt("thumbs").auto_shrink(false);
                if follow {
                    let row_full = row_h + ui.spacing().item_spacing.y;
                    area = area.vertical_scroll_offset(centred_offset(current, row_full, ui.available_height()));
                }
                let accent = ui.visuals().hyperlink_color;
                let line = ui.visuals().widgets.noninteractive.bg_stroke.color;
                area.show_rows(ui, row_h, n, |ui, range| {
                    for p in range {
                        shown.push(p);
                        // As wide as the list and no wider, so the panel
                        // doesn't grow to fit its own content.
                        let (row, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), row_h), egui::Sense::hover());
                        let aspect = v.page_aspect(p);
                        let h = (width * aspect).min(max_h);
                        let w = h / aspect;
                        let rect = egui::Rect::from_center_size(egui::pos2(row.left() + width / 2.0 + space::XS, row.top() + space::XS + max_h / 2.0), egui::vec2(w, h));
                        let resp = ui.interact(rect, ui.scope_id().with(("thumb", p)), egui::Sense::click());
                        let painter = ui.painter();
                        painter.rect_filled(rect.translate(egui::vec2(0.0, 1.0)).expand(1.0), 3.0, egui::Color32::from_black_alpha(24));
                        painter.rect_filled(rect, 0.0, egui::Color32::WHITE);
                        if let Some(t) = v.thumbnail(p) {
                            painter.image(t.id(), rect, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                        }
                        if p == current {
                            painter.rect_stroke(rect.expand(3.0), 5.0, egui::Stroke::new(2.0, accent), egui::StrokeKind::Outside);
                        } else if resp.hovered() {
                            painter.rect_stroke(rect.expand(3.0), 5.0, egui::Stroke::new(1.5, line), egui::StrokeKind::Outside);
                        }
                        let label_pos = egui::pos2(rect.center().x, rect.bottom() + space::S + 2.0);
                        let (text_color, font) = if p == current {
                            (accent, egui::FontId::proportional(11.5))
                        } else {
                            (ui.visuals().weak_text_color(), egui::FontId::proportional(11.0))
                        };
                        painter.text(label_pos, egui::Align2::CENTER_TOP, format!("{}", p + 1), font, text_color);
                        if resp.clicked() {
                            clicked = Some(p);
                        }
                        let size = v.page_size(p);
                        resp.context_menu(|ui| {
                            if let Some(op) = page_menu(ui, p, n, size) {
                                page_op = Some(op);
                            }
                        });
                    }
                });
                v.want_thumbs(shown, svc);
                if let Some(p) = clicked {
                    v.go_to_page(p);
                    // The click already shows the page; don't jump the list.
                    self.side_follow = Some(p);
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
                            ui.add_space(item.depth as f32 * space::L);
                            let label = if item.title.is_empty() { "(untitled)" } else { item.title.as_str() };
                            let r = ui.add(egui::Button::new(label).frame_when_inactive(false).truncate());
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
            SideTab::Signatures => {
                if let Some(p) = super::certsign::signature_list(ui, &self.sigs, &mut self.cert.open) {
                    v.go_to_page(p);
                }
            }
        }
    }

    /// The folded sidebar: a button to open it, a box to jump to a page,
    /// and every page number to click.
    pub(super) fn page_strip(&mut self, ui: &mut egui::Ui) {
        let Some(v) = self.viewer.as_mut() else { return };
        ui.vertical_centered(|ui| {
            if theme::icon_button(ui, icon::SIDEBAR_SIMPLE, "Show the pages sidebar").clicked() {
                self.sidebar = true;
            }
            ui.add_space(space::XS);
            page_box(ui, v, &mut self.strip_input, STRIP_W - 16.0).on_hover_text("Type a page number and press Enter");
            ui.add_space(space::XS);
            ui.separator();
        });
        let follow = self.side_follow != Some(v.current_page);
        self.side_follow = Some(v.current_page);
        let n = v.page_count();
        let current = v.current_page;
        let mut area = egui::ScrollArea::vertical().id_salt("page-strip").auto_shrink(false).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded);
        if follow {
            let row_full = STRIP_ROW + 2.0;
            area = area.vertical_scroll_offset(centred_offset(current, row_full, ui.available_height()));
        }
        let mut go = None;
        ui.spacing_mut().item_spacing.y = 2.0;
        area.show_rows(ui, STRIP_ROW, n, |ui, range| {
            for p in range {
                let on = p == current;
                let text = RichText::new(format!("{}", p + 1)).size(12.0);
                if ui
                    .add(
                        egui::Button::selectable(on, (egui::Atom::grow(), text, egui::Atom::grow()))
                            .frame_when_inactive(on)
                            .min_size(egui::vec2(ui.available_width() - 6.0, STRIP_ROW)),
                    )
                    .on_hover_text(format!("Page {}", p + 1))
                    .clicked()
                {
                    go = Some(p);
                }
            }
        });
        if let Some(p) = go {
            v.go_to_page(p);
            self.side_follow = Some(p);
        }
    }

    /// Undo, redo, save and save as, and the button that folds the pane.
    pub(super) fn pane_header(&mut self, ui: &mut egui::Ui, action: &mut Option<Action>) {
        let Some(v) = self.viewer.as_ref() else { return };
        let (can_undo, can_redo, dirty) = (v.edit.can_undo, v.edit.can_redo, v.edit.dirty);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::XS;
            if theme::icon_button_enabled(ui, can_undo, icon::ARROW_COUNTER_CLOCKWISE, "Undo (Ctrl+Z)").clicked() {
                *action = Some(Box::new(|a| a.undo()));
            }
            if theme::icon_button_enabled(ui, can_redo, icon::ARROW_CLOCKWISE, "Redo (Ctrl+Y)").clicked() {
                *action = Some(Box::new(|a| a.redo()));
            }
            ui.add_space(space::XS);
            // In a narrow pane, Save and Save as show icons only (names on
            // hover), so the row never pushes the pane wider.
            let fold_w = theme::BUTTON_H + 2.0 * space::XS;
            let need = theme::labelled_width(ui, "Save") + theme::labelled_width(ui, "Save as") + fold_w + 3.0 * space::XS;
            let full = ui.available_width() >= need;
            let (save, save_as) = if full { ("Save", "Save as") } else { ("", "") };
            let save_tip = if dirty { "Save the changes into this file (Ctrl+S)" } else { "No unsaved changes" };
            if theme::primary(ui, dirty, icon::FLOPPY_DISK, save, save_tip).clicked() {
                *action = Some(Box::new(|a| {
                    a.save_doc(false);
                }));
            }
            if theme::labelled(ui, true, icon::FILE_ARROW_DOWN, save_as, "Save as: a fresh, compact copy (Ctrl+Shift+S)").clicked() {
                *action = Some(Box::new(|a| {
                    a.save_doc(true);
                }));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if theme::icon_button(ui, icon::SIDEBAR_SIMPLE, "Fold the edit pane to icons").clicked() {
                    *action = Some(Box::new(|a| a.edit_pane = false));
                }
            });
        });
    }

    /// The folded edit pane: open it, undo, redo, save, save as, and the
    /// tools (each opens the pane on its options).
    pub(super) fn edit_strip(&mut self, ui: &mut egui::Ui) {
        let Some(v) = self.viewer.as_mut() else { return };
        let (can_undo, can_redo, dirty) = (v.edit.can_undo, v.edit.can_redo, v.edit.dirty);
        let mut action: Option<Action> = None;
        egui::ScrollArea::vertical().id_salt("edit-strip").auto_shrink(false).show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = space::XS;
                if theme::icon_button(ui, icon::SIDEBAR_SIMPLE, "Show the edit pane").clicked() {
                    self.edit_pane = true;
                }
                ui.separator();
                if theme::icon_button_enabled(ui, can_undo, icon::ARROW_COUNTER_CLOCKWISE, "Undo (Ctrl+Z)").clicked() {
                    action = Some(Box::new(|a| a.undo()));
                }
                if theme::icon_button_enabled(ui, can_redo, icon::ARROW_CLOCKWISE, "Redo (Ctrl+Y)").clicked() {
                    action = Some(Box::new(|a| a.redo()));
                }
                let save_tip = if dirty { "Save the changes into this file (Ctrl+S)" } else { "No unsaved changes" };
                if theme::icon_button_enabled(ui, dirty, icon::FLOPPY_DISK, save_tip).clicked() {
                    action = Some(Box::new(|a| {
                        a.save_doc(false);
                    }));
                }
                if theme::icon_button(ui, icon::FILE_ARROW_DOWN, "Save as: a fresh, compact copy (Ctrl+Shift+S)").clicked() {
                    action = Some(Box::new(|a| {
                        a.save_doc(true);
                    }));
                }
                ui.separator();
                for (t, glyph, _, tip) in pane::tool_list() {
                    if theme::icon_toggle(ui, v.tool == t, glyph, tip).clicked() {
                        v.set_tool(t);
                        if t != Tool::Select {
                            self.edit_pane = true;
                        }
                    }
                }
            });
        });
        if let Some(f) = action {
            f(self);
        }
    }
}

/// A box showing the current page; typing a number and Enter goes there.
fn page_box(ui: &mut egui::Ui, v: &mut Viewer, input: &mut String, width: f32) -> egui::Response {
    let resp = ui.add(egui::TextEdit::singleline(input).desired_width(width).align(egui::Align2::CENTER_CENTER));
    // Read what was typed before the box goes back to showing the page.
    if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
        && let Ok(n) = input.trim().parse::<usize>()
    {
        v.go_to_page(n.max(1) - 1);
    }
    if !resp.has_focus() {
        *input = (v.current_page + 1).to_string();
    }
    resp
}

/// Wide enough for the document's largest page number.
fn page_box_width(pages: usize) -> f32 {
    24.0 + 8.0 * pages.max(1).to_string().len() as f32
}

/// Space between groups of toolbar buttons, with a soft divider.
fn gap(ui: &mut egui::Ui) {
    ui.add_space(space::XS);
    ui.add(egui::Separator::default().vertical().spacing(space::S));
    ui.add_space(space::XS);
}

/// The website and the source code, for the About window.
const SITE_URL: &str = "https://pagefern.github.io/pagefern/";
const SOURCE_URL: &str = "https://github.com/pagefern/pagefern";
/// Donations; the same username as `buymeacoffee` in docs/_config.yml.
const COFFEE_URL: &str = "https://buymeacoffee.com/pagefern";

impl PdfEditorApp {
    /// The About window, and the Terms of Use opened from it.
    pub(super) fn about_window(&mut self, ctx: &egui::Context) {
        if self.terms_window {
            let modal = egui::Modal::new(egui::Id::unique("terms-window")).show(ctx, |ui| {
                ui.set_width(620.0);
                ui.heading("Terms of Use");
                ui.label(
                    RichText::new(format!("Version {}. You agreed to them on {}.", crate::terms::VERSION, self.terms.date))
                        .small()
                        .weak(),
                );
                ui.add_space(space::S);
                egui::ScrollArea::vertical().max_height((ctx.content_rect().height() - 200.0).max(160.0)).show(ui, |ui| {
                    // Clear of the scroll bar.
                    ui.set_width(ui.available_width() - 12.0);
                    crate::terms::show_text(ui);
                });
                ui.add_space(space::S);
                ui.separator();
                if ui.button("Close").clicked() {
                    self.terms_window = false;
                }
            });
            if modal.should_close() {
                self.terms_window = false;
            }
            return;
        }
        if !self.about {
            return;
        }
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::unique("about")).show(ctx, |ui| {
            ui.set_width(420.0);
            ui.heading(crate::PRODUCT_NAME);
            ui.label(RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION"))).weak());
            ui.add_space(space::S);
            ui.label("A free, open source PDF viewer and editor, licensed MIT or Apache 2.0. Written by AI agents, directed by a human maintainer.");
            ui.add_space(space::S);
            ui.horizontal(|ui| {
                ui.hyperlink_to("Website", SITE_URL);
                ui.label("·");
                ui.hyperlink_to("Source code", SOURCE_URL);
                ui.label("·");
                ui.hyperlink_to("Buy me a coffee", COFFEE_URL);
            });
            ui.add_space(space::M);
            ui.label(RichText::new("Usage counts").strong());
            let counts = if crate::usage::keys().is_some() {
                "This app sends anonymous usage counts to Google Analytics: that it started, its version, your system type and the names of the tools you use. Never file names, paths, document contents or anything you type. Section 6 of the Terms of Use has the details."
            } else {
                "This copy of the app was built without an analytics key, so it sends no usage counts."
            };
            ui.label(RichText::new(counts).small());
            ui.add_space(space::M);
            ui.horizontal(|ui| {
                if ui.button("Read the Terms of Use").clicked() {
                    self.terms_window = true;
                }
                if ui.button("Close").clicked() {
                    close = true;
                }
            });
        });
        if close || modal.should_close() {
            self.about = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::centred_offset;

    #[test]
    fn centres_the_current_row() {
        // Row 10 of 20 px rows in a 100 px view: its top at 40 px from the view's top.
        assert_eq!(centred_offset(10, 20.0, 100.0), 160.0);
        // Rows near the top don't scroll past the start.
        assert_eq!(centred_offset(1, 20.0, 100.0), 0.0);
    }
}
