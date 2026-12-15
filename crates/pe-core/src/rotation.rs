//! View rotation in quarter turns, and the coordinate maps that go with it.
//!
//! Page coordinates are always in points with the origin at the top-left of
//! the *unrotated* page (y down). Display coordinates are the same, but for
//! the page as shown after rotating it clockwise by `quarter_turns * 90°`.

/// Clockwise view rotation, in quarter turns (0..=3).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Rotation(u8);

impl Rotation {
    pub const NONE: Rotation = Rotation(0);

    pub fn from_quarter_turns(q: i32) -> Self {
        Rotation(q.rem_euclid(4) as u8)
    }

    pub fn quarter_turns(self) -> u8 {
        self.0
    }

    pub fn degrees(self) -> u32 {
        self.0 as u32 * 90
    }

    pub fn clockwise(self) -> Self {
        Self::from_quarter_turns(self.0 as i32 + 1)
    }

    pub fn counter_clockwise(self) -> Self {
        Self::from_quarter_turns(self.0 as i32 - 1)
    }

    /// True for 90° and 270°, where width and height swap.
    pub fn swaps_axes(self) -> bool {
        self.0 % 2 == 1
    }

    /// Size of a `w` x `h` page as displayed.
    pub fn size(self, w: f32, h: f32) -> (f32, f32) {
        if self.swaps_axes() { (h, w) } else { (w, h) }
    }

    /// Maps a point on the unrotated page (size `w` x `h`) to the displayed page.
    pub fn to_display(self, w: f32, h: f32, x: f32, y: f32) -> (f32, f32) {
        match self.0 {
            1 => (h - y, x),
            2 => (w - x, h - y),
            3 => (y, w - x),
            _ => (x, y),
        }
    }

    /// Maps a point on the displayed page back to the unrotated page (size `w` x `h`).
    pub fn to_page(self, w: f32, h: f32, u: f32, v: f32) -> (f32, f32) {
        match self.0 {
            1 => (v, h - u),
            2 => (w - u, h - v),
            3 => (w - v, u),
            _ => (u, v),
        }
    }

    /// Maps the rectangle `(x, y, rw, rh)` on the unrotated page to the
    /// displayed page, returned as `(x, y, width, height)`.
    pub fn rect_to_display(self, w: f32, h: f32, rect: (f32, f32, f32, f32)) -> (f32, f32, f32, f32) {
        let (x, y, rw, rh) = rect;
        let (ax, ay) = self.to_display(w, h, x, y);
        let (bx, by) = self.to_display(w, h, x + rw, y + rh);
        (ax.min(bx), ay.min(by), (ax - bx).abs(), (ay - by).abs())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_sizes() {
        let (w, h) = (612.0, 792.0);
        for q in 0..4 {
            let r = Rotation::from_quarter_turns(q);
            let (dw, dh) = r.size(w, h);
            let (u, v) = r.to_display(w, h, 100.0, 50.0);
            assert!((0.0..=dw).contains(&u) && (0.0..=dh).contains(&v));
            let (x, y) = r.to_page(w, h, u, v);
            assert!((x - 100.0).abs() < 1e-3 && (y - 50.0).abs() < 1e-3, "q={q}");
        }
        assert_eq!(Rotation::from_quarter_turns(-1).quarter_turns(), 3);
        assert_eq!(Rotation::NONE.counter_clockwise().degrees(), 270);
    }

    #[test]
    fn quarter_turn_moves_top_left_to_top_right() {
        // Rotating clockwise puts the page's top-left corner at the top-right.
        let r = Rotation::from_quarter_turns(1);
        assert_eq!(r.to_display(612.0, 792.0, 0.0, 0.0), (792.0, 0.0));
        let rect = r.rect_to_display(612.0, 792.0, (0.0, 0.0, 10.0, 20.0));
        assert_eq!(rect, (772.0, 0.0, 20.0, 10.0));
    }
}
