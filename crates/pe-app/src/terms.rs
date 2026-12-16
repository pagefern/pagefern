//! The Terms of Use: shown on first launch (and again when they change), and
//! readable later from the About window. The text is TERMS.md at the root of
//! the repository; the website shows the same file (docs/_includes/terms.md,
//! kept identical by a test below).

use egui::RichText;
use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

/// The terms, as shipped.
pub(crate) const TEXT: &str = include_str!("../../../TERMS.md");

/// Bump this (and the "Version" line in TERMS.md) whenever the terms change,
/// so everyone is asked to agree again.
pub(crate) const VERSION: &str = "2026-12-16";

/// Which version of the terms was accepted, and on which day (UTC).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub(crate) struct Accepted {
    pub version: String,
    pub date: String,
}

impl Accepted {
    pub(crate) fn now() -> Self {
        Self { version: VERSION.into(), date: today() }
    }

    pub(crate) fn current(&self) -> bool {
        self.version == VERSION
    }
}

/// Today's date in UTC as YYYY-MM-DD.
pub(crate) fn today() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or_default();
    let (y, m, d) = civil_from_days((secs / 86_400) as i64);
    format!("{y:04}-{m:02}-{d:02}")
}

/// Today's date as a stamp's second line shows it, such as "16 Dec 2026"
/// (by the clock's UTC day).
pub(crate) fn today_label() -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (y, m, d) = civil_from_days((secs / 86_400) as i64);
    format!("{d} {} {y}", MONTHS[(m as usize).clamp(1, 12) - 1])
}

/// Days since 1970-01-01 to a calendar date (Howard Hinnant's algorithm).
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}

/// What the person chose on the first-launch screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Choice {
    Agree,
    Quit,
}

/// Draws the terms (without their title) as simple formatted text.
pub(crate) fn show_text(ui: &mut egui::Ui) {
    for line in TEXT.lines() {
        let line = line.trim_end().replace('`', "");
        if line.starts_with("# ") {
            continue;
        }
        if let Some(h) = line.strip_prefix("## ") {
            ui.add_space(10.0);
            ui.label(RichText::new(h).strong().size(15.5));
            ui.add_space(2.0);
        } else if let Some(item) = line.strip_prefix("- ") {
            ui.horizontal_top(|ui| {
                ui.add_space(6.0);
                ui.label("•");
                ui.add(egui::Label::new(item).wrap());
            });
        } else if line.is_empty() {
            ui.add_space(4.0);
        } else {
            ui.add(egui::Label::new(line).wrap());
        }
    }
}

/// The first-launch screen. Fills the window; the app can't be used until
/// the person agrees. `changed` says they agreed to an older version.
pub(crate) fn gate(ui: &mut egui::Ui, changed: bool) -> Option<Choice> {
    let mut choice = None;
    egui::CentralPanel::default().show(ui, |ui| {
        let full = ui.max_rect();
        let width = full.width().min(760.0);
        let column = egui::Rect::from_min_size(egui::pos2(full.center().x - width / 2.0, full.top()), egui::vec2(width, full.height()));
        ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
            ui.add_space(18.0);
            let title = if changed { "The Terms of Use have changed" } else { "Welcome to Pagefern" };
            ui.label(RichText::new(title).size(22.0).strong());
            ui.add_space(4.0);
            ui.label(
                "Please read the Terms of Use. You need to agree to them to use Pagefern. \
                 They include the anonymous usage counts the app sends (section 6).",
            );
            ui.add_space(10.0);
            // Room for the buttons below the frame.
            let list_h = (full.bottom() - ui.cursor().top() - 100.0).max(120.0);
            egui::Frame::group(ui.style()).inner_margin(egui::Margin::same(14)).show(ui, |ui| {
                egui::ScrollArea::vertical().min_scrolled_height(list_h).max_height(list_h).auto_shrink([false, false]).show(ui, |ui| {
                    // Clear of the scroll bar.
                    ui.set_width(ui.available_width() - 12.0);
                    show_text(ui);
                });
            });
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                let agree = egui::Button::new(RichText::new("Agree and continue").strong())
                    .fill(ui.visuals().selection.bg_fill)
                    .min_size(egui::vec2(170.0, crate::theme::BUTTON_H));
                if ui.add(agree).clicked() {
                    choice = Some(Choice::Agree);
                }
                if ui.add(egui::Button::new("Quit").min_size(egui::vec2(90.0, crate::theme::BUTTON_H))).clicked() {
                    choice = Some(Choice::Quit);
                }
                ui.label(RichText::new(format!("Terms version {VERSION}")).weak().small());
            });
        });
    });
    choice
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_matches_the_text() {
        assert!(TEXT.contains(&format!("Version {VERSION}")), "update the Version line in TERMS.md and terms::VERSION together");
    }

    #[test]
    fn website_copy_is_identical() {
        let site = include_str!("../../../docs/_includes/terms.md");
        assert_eq!(site, TEXT, "copy TERMS.md to docs/_includes/terms.md");
    }

    #[test]
    fn terms_cover_what_was_asked() {
        for needle in [
            "WITHOUT WARRANTY OF ANY KIND",
            "IN NO EVENT SHALL THE AUTHORS",
            "does not protect, secure",
            "may not be legally valid",
            "sole discretion",
            "forge, falsify or fake",
            "Google Analytics",
            "never sends",
        ] {
            assert!(TEXT.contains(needle), "terms lost: {needle}");
        }
    }

    #[test]
    fn dates() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_803), (2026, 12, 16));
        assert_eq!(civil_from_days(11_016), (2000, 2, 29));
        assert_eq!(today().len(), 10);
    }

    #[test]
    fn accepted_versions() {
        assert!(Accepted::now().current());
        assert!(!Accepted { version: "2020-01-01".into(), date: String::new() }.current());
        assert!(!Accepted::default().current());
    }
}
