//! The copy and cover tools. You draw a shaped selection on a page, then
//! either place a copy of it somewhere else (and resize it), or cover it
//! with a patch of clean background dragged from another spot. Everything
//! is kept in page points, so zooming in to line things up never moves them.

use egui::epaint::{Mesh, Vertex};
use egui::{Color32, CursorIcon, Pos2, Rect, Shape, Stroke, TextureHandle, TextureOptions, Vec2};
use pe_core::Rotation;
use pe_render::patch::{seam_width, tile, Patch};
use pe_render::{AreaShape, DocId, PageRect, RenderService};

/// What the selection is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AreaMode {
    /// Copy the selected piece and place it somewhere else.
    Copy,
    /// Hide the selected area under a patch taken from somewhere else.
    Cover,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ShapeKind {
    Rect,
    Round,
    Oval,
    Freehand,
}

impl ShapeKind {
    pub const ALL: [ShapeKind; 4] = [ShapeKind::Rect, ShapeKind::Round, ShapeKind::Oval, ShapeKind::Freehand];

    pub fn label(self) -> &'static str {
        match self {
            ShapeKind::Rect => "Rectangle",
            ShapeKind::Round => "Rounded rectangle",
            ShapeKind::Oval => "Oval",
            ShapeKind::Freehand => "Freehand",
        }
    }
}

/// Corner radius of the rounded rectangle, as a fraction of the shorter side.
const ROUND: f32 = 0.2;
/// Grab distance around a handle, in screen pixels.
pub(crate) const HANDLE_GRAB: f32 = 8.0;
/// Smallest selection, in points.
pub(crate) const MIN_SIDE: f32 = 2.0;

/// Where one page is on screen.
pub struct PageMap {
    pub min: Pos2,
    pub zoom: f32,
    /// Page size as shown (before view rotation).
    pub w: f32,
    pub h: f32,
    pub rot: Rotation,
}

impl PageMap {
    pub fn to_screen(&self, x: f32, y: f32) -> Pos2 {
        let (u, v) = self.rot.to_display(self.w, self.h, x, y);
        self.min + Vec2::new(u, v) * self.zoom
    }

    pub fn to_page(&self, p: Pos2) -> (f32, f32) {
        let d = (p - self.min) / self.zoom;
        self.rot.to_page(self.w, self.h, d.x, d.y)
    }

    pub(crate) fn clamp(&self, (x, y): (f32, f32)) -> (f32, f32) {
        (x.clamp(0.0, self.w), y.clamp(0.0, self.h))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Grab {
    SelMove,
    SelHandle(u8),
    PieceMove(usize),
    PieceHandle(usize, u8),
}

enum Stage {
    Drawing { start: (f32, f32), cur: (f32, f32), points: Vec<(f32, f32)> },
    Ready,
}

/// The most patches a cover can take.
pub const MAX_PATCHES: usize = 8;

pub struct AreaEdit {
    pub page: usize,
    pub mode: AreaMode,
    kind: ShapeKind,
    stage: Stage,
    /// The selection's rectangle: what is copied (Copy) or hidden (Cover).
    sel: PageRect,
    /// The freehand outline, as fractions of `sel`.
    poly: Vec<(f32, f32)>,
    /// Where the copy goes (Copy: one), or where the background patches
    /// come from (Cover: one or more, repeated across the area).
    pieces: Vec<PageRect>,
    /// What is being dragged, where the drag started, and the rectangle then.
    grab: Option<(Grab, (f32, f32), PageRect)>,
    /// The picture that will land, and what it was made from.
    preview: Option<Preview>,
}

/// The picture that will land, and what it was made from.
#[derive(PartialEq)]
struct PreviewKey {
    sources: Vec<PageRect>,
    size: (f32, f32),
    scale: f32,
    poly: Vec<(f32, f32)>,
    kind: ShapeKind,
    soft: f32,
}

struct Preview {
    key: PreviewKey,
    tex: TextureHandle,
}

impl AreaEdit {
    /// Starts drawing a selection at page point `at`.
    pub fn start(page: usize, mode: AreaMode, kind: ShapeKind, at: (f32, f32)) -> Self {
        AreaEdit {
            page,
            mode,
            kind,
            stage: Stage::Drawing { start: at, cur: at, points: vec![at] },
            sel: PageRect { x: at.0, y: at.1, w: 0.0, h: 0.0 },
            poly: Vec::new(),
            pieces: Vec::new(),
            grab: None,
            preview: None,
        }
    }

    /// Opens an area placed earlier for changing: the selection `sel` in
    /// `shape`, with the copy's place or the cover's patches in `pieces`.
    pub fn reopen(page: usize, mode: AreaMode, shape: &AreaShape, sel: PageRect, pieces: Vec<PageRect>) -> Self {
        let (kind, poly) = match shape {
            AreaShape::Rect => (ShapeKind::Rect, Vec::new()),
            AreaShape::RoundRect { .. } => (ShapeKind::Round, Vec::new()),
            AreaShape::Ellipse => (ShapeKind::Oval, Vec::new()),
            AreaShape::Polygon(p) => (ShapeKind::Freehand, p.clone()),
        };
        let pieces = if pieces.is_empty() { vec![PageRect { x: sel.x + sel.w + 12.0, ..sel }] } else { pieces };
        AreaEdit { page, mode, kind, stage: Stage::Ready, sel, poly, pieces, grab: None, preview: None }
    }

    /// The outline kind, for the shape picker.
    pub fn kind(&self) -> ShapeKind {
        self.kind
    }

    /// Changes the outline. A freehand outline cannot be made up, so a
    /// selection drawn as another shape keeps its shape then.
    pub fn set_kind(&mut self, kind: ShapeKind) {
        if kind == ShapeKind::Freehand && self.poly.is_empty() && self.is_ready() {
            return;
        }
        self.kind = kind;
        self.preview = None;
    }

    pub fn is_ready(&self) -> bool {
        matches!(self.stage, Stage::Ready)
    }

    pub fn is_dragging(&self) -> bool {
        self.grab.is_some() || matches!(self.stage, Stage::Drawing { .. })
    }

    pub fn shape(&self) -> AreaShape {
        match self.kind {
            ShapeKind::Rect => AreaShape::Rect,
            ShapeKind::Round => AreaShape::RoundRect { radius: ROUND },
            ShapeKind::Oval => AreaShape::Ellipse,
            ShapeKind::Freehand => AreaShape::Polygon(self.poly.clone()),
        }
    }

    /// Copy: the area copied from and the area it lands on.
    pub fn source_dest(&self) -> (PageRect, PageRect) {
        (self.sel, self.pieces.first().copied().unwrap_or(self.sel))
    }

    /// Cover: the area covered.
    pub fn area(&self) -> PageRect {
        self.sel
    }

    /// Cover: the background patches.
    pub fn patches(&self) -> &[PageRect] {
        &self.pieces
    }

    /// Cover: adds another patch below the last one, the same size.
    pub fn add_patch(&mut self, map: &PageMap) {
        let Some(&last) = self.pieces.last() else { return };
        if self.pieces.len() >= MAX_PATCHES {
            return;
        }
        let mut next = PageRect { y: last.y + last.h + 8.0, ..last };
        if next.y + next.h > map.h {
            next = PageRect { x: last.x + last.w + 8.0, y: last.y, ..last };
        }
        self.pieces.push(fit_page(map, next));
    }

    /// Cover: removes the last patch added, keeping at least one.
    pub fn remove_patch(&mut self) {
        if self.pieces.len() > 1 {
            self.pieces.pop();
        }
    }

    /// What a press at `pos` would grab.
    fn hit(&self, map: &PageMap, pos: Pos2) -> Option<Grab> {
        if !self.is_ready() {
            return None;
        }
        let near = |r: PageRect| handles(r).iter().position(|&(x, y)| map.to_screen(x, y).distance(pos) <= HANDLE_GRAB);
        let inside = |r: PageRect| {
            let (x, y) = map.to_page(pos);
            x >= r.x && x <= r.x + r.w && y >= r.y && y <= r.y + r.h
        };
        for (k, &r) in self.pieces.iter().enumerate().rev() {
            if let Some(i) = near(r) {
                return Some(Grab::PieceHandle(k, i as u8));
            }
            if inside(r) {
                return Some(Grab::PieceMove(k));
            }
        }
        if let Some(i) = near(self.sel) {
            return Some(Grab::SelHandle(i as u8));
        }
        inside(self.sel).then_some(Grab::SelMove)
    }

    /// The pointer to show over `pos`.
    pub fn cursor(&self, map: &PageMap, pos: Pos2) -> CursorIcon {
        match self.grab.map(|g| g.0).or_else(|| self.hit(map, pos)) {
            Some(Grab::SelMove | Grab::PieceMove(_)) => CursorIcon::Grab,
            Some(Grab::SelHandle(i) | Grab::PieceHandle(_, i)) => match i % 4 {
                0 => CursorIcon::ResizeNwSe,
                1 => CursorIcon::ResizeVertical,
                2 => CursorIcon::ResizeNeSw,
                _ => CursorIcon::ResizeHorizontal,
            },
            None => CursorIcon::Crosshair,
        }
    }

    /// A press at `pos`: grabs a handle or a piece. Returns false when it
    /// grabbed nothing (the caller then starts a new selection).
    pub fn press(&mut self, map: &PageMap, pos: Pos2) -> bool {
        match self.hit(map, pos) {
            Some(g) => {
                let r = match g {
                    Grab::SelMove | Grab::SelHandle(_) => self.sel,
                    Grab::PieceMove(k) | Grab::PieceHandle(k, _) => self.pieces[k],
                };
                self.grab = Some((g, map.to_page(pos), r));
                true
            }
            None => false,
        }
    }

    /// The pointer moved to `pos` with the button down. `free` (Shift) lets
    /// a corner change the shape's proportions.
    pub fn drag(&mut self, map: &PageMap, pos: Pos2, free: bool) {
        let at = map.clamp(map.to_page(pos));
        if let Stage::Drawing { start, cur, points } = &mut self.stage {
            *cur = at;
            if points.last().is_none_or(|&(x, y)| ((x - at.0).powi(2) + (y - at.1).powi(2)).sqrt() * map.zoom > 2.0) {
                points.push(at);
            }
            self.sel = rect_from(*start, at);
            return;
        }
        let Some((g, from, orig)) = self.grab else { return };
        let (dx, dy) = (at.0 - from.0, at.1 - from.1);
        let moved = fit_page(map, PageRect { x: orig.x + dx, y: orig.y + dy, ..orig });
        match g {
            Grab::SelMove => self.sel = moved,
            Grab::PieceMove(k) => self.pieces[k] = moved,
            Grab::SelHandle(i) => self.sel = resize(orig, i, dx, dy, !free && self.kind != ShapeKind::Rect),
            // A copy keeps its proportions; a patch is any size.
            Grab::PieceHandle(k, i) => self.pieces[k] = resize(orig, i, dx, dy, !free && self.mode == AreaMode::Copy),
        }
    }

    /// The button went up. Returns false when the selection drawn was too
    /// small to keep.
    pub fn release(&mut self) -> bool {
        self.grab = None;
        let Stage::Drawing { start, cur, points } = &self.stage else { return true };
        let (start, cur) = (*start, *cur);
        let sel = if self.kind == ShapeKind::Freehand {
            let (x0, y0, x1, y1) = points.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |a, &(x, y)| {
                (a.0.min(x), a.1.min(y), a.2.max(x), a.3.max(y))
            });
            PageRect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
        } else {
            rect_from(start, cur)
        };
        if sel.w < MIN_SIDE || sel.h < MIN_SIDE || (self.kind == ShapeKind::Freehand && points.len() < 3) {
            return false;
        }
        if self.kind == ShapeKind::Freehand {
            self.poly = points.iter().map(|&(x, y)| ((x - sel.x) / sel.w, (y - sel.y) / sel.h)).collect();
        }
        self.sel = sel;
        // The copy or patch starts just beside the selection. A patch the
        // size of the area covers it in one piece; a smaller one repeats.
        let gap = 12.0;
        self.pieces = vec![PageRect { x: sel.x + sel.w + gap, y: sel.y, ..sel }];
        self.stage = Stage::Ready;
        true
    }

    /// Draws the selection, the pieces and their handles, rendering the
    /// picture that will land when what it shows has changed. `soft` is the
    /// cover's soft edge, in points.
    pub fn draw(&mut self, painter: &egui::Painter, map: &PageMap, svc: &RenderService, doc: DocId, ppp: f32, soft: f32) {
        let blue = Color32::from_rgb(30, 110, 240);
        let orange = Color32::from_rgb(235, 120, 0);
        if let Stage::Drawing { start, cur, points } = &self.stage {
            let pts: Vec<(f32, f32)> = if self.kind == ShapeKind::Freehand {
                points.clone()
            } else {
                outline(self.kind, &[], rect_from(*start, *cur))
            };
            stroke_outline(painter, map, &pts, blue, self.kind == ShapeKind::Freehand);
            return;
        }
        let (sources, dest, soft) = match self.mode {
            AreaMode::Copy => (vec![self.sel], self.pieces[0], 0.0),
            AreaMode::Cover => (self.pieces.clone(), self.sel, soft),
        };
        let fitted = if self.mode == AreaMode::Copy { sources[0] } else { dest };
        let scale = (map.zoom * ppp).clamp(1.0, 4.0).min(900.0 / fitted.w.max(fitted.h).max(1.0));
        let key = PreviewKey { sources, size: (dest.w, dest.h), scale, poly: self.poly.clone(), kind: self.kind, soft };
        if self.preview.as_ref().is_none_or(|p| p.key != key)
            && let Some(img) = self.picture(&key, svc, doc)
        {
            let tex = painter.ctx().load_texture("area-preview", img, TextureOptions::LINEAR);
            self.preview = Some(Preview { key, tex });
        }
        if let Some(Preview { tex, .. }) = &self.preview {
            // The picture as it will land, turned with the view.
            let corners = [(dest.x, dest.y), (dest.x + dest.w, dest.y), (dest.x + dest.w, dest.y + dest.h), (dest.x, dest.y + dest.h)];
            let uvs = [Pos2::new(0.0, 0.0), Pos2::new(1.0, 0.0), Pos2::new(1.0, 1.0), Pos2::new(0.0, 1.0)];
            let mut mesh = Mesh::with_texture(tex.id());
            for (c, uv) in corners.iter().zip(uvs) {
                mesh.vertices.push(Vertex { pos: map.to_screen(c.0, c.1), uv, color: Color32::WHITE });
            }
            mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
            painter.add(Shape::mesh(mesh));
        }
        let sel_pts = outline(self.kind, &self.poly, self.sel);
        stroke_outline(painter, map, &sel_pts, blue, true);
        draw_handles(painter, map, self.sel, blue);
        match self.mode {
            AreaMode::Copy => {
                let piece = self.pieces[0];
                stroke_outline(painter, map, &outline(self.kind, &self.poly, piece), orange, true);
                draw_handles(painter, map, piece, orange);
            }
            AreaMode::Cover => {
                let many = self.pieces.len() > 1;
                for (k, &piece) in self.pieces.iter().enumerate() {
                    stroke_outline(painter, map, &outline(ShapeKind::Rect, &[], piece), orange, true);
                    draw_handles(painter, map, piece, orange);
                    let c = map.to_screen(piece.x + piece.w / 2.0, piece.y + piece.h / 2.0);
                    let label = if many { format!("patch {}", k + 1) } else { "patch".to_owned() };
                    painter.text(c, egui::Align2::CENTER_CENTER, label, egui::FontId::proportional(11.0), orange);
                }
            }
        }
    }

    /// The picture that will land: the copied area (Copy) or the patches
    /// repeated across the area (Cover), cut to the shape.
    fn picture(&self, key: &PreviewKey, svc: &RenderService, doc: DocId) -> Option<egui::ColorImage> {
        let scale = key.scale;
        let (w, h, mut pixels) = match self.mode {
            AreaMode::Copy => {
                let img = svc.render_area(doc, self.page, key.sources[0], scale).ok()?;
                (img.width as usize, img.height as usize, img.pixels)
            }
            AreaMode::Cover => {
                let (dw, dh) = key.size;
                let mut renders = Vec::new();
                for r in &key.sources {
                    let r = PageRect { w: r.w.min(dw), h: r.h.min(dh), ..*r };
                    renders.push(svc.render_area(doc, self.page, r, scale).ok()?);
                }
                let list: Vec<Patch> = renders.iter().map(|i| Patch { width: i.width as usize, height: i.height as usize, pixels: &i.pixels }).collect();
                let (w, h) = ((dw * scale).ceil().max(1.0) as usize, (dh * scale).ceil().max(1.0) as usize);
                let seam = (seam_width(key.soft) * scale).round() as usize;
                (w, h, tile(&list, w, h, seam))
            }
        };
        let shape = self.shape();
        for y in 0..h {
            for x in 0..w {
                let c = shape.coverage(x as f32 + 0.5, y as f32 + 0.5, w as f32, h as f32, key.soft * scale);
                pixels[(y * w + x) * 4 + 3] = (c * 255.0) as u8;
            }
        }
        Some(egui::ColorImage::from_rgba_unmultiplied([w, h], &pixels))
    }

    /// Where to put the bar with the Place and Cancel buttons: under the
    /// lowest of the rectangles.
    pub fn bar_anchor(&self, map: &PageMap) -> Pos2 {
        let pts = std::iter::once(self.sel)
            .chain(self.pieces.iter().copied())
            .flat_map(handles)
            .map(|(x, y)| map.to_screen(x, y))
            .collect::<Vec<_>>();
        let bottom = pts.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        let left = pts.iter().map(|p| p.x).fold(f32::MAX, f32::min);
        Pos2::new(left, bottom + 10.0)
    }
}

/// `r` moved, unchanged in size, to lie on the page.
pub(crate) fn fit_page(map: &PageMap, r: PageRect) -> PageRect {
    PageRect { x: r.x.clamp(0.0, (map.w - r.w).max(0.0)), y: r.y.clamp(0.0, (map.h - r.h).max(0.0)), ..r }
}

fn rect_from(a: (f32, f32), b: (f32, f32)) -> PageRect {
    PageRect { x: a.0.min(b.0), y: a.1.min(b.1), w: (a.0 - b.0).abs(), h: (a.1 - b.1).abs() }
}

/// The eight handles, clockwise from the top-left corner.
pub(crate) fn handles(r: PageRect) -> [(f32, f32); 8] {
    let (x0, y0, x1, y1) = (r.x, r.y, r.x + r.w, r.y + r.h);
    let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    [(x0, y0), (cx, y0), (x1, y0), (x1, cy), (x1, y1), (cx, y1), (x0, y1), (x0, cy)]
}

/// Moves handle `i` of `r` by `(dx, dy)`. Corners keep the proportions
/// when `keep` is set; the opposite side or corner stays put.
pub(crate) fn resize(r: PageRect, i: u8, dx: f32, dy: f32, keep: bool) -> PageRect {
    let (mut x0, mut y0, mut x1, mut y1) = (r.x, r.y, r.x + r.w, r.y + r.h);
    let (left, top, right, bottom) = match i {
        0 => (true, true, false, false),
        1 => (false, true, false, false),
        2 => (false, true, true, false),
        3 => (false, false, true, false),
        4 => (false, false, true, true),
        5 => (false, false, false, true),
        6 => (true, false, false, true),
        _ => (true, false, false, false),
    };
    let corner = (left || right) && (top || bottom);
    let (mut dx, mut dy) = (dx, dy);
    if corner && keep && r.w > 0.0 && r.h > 0.0 {
        // Follow whichever way the pointer moved more, keeping the ratio.
        let sx = if left { -dx } else { dx } / r.w;
        let sy = if top { -dy } else { dy } / r.h;
        let s = if sx.abs() > sy.abs() { sx } else { sy };
        dx = s * r.w * if left { -1.0 } else { 1.0 };
        dy = s * r.h * if top { -1.0 } else { 1.0 };
    }
    if left {
        x0 = (x0 + dx).min(x1 - MIN_SIDE);
    }
    if right {
        x1 = (x1 + dx).max(x0 + MIN_SIDE);
    }
    if top {
        y0 = (y0 + dy).min(y1 - MIN_SIDE);
    }
    if bottom {
        y1 = (y1 + dy).max(y0 + MIN_SIDE);
    }
    PageRect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
}

/// Points around a shape fitted to `r`, in page points.
fn outline(kind: ShapeKind, poly: &[(f32, f32)], r: PageRect) -> Vec<(f32, f32)> {
    let (x0, y0, x1, y1) = (r.x, r.y, r.x + r.w, r.y + r.h);
    match kind {
        ShapeKind::Rect => vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)],
        ShapeKind::Oval => (0..64)
            .map(|i| {
                let t = i as f32 / 64.0 * std::f32::consts::TAU;
                (r.x + r.w / 2.0 * (1.0 + t.cos()), r.y + r.h / 2.0 * (1.0 + t.sin()))
            })
            .collect(),
        ShapeKind::Round => {
            let rad = ROUND * r.w.min(r.h);
            let mut pts = Vec::new();
            for (cx, cy, a0) in [(x1 - rad, y0 + rad, -90.0f32), (x1 - rad, y1 - rad, 0.0), (x0 + rad, y1 - rad, 90.0), (x0 + rad, y0 + rad, 180.0)] {
                for k in 0..=8 {
                    let a = (a0 + k as f32 * 90.0 / 8.0).to_radians();
                    pts.push((cx + rad * a.cos(), cy + rad * a.sin()));
                }
            }
            pts
        }
        ShapeKind::Freehand => poly.iter().map(|&(u, v)| (r.x + u * r.w, r.y + v * r.h)).collect(),
    }
}

pub(crate) fn stroke_outline(painter: &egui::Painter, map: &PageMap, pts: &[(f32, f32)], color: Color32, closed: bool) {
    if pts.len() < 2 {
        return;
    }
    let screen: Vec<Pos2> = pts.iter().map(|&(x, y)| map.to_screen(x, y)).collect();
    let line = |w: f32, c: Color32| {
        if closed { Shape::closed_line(screen.clone(), Stroke::new(w, c)) } else { Shape::line(screen.clone(), Stroke::new(w, c)) }
    };
    painter.add(line(3.5, Color32::from_white_alpha(200)));
    painter.add(line(1.5, color));
}

pub(crate) fn draw_handles(painter: &egui::Painter, map: &PageMap, r: PageRect, color: Color32) {
    for (x, y) in handles(r) {
        let c = map.to_screen(x, y);
        let sq = Rect::from_center_size(c, Vec2::splat(7.0));
        painter.rect_filled(sq, 1.0, Color32::WHITE);
        painter.rect_stroke(sq, 1.0, Stroke::new(1.5, color), egui::StrokeKind::Inside);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corners_keep_proportions_and_sides_do_not() {
        let r = PageRect { x: 10.0, y: 10.0, w: 100.0, h: 50.0 };
        let big = resize(r, 4, 100.0, 10.0, true);
        assert_eq!((big.x, big.y, big.w, big.h), (10.0, 10.0, 200.0, 100.0));
        let wide = resize(r, 3, 30.0, 99.0, true);
        assert_eq!((wide.w, wide.h), (130.0, 50.0));
        let free = resize(r, 0, -10.0, 5.0, false);
        assert_eq!((free.x, free.y, free.w, free.h), (0.0, 15.0, 110.0, 45.0));
        // Dragging past the opposite side stops at the smallest size.
        let flat = resize(r, 5, 0.0, -500.0, false);
        assert_eq!(flat.h, MIN_SIDE);
    }

    #[test]
    fn a_drawn_selection_gets_a_piece_beside_it() {
        let map = PageMap { min: Pos2::ZERO, zoom: 2.0, w: 600.0, h: 800.0, rot: Rotation::NONE };
        let mut a = AreaEdit::start(0, AreaMode::Copy, ShapeKind::Oval, (50.0, 60.0));
        a.drag(&map, Pos2::new(300.0, 220.0), false);
        assert!(a.release());
        assert_eq!(a.sel, PageRect { x: 50.0, y: 60.0, w: 100.0, h: 50.0 });
        assert_eq!(a.pieces, vec![PageRect { x: 162.0, y: 60.0, w: 100.0, h: 50.0 }]);
        // Zooming changes nothing on the page: the same page point is grabbed.
        let zoomed = PageMap { zoom: 4.0, ..map };
        assert!(a.press(&zoomed, zoomed.to_screen(200.0, 80.0)));
        a.drag(&zoomed, zoomed.to_screen(300.0, 280.0), false);
        a.release();
        assert_eq!(a.pieces, vec![PageRect { x: 262.0, y: 260.0, w: 100.0, h: 50.0 }]);
        let (src, dest) = a.source_dest();
        assert_eq!((src, dest), (a.sel, a.pieces[0]));
    }

    #[test]
    fn cover_patches_are_any_size_and_more_can_be_added() {
        let map = PageMap { min: Pos2::ZERO, zoom: 1.0, w: 600.0, h: 800.0, rot: Rotation::NONE };
        let mut a = AreaEdit::start(0, AreaMode::Cover, ShapeKind::Rect, (10.0, 10.0));
        a.drag(&map, Pos2::new(210.0, 50.0), false);
        assert!(a.release());
        assert_eq!(a.patches(), &[PageRect { x: 222.0, y: 10.0, w: 200.0, h: 40.0 }]);
        // Shrinking the patch leaves the area as it is; the patch repeats.
        assert!(a.press(&map, map.to_screen(422.0, 50.0)), "the patch's bottom-right handle");
        a.drag(&map, map.to_screen(262.0, 30.0), false);
        a.release();
        assert_eq!(a.patches()[0], PageRect { x: 222.0, y: 10.0, w: 40.0, h: 20.0 });
        assert_eq!(a.area(), PageRect { x: 10.0, y: 10.0, w: 200.0, h: 40.0 });
        a.add_patch(&map);
        assert_eq!(a.patches()[1], PageRect { x: 222.0, y: 38.0, w: 40.0, h: 20.0 });
        a.remove_patch();
        a.remove_patch();
        assert_eq!(a.patches().len(), 1, "one patch always stays");
    }

    #[test]
    fn a_tiny_or_empty_selection_is_dropped() {
        let map = PageMap { min: Pos2::ZERO, zoom: 1.0, w: 600.0, h: 800.0, rot: Rotation::NONE };
        let mut a = AreaEdit::start(0, AreaMode::Copy, ShapeKind::Freehand, (10.0, 10.0));
        a.drag(&map, Pos2::new(11.0, 11.0), false);
        assert!(!a.release());
    }
}
