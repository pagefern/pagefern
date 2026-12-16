//! The Sign tool's panel: a signature or initials, drawn on a pad, typed in
//! a handwriting font, or taken from a picture (a photo or scan of a
//! signature on paper), in the chosen ink colour. The last signature and
//! initials placed are kept for next time.
//!
//! This makes a visible signature: a mark on the page. It does not sign the
//! file with a certificate.

use crate::place::{Stamp, StampKind};
use crate::theme::icon;
use egui::{Color32, Pos2, Rect, RichText, Sense, Shape, Stroke, TextureHandle, TextureOptions, Vec2};
use pe_render::stamp::{ScriptFont, clear_background, fit_strokes, picture_size, rasterize_ink, script_fonts, text_outline};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;

/// Height of a placed signature and of initials, in points.
const SIGNATURE_HEIGHT: f32 = 36.0;
const INITIALS_HEIGHT: f32 = 22.0;
/// Most of the page's width a new signature may take.
const MAX_WIDTH: f32 = 0.45;
/// Height of the drawing pad, in screen points.
const PAD_HEIGHT: f32 = 130.0;
/// Pictures larger than this are not kept for next time.
const SAVED_PICTURE_MAX: usize = 400_000;

/// Ink colours offered first.
pub const INKS: [(&str, [u8; 3]); 3] = [("Black", [0, 0, 0]), ("Blue", [22, 48, 140]), ("Dark blue", [12, 28, 80])];

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum How {
    #[default]
    Draw,
    Type,
    Picture,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
enum Pen {
    Fine,
    #[default]
    Medium,
    Bold,
}

impl Pen {
    /// Width on the pad, in screen points.
    fn width(self) -> f32 {
        match self {
            Pen::Fine => 1.6,
            Pen::Medium => 2.6,
            Pen::Bold => 4.0,
        }
    }
}

/// A signature or initials kept for next time. Drawn and typed marks are
/// kept as their outlines, so a typed one needs no font later.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SavedMark {
    Ink { strokes: Vec<Vec<(f32, f32)>>, aspect: f32, pen: f32, filled: bool },
    Picture { png: Vec<u8> },
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedMarks {
    pub signature: Option<SavedMark>,
    pub initials: Option<SavedMark>,
}

/// A picture of a signature: its file name, the file as read, and the file
/// to place (with its paper cleared, or as read).
type ChosenPicture = (String, Arc<Vec<u8>>, Arc<Vec<u8>>);

/// What the Sign panel remembers between frames.
pub struct SignPanel {
    initials: bool,
    how: How,
    /// Strokes on the pad, in screen points from its top-left corner.
    strokes: Vec<Vec<(f32, f32)>>,
    drawing: bool,
    pen: Pen,
    pub color: [u8; 3],
    name: String,
    short: String,
    fonts: Option<Vec<ScriptFont>>,
    font: usize,
    font_data: Option<(PathBuf, Arc<Vec<u8>>)>,
    preview: Option<(String, TextureHandle)>,
    picture: Option<ChosenPicture>,
    clear_bg: bool,
    remember: bool,
    pub saved: SavedMarks,
    pub error: Option<String>,
}

impl Default for SignPanel {
    fn default() -> Self {
        SignPanel {
            initials: false,
            how: How::Draw,
            strokes: Vec::new(),
            drawing: false,
            pen: Pen::Medium,
            color: INKS[1].1,
            name: String::new(),
            short: String::new(),
            fonts: None,
            font: 0,
            font_data: None,
            preview: None,
            picture: None,
            clear_bg: true,
            remember: true,
            saved: SavedMarks::default(),
            error: None,
        }
    }
}

/// What to place: the mark, what it is, and how high it lands.
pub type Placement = (Stamp, StampKind, f32);

impl SignPanel {
    pub fn with_saved(saved: SavedMarks) -> Self {
        SignPanel { saved, ..Default::default() }
    }

    fn kind(&self) -> StampKind {
        if self.initials { StampKind::Initials } else { StampKind::Signature }
    }

    fn height(&self) -> f32 {
        if self.initials { INITIALS_HEIGHT } else { SIGNATURE_HEIGHT }
    }

    pub fn max_width() -> f32 {
        MAX_WIDTH
    }

    fn saved_slot(&mut self) -> &mut Option<SavedMark> {
        if self.initials { &mut self.saved.initials } else { &mut self.saved.signature }
    }

    /// The mark kept for next time, ready to place.
    fn saved_stamp(&self) -> Option<Stamp> {
        let slot = if self.initials { &self.saved.initials } else { &self.saved.signature };
        Some(match slot.as_ref()? {
            SavedMark::Ink { strokes, aspect, pen, filled } => {
                Stamp::Ink { strokes: strokes.clone(), aspect: *aspect, pen: *pen, color: self.color, filled: *filled }
            }
            SavedMark::Picture { png } => {
                let (w, h) = picture_size(png).ok()?;
                Stamp::Picture { data: Arc::new(png.clone()), aspect: w as f32 / h as f32 }
            }
        })
    }

    fn remember_stamp(&mut self, stamp: &Stamp) {
        if !self.remember {
            return;
        }
        let mark = match stamp {
            Stamp::Ink { strokes, aspect, pen, filled, .. } => {
                SavedMark::Ink { strokes: strokes.clone(), aspect: *aspect, pen: *pen, filled: *filled }
            }
            Stamp::Picture { data, .. } if data.len() <= SAVED_PICTURE_MAX => SavedMark::Picture { png: data.as_ref().clone() },
            Stamp::Picture { .. } | Stamp::Smart { .. } | Stamp::Rubber { .. } => return,
        };
        *self.saved_slot() = Some(mark);
    }

    /// The drawn mark, fitted to its box.
    fn drawn(&self) -> Option<Stamp> {
        let strokes: Vec<Vec<(f32, f32)>> = self.strokes.iter().filter(|s| !s.is_empty()).cloned().collect();
        let f = fit_strokes(&strokes, 0.02)?;
        let pen = (self.pen.width() / f.height.max(1.0)).clamp(0.002, 0.5);
        Some(Stamp::Ink { strokes: f.strokes, aspect: f.aspect, pen, color: self.color, filled: false })
    }

    /// The typed mark, in the chosen font.
    fn typed(&mut self) -> Option<Stamp> {
        let text = if self.initials { self.short.trim().to_string() } else { self.name.trim().to_string() };
        if text.is_empty() {
            return None;
        }
        let data = self.font_bytes()?;
        let f = text_outline(&data, &text)?;
        Some(Stamp::Ink { strokes: f.strokes, aspect: f.aspect, pen: 0.0, color: self.color, filled: true })
    }

    fn font_bytes(&mut self) -> Option<Arc<Vec<u8>>> {
        let path = self.fonts.as_ref()?.get(self.font)?.path.clone();
        if self.font_data.as_ref().is_none_or(|(p, _)| *p != path) {
            let data = std::fs::read(&path).ok()?;
            self.font_data = Some((path, Arc::new(data)));
        }
        self.font_data.as_ref().map(|(_, d)| d.clone())
    }

    fn pictured(&self) -> Option<Stamp> {
        let (_, _, data) = self.picture.as_ref()?;
        let (w, h) = picture_size(data).ok()?;
        Some(Stamp::Picture { data: data.clone(), aspect: w as f32 / h as f32 })
    }

    /// Clears the paper from the picture, or puts it back.
    fn apply_clear(&mut self) {
        let clear = self.clear_bg;
        let Some((_, original, data)) = self.picture.as_mut() else { return };
        if !clear {
            *data = original.clone();
            return;
        }
        match clear_background(original) {
            Ok(png) => *data = Arc::new(png),
            Err(e) => self.error = Some(format!("Could not clear the background: {e}")),
        }
    }

    /// Draws the panel. Returns what to place when the user asks for it.
    pub fn ui(&mut self, ui: &mut egui::Ui) -> Option<Placement> {
        let mut out = None;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.initials, false, "Signature");
            ui.selectable_value(&mut self.initials, true, "Initials");
        });
        let noun = self.kind().noun();
        if let Some(stamp) = self.saved_stamp() {
            ui.horizontal(|ui| {
                if ui.button(format!("Use saved {noun}")).on_hover_text(format!("Place the {noun} you used last time")).clicked() {
                    out = Some((stamp, self.kind(), self.height()));
                }
                if ui.small_button("Forget it").clicked() {
                    *self.saved_slot() = None;
                }
            });
        }
        ui.horizontal(|ui| {
            let before = self.how;
            crate::theme::tabs(
                ui,
                &mut self.how,
                &[
                    (How::Draw, icon::PEN_NIB, "Draw".to_string()),
                    (How::Type, icon::KEYBOARD, "Type".to_string()),
                    (How::Picture, icon::IMAGE, "Picture".to_string()),
                ],
            );
            if self.how == How::Type && before != How::Type && self.fonts.is_none() {
                self.fonts = Some(script_fonts());
            }
        });
        ui.horizontal(|ui| {
            for (name, c) in INKS {
                let fill = Color32::from_rgb(c[0], c[1], c[2]);
                let swatch = egui::Button::new("").selected(self.color == c).min_size(Vec2::new(28.0, 24.0));
                let resp = ui.add(swatch);
                ui.painter().circle_filled(resp.rect.center(), 7.0, fill);
                if resp.on_hover_text(name).clicked() {
                    self.color = c;
                    self.preview = None;
                }
            }
            if ui.color_edit_button_srgb(&mut self.color).changed() {
                self.preview = None;
            }
            ui.label("ink");
        });
        let ready = match self.how {
            How::Draw => {
                self.pad(ui);
                self.drawn()
            }
            How::Type => self.type_ui(ui),
            How::Picture => self.picture_ui(ui),
        };
        ui.checkbox(&mut self.remember, format!("Keep this {noun} for next time"));
        let tip = match self.how {
            How::Draw => "Draw on the pad first",
            How::Type => "Type the name first",
            How::Picture => "Choose a picture first",
        };
        let w = ui.available_width() - 8.0;
        let place = ui.add_enabled(ready.is_some(), egui::Button::new(format!("Place {noun} on the page")).min_size(Vec2::new(w, 24.0)));
        if place.on_disabled_hover_text(tip).clicked()
            && let Some(stamp) = ready
        {
            self.remember_stamp(&stamp);
            out = Some((stamp, self.kind(), self.height()));
        }
        if let Some(e) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        out
    }

    /// The drawing pad.
    fn pad(&mut self, ui: &mut egui::Ui) {
        let w = ui.available_width() - 8.0;
        let (resp, painter) = ui.allocate_painter(Vec2::new(w, PAD_HEIGHT), Sense::drag());
        let r = resp.rect;
        painter.rect_filled(r, 4.0, Color32::WHITE);
        painter.rect_stroke(r, 4.0, Stroke::new(1.0, Color32::from_gray(170)), egui::StrokeKind::Inside);
        let base = r.top() + r.height() * 0.72;
        painter.line_segment([Pos2::new(r.left() + 14.0, base), Pos2::new(r.right() - 14.0, base)], Stroke::new(1.0, Color32::from_gray(205)));
        painter.text(Pos2::new(r.left() + 16.0, base - 4.0), egui::Align2::LEFT_BOTTOM, icon::X, egui::FontId::proportional(14.0), Color32::from_gray(160));
        if self.strokes.is_empty() && !self.drawing {
            let hint = if self.initials { "Draw your initials here" } else { "Draw your signature here" };
            painter.text(r.center(), egui::Align2::CENTER_CENTER, hint, egui::FontId::proportional(13.0), Color32::from_gray(150));
        }
        if resp.drag_started() {
            self.strokes.push(Vec::new());
            self.drawing = true;
        }
        if self.drawing
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let p = pos.clamp(r.min, r.max) - r.min;
            let s = self.strokes.last_mut().expect("a stroke was started");
            if s.last().is_none_or(|&(x, y)| (x - p.x).hypot(y - p.y) >= 0.8) {
                s.push((p.x, p.y));
            }
        }
        if resp.drag_stopped() {
            self.drawing = false;
        }
        if resp.clicked()
            && let Some(pos) = resp.interact_pointer_pos()
        {
            let p = pos - r.min;
            self.strokes.push(vec![(p.x, p.y)]);
        }
        let c = Color32::from_rgb(self.color[0], self.color[1], self.color[2]);
        let width = self.pen.width();
        for s in &self.strokes {
            let pts: Vec<Pos2> = s.iter().map(|&(x, y)| r.min + Vec2::new(x, y)).collect();
            match pts.len() {
                0 => {}
                1 => {
                    painter.circle_filled(pts[0], width / 2.0, c);
                }
                _ => {
                    painter.add(Shape::line(pts, Stroke::new(width, c)));
                }
            }
        }
        ui.horizontal(|ui| {
            for (p, name) in [(Pen::Fine, "Fine"), (Pen::Medium, "Medium"), (Pen::Bold, "Bold")] {
                ui.selectable_value(&mut self.pen, p, name);
            }
            if ui.add_enabled(!self.strokes.is_empty(), egui::Button::new(icon::ARROW_COUNTER_CLOCKWISE).small()).on_hover_text("Take back the last stroke").clicked() {
                self.strokes.pop();
            }
            if ui.add_enabled(!self.strokes.is_empty(), egui::Button::new("Clear").small()).clicked() {
                self.strokes.clear();
            }
        });
    }

    /// Typing the name, the font and a preview.
    fn type_ui(&mut self, ui: &mut egui::Ui) -> Option<Stamp> {
        let (text, hint) = if self.initials { (&mut self.short, "Your initials") } else { (&mut self.name, "Your name") };
        ui.add(egui::TextEdit::singleline(text).hint_text(hint).desired_width(ui.available_width() - 8.0));
        let fonts = self.fonts.get_or_insert_with(script_fonts);
        let mut font = self.font.min(fonts.len().saturating_sub(1));
        // Right to left, so the font list takes what the button leaves and
        // never pushes the pane wider.
        let row = Vec2::new(ui.available_width(), ui.spacing().interact_size.y);
        ui.allocate_ui_with_layout(row, egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let other = ui.button("Other…").on_hover_text("Use a font file (TrueType or OpenType)");
            let shown = fonts.get(font).map_or("No handwriting font found", |f| f.name.as_str()).to_owned();
            egui::ComboBox::from_id_salt("sign-font").selected_text(shown).truncate().width((ui.available_width() - 8.0).max(60.0)).show_ui(ui, |ui| {
                for (i, f) in fonts.iter().enumerate() {
                    ui.selectable_value(&mut font, i, &f.name);
                }
            });
            if other.clicked()
                && let Some(path) = rfd::FileDialog::new().add_filter("Fonts", &["ttf", "otf", "ttc"]).pick_file()
            {
                let name = std::fs::read(&path)
                    .ok()
                    .filter(|d| text_outline(d, "Ab").is_some())
                    .map(|_| path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default());
                match name {
                    Some(name) => {
                        fonts.insert(0, ScriptFont { name, path });
                        font = 0;
                    }
                    None => self.error = Some("That font file could not be read.".into()),
                }
            }
        });
        if font != self.font {
            self.font = font;
            self.preview = None;
        }
        if self.fonts.as_ref().is_some_and(|f| f.is_empty()) {
            ui.label(RichText::new("No handwriting or italic fonts were found on this computer. Choose a font file with Other….").weak());
        }
        let stamp = self.typed();
        if let Some(Stamp::Ink { strokes, aspect, color, .. }) = &stamp {
            let max_w = ui.available_width() - 8.0;
            let h = (max_w / aspect).min(54.0);
            let w = (h * aspect).max(1.0);
            let px = ui.ctx().pixels_per_point();
            let (pw, ph) = ((w * px).round() as usize, (h * px).round().max(1.0) as usize);
            let key = format!("{}|{}|{:?}|{pw}x{ph}", if self.initials { &self.short } else { &self.name }, self.font, color);
            if self.preview.as_ref().is_none_or(|(k, _)| *k != key) {
                let img = egui::ColorImage::from_rgba_unmultiplied([pw, ph], &rasterize_ink(strokes, 0.0, true, *color, pw, ph));
                self.preview = Some((key, ui.ctx().load_texture("sign-preview", img, TextureOptions::LINEAR)));
            }
            if let Some((_, tex)) = &self.preview {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(max_w, h + 8.0), Sense::hover());
                ui.painter().rect_filled(rect, 4.0, Color32::WHITE);
                let img = Rect::from_center_size(rect.center(), Vec2::new(w, h));
                ui.painter().image(tex.id(), img, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
            }
        }
        stamp
    }

    /// Choosing a picture of a signature.
    fn picture_ui(&mut self, ui: &mut egui::Ui) -> Option<Stamp> {
        ui.horizontal(|ui| {
            if ui.button("Choose picture…").clicked()
                && let Some(path) = rfd::FileDialog::new().add_filter("Pictures", &["png", "jpg", "jpeg"]).pick_file()
            {
                self.error = None;
                match std::fs::read(&path).map_err(|e| e.to_string()).and_then(|d| picture_size(&d).map(|_| d).map_err(|e| e.to_string())) {
                    Ok(data) => {
                        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let data = Arc::new(data);
                        self.picture = Some((name, data.clone(), data));
                        self.apply_clear();
                    }
                    Err(e) => self.error = Some(format!("Could not use that picture: {e}")),
                }
            }
            if let Some((name, _, _)) = &self.picture {
                ui.label(RichText::new(name).weak());
            }
        });
        if ui
            .checkbox(&mut self.clear_bg, "Make the paper see-through")
            .on_hover_text("Clears the white or grey paper around a photographed or scanned signature, keeping the ink")
            .changed()
        {
            self.apply_clear();
        }
        self.pictured()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawn_signature_is_fitted_and_remembered() {
        let mut s = SignPanel { strokes: vec![vec![(10.0, 50.0), (110.0, 70.0)], vec![(60.0, 90.0)]], ..Default::default() };
        let Some(Stamp::Ink { strokes, aspect, pen, filled, color }) = s.drawn() else { panic!("a drawing") };
        assert!(!filled);
        assert_eq!(color, INKS[1].1);
        assert_eq!(strokes.len(), 2);
        assert!(strokes.iter().flatten().all(|&(u, v)| (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v)));
        assert!(aspect > 2.0 && aspect < 3.0, "about 100 wide by 40 high: {aspect}");
        assert!((pen * 42.0 - 2.6).abs() < 0.3, "the pen's width keeps its size on the pad: {pen}");
        let stamp = s.drawn().unwrap();
        s.remember_stamp(&stamp);
        s.color = [0, 0, 0];
        let Some(Stamp::Ink { color, .. }) = s.saved_stamp() else { panic!("kept") };
        assert_eq!(color, [0, 0, 0], "a kept mark takes the ink chosen now");
        s.initials = true;
        assert!(s.saved_stamp().is_none(), "initials are kept apart");
    }
}
