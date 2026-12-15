//! Placing a picture or a signature: a box on a page showing what will
//! land, which you drag into place and resize by its handles. Like the copy
//! and cover tools, everything is kept in page points, so zooming in to line
//! it up never moves it.

use crate::area::{HANDLE_GRAB, PageMap, draw_handles, fit_page, handles, resize, stroke_outline};
use egui::epaint::{Mesh, Vertex};
use egui::{Color32, CursorIcon, Pos2, Shape, Stroke, TextureHandle, TextureOptions};
use pe_render::stamp::{decode_picture, rasterize_ink};
use pe_render::{EditOp, PageRect};
use std::sync::Arc;

/// What is being placed.
#[derive(Clone, Debug, PartialEq)]
pub enum Stamp {
    /// A PNG or JPEG file; `aspect` is its width over its height.
    Picture { data: Arc<Vec<u8>>, aspect: f32 },
    /// A drawn or typed mark, as [`EditOp::AddInk`] has it.
    Ink { strokes: Vec<Vec<(f32, f32)>>, aspect: f32, pen: f32, color: [u8; 3], filled: bool },
}

impl Stamp {
    pub fn aspect(&self) -> f32 {
        match self {
            Stamp::Picture { aspect, .. } | Stamp::Ink { aspect, .. } => aspect.clamp(0.01, 100.0),
        }
    }

    /// The change that adds it to `page` over `rect`.
    pub fn op(&self, page: usize, rect: PageRect) -> EditOp {
        match self {
            Stamp::Picture { data, .. } => EditOp::AddImage { page, rect, data: data.as_ref().clone() },
            Stamp::Ink { strokes, pen, color, filled, .. } => {
                EditOp::AddInk { page, rect, strokes: strokes.clone(), pen: *pen, color: *color, filled: *filled }
            }
        }
    }

    /// What an earlier change placed, and where.
    pub fn from_op(op: &EditOp) -> Option<(usize, PageRect, Stamp)> {
        match op {
            EditOp::AddImage { page, rect, data } => {
                Some((*page, *rect, Stamp::Picture { data: Arc::new(data.clone()), aspect: rect.w / rect.h.max(0.01) }))
            }
            EditOp::AddInk { page, rect, strokes, pen, color, filled } => Some((
                *page,
                *rect,
                Stamp::Ink { strokes: strokes.clone(), aspect: rect.w / rect.h.max(0.01), pen: *pen, color: *color, filled: *filled },
            )),
            _ => None,
        }
    }
}

/// What it is, for the words on the bar.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StampKind {
    Picture,
    Signature,
    Initials,
}

impl StampKind {
    pub fn noun(self) -> &'static str {
        match self {
            StampKind::Picture => "picture",
            StampKind::Signature => "signature",
            StampKind::Initials => "initials",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Grab {
    Move,
    Handle(u8),
}

/// The picture shown while placing, and what it was drawn for.
struct Preview {
    key: (usize, usize, [u8; 3]),
    tex: TextureHandle,
}

pub struct Placer {
    pub page: usize,
    pub rect: PageRect,
    pub stamp: Stamp,
    pub kind: StampKind,
    grab: Option<(Grab, (f32, f32), PageRect)>,
    preview: Option<Preview>,
}

/// Longest side of a picture's preview, in pixels.
const PREVIEW_MAX: usize = 1600;

impl Placer {
    pub fn new(page: usize, rect: PageRect, stamp: Stamp, kind: StampKind) -> Self {
        Placer { page, rect, stamp, kind, grab: None, preview: None }
    }

    /// A box for `stamp` `height` points high (at most `max_w` wide)
    /// centred on page point `at`, kept on the page.
    pub fn centred(page: usize, map: &PageMap, at: (f32, f32), stamp: Stamp, kind: StampKind, height: f32, max_w: f32) -> Self {
        let a = stamp.aspect();
        let (mut w, mut h) = (height * a, height);
        if w > max_w {
            (w, h) = (max_w, max_w / a);
        }
        if h > map.h * 0.9 {
            (w, h) = (map.h * 0.9 * a, map.h * 0.9);
        }
        let rect = fit_page(map, PageRect { x: at.0 - w / 2.0, y: at.1 - h / 2.0, w, h });
        Placer::new(page, rect, stamp, kind)
    }

    pub fn is_dragging(&self) -> bool {
        self.grab.is_some()
    }

    /// Changes what is placed, keeping the box's height and middle.
    pub fn set_stamp(&mut self, stamp: Stamp) {
        let (cx, h) = (self.rect.x + self.rect.w / 2.0, self.rect.h);
        let w = h * stamp.aspect();
        self.rect = PageRect { x: cx - w / 2.0, w, ..self.rect };
        self.stamp = stamp;
        self.preview = None;
    }

    /// The ink's colour, for drawn and typed marks.
    pub fn color_mut(&mut self) -> Option<&mut [u8; 3]> {
        match &mut self.stamp {
            Stamp::Ink { color, .. } => Some(color),
            Stamp::Picture { .. } => None,
        }
    }

    /// The pen's width in points, for drawn marks.
    pub fn pen_points(&self) -> Option<f32> {
        match &self.stamp {
            Stamp::Ink { pen, filled: false, .. } => Some(pen * self.rect.h),
            _ => None,
        }
    }

    pub fn set_pen_points(&mut self, points: f32) {
        let h = self.rect.h.max(0.01);
        if let Stamp::Ink { pen, filled: false, .. } = &mut self.stamp {
            *pen = (points / h).clamp(0.001, 0.5);
        }
    }

    fn hit(&self, map: &PageMap, pos: Pos2) -> Option<Grab> {
        if let Some(i) = handles(self.rect).iter().position(|&(x, y)| map.to_screen(x, y).distance(pos) <= HANDLE_GRAB) {
            return Some(Grab::Handle(i as u8));
        }
        self.rect.contains(map.to_page(pos).0, map.to_page(pos).1).then_some(Grab::Move)
    }

    /// The pointer to show over `pos` on its page.
    pub fn cursor(&self, map: &PageMap, pos: Pos2) -> CursorIcon {
        match self.grab.map(|g| g.0).or_else(|| self.hit(map, pos)) {
            Some(Grab::Move) => CursorIcon::Grab,
            Some(Grab::Handle(i)) => match i % 4 {
                0 => CursorIcon::ResizeNwSe,
                1 => CursorIcon::ResizeVertical,
                2 => CursorIcon::ResizeNeSw,
                _ => CursorIcon::ResizeHorizontal,
            },
            None => CursorIcon::Crosshair,
        }
    }

    /// A press at `pos` on this page: grabs the box or a handle. Returns
    /// false when the press missed it.
    pub fn press(&mut self, map: &PageMap, pos: Pos2) -> bool {
        match self.hit(map, pos) {
            Some(g) => {
                self.grab = Some((g, map.to_page(pos), self.rect));
                true
            }
            None => false,
        }
    }

    /// Moves the box so its middle is at page point `at` on page `page`.
    pub fn move_to(&mut self, page: usize, map: &PageMap, at: (f32, f32)) {
        self.page = page;
        let r = PageRect { x: at.0 - self.rect.w / 2.0, y: at.1 - self.rect.h / 2.0, ..self.rect };
        self.rect = fit_page(map, r);
    }

    /// The pointer moved to `pos` with the button down. The box keeps its
    /// proportions unless `free` (Shift).
    pub fn drag(&mut self, map: &PageMap, pos: Pos2, free: bool) {
        let Some((g, from, orig)) = self.grab else { return };
        let at = map.clamp(map.to_page(pos));
        let (dx, dy) = (at.0 - from.0, at.1 - from.1);
        self.rect = match g {
            Grab::Move => fit_page(map, PageRect { x: orig.x + dx, y: orig.y + dy, ..orig }),
            Grab::Handle(i) => resize(orig, i, dx, dy, !free),
        };
        if free && let Stamp::Picture { aspect, .. } | Stamp::Ink { aspect, .. } = &mut self.stamp {
            *aspect = self.rect.w / self.rect.h.max(0.01);
        }
    }

    pub fn release(&mut self) {
        self.grab = None;
    }

    /// Draws what will land, its outline and its handles.
    pub fn draw(&mut self, painter: &egui::Painter, map: &PageMap) {
        let r = self.rect;
        let corners = [(r.x, r.y), (r.x + r.w, r.y), (r.x + r.w, r.y + r.h), (r.x, r.y + r.h)];
        match &self.stamp {
            Stamp::Ink { strokes, pen, color, filled: false, .. } => {
                let c = Color32::from_rgb(color[0], color[1], color[2]);
                let width = (pen * r.h * map.zoom).max(1.0);
                for s in strokes {
                    let pts: Vec<Pos2> = s.iter().map(|&(u, v)| map.to_screen(r.x + u * r.w, r.y + v * r.h)).collect();
                    if pts.len() == 1 {
                        painter.circle_filled(pts[0], width / 2.0, c);
                    } else {
                        painter.add(Shape::line(pts, Stroke::new(width, c)));
                    }
                }
            }
            _ => {
                let size_px = |side: f32| (side * map.zoom).round().clamp(1.0, 2400.0) as usize;
                let key = match &self.stamp {
                    Stamp::Ink { color, .. } => (size_px(r.w), size_px(r.h), *color),
                    Stamp::Picture { .. } => (0, 0, [0; 3]),
                };
                if self.preview.as_ref().is_none_or(|p| p.key != key)
                    && let Some(img) = self.picture(key)
                {
                    let tex = painter.ctx().load_texture("place-preview", img, TextureOptions::LINEAR);
                    self.preview = Some(Preview { key, tex });
                }
                if let Some(p) = &self.preview {
                    let uvs = [Pos2::new(0.0, 0.0), Pos2::new(1.0, 0.0), Pos2::new(1.0, 1.0), Pos2::new(0.0, 1.0)];
                    let mut mesh = Mesh::with_texture(p.tex.id());
                    for (c, uv) in corners.iter().zip(uvs) {
                        mesh.vertices.push(Vertex { pos: map.to_screen(c.0, c.1), uv, color: Color32::WHITE });
                    }
                    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
                    painter.add(Shape::mesh(mesh));
                }
            }
        }
        let orange = Color32::from_rgb(235, 120, 0);
        stroke_outline(painter, map, &corners, orange, true);
        draw_handles(painter, map, r, orange);
    }

    /// The preview picture: the picture itself (made smaller when big), or
    /// typed outlines drawn at the size shown.
    fn picture(&self, (w, h, color): (usize, usize, [u8; 3])) -> Option<egui::ColorImage> {
        match &self.stamp {
            Stamp::Picture { data, .. } => {
                let pic = decode_picture(data).ok()?;
                let (pw, ph) = (pic.width as usize, pic.height as usize);
                let s = PREVIEW_MAX as f32 / pw.max(ph) as f32;
                if s >= 1.0 {
                    return Some(egui::ColorImage::from_rgba_unmultiplied([pw, ph], &pic.rgba));
                }
                let (w, h) = (((pw as f32 * s) as usize).max(1), ((ph as f32 * s) as usize).max(1));
                Some(egui::ColorImage::from_rgba_unmultiplied([w, h], &shrink(&pic.rgba, pw, ph, w, h)))
            }
            Stamp::Ink { strokes, pen, filled, .. } => {
                let px = rasterize_ink(strokes, *pen, *filled, color, w, h);
                Some(egui::ColorImage::from_rgba_unmultiplied([w, h], &px))
            }
        }
    }

    /// Where to put the bar with the Place and Cancel buttons: under the box.
    /// Where the Place and Cancel bar goes: under the box, or above it when
    /// there is no room for the bar (`bar_height` tall) below it in `view`.
    pub fn bar_anchor(&self, map: &PageMap, view: egui::Rect, bar_height: f32) -> (Pos2, egui::Align2) {
        let pts: Vec<Pos2> = handles(self.rect).iter().map(|&(x, y)| map.to_screen(x, y)).collect();
        let top = pts.iter().map(|p| p.y).fold(f32::MAX, f32::min);
        let bottom = pts.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        let left = pts.iter().map(|p| p.x).fold(f32::MAX, f32::min).max(view.left());
        if bottom + 10.0 + bar_height > view.bottom() && top - 10.0 - bar_height > view.top() {
            (Pos2::new(left, top - 10.0), egui::Align2::LEFT_BOTTOM)
        } else {
            (Pos2::new(left, bottom + 10.0), egui::Align2::LEFT_TOP)
        }
    }
}

/// An RGBA picture `sw` × `sh` made `w` × `h` (smaller) by averaging boxes
/// of pixels.
fn shrink(rgba: &[u8], sw: usize, sh: usize, w: usize, h: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        let (y0, y1) = (y * sh / h, ((y + 1) * sh / h).max(y * sh / h + 1));
        for x in 0..w {
            let (x0, x1) = (x * sw / w, ((x + 1) * sw / w).max(x * sw / w + 1));
            let mut acc = [0u32; 4];
            for yy in y0..y1 {
                for xx in x0..x1 {
                    for (k, a) in acc.iter_mut().enumerate() {
                        *a += rgba[(yy * sw + xx) * 4 + k] as u32;
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            out.extend(acc.iter().map(|a| (a / n) as u8));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use pe_core::Rotation;

    fn ink() -> Stamp {
        Stamp::Ink { strokes: vec![vec![(0.0, 0.5), (1.0, 0.5)]], aspect: 4.0, pen: 0.05, color: [0, 0, 0], filled: false }
    }

    #[test]
    fn a_box_starts_centred_and_keeps_its_proportions() {
        let map = PageMap { min: Pos2::ZERO, zoom: 2.0, w: 600.0, h: 800.0, rot: Rotation::NONE };
        let mut p = Placer::centred(0, &map, (300.0, 400.0), ink(), StampKind::Signature, 40.0, 270.0);
        assert_eq!(p.rect, PageRect { x: 220.0, y: 380.0, w: 160.0, h: 40.0 });
        // The bottom-right corner, dragged right, grows both sides alike.
        assert!(p.press(&map, map.to_screen(380.0, 420.0)));
        p.drag(&map, map.to_screen(420.0, 420.0), false);
        p.release();
        assert_eq!((p.rect.w, p.rect.h), (200.0, 50.0));
        assert_eq!(p.pen_points(), Some(2.5), "the pen grows with the box");
        // Dragging the middle moves it; the page edge stops it.
        assert!(p.press(&map, map.to_screen(300.0, 400.0)));
        p.drag(&map, map.to_screen(-500.0, 400.0), false);
        p.release();
        assert_eq!(p.rect.x, 0.0);
        // A press beside it grabs nothing.
        assert!(!p.press(&map, map.to_screen(590.0, 20.0)));
    }

    #[test]
    fn a_wide_mark_is_fitted_to_the_width_given_and_the_op_matches() {
        let map = PageMap { min: Pos2::ZERO, zoom: 1.0, w: 600.0, h: 800.0, rot: Rotation::NONE };
        let p = Placer::centred(2, &map, (590.0, 10.0), ink(), StampKind::Initials, 100.0, 200.0);
        assert_eq!((p.rect.w, p.rect.h), (200.0, 50.0));
        assert_eq!((p.rect.x, p.rect.y), (400.0, 0.0), "kept on the page");
        let op = p.stamp.op(p.page, p.rect);
        let (page, rect, back) = Stamp::from_op(&op).unwrap();
        assert_eq!((page, rect), (2, p.rect));
        assert_eq!(back, ink());
    }
}
