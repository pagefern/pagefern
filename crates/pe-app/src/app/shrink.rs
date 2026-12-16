//! "Make the file smaller": the dialog that stores a scanned document's
//! pictures again at the resolution they are shown at, in the background.

use super::PdfEditorApp;
use crate::theme::{self, icon, space};
use egui::RichText;
use pe_render::SaveMode;
use pe_shrink::{Colour, Options, Preset, Report};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

enum Msg {
    Progress(usize, usize),
    Done(Result<(Vec<u8>, Report), String>),
}

struct Job {
    rx: mpsc::Receiver<Msg>,
    done: usize,
    total: usize,
    target: PathBuf,
    /// The page to show when the smaller copy opens.
    page: usize,
}

#[derive(Default)]
pub(super) struct ShrinkDialog {
    pub open: bool,
    preset: Preset,
    colour: Colour,
    job: Option<Job>,
    error: Option<String>,
}

fn preset_note(p: Preset) -> &'static str {
    match p {
        Preset::HighQuality => "300 dpi. Hard to tell from the original; the smallest saving.",
        Preset::Balanced => "200 dpi. Sharp on screen and in print. Right for most scans.",
        Preset::Small => "150 dpi. The smallest file that is still easy to read; fine print gets soft.",
    }
}

fn colour_label(c: Colour) -> &'static str {
    match c {
        Colour::Auto => "Automatic: grey where there's no colour",
        Colour::Keep => "Keep colour",
        Colour::Grey => "Greyscale",
        Colour::BlackWhite => "Black and white (typed or printed text)",
    }
}

pub(super) fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

impl PdfEditorApp {
    /// Starts the work: the document as it is now (changes included) goes to
    /// a background thread.
    fn start_shrink(&mut self, ctx: &egui::Context) -> Result<(), String> {
        let (Ok(svc), Some(v)) = (&self.svc, self.viewer.as_mut()) else { return Err("Open a document first".into()) };
        let current = v.info.path.clone();
        let stem = current.as_ref().and_then(|p| p.file_stem()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "document".into());
        let mut dialog = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_file_name(format!("{stem}-smaller.pdf"));
        if let Some(dir) = current.as_ref().and_then(|p| p.parent()) {
            dialog = dialog.set_directory(dir);
        }
        let Some(target) = dialog.save_file() else { return Ok(()) };
        // With no changes the file on disk is the document; otherwise the
        // changes are saved into a copy first.
        let bytes = match &current {
            Some(path) if !v.edit.dirty => std::fs::read(path).map_err(|e| format!("Could not read {}: {e}", file_name(path)))?,
            _ => {
                let dir = target.parent().map(Path::to_path_buf).unwrap_or_default();
                let temp = dir.join(format!(".{}.unshrunk", file_name(&target)));
                svc.save(v.info.id, &temp, SaveMode::Full).map_err(|e| format!("Could not save the copy to shrink: {e}"))?;
                let bytes = std::fs::read(&temp).map_err(|e| e.to_string());
                let _ = std::fs::remove_file(&temp);
                bytes?
            }
        };
        let opts = Options::preset(self.shrink.preset, self.shrink.colour);
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut last = usize::MAX;
            let result = pe_shrink::shrink(&bytes, &opts, &mut |done, total| {
                if done != last {
                    last = done;
                    let _ = tx.send(Msg::Progress(done, total));
                    ctx.request_repaint();
                }
            });
            let _ = tx.send(Msg::Done(result.map_err(|e| e.to_string())));
            ctx.request_repaint();
        });
        self.shrink.job = Some(Job { rx, done: 0, total: 0, target, page: v.current_page });
        Ok(())
    }

    /// Takes progress and the result of a running job.
    pub(super) fn poll_shrink(&mut self) {
        let Some(job) = self.shrink.job.as_mut() else { return };
        let mut done = None;
        while let Ok(msg) = job.rx.try_recv() {
            match msg {
                Msg::Progress(d, t) => (job.done, job.total) = (d, t),
                Msg::Done(r) => done = Some(r),
            }
        }
        let Some(result) = done else { return };
        let job = self.shrink.job.take().expect("running");
        match result.and_then(|(bytes, report)| self.finish_shrink(&job, &bytes, &report)) {
            Ok(Some(msg)) => {
                self.notice = Some(msg);
                self.shrink.open = false;
                self.shrink.error = None;
            }
            Ok(None) => {
                self.shrink.error = Some("Pagefern couldn't make this file any smaller, so nothing was saved. Try Smallest, or Black and white for typed pages.".into());
            }
            Err(e) => self.shrink.error = Some(e),
        }
    }

    /// Writes and opens the smaller copy. `None` when it isn't smaller.
    fn finish_shrink(&mut self, job: &Job, bytes: &[u8], report: &Report) -> Result<Option<String>, String> {
        if report.after >= report.before {
            return Ok(None);
        }
        let name = file_name(&job.target);
        let dir = job.target.parent().map(Path::to_path_buf).unwrap_or_default();
        let partial = dir.join(format!(".{name}.shrinking"));
        std::fs::write(&partial, bytes).map_err(|e| format!("Could not write {name}: {e}"))?;
        std::fs::rename(&partial, &job.target).map_err(|e| {
            let _ = std::fs::remove_file(&partial);
            format!("Could not write {name}: {e}")
        })?;
        self.open_now(job.target.clone(), None);
        if let Some(v) = self.viewer.as_mut() {
            v.go_to_page(job.page);
        }
        Ok(Some(format!(
            "Saved {name}: {} → {} ({:.0}% smaller)",
            pe_shrink::human_size(report.before),
            pe_shrink::human_size(report.after),
            report.saved_percent().floor()
        )))
    }

    pub(super) fn shrink_dialog(&mut self, ctx: &egui::Context) {
        if !self.shrink.open {
            return;
        }
        let Some(v) = self.viewer.as_ref() else {
            self.shrink.open = false;
            return;
        };
        let size = v.info.path.as_ref().and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len() as usize);
        let (dirty, signed) = (v.edit.dirty, v.info.signature_count);
        let mut go = false;
        let mut close = false;
        let s = &mut self.shrink;
        let running = s.job.is_some();
        let modal = egui::Modal::new(egui::Id::unique("shrink-file")).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.heading(format!("{} Make the file smaller", icon::ARROWS_IN_SIMPLE));
            ui.add_space(space::XS);
            ui.label(
                RichText::new(
                    "Scanned pages are pictures, often stored far sharper than a page needs. Pagefern stores them again at the resolution below; text, drawings and form fields stay as they are.",
                )
                .small()
                .weak(),
            );
            ui.add_space(space::M);
            let now = match size {
                Some(b) if dirty => format!("{} on disk, plus your unsaved changes", pe_shrink::human_size(b)),
                Some(b) => pe_shrink::human_size(b),
                None => "not saved yet".into(),
            };
            ui.horizontal(|ui| {
                ui.label("Now");
                ui.label(RichText::new(now).strong());
            });
            ui.add_space(space::S);
            ui.add_enabled_ui(!running, |ui| {
                theme::tabs(
                    ui,
                    &mut s.preset,
                    &[
                        (Preset::HighQuality, icon::SPARKLE, "High quality".to_string()),
                        (Preset::Balanced, icon::SCALES, "Balanced".to_string()),
                        (Preset::Small, icon::ARROWS_IN_SIMPLE, "Smallest".to_string()),
                    ],
                );
                ui.label(RichText::new(preset_note(s.preset)).small().weak());
                ui.add_space(space::S);
                ui.horizontal(|ui| {
                    ui.label("Colour");
                    egui::ComboBox::from_id_salt("shrink-colour").width(300.0).selected_text(colour_label(s.colour)).show_ui(ui, |ui| {
                        for c in [Colour::Auto, Colour::Keep, Colour::Grey, Colour::BlackWhite] {
                            ui.selectable_value(&mut s.colour, c, colour_label(c));
                        }
                    });
                });
                if s.colour == Colour::BlackWhite {
                    ui.label(RichText::new("Whole-page scans become pure black and white, the smallest of all. Not for photos, stamps or coloured highlights.").small().weak());
                }
            });
            if signed > 0 {
                ui.add_space(space::S);
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "This file is signed. The smaller copy is written afresh, so its signatures won't hold; sign the smaller copy again if you need them.",
                );
            }
            ui.add_space(space::M);
            if let Some(job) = &s.job {
                let text = if job.total == 0 { "Reading the file…".to_owned() } else { format!("Picture {} of {}", (job.done + 1).min(job.total), job.total) };
                let frac = if job.total == 0 { 0.0 } else { job.done as f32 / job.total as f32 };
                ui.add(egui::ProgressBar::new(frac).text(text).animate(true));
                ui.add_space(space::S);
            }
            ui.horizontal(|ui| {
                if theme::primary(ui, !running, icon::FILE_ARROW_DOWN, "Make smaller and save as…", "Save a smaller copy and open it; this file stays as it is").clicked() {
                    go = true;
                }
                close = ui.add_enabled(!running, egui::Button::new("Cancel")).clicked();
            });
            if let Some(e) = &s.error {
                ui.add_space(space::S);
                ui.colored_label(ui.visuals().error_fg_color, e);
            }
        });
        if go {
            self.shrink.error = None;
            if let Err(e) = self.start_shrink(ctx) {
                self.shrink.error = Some(e);
            }
        } else if close || (modal.should_close() && !running) {
            self.shrink.open = false;
            self.shrink.error = None;
        }
    }
}
