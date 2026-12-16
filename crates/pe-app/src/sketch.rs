//! The Draw tool: freehand pen and highlighter, lines, arrows, rectangles
//! and ovals drawn with the mouse or a pen, and an eraser for them. Each
//! finished stroke or shape goes onto the page as its own change, so Undo
//! takes back the last one. Points are kept in page points, as shown.

use crate::area::PageMap;
use egui::{Color32, Pos2, Stroke};
use pe_render::PageRect;
use pe_render::draw::{Shape, ShapeKind, arrow_head, line_ends};

/// What a drag with the Draw tool makes.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum DrawMode {
    #[default]
    Pen,
    Highlighter,
    Line,
    Arrow,
    Rect,
    Oval,
    Eraser,
}

impl DrawMode {
    pub const ALL: [DrawMode; 7] =
        [DrawMode::Pen, DrawMode::Highlighter, DrawMode::Line, DrawMode::Arrow, DrawMode::Rect, DrawMode::Oval, DrawMode::Eraser];

    pub fn label(self) -> &'static str {
        match self {
            DrawMode::Pen => "Pen",
            DrawMode::Highlighter => "Highlighter",
            DrawMode::Line => "Line",
            DrawMode::Arrow => "Arrow",
            DrawMode::Rect => "Rectangle",
            DrawMode::Oval => "Oval",
            DrawMode::Eraser => "Eraser",
        }
    }

    pub fn icon(self) -> &'static str {
        use crate::theme::icon;
        match self {
            DrawMode::Pen => icon::PEN,
            DrawMode::Highlighter => icon::HIGHLIGHTER,
            DrawMode::Line => icon::LINE_SEGMENT,
            DrawMode::Arrow => icon::ARROW_UP_RIGHT,
            DrawMode::Rect => icon::RECTANGLE,
            DrawMode::Oval => icon::CIRCLE,
            DrawMode::Eraser => icon::ERASER,
        }
    }

    /// Whether it draws a closed shape that can be filled.
    pub fn fillable(self) -> bool {
        matches!(self, DrawMode::Rect | DrawMode::Oval)
    }

    /// Whether its line can be dashed.
    pub fn dashable(self) -> bool {
        matches!(self, DrawMode::Line | DrawMode::Arrow | DrawMode::Rect | DrawMode::Oval)
    }
}

/// How new strokes and shapes look.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct DrawStyle {
    pub color: [u8; 3],
    pub fill: Option<[u8; 3]>,
    pub width: f32,
    pub opacity: f32,
    pub dashed: bool,
}

/// The Draw tool's state: the mode, the looks it remembers, and the stroke
/// being drawn.
pub struct Sketch {
    pub mode: DrawMode,
    /// For the pen, lines and shapes.
    pub style: DrawStyle,
    /// For the highlighter.
    pub marker: DrawStyle,
    /// The stroke or shape being drawn: its page and its points so far.
    live: Option<(usize, Vec<(f32, f32)>)>,
}

impl Default for Sketch {
    fn default() -> Self {
        Sketch {
            mode: DrawMode::Pen,
            style: DrawStyle { color: [20, 60, 200], fill: None, width: 2.0, opacity: 1.0, dashed: false },
            marker: DrawStyle { color: [255, 225, 0], fill: None, width: 14.0, opacity: 0.5, dashed: false },
            live: None,
        }
    }
}

impl Sketch {
    /// The look the current mode uses.
    pub fn style_mut(&mut self) -> &mut DrawStyle {
        if self.mode == DrawMode::Highlighter { &mut self.marker } else { &mut self.style }
    }

    pub fn is_drawing(&self) -> bool {
        self.live.is_some()
    }

    pub fn cancel(&mut self) {
        self.live = None;
    }

    /// The page being drawn on, if a stroke or shape is under way.
    pub fn live_page(&self) -> Option<usize> {
        self.live.as_ref().map(|(p, _)| *p)
    }

    /// The button went down at `at` on `page`.
    pub fn press(&mut self, page: usize, at: (f32, f32)) {
        if self.mode != DrawMode::Eraser {
            self.live = Some((page, vec![at]));
        }
    }

    /// The pointer moved to `at` with the button down. Points closer than
    /// `step` to the last one are skipped.
    pub fn drag(&mut self, at: (f32, f32), step: f32) {
        let freehand = matches!(self.mode, DrawMode::Pen | DrawMode::Highlighter);
        let Some((_, pts)) = self.live.as_mut() else { return };
        if !freehand {
            pts.truncate(1);
            pts.push(at);
            return;
        }
        let last = *pts.last().expect("a live stroke has a point");
        if ((at.0 - last.0).powi(2) + (at.1 - last.1).powi(2)).sqrt() >= step {
            pts.push(at);
        }
    }

    /// The button came up: the finished shape and its page, if it is big
    /// enough to keep.
    pub fn release(&mut self, straight: bool) -> Option<(usize, Shape)> {
        let shape = self.live_shape(straight);
        self.live = None;
        shape
    }

    /// The stroke or shape being drawn, as it would be added now. `straight`
    /// (Shift) makes freehand strokes straight, keeps lines to steps of 45
    /// degrees and makes rectangles and ovals square and round.
    pub fn live_shape(&self, straight: bool) -> Option<(usize, Shape)> {
        let (page, pts) = self.live.as_ref()?;
        let style = if self.mode == DrawMode::Highlighter { self.marker } else { self.style };
        let (a, mut z) = (pts[0], *pts.last()?);
        let far = |a: (f32, f32), z: (f32, f32)| (z.0 - a.0).abs().max((z.1 - a.1).abs());
        let kind = match self.mode {
            DrawMode::Pen | DrawMode::Highlighter => {
                if straight {
                    ShapeKind::Pen(if pts.len() > 1 { vec![a, z] } else { vec![a] })
                } else {
                    ShapeKind::Pen(simplify(pts, 0.2))
                }
            }
            DrawMode::Line | DrawMode::Arrow => {
                if straight {
                    z = snap45(a, z);
                }
                if far(a, z) < 2.0 {
                    return None;
                }
                ShapeKind::Line { from: a, to: z, start_arrow: false, end_arrow: self.mode == DrawMode::Arrow }
            }
            DrawMode::Rect | DrawMode::Oval => {
                let (mut w, mut h) = (z.0 - a.0, z.1 - a.1);
                if straight {
                    let s = w.abs().max(h.abs());
                    (w, h) = (s * w.signum(), s * h.signum());
                }
                let r = PageRect { x: a.0.min(a.0 + w), y: a.1.min(a.1 + h), w: w.abs(), h: h.abs() };
                if r.w < 2.0 || r.h < 2.0 {
                    return None;
                }
                if self.mode == DrawMode::Rect { ShapeKind::Rect(r) } else { ShapeKind::Ellipse(r) }
            }
            DrawMode::Eraser => return None,
        };
        let freehand = matches!(kind, ShapeKind::Pen(_));
        Some((
            *page,
            Shape {
                kind,
                color: style.color,
                fill: if self.mode.fillable() { style.fill } else { None },
                width: style.width,
                opacity: style.opacity,
                dashed: style.dashed && !freehand,
                highlighter: self.mode == DrawMode::Highlighter,
            },
        ))
    }
}

/// `z` moved to the nearest direction from `a` in steps of 45 degrees.
fn snap45(a: (f32, f32), z: (f32, f32)) -> (f32, f32) {
    let (dx, dy) = (z.0 - a.0, z.1 - a.1);
    let len = (dx * dx + dy * dy).sqrt();
    let step = std::f32::consts::FRAC_PI_4;
    let ang = (dy.atan2(dx) / step).round() * step;
    (a.0 + len * ang.cos(), a.1 + len * ang.sin())
}

/// The points of a stroke with those that hardly change its path left out
/// (Ramer-Douglas-Peucker, `eps` points).
pub fn simplify(pts: &[(f32, f32)], eps: f32) -> Vec<(f32, f32)> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let mut keep = vec![false; pts.len()];
    keep[0] = true;
    keep[pts.len() - 1] = true;
    let mut stack = vec![(0, pts.len() - 1)];
    while let Some((i, j)) = stack.pop() {
        let (a, b) = (pts[i], pts[j]);
        let (mut best, mut at) = (0.0f32, 0);
        for (k, &p) in pts.iter().enumerate().take(j).skip(i + 1) {
            let d = seg_dist(p, a, b);
            if d > best {
                (best, at) = (d, k);
            }
        }
        if best > eps {
            keep[at] = true;
            stack.push((i, at));
            stack.push((at, j));
        }
    }
    pts.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

fn seg_dist(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0) } else { 0.0 };
    ((p.0 - a.0 - t * dx).powi(2) + (p.1 - a.1 - t * dy).powi(2)).sqrt()
}

/// Draws `s` on screen as it will look on the page.
pub fn paint(painter: &egui::Painter, map: &PageMap, s: &Shape) {
    let alpha = (s.opacity.clamp(0.0, 1.0) * 255.0).round() as u8;
    let rgba = |c: [u8; 3]| Color32::from_rgba_unmultiplied(c[0], c[1], c[2], alpha);
    let col = rgba(s.color);
    let w = (s.width * map.zoom).max(1.0);
    let stroke = Stroke::new(w, col);
    let at = |p: (f32, f32)| map.to_screen(p.0, p.1);
    let dash = ((s.width * 3.0).max(4.0) * map.zoom, (s.width * 2.0).max(3.0) * map.zoom);
    let outline = |pts: Vec<Pos2>, closed: bool| {
        let mut pts = pts;
        if closed && let Some(&first) = pts.first() {
            pts.push(first);
        }
        if s.dashed {
            painter.extend(egui::Shape::dashed_line(&pts, stroke, dash.0, dash.1));
        } else {
            painter.add(egui::Shape::line(pts, stroke));
        }
    };
    match &s.kind {
        ShapeKind::Pen(p) if p.len() == 1 => {
            painter.circle_filled(at(p[0]), w / 2.0, col);
        }
        ShapeKind::Pen(p) => outline(p.iter().map(|&q| at(q)).collect(), false),
        ShapeKind::Line { from, to, start_arrow, end_arrow } => {
            let (a, z) = line_ends(*from, *to, *start_arrow, *end_arrow, s.width);
            outline(vec![at(a), at(z)], false);
            let mut heads = Vec::new();
            if *end_arrow {
                heads.push(arrow_head(*from, *to, s.width));
            }
            if *start_arrow {
                heads.push(arrow_head(*to, *from, s.width));
            }
            for h in heads {
                painter.add(egui::Shape::convex_polygon(h.iter().map(|&q| at(q)).collect(), col, Stroke::NONE));
            }
        }
        ShapeKind::Rect(r) => {
            let pts = vec![at((r.x, r.y)), at((r.x + r.w, r.y)), at((r.x + r.w, r.y + r.h)), at((r.x, r.y + r.h))];
            if let Some(f) = s.fill {
                painter.add(egui::Shape::convex_polygon(pts.clone(), rgba(f), Stroke::NONE));
            }
            outline(pts, true);
        }
        ShapeKind::Ellipse(r) => {
            let (cx, cy, rx, ry) = (r.x + r.w / 2.0, r.y + r.h / 2.0, r.w / 2.0, r.h / 2.0);
            let pts: Vec<Pos2> = (0..72)
                .map(|i| {
                    let t = i as f32 / 72.0 * std::f32::consts::TAU;
                    at((cx + rx * t.cos(), cy + ry * t.sin()))
                })
                .collect();
            if let Some(f) = s.fill {
                painter.add(egui::Shape::convex_polygon(pts.clone(), rgba(f), Stroke::NONE));
            }
            outline(pts, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_makes_the_shape_of_the_mode() {
        let mut s = Sketch::default();
        s.press(1, (10.0, 10.0));
        for i in 1..=20 {
            s.drag((10.0 + i as f32 * 5.0, 10.0), 1.0);
        }
        let (page, pen) = s.release(false).unwrap();
        assert_eq!(page, 1);
        let ShapeKind::Pen(p) = &pen.kind else { panic!("a pen stroke") };
        assert_eq!(p.as_slice(), &[(10.0, 10.0), (110.0, 10.0)], "a straight drag needs only its ends");
        assert!(!pen.highlighter && !s.is_drawing());

        s.mode = DrawMode::Rect;
        s.style.fill = Some([1, 2, 3]);
        s.press(0, (50.0, 50.0));
        s.drag((20.0, 70.0), 1.0);
        let (_, r) = s.release(true).unwrap();
        assert_eq!(r.kind, ShapeKind::Rect(PageRect { x: 20.0, y: 50.0, w: 30.0, h: 30.0 }), "Shift makes a square");
        assert_eq!(r.fill, Some([1, 2, 3]));

        s.mode = DrawMode::Arrow;
        s.press(0, (0.0, 0.0));
        s.drag((100.0, 10.0), 1.0);
        let (_, a) = s.release(true).unwrap();
        let ShapeKind::Line { to, end_arrow: true, .. } = a.kind else { panic!("an arrow") };
        assert!((to.1).abs() < 1e-3 && (to.0 - 100.5).abs() < 0.1, "snapped flat: {to:?}");
        assert_eq!(a.fill, None);

        s.mode = DrawMode::Highlighter;
        s.press(0, (0.0, 0.0));
        s.drag((40.0, 0.0), 1.0);
        let (_, h) = s.release(false).unwrap();
        assert!(h.highlighter && h.width == 14.0 && h.opacity == 0.5);

        s.mode = DrawMode::Line;
        s.press(0, (0.0, 0.0));
        s.drag((1.0, 1.0), 1.0);
        assert!(s.release(false).is_none(), "too short to keep");
    }

    #[test]
    fn simplifying_keeps_the_corners() {
        let pts = vec![(0.0, 0.0), (1.0, 0.01), (2.0, 0.0), (2.0, 1.0), (2.01, 2.0), (2.0, 3.0)];
        assert_eq!(simplify(&pts, 0.1), vec![(0.0, 0.0), (2.0, 0.0), (2.0, 3.0)]);
    }
}
