//! The Smart text tool's panel: the look read from a sample of the page,
//! the sliders that fine-tune it, and the words to write in it.

use crate::place::{Stamp, StampKind};
use crate::viewer::Viewer;
use egui::RichText;
use pe_render::smart::{self, Detected, FontMatch, Sample, TextLook};
use pe_render::{DocId, PageRect, RenderService};
use std::sync::mpsc::{Receiver, channel};

/// How far a sample's analysis has got.
enum Reading {
    /// Nothing picked yet.
    None,
    /// Being measured; the sample is kept to match again with other words.
    Busy(Receiver<Result<Detected, String>>),
    Done(Box<Detected>),
    Failed(String),
}

pub struct SmartPanel {
    reading: Reading,
    /// The sample last read, for matching again.
    sample: Option<(usize, PageRect, std::sync::Arc<Sample>)>,
    /// What the sample says, as the page has it or as typed.
    sample_text: String,
    /// The look to write in, before it is placed.
    look: Option<TextLook>,
    /// The words to write.
    text: String,
    /// Every font installed, for the list.
    all_fonts: bool,
    /// Typed into the font list's search box.
    font_search: String,
    /// The font list was open last frame.
    font_list_open: bool,
    /// `sample_text` is a guess read letter by letter.
    guessed: bool,
}

impl Default for SmartPanel {
    fn default() -> Self {
        Self {
            reading: Reading::None,
            sample: None,
            sample_text: String::new(),
            look: None,
            text: String::new(),
            all_fonts: false,
            font_search: String::new(),
            font_list_open: false,
            guessed: false,
        }
    }
}

fn hint(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).weak()).selectable(false).wrap());
}

impl SmartPanel {
    /// Reads the sample at `rect` on `page`, measuring it in the background.
    pub fn pick(&mut self, svc: &RenderService, doc: DocId, page: usize, rect: PageRect, ctx: &egui::Context) {
        match svc.smart_sample(doc, page, rect) {
            Ok(sample) => {
                self.sample_text = sample.info.text.trim().to_string();
                self.guessed = false;
                let sample = std::sync::Arc::new(sample);
                self.sample = Some((page, rect, sample));
                self.measure(None, ctx);
            }
            Err(e) => self.reading = Reading::Failed(format!("Could not read that part of the page: {e}")),
        }
    }

    fn measure(&mut self, hint: Option<String>, ctx: &egui::Context) {
        let Some((_, _, sample)) = self.sample.clone() else { return };
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let fonts = smart::system_fonts();
            let r = smart::analyse(&sample, hint.as_deref(), Some(fonts)).map_err(|e| e.to_string());
            let _ = tx.send(r);
            ctx.request_repaint();
        });
        self.reading = Reading::Busy(rx);
    }

    /// Drops the sample, for a new document or a new start.
    pub fn reset(&mut self) {
        *self = SmartPanel { text: std::mem::take(&mut self.text), ..Default::default() };
    }

    fn poll(&mut self) {
        if let Reading::Busy(rx) = &self.reading {
            match rx.try_recv() {
                Ok(Ok(d)) => {
                    if self.sample_text.is_empty() {
                        self.sample_text = d.sample_text.clone();
                    }
                    if self.sample_text.is_empty() && !d.guess.is_empty() {
                        self.sample_text = d.guess.clone();
                        self.guessed = true;
                    }
                    self.look = Some(d.look.clone());
                    self.reading = Reading::Done(Box::new(d));
                }
                Ok(Err(e)) => self.reading = Reading::Failed(e),
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.reading = Reading::Failed("The measuring stopped.".into()),
            }
        }
    }

    /// Draws the panel. Placing, the text being placed is the one changed.
    pub fn ui(&mut self, ui: &mut egui::Ui, v: &mut Viewer) {
        self.poll();
        let placing = v.placing() == Some(StampKind::Text);
        match &self.reading {
            Reading::None if !placing => {
                crate::theme::card(ui, |ui| {
                    hint(ui, "Drag a box around a line or two of the page's text. Its font, size, colour and how clear or blurry it is are read from it, so the words you type look the same.")
                });
                return;
            }
            Reading::Busy(_) => {
                crate::theme::card(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Matching the font and clarity…");
                    })
                });
                return;
            }
            Reading::Failed(e) => {
                let e = e.clone();
                crate::theme::card(ui, |ui| {
                    ui.colored_label(ui.visuals().warn_fg_color, e);
                    hint(ui, "Drag a box around a line or two of text to try again.");
                });
                return;
            }
            _ => {}
        }

        // Placing: the placer holds the look, scaled to its box.
        let mut look = if placing {
            let pl = v.placer_mut().expect("placing");
            self.text = match &pl.stamp {
                Stamp::Smart { text, .. } => text.clone(),
                _ => self.text.clone(),
            };
            match pl.stamp.smart_look(pl.rect.h) {
                Some(l) => l,
                None => return,
            }
        } else {
            match &self.look {
                Some(l) => l.clone(),
                None => return,
            }
        };
        let before = (look.clone(), self.text.clone());

        // The sample: what was read from the page, and the words it says.
        if let Reading::Done(d) = &self.reading {
            let kind = if d.vector { "typed text" } else { "a scan or picture" };
            let blur = if look.blur < 0.05 && look.dpi == 0.0 { "sharp".to_string() } else { format!("blur {:.1} pt", look.blur) };
            let summary = format!("The sample looks like {kind}: {}, {:.1} pt, {blur}.", look.font.label(), look.size);
            let mut rematch = false;
            crate::theme::group(ui, "smart-sample", "Sample", !placing, |ui| {
                hint(ui, &summary);
                if !placing {
                    ui.label(RichText::new("The sample says").small());
                    if ui.add(egui::TextEdit::singleline(&mut self.sample_text).desired_width(ui.available_width())).changed() {
                        self.guessed = false;
                    }
                    if self.guessed {
                        hint(ui, "This is read letter by letter, so it may be wrong. Correct it and match again for a surer font.");
                    }
                    rematch = ui.small_button("Match again with these words").on_hover_text("Telling it what the sample says makes the font match much surer").clicked();
                }
            });
            if rematch {
                let words = self.sample_text.trim().to_string();
                self.guessed = false;
                self.measure((!words.is_empty()).then_some(words), ui.ctx());
                return;
            }
        }

        let matches: &[FontMatch] = match &self.reading {
            Reading::Done(d) => &d.matches,
            _ => &[],
        };
        let all_fonts = &mut self.all_fonts;
        let font_search = &mut self.font_search;
        let list_open = &mut self.font_list_open;
        let text = &mut self.text;
        crate::theme::group(ui, "smart-text", "Your text", true, |ui| {
            ui.add(egui::TextEdit::multiline(text).desired_rows(2).desired_width(ui.available_width()).hint_text("Type the new words"));
            let list = egui::ComboBox::from_id_salt("smart-font")
                .width(ui.available_width() - 8.0)
                .height(340.0)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .selected_text(look.font.label())
                .show_ui(ui, |ui| {
                    let search = ui.add(
                        egui::TextEdit::singleline(font_search)
                            .hint_text(format!("{}  Search fonts", crate::theme::icon::MAGNIFYING_GLASS))
                            .desired_width(f32::INFINITY),
                    );
                    // Ready to type into as soon as the list opens.
                    if !*list_open {
                        search.request_focus();
                        *list_open = true;
                    }
                    let q = font_search.trim().to_lowercase();
                    let hit = |name: &str| q.is_empty() || name.to_lowercase().contains(&q);
                    let mut shown = 0;
                    let found: Vec<&FontMatch> = matches.iter().filter(|m| hit(&m.label)).collect();
                    if !found.is_empty() {
                        ui.label(RichText::new("Matched from the sample").small().weak());
                    }
                    for m in found {
                        shown += 1;
                        let label = format!("{}  {:.0}%", m.label, m.score.clamp(0.0, 1.0) * 100.0);
                        if ui.selectable_label(look.font == m.font, label).clicked() {
                            look.font = m.font.clone();
                            look.size = m.size;
                            ui.close();
                        }
                    }
                    ui.separator();
                    if q.is_empty() {
                        ui.checkbox(all_fonts, "Show every installed font");
                    } else {
                        ui.label(RichText::new("Installed fonts").small().weak());
                    }
                    if *all_fonts || !q.is_empty() {
                        for f in smart::system_fonts().iter().filter(|f| hit(&f.name)) {
                            shown += 1;
                            let src = f.source();
                            if ui.selectable_label(look.font == src, &f.name).clicked() {
                                look.font = src;
                                ui.close();
                            }
                        }
                    }
                    if shown == 0 {
                        hint(ui, "No installed font has that in its name.");
                    }
                });
            if list.inner.is_none() {
                *list_open = false;
            }
            // A match that isn't a sure one may be the wrong font.
            if let Some(m) = matches.iter().find(|m| m.font == look.font)
                && m.score < smart::SURE_SCORE
            {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    format!(
                        "{}  This font may not be the right one: it is only {:.0}% like the sample. Search the list for another, or type what the sample says and match again.",
                        crate::theme::icon::WARNING,
                        m.score.clamp(0.0, 1.0) * 100.0
                    ),
                );
            }
            ui.horizontal(|ui| {
                ui.add(egui::DragValue::new(&mut look.size).range(3.0..=200.0).speed(0.1).max_decimals(1).suffix(" pt"));
                ui.label("size");
                ui.color_edit_button_srgb(&mut look.color);
                ui.label("ink");
            });
        });

        crate::theme::group(ui, "smart-look", "How the scan looks", false, |ui| {
            ui.horizontal(|ui| {
                let mut paper = look.paper.is_some();
                if ui.checkbox(&mut paper, "Paper behind").on_hover_text("Fill the box with the sample's paper colour, to hide what is under it").changed() {
                    look.paper = if paper { Some(look.paper.unwrap_or([255, 255, 255])) } else { None };
                }
                if let Some(p) = look.paper.as_mut() {
                    ui.color_edit_button_srgb(p);
                }
            });
            let mut sharp = look.dpi == 0.0;
            if ui.checkbox(&mut sharp, "Sharp (no scan pixels)").changed() {
                look.dpi = if sharp { 0.0 } else { 200.0 };
            }
            if !sharp {
                ui.add(egui::Slider::new(&mut look.dpi, 50.0..=600.0).text("scan dpi").step_by(1.0))
                    .on_hover_text("Lower makes the letters blockier, like a coarse scan");
            }
            ui.add(egui::Slider::new(&mut look.blur, 0.0..=3.0).text("blur").suffix(" pt").max_decimals(2)).on_hover_text("Softens the letters' edges");
            ui.add(egui::Slider::new(&mut look.spread, -0.6..=0.6).text("ink spread").suffix(" pt").max_decimals(2))
                .on_hover_text("More makes strokes heavier, like a dark photocopy; less makes them thinner");
            ui.add(egui::Slider::new(&mut look.noise, 0.0..=1.0).text("grain").max_decimals(2)).on_hover_text("Speckle in the ink and paper");
        });

        let missing = smart::missing_letters(&look, &self.text);
        if !missing.is_empty() {
            ui.colored_label(ui.visuals().warn_fg_color, format!("This font has no {missing}. Pick another font."));
        }

        let changed = before != (look.clone(), self.text.clone());
        if placing {
            if changed
                && !self.text.trim().is_empty()
                && missing.is_empty()
                && let Some(pl) = v.placer_mut()
                && pl.set_smart(&self.text, look.clone()).is_err()
            {
                ui.colored_label(ui.visuals().warn_fg_color, "Could not draw that text.");
            }
            self.look = Some(look);
        } else {
            self.look = Some(look.clone());
            let ready = !self.text.trim().is_empty() && missing.is_empty();
            if ui.add_enabled(ready, egui::Button::new("Place on page")).on_hover_text("Puts the text below the sample, to drag anywhere").clicked() {
                match Stamp::smart(&self.text, look) {
                    Ok(stamp) => {
                        let (page, rect) = self.sample.as_ref().map(|(p, r, _)| (*p, *r)).unwrap_or((v.current_page, PageRect { x: 72.0, y: 72.0, w: 1.0, h: 1.0 }));
                        let Stamp::Smart { natural, .. } = &stamp else { unreachable!() };
                        let at = PageRect { x: rect.x, y: rect.y + rect.h + 4.0, w: natural.0, h: natural.1 };
                        v.place_at(page, at, stamp, StampKind::Text);
                    }
                    Err(e) => {
                        ui.colored_label(ui.visuals().warn_fg_color, format!("Could not draw that text: {e}"));
                    }
                }
            }
        }
    }
}
