//! Positions of pages on the scrollable canvas.
//!
//! Units are *logical pixels* (egui points): a page `w` points wide is
//! `w * zoom` logical pixels wide. The renderer multiplies by the display's
//! pixels-per-point on top of that to get physical pixels.

use crate::geom::PixelRect;

/// How pages are arranged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LayoutMode {
    /// One column, every page below the previous one.
    #[default]
    Continuous,
    /// Two columns, like a printed book: page 1 alone on the right, then
    /// pairs (2,3), (4,5) and so on.
    Facing,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageSlot {
    pub page: usize,
    pub rect: PixelRect,
}

#[derive(Debug, Clone)]
pub struct Layout {
    slots: Vec<PageSlot>,
    width: f32,
    height: f32,
    zoom: f32,
    mode: LayoutMode,
}

pub const PAGE_GAP: f32 = 12.0;
pub const MARGIN: f32 = 16.0;

impl Layout {
    /// `sizes` are page sizes in points, `(width, height)`.
    pub fn new(sizes: &[(f32, f32)], zoom: f32, mode: LayoutMode) -> Self {
        let mut slots = Vec::with_capacity(sizes.len());
        let mut y = MARGIN;
        let width: f32;
        match mode {
            LayoutMode::Continuous => {
                let max_w = sizes.iter().map(|s| s.0 * zoom).fold(0.0, f32::max);
                width = max_w + 2.0 * MARGIN;
                for (i, &(w, h)) in sizes.iter().enumerate() {
                    let (w, h) = (w * zoom, h * zoom);
                    let x = MARGIN + (max_w - w) / 2.0;
                    slots.push(PageSlot {
                        page: i,
                        rect: PixelRect::new(x, y, w, h),
                    });
                    y += h + PAGE_GAP;
                }
            }
            LayoutMode::Facing => {
                // Rows: [0], [1,2], [3,4], ...
                let mut rows: Vec<Vec<usize>> = Vec::new();
                if !sizes.is_empty() {
                    rows.push(vec![0]);
                }
                let mut i = 1;
                while i < sizes.len() {
                    let mut row = vec![i];
                    if i + 1 < sizes.len() {
                        row.push(i + 1);
                    }
                    rows.push(row);
                    i += 2;
                }
                let col_w = sizes.iter().map(|s| s.0 * zoom).fold(0.0, f32::max);
                width = 2.0 * col_w + PAGE_GAP + 2.0 * MARGIN;
                let mid = MARGIN + col_w + PAGE_GAP / 2.0;
                for (r, row) in rows.iter().enumerate() {
                    let row_h = row.iter().map(|&p| sizes[p].1 * zoom).fold(0.0, f32::max);
                    for (k, &p) in row.iter().enumerate() {
                        let (w, h) = (sizes[p].0 * zoom, sizes[p].1 * zoom);
                        // Left column: right-aligned to the spine; right column: left-aligned.
                        let left_side = r != 0 && k == 0;
                        let x = if left_side {
                            mid - PAGE_GAP / 2.0 - w
                        } else {
                            mid + PAGE_GAP / 2.0
                        };
                        slots.push(PageSlot {
                            page: p,
                            rect: PixelRect::new(x, y + (row_h - h) / 2.0, w, h),
                        });
                    }
                    y += row_h + PAGE_GAP;
                }
            }
        }
        let height = if slots.is_empty() {
            2.0 * MARGIN
        } else {
            y - PAGE_GAP + MARGIN
        };
        Self {
            slots,
            width,
            height,
            zoom,
            mode,
        }
    }

    pub fn zoom(&self) -> f32 {
        self.zoom
    }
    pub fn mode(&self) -> LayoutMode {
        self.mode
    }
    pub fn content_size(&self) -> (f32, f32) {
        (self.width, self.height)
    }
    pub fn slots(&self) -> &[PageSlot] {
        &self.slots
    }
    pub fn slot(&self, page: usize) -> Option<&PageSlot> {
        // Slots are stored in page order in both modes.
        self.slots.get(page).filter(|s| s.page == page)
    }

    /// Pages whose slot intersects `view` (in content coordinates), in page
    /// order. Uses a binary search on y, so it is cheap for huge documents.
    pub fn visible(&self, view: PixelRect) -> Vec<usize> {
        if self.slots.is_empty() {
            return Vec::new();
        }
        // Slots are sorted by top edge; find the first slot whose bottom is below view.y.
        let start = self
            .slots
            .partition_point(|s| s.rect.bottom() < view.y)
            .saturating_sub(1);
        let mut out = Vec::new();
        for s in &self.slots[start..] {
            if s.rect.y > view.bottom() {
                break;
            }
            if s.rect.intersects(&view) {
                out.push(s.page);
            }
        }
        out
    }

    /// The page a reader would call "current": the visible page covering
    /// the most of the view's height, ties going to the earlier page.
    pub fn current_page(&self, view: PixelRect) -> usize {
        let mut best = (0usize, -1.0f32);
        for p in self.visible(view) {
            let r = self.slots[p].rect;
            let cover = r.bottom().min(view.bottom()) - r.y.max(view.y);
            if cover > best.1 + 0.5 {
                best = (p, cover);
            }
        }
        best.0
    }

    /// Vertical scroll offset that puts the top of `page` at the top of the
    /// view (with a small margin).
    pub fn scroll_offset_for_page(&self, page: usize) -> f32 {
        self.slot(page)
            .map(|s| (s.rect.y - MARGIN).max(0.0))
            .unwrap_or(0.0)
    }

    /// Maps a content point to `(page, fx, fy)` where `fx, fy` are fractions
    /// of the page size. Used to keep the point under the cursor fixed while
    /// zooming. Returns the nearest page if the point is in a gap.
    pub fn anchor_at(&self, x: f32, y: f32) -> Option<(usize, f32, f32)> {
        if self.slots.is_empty() {
            return None;
        }
        let idx = self
            .slots
            .partition_point(|s| s.rect.bottom() < y)
            .min(self.slots.len() - 1);
        // In facing mode the row may hold two pages; pick the horizontally closer one.
        let mut best = idx;
        if self.mode == LayoutMode::Facing {
            for cand in [idx.saturating_sub(1), idx, (idx + 1).min(self.slots.len() - 1)] {
                let r = self.slots[cand].rect;
                if y >= r.y && y <= r.bottom() && x >= r.x && x <= r.right() {
                    best = cand;
                }
            }
        }
        let r = self.slots[best].rect;
        Some((self.slots[best].page, (x - r.x) / r.w, (y - r.y) / r.h))
    }

    /// Inverse of [`Layout::anchor_at`].
    pub fn point_for_anchor(&self, page: usize, fx: f32, fy: f32) -> Option<(f32, f32)> {
        self.slot(page)
            .map(|s| (s.rect.x + fx * s.rect.w, s.rect.y + fy * s.rect.h))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn letter(n: usize) -> Vec<(f32, f32)> {
        vec![(612.0, 792.0); n]
    }

    #[test]
    fn continuous_stacks_pages_with_gaps() {
        let l = Layout::new(&letter(3), 1.0, LayoutMode::Continuous);
        let s = l.slots();
        assert_eq!(s[0].rect.y, MARGIN);
        assert_eq!(s[1].rect.y, MARGIN + 792.0 + PAGE_GAP);
        assert_eq!(l.content_size().0, 612.0 + 2.0 * MARGIN);
        assert_eq!(l.content_size().1, 3.0 * 792.0 + 2.0 * PAGE_GAP + 2.0 * MARGIN);
    }

    #[test]
    fn mixed_widths_are_centred() {
        let l = Layout::new(&[(600.0, 800.0), (300.0, 400.0)], 1.0, LayoutMode::Continuous);
        assert_eq!(l.slots()[1].rect.x, MARGIN + 150.0);
    }

    #[test]
    fn visible_and_current_page() {
        let l = Layout::new(&letter(100), 0.5, LayoutMode::Continuous);
        let top = l.slot(40).unwrap().rect.y;
        let view = PixelRect::new(0.0, top - 20.0, 400.0, 500.0);
        let vis = l.visible(view);
        assert_eq!(vis.first(), Some(&39));
        assert!(vis.contains(&40) && vis.contains(&41));
        assert_eq!(l.current_page(view), 40);
    }

    #[test]
    fn anchor_round_trips_across_zoom() {
        let a = Layout::new(&letter(10), 1.0, LayoutMode::Continuous);
        let (p, fx, fy) = a.anchor_at(300.0, a.slot(5).unwrap().rect.y + 100.0).unwrap();
        assert_eq!(p, 5);
        let b = Layout::new(&letter(10), 2.0, LayoutMode::Continuous);
        let (x, y) = b.point_for_anchor(p, fx, fy).unwrap();
        assert!((y - (b.slot(5).unwrap().rect.y + 200.0)).abs() < 0.01);
        assert!((x - (MARGIN + (300.0 - MARGIN) * 2.0)).abs() < 0.01);
    }

    #[test]
    fn facing_puts_first_page_alone_then_pairs() {
        let l = Layout::new(&letter(5), 1.0, LayoutMode::Facing);
        let s = l.slots();
        assert_eq!(s[1].rect.y, s[2].rect.y);
        assert!(s[1].rect.x < s[2].rect.x);
        assert!(s[0].rect.y < s[1].rect.y);
        assert_eq!(s[3].rect.y, s[4].rect.y);
        assert_eq!(l.visible(PixelRect::new(0.0, s[1].rect.y + 5.0, 2000.0, 10.0)), vec![1, 2]);
    }

    #[test]
    fn empty_document() {
        let l = Layout::new(&[], 1.0, LayoutMode::Continuous);
        assert!(l.visible(PixelRect::new(0.0, 0.0, 100.0, 100.0)).is_empty());
        assert_eq!(l.current_page(PixelRect::new(0.0, 0.0, 100.0, 100.0)), 0);
    }
}
