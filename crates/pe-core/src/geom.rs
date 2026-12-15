//! Page-to-pixel geometry shared by the renderer and the UI.

/// Pixel size of a page side of `points` length rendered at `scale` pixels
/// per point. Both the renderer and the UI use this one formula so tiles
/// line up exactly.
pub fn pixel_extent(points: f32, scale: f32) -> u32 {
    ((points * scale).round() as i64).clamp(1, i32::MAX as i64) as u32
}

/// Number of tile columns and rows covering a `w` x `h` pixel page.
pub fn tile_grid(w: u32, h: u32, tile_px: u32) -> (u32, u32) {
    (w.div_ceil(tile_px).max(1), h.div_ceil(tile_px).max(1))
}

/// An axis-aligned rectangle in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PixelRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl PixelRect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn intersects(&self, o: &PixelRect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
}

/// Tiles of a page that overlap `view`. `view` is in the page's own pixel
/// space (origin at the page's top-left corner at the render scale). Tiles
/// are returned nearest-to-the-view-centre first, so the middle of the
/// screen fills in before the edges.
pub fn tiles_in_view(page_w: u32, page_h: u32, tile_px: u32, view: PixelRect) -> Vec<(u32, u32)> {
    let (cols, rows) = tile_grid(page_w, page_h, tile_px);
    let t = tile_px as f32;
    let x0 = (view.x / t).floor().max(0.0) as u32;
    let y0 = (view.y / t).floor().max(0.0) as u32;
    let x1 = ((view.right() / t).ceil().max(0.0) as u32).min(cols);
    let y1 = ((view.bottom() / t).ceil().max(0.0) as u32).min(rows);
    let (cx, cy) = (view.x + view.w / 2.0, view.y + view.h / 2.0);
    let mut out = Vec::new();
    for ty in y0..y1 {
        for tx in x0..x1 {
            out.push((tx, ty));
        }
    }
    out.sort_by(|a, b| {
        let d = |p: &(u32, u32)| {
            let mx = (p.0 as f32 + 0.5) * t - cx;
            let my = (p.1 as f32 + 0.5) * t - cy;
            mx * mx + my * my
        };
        d(a).total_cmp(&d(b))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extent_rounds_and_never_hits_zero() {
        assert_eq!(pixel_extent(612.0, 1.0), 612);
        assert_eq!(pixel_extent(612.0, 1.5), 918);
        assert_eq!(pixel_extent(0.1, 0.1), 1);
    }

    #[test]
    fn grid_covers_partial_tiles() {
        assert_eq!(tile_grid(1024, 1024, 512), (2, 2));
        assert_eq!(tile_grid(1025, 10, 512), (3, 1));
    }

    #[test]
    fn view_selects_overlapping_tiles_centre_first() {
        let tiles = tiles_in_view(2048, 2048, 512, PixelRect::new(600.0, 600.0, 400.0, 400.0));
        assert_eq!(tiles.len(), 1);
        assert_eq!(tiles[0], (1, 1));
        let tiles = tiles_in_view(2048, 2048, 512, PixelRect::new(0.0, 0.0, 2048.0, 600.0));
        assert_eq!(tiles.len(), 8);
        // Centre of the view is around (1024, 300): tile (1,0) or (2,0) first.
        assert!(tiles[0].1 == 0 && (tiles[0].0 == 1 || tiles[0].0 == 2));
    }

    #[test]
    fn view_outside_page_gives_nothing() {
        let tiles = tiles_in_view(500, 500, 256, PixelRect::new(600.0, 0.0, 100.0, 100.0));
        assert!(tiles.is_empty());
    }
}
