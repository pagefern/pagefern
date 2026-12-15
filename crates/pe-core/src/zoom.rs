//! Zoom state and the standard zoom steps.

/// How the zoom follows the window size.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FitMode {
    /// A fixed factor chosen by the user.
    #[default]
    None,
    /// Widest page fills the view width.
    Width,
    /// Tallest page fits fully in the view.
    Page,
}

pub const MIN_ZOOM: f32 = 0.1;
pub const MAX_ZOOM: f32 = 32.0;
/// The preset steps used by zoom in / zoom out, like Acrobat's.
pub const STEPS: &[f32] = &[
    0.1, 0.125, 0.25, 0.333, 0.5, 0.667, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0,
    16.0, 24.0, 32.0,
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zoom {
    pub factor: f32,
    pub fit: FitMode,
}

impl Default for Zoom {
    fn default() -> Self {
        Self {
            factor: 1.0,
            fit: FitMode::Width,
        }
    }
}

impl Zoom {
    pub fn clamp(f: f32) -> f32 {
        f.clamp(MIN_ZOOM, MAX_ZOOM)
    }

    pub fn set(&mut self, f: f32) {
        self.factor = Self::clamp(f);
        self.fit = FitMode::None;
    }

    pub fn step_in(&mut self) {
        let next = STEPS
            .iter()
            .copied()
            .find(|s| *s > self.factor * 1.001)
            .unwrap_or(MAX_ZOOM);
        self.set(next);
    }

    pub fn step_out(&mut self) {
        let prev = STEPS
            .iter()
            .rev()
            .copied()
            .find(|s| *s < self.factor * 0.999)
            .unwrap_or(MIN_ZOOM);
        self.set(prev);
    }

    /// Recomputes the factor for the fit mode, given the view size and the
    /// largest page size in points. The view excludes scroll bars.
    pub fn apply_fit(&mut self, view_w: f32, view_h: f32, max_page_w: f32, max_page_h: f32, margin: f32) {
        if max_page_w <= 0.0 || max_page_h <= 0.0 {
            return;
        }
        let avail_w = (view_w - 2.0 * margin).max(50.0);
        let avail_h = (view_h - 2.0 * margin).max(50.0);
        match self.fit {
            FitMode::None => {}
            FitMode::Width => self.factor = Self::clamp(avail_w / max_page_w),
            FitMode::Page => {
                self.factor = Self::clamp((avail_w / max_page_w).min(avail_h / max_page_h))
            }
        }
    }

    pub fn percent(&self) -> u32 {
        (self.factor * 100.0).round() as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_move_between_presets() {
        let mut z = Zoom { factor: 1.0, fit: FitMode::Width };
        z.step_in();
        assert_eq!(z.factor, 1.25);
        assert_eq!(z.fit, FitMode::None);
        z.step_out();
        z.step_out();
        assert_eq!(z.factor, 0.75);
        z.set(1.1);
        z.step_in();
        assert_eq!(z.factor, 1.25);
    }

    #[test]
    fn steps_saturate() {
        let mut z = Zoom::default();
        z.set(32.0);
        z.step_in();
        assert_eq!(z.factor, MAX_ZOOM);
        z.set(0.1);
        z.step_out();
        assert_eq!(z.factor, MIN_ZOOM);
    }

    #[test]
    fn fit_width_and_page() {
        let mut z = Zoom { factor: 1.0, fit: FitMode::Width };
        z.apply_fit(1256.0, 800.0, 612.0, 792.0, 16.0);
        assert!((z.factor - 2.0).abs() < 1e-4);
        z.fit = FitMode::Page;
        z.apply_fit(1256.0, 824.0, 612.0, 792.0, 16.0);
        assert!((z.factor - 1.0).abs() < 1e-4);
    }
}
