//! One open document and its scrolling, zooming, tiled canvas.

use egui::{Color32, CursorIcon, RichText, Pos2, Rect, Stroke, StrokeKind, TextureHandle, TextureOptions, Vec2};
use pe_core::selection::{self, Box2};
use pe_core::{tiles_in_view, FitMode, Layout, LayoutMode, LruCache, PixelRect, Rotation, Selection, TextPos, Zoom};
use pe_render::{AreaShape, Comment, DocInfo, EditOp, EditState, FieldKind, FieldValue, FormField, Link, LinkTarget, PageRect, Paragraph, RenderError, RenderService, SearchHit, StdFont, TileKey, TileResult};
use crate::area::{AreaEdit, AreaMode, MAX_PATCHES, PageMap, ShapeKind};
use crate::place::{Placer, Stamp, StampKind};
use crate::history;
use crate::sketch::DrawMode;
use std::collections::{HashMap, HashSet};

/// Tile edge in physical pixels.
pub const TILE_PX: u32 = 512;
/// Marker tile size for whole-page low-resolution renders (thumbnails and
/// placeholders shown while sharp tiles load).
pub const THUMB_TILE_PX: u32 = 1 << 15;
/// Thumbnail width in physical pixels.
pub const THUMB_W: f32 = 180.0;
/// The widest a thumbnail is drawn, in pixels.
pub const THUMB_MAX: u32 = 480;
/// Memory for thumbnails. Far-off pages give theirs back, so scrolling
/// through a long document doesn't keep every page in memory.
const THUMB_BUDGET: usize = 96 * 1024 * 1024;
/// GPU memory budget for sharp tiles.
const TILE_BUDGET: usize = 384 * 1024 * 1024;
/// Pages either side of the view whose thumbnails are fetched ahead.
const PREFETCH_PAGES: usize = 3;
/// Back-navigation entries kept after following links.
const HISTORY_MAX: usize = 50;

/// A page's characters, loaded when the pointer first needs them.
#[derive(Default)]
struct PageText {
    chars: Vec<char>,
    boxes: Vec<Box2>,
}

/// What the app should do after a click on the canvas.
pub enum CanvasRequest {
    /// A web or mail link was clicked; the app asks before opening it.
    OpenUri(String),
    /// A link the viewer does not follow (another file, a program).
    Unsupported,
    /// The user clicked a page while placing a note (page point, as shown).
    PlaceNote { page: usize, x: f32, y: f32 },
    /// The user filled in a form field.
    SetField { page: usize, index: usize, value: FieldValue },
    /// The user changed a piece of the page's own text.
    ReplaceText { page: usize, index: usize, text: String },
    /// The user rewrote a paragraph of the page's own text.
    ReplaceParagraph { page: usize, indices: Vec<usize>, text: String },
    /// The user typed new text onto a page (top-left of the first line, as shown).
    AddText { page: usize, x: f32, y: f32, text: String, font: StdFont, size: f32, color: [u8; 3], face: Option<pe_render::smart::FontSource> },
    /// The user placed a copy of an area, or covered one with a patch.
    /// `replace`: the change in the history this one replaces, when an
    /// earlier area was reopened.
    CopyArea { page: usize, shape: AreaShape, source: PageRect, dest: PageRect, replace: Option<usize> },
    CoverArea { page: usize, shape: AreaShape, dest: PageRect, patches: Vec<PageRect>, soft: f32, replace: Option<usize> },
    /// The user placed a picture or a signature (`op` adds it), in place of
    /// the change `replace` when an earlier one was reopened.
    Place { op: EditOp, replace: Option<usize> },
    /// A click landed on an earlier change: open it in the edit pane.
    PickEdit { index: usize },
    /// The user picked a sample of the page's text for smart text.
    SmartSample { page: usize, rect: PageRect },
    /// The eraser touched a drawing: take out the change at `index`.
    Erase { index: usize },
}

/// What the edit pane can ask of a copy or cover selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AreaCommand {
    AddPatch,
    RemovePatch,
    Place,
    Cancel,
}

/// Where the copy or cover selection stands, for the edit pane.
#[derive(Debug, Clone, Copy)]
pub struct AreaStatus {
    /// The selection is drawn and can be placed.
    pub ready: bool,
    pub patches: usize,
}

/// A point on a page, in points.
type Point = (f32, f32);

/// What a click or drag on a page does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tool {
    /// Select text, follow links, fill in fields.
    Select,
    /// Place a note.
    Note,
    /// Change the page's own text.
    EditText,
    /// Type new text onto the page.
    AddText,
    /// Copy an area, or cover one with a patch.
    Area(AreaMode),
    /// Add a picture.
    Image,
    /// Add a signature or initials: drawn, typed or a picture.
    Sign,
    /// Pick a sample of the page's text, then type new text in its look.
    SmartText,
    /// Mark areas to black out for good.
    Redact,
    /// Draw with a pen or highlighter, or draw lines, arrows and shapes.
    Draw,
    /// Put a rubber stamp such as APPROVED, or a check mark, on the page.
    Stamp,
}

/// A paragraph of the page's own text being changed on the canvas.
struct ParaEdit {
    page: usize,
    para: Paragraph,
    text: String,
    frames: u32,
    focused: bool,
    /// The text last checked against the font, and the letters it lacks.
    checked: Option<(String, String)>,
}

/// New text being typed onto a page.
struct NewText {
    page: usize,
    x: f32,
    y: f32,
    text: String,
    frames: u32,
    focused: bool,
}

/// A form field being filled in on the canvas.
struct FieldEdit {
    page: usize,
    field: FormField,
    /// Text typed so far (text fields).
    text: String,
    /// Frames drawn so far. The click that opened the editor can clear
    /// keyboard focus on the next frame, so focus is asked for until held.
    frames: u32,
    /// The text box has held keyboard focus at least once.
    focused: bool,
}

pub struct Viewer {
    pub info: DocInfo,
    /// Page sizes in points, unrotated.
    sizes: Vec<(f32, f32)>,
    /// Page sizes as displayed, after the view rotation.
    disp: Vec<(f32, f32)>,
    pub rotation: Rotation,
    max_w: f32,
    max_h: f32,
    pub zoom: Zoom,
    pub mode: LayoutMode,
    layout: Layout,
    tiles: LruCache<TileKey, TextureHandle>,
    /// Thumbnails by page, with the width they were drawn at.
    thumbs: LruCache<usize, (u32, TextureHandle)>,
    /// The width thumbnails are drawn at, in pixels (the sidebar's width).
    thumb_px: u32,
    requested: HashSet<TileKey>,
    generation: u64,
    /// Scroll offset to apply on the next frame.
    pending_scroll: Option<Vec2>,
    /// Zoom anchor: content point to keep under a screen position.
    zoom_anchor: Option<(usize, f32, f32, Vec2)>,
    pub current_page: usize,
    viewport_size: Vec2,
    last_offset: Vec2,
    pub search_hits: Vec<SearchHit>,
    pub search_current: Option<usize>,
    pub stats: Stats,
    drawn_once: bool,
    text: HashMap<usize, PageText>,
    links: HashMap<usize, Vec<Link>>,
    comments: HashMap<usize, Vec<Comment>>,
    fields: HashMap<usize, Vec<FormField>>,
    field_edit: Option<FieldEdit>,
    paras: HashMap<usize, Vec<Paragraph>>,
    para_edit: Option<ParaEdit>,
    new_text: Option<NewText>,
    area: Option<AreaEdit>,
    pub selection: Option<Selection>,
    dragging: bool,
    history: Vec<f32>,
    /// Pages the engine could not draw, with the reason.
    pub failed_pages: HashMap<usize, String>,
    pub request: Option<CanvasRequest>,
    /// Page to show once the first layout is known (restoring where the
    /// reader left off).
    pub restore_page: Option<usize>,
    /// Whether the canvas has been laid out once; a restored page waits for
    /// that, so the scroll it asks for is not clamped to an empty view.
    canvas_shown: bool,
    /// Undo, redo and unsaved-changes state from the engine.
    pub edit: EditState,
    /// Tile results from generations before the last edit show the old
    /// document and are dropped.
    min_generation: u64,
    /// What a click on a page does.
    pub tool: Tool,
    /// Font, size and colour for new text; the last ones used are kept.
    pub text_font: StdFont,
    /// An installed font for new text, in place of `text_font`.
    pub text_face: Option<pe_render::smart::FontSource>,
    /// The font new text really uses, after looking at its letters.
    pub text_choice: crate::fontpick::Chooser,
    pub text_size: f32,
    pub text_color: [u8; 3],
    /// Outline for the copy and cover tools.
    pub area_shape: ShapeKind,
    /// Soft edge for covering, in points.
    pub area_feather: f32,
    /// A step for the copy or cover selection, asked for outside the canvas
    /// (the edit pane), run when the canvas next draws it.
    pub area_command: Option<AreaCommand>,
    /// The changes in effect, oldest first (see [`RenderService::edit_history`]).
    pub edits: Vec<EditOp>,
    /// The change open in the edit pane, outlined on its page.
    pub picked: Option<usize>,
    /// The change the open area selection was reopened from.
    area_replace: Option<usize>,
    /// A picture or signature being placed.
    place: Option<Placer>,
    /// The change the open picture or signature was reopened from.
    place_replace: Option<usize>,
    /// Place or Cancel for the picture or signature, asked for outside the
    /// canvas (the edit pane).
    pub place_command: Option<AreaCommand>,
    /// The pages on screen and the visible part of the canvas, as last drawn.
    last_view: Option<(Vec<(usize, Rect)>, Rect)>,
    /// The smart text sample being dragged out: its page and corners.
    smart_drag: Option<(usize, Point, Point)>,
    /// Areas marked for redaction, on the page as shown, not yet applied.
    pub redact_marks: Vec<(usize, PageRect)>,
    /// A redaction mark being drawn: page, start and current corner.
    redact_drag: Option<(usize, Point, Point)>,
    /// The Draw tool's mode, looks and the stroke being drawn.
    pub sketch: crate::sketch::Sketch,
    /// The stamp a click on a page puts there with the Stamp tool, and how
    /// high it starts, in points.
    pub stamp_armed: Option<(pe_render::draw::RubberStamp, f32)>,
    /// The sample smart text copies its look from.
    pub smart_sample: Option<(usize, PageRect)>,
}

#[derive(Default, Clone, Copy)]
pub struct Stats {
    pub tiles_cached: usize,
    pub tile_mb: f32,
    pub in_flight: usize,
}

impl Viewer {
    /// A view of a freshly opened document. `generation` must be a new one
    /// from the render service: the renderer drops tile requests from
    /// generations older than the last it saw, and that counter carries on
    /// from the previous document.
    pub fn new(info: DocInfo, generation: u64) -> Self {
        let sizes: Vec<(f32, f32)> = info.page_sizes.iter().map(|s| (s.width, s.height)).collect();
        let disp = sizes.clone();
        let max_w = sizes.iter().map(|s| s.0).fold(0.0, f32::max);
        let max_h = sizes.iter().map(|s| s.1).fold(0.0, f32::max);
        let zoom = Zoom::default();
        let layout = Layout::new(&sizes, zoom.factor, LayoutMode::Continuous);
        Self {
            info,
            sizes,
            disp,
            rotation: Rotation::NONE,
            max_w,
            max_h,
            zoom,
            mode: LayoutMode::Continuous,
            layout,
            tiles: LruCache::new(TILE_BUDGET),
            thumbs: LruCache::new(THUMB_BUDGET),
            thumb_px: THUMB_W as u32,
            requested: HashSet::new(),
            generation,
            pending_scroll: None,
            zoom_anchor: None,
            current_page: 0,
            viewport_size: Vec2::new(800.0, 600.0),
            last_offset: Vec2::ZERO,
            search_hits: Vec::new(),
            search_current: None,
            stats: Stats::default(),
            drawn_once: false,
            text: HashMap::new(),
            links: HashMap::new(),
            comments: HashMap::new(),
            fields: HashMap::new(),
            field_edit: None,
            paras: HashMap::new(),
            para_edit: None,
            new_text: None,
            area: None,
            selection: None,
            dragging: false,
            history: Vec::new(),
            failed_pages: HashMap::new(),
            request: None,
            restore_page: None,
            canvas_shown: false,
            edit: EditState::default(),
            min_generation: generation,
            tool: Tool::Select,
            text_font: StdFont::default(),
            text_face: None,
            text_choice: crate::fontpick::Chooser::default(),
            text_size: 12.0,
            text_color: [0, 0, 0],
            area_shape: ShapeKind::Rect,
            area_feather: 1.0,
            area_command: None,
            edits: Vec::new(),
            picked: None,
            area_replace: None,
            place: None,
            place_replace: None,
            place_command: None,
            last_view: None,
            smart_drag: None,
            redact_marks: Vec::new(),
            redact_drag: None,
            sketch: crate::sketch::Sketch::default(),
            stamp_armed: None,
            smart_sample: None,
        }
    }

    /// Swaps in the document as it is after an edit. `generation` must have
    /// been started before the edit was sent, so tiles of the old document
    /// still on their way are dropped. The file path stays as it is, since
    /// Save As may have moved it.
    pub fn replace_document(&mut self, mut info: DocInfo, edit: EditState, generation: u64) {
        info.path = self.info.path.take();
        let same_shape = info.page_sizes == self.info.page_sizes;
        self.info = info;
        self.edit = edit;
        self.sizes = self.info.page_sizes.iter().map(|s| (s.width, s.height)).collect();
        let r = self.rotation;
        self.disp = self.sizes.iter().map(|&(w, h)| r.size(w, h)).collect();
        self.max_w = self.disp.iter().map(|s| s.0).fold(0.0, f32::max);
        self.max_h = self.disp.iter().map(|s| s.1).fold(0.0, f32::max);
        self.tiles.clear();
        self.thumbs.clear();
        self.requested.clear();
        self.text.clear();
        self.links.clear();
        self.comments.clear();
        self.fields.clear();
        self.field_edit = None;
        self.paras.clear();
        self.para_edit = None;
        self.new_text = None;
        self.area = None;
        self.place = None;
        self.failed_pages.clear();
        self.selection = None;
        self.search_hits.clear();
        self.search_current = None;
        self.history.clear();
        self.generation = generation;
        self.min_generation = generation;
        let page = self.current_page.min(self.page_count().saturating_sub(1));
        self.relayout();
        if same_shape {
            self.pending_scroll = Some(self.last_offset);
            self.current_page = page;
        } else {
            self.go_to_page(page);
        }
    }

    /// The selection as one rectangle per text line, grouped by page, in
    /// points on the page as the engine shows it (before view rotation).
    pub fn selection_lines(&mut self, svc: &RenderService) -> Vec<(usize, Vec<PageRect>)> {
        let Some(sel) = self.selection.filter(|s| !s.is_empty()) else { return Vec::new() };
        let mut out = Vec::new();
        for page in sel.pages() {
            self.ensure_text(svc, page);
            let t = &self.text[&page];
            let Some(range) = sel.range_on(page, t.chars.len()) else { continue };
            let rects: Vec<PageRect> = selection::line_boxes(t.boxes[range].iter().copied())
                .into_iter()
                .filter(|b| b.2 > 0.0 && b.3 > 0.0)
                .map(|(x, y, w, h)| PageRect { x, y, w, h })
                .collect();
            if !rects.is_empty() {
                out.push((page, rects));
            }
        }
        out
    }

    /// Size of a page as stored, in points (before view rotation).
    pub fn page_size(&self, page: usize) -> (f32, f32) {
        self.sizes.get(page).copied().unwrap_or((612.0, 792.0))
    }

    pub fn page_count(&self) -> usize {
        self.sizes.len()
    }

    pub fn thumbnail(&self, page: usize) -> Option<&TextureHandle> {
        self.thumbs.peek(&page).map(|(_, t)| t)
    }

    /// Sets the width thumbnails are drawn at, in pixels. Thumbnails of
    /// another width stay on show until new ones arrive.
    pub fn set_thumb_px(&mut self, px: u32) {
        // Steps of 40 px, so dragging the sidebar edge doesn't redraw every
        // thumbnail at each pixel.
        let px = (px.div_ceil(40) * 40).clamp(80, THUMB_MAX);
        self.thumb_px = px;
    }

    /// A page needs a (new) thumbnail: it has none, or one of another width.
    fn needs_thumb(&self, page: usize) -> bool {
        !self.failed_pages.contains_key(&page) && self.thumbs.peek(&page).is_none_or(|(w, _)| w.abs_diff(self.thumb_px) > 2)
    }

    /// How many thumbnails are in memory, and their size in bytes.
    pub fn thumb_memory(&self) -> (usize, usize) {
        (self.thumbs.len(), self.thumbs.used_bytes())
    }

    pub fn page_aspect(&self, page: usize) -> f32 {
        let (w, h) = self.disp[page];
        h / w
    }

    /// Turns the view a quarter turn. Rotation is a view setting; the file
    /// is not changed.
    pub fn rotate(&mut self, clockwise: bool) {
        self.rotation = if clockwise { self.rotation.clockwise() } else { self.rotation.counter_clockwise() };
        let r = self.rotation;
        self.disp = self.sizes.iter().map(|&(w, h)| r.size(w, h)).collect();
        self.max_w = self.disp.iter().map(|s| s.0).fold(0.0, f32::max);
        self.max_h = self.disp.iter().map(|s| s.1).fold(0.0, f32::max);
        self.tiles.clear();
        self.thumbs.clear();
        self.requested.clear();
        let page = self.current_page;
        self.relayout();
        self.go_to_page(page);
    }

    /// True when back navigation (after following a link) is possible.
    pub fn can_go_back(&self) -> bool {
        !self.history.is_empty()
    }

    pub fn go_back(&mut self) {
        if let Some(y) = self.history.pop() {
            self.pending_scroll = Some(Vec2::new(self.last_offset.x, y));
        }
    }

    fn push_history(&mut self) {
        self.history.push(self.last_offset.y);
        if self.history.len() > HISTORY_MAX {
            self.history.remove(0);
        }
    }

    // ---- navigation -------------------------------------------------------

    pub fn go_to_page(&mut self, page: usize) {
        let page = page.min(self.page_count().saturating_sub(1));
        let y = self.layout.scroll_offset_for_page(page);
        self.pending_scroll = Some(Vec2::new(self.last_offset.x, y));
        self.current_page = page;
    }

    /// Brings `page` into view, leaving the view where it is when part of
    /// the page already shows.
    pub fn show_page(&mut self, page: usize) {
        let page = page.min(self.page_count().saturating_sub(1));
        if let Some(slot) = self.layout.slot(page) {
            let top = self.last_offset.y;
            let bottom = top + self.viewport_size.y;
            if slot.rect.y < bottom && slot.rect.y + slot.rect.h > top {
                self.current_page = page;
                return;
            }
        }
        self.go_to_page(page);
    }

    pub fn next_page(&mut self) {
        let step = if self.mode == LayoutMode::Facing && self.current_page > 0 { 2 } else { 1 };
        self.go_to_page(self.current_page + step);
    }

    pub fn prev_page(&mut self) {
        let step = if self.mode == LayoutMode::Facing && self.current_page > 2 { 2 } else { 1 };
        self.go_to_page(self.current_page.saturating_sub(step));
    }

    /// Scrolls so a search hit is visible, roughly a third of the way down.
    pub fn reveal_hit(&mut self, idx: usize) {
        let Some(hit) = self.search_hits.get(idx) else { return };
        self.search_current = Some(idx);
        let Some(slot) = self.layout.slot(hit.page) else { return };
        let z = self.layout.zoom();
        let (w, h) = self.sizes[hit.page];
        let rot = self.rotation;
        let r = hit.rects.first().map(|r| {
            let (x, y, rw, rh) = rot.rect_to_display(w, h, (r.x, r.y, r.w, r.h));
            pe_render::PageRect { x, y, w: rw, h: rh }
        });
        let y = slot.rect.y + r.map(|r| r.y * z).unwrap_or(0.0) - self.viewport_size.y / 3.0;
        let x = if let Some(r) = r {
            let cx = slot.rect.x + r.x * z;
            if cx < self.last_offset.x || cx > self.last_offset.x + self.viewport_size.x {
                (cx - self.viewport_size.x / 3.0).max(0.0)
            } else {
                self.last_offset.x
            }
        } else {
            self.last_offset.x
        };
        self.pending_scroll = Some(Vec2::new(x, y.max(0.0)));
        self.current_page = hit.page;
    }

    // ---- zoom -------------------------------------------------------------

    /// Changes the zoom keeping the content under `screen_anchor` (relative to
    /// the viewport's top-left) fixed. `None` anchors at the view centre.
    pub fn set_zoom(&mut self, new_zoom: Zoom, screen_anchor: Option<Vec2>) {
        let anchor = screen_anchor.unwrap_or(self.viewport_size / 2.0);
        let content = self.last_offset + anchor - self.centering_offset();
        if let Some((p, fx, fy)) = self.layout.anchor_at(content.x, content.y) {
            self.zoom_anchor = Some((p, fx, fy, anchor));
        }
        self.zoom = new_zoom;
    }

    pub fn zoom_in(&mut self, anchor: Option<Vec2>) {
        let mut z = self.zoom;
        z.step_in();
        self.set_zoom(z, anchor);
    }

    pub fn zoom_out(&mut self, anchor: Option<Vec2>) {
        let mut z = self.zoom;
        z.step_out();
        self.set_zoom(z, anchor);
    }

    pub fn set_fit(&mut self, fit: FitMode) {
        let z = Zoom { factor: self.zoom.factor, fit };
        self.set_zoom(z, None);
    }

    pub fn set_mode(&mut self, mode: LayoutMode) {
        if mode != self.mode {
            self.mode = mode;
            let page = self.current_page;
            self.relayout();
            self.go_to_page(page);
        }
    }

    fn relayout(&mut self) {
        self.layout = Layout::new(&self.disp, self.zoom.factor, self.mode);
    }

    /// Horizontal shift that centres content narrower than the view.
    fn centering_offset(&self) -> Vec2 {
        let (cw, _) = self.layout.content_size();
        Vec2::new(((self.viewport_size.x - cw) / 2.0).max(0.0), 0.0)
    }

    // ---- results ----------------------------------------------------------

    pub fn accept(&mut self, ctx: &egui::Context, r: TileResult) {
        if r.key.doc != self.info.id
            || r.key.rotation != self.rotation.quarter_turns()
            || r.generation < self.min_generation
        {
            self.requested.remove(&r.key);
            return;
        }
        self.requested.remove(&r.key);
        let img = match r.image {
            Ok(img) => img,
            Err(e) => {
                log::warn!("tile {:?} failed: {e}", r.key);
                // Stop asking for a page the engine cannot draw, so a broken
                // page does not keep the renderer busy (or crashing).
                let why = if e == RenderError::PageFailed(r.key.page).to_string() {
                    "This page made the PDF engine stop, so it is not shown.".to_string()
                } else {
                    format!("This page could not be drawn: {e}")
                };
                self.failed_pages.insert(r.key.page, why);
                return;
            }
        };
        let color = egui::ColorImage::from_rgba_unmultiplied(
            [img.width as usize, img.height as usize],
            &img.pixels,
        );
        let name = format!("p{}-{}-{}-{}-r{}", r.key.page, r.key.scale_milli, r.key.tx, r.key.ty, r.key.rotation);
        let tex = ctx.load_texture(name, color, TextureOptions::LINEAR);
        if r.key.tile_px == THUMB_TILE_PX {
            let cost = (img.width * img.height * 4) as usize;
            self.thumbs.insert(r.key.page, (img.width, tex), cost);
        } else {
            let cost = (img.width * img.height * 4) as usize;
            self.tiles.insert(r.key, tex, cost);
        }
    }

    fn thumb_key(&self, page: usize) -> TileKey {
        let scale = self.thumb_px as f32 / self.disp[page].0.max(1.0);
        TileKey {
            doc: self.info.id,
            page,
            scale_milli: (scale * 1000.0).round().max(1.0) as u32,
            tile_px: THUMB_TILE_PX,
            tx: 0,
            ty: 0,
            rotation: self.rotation.quarter_turns(),
        }
    }

    /// If something else started a newer generation on the render service,
    /// the renderer drops whatever this view asked for under an older one
    /// without answering. Forget those requests so they are asked for again.
    fn catch_up(&mut self, svc: &RenderService) {
        let current = svc.current_generation();
        if current > self.generation {
            self.generation = current;
            self.requested.clear();
        }
    }

    /// Thumbnails wanted by the sidebar for these pages.
    pub fn want_thumbs(&mut self, pages: impl IntoIterator<Item = usize>, svc: &RenderService) {
        self.catch_up(svc);
        let keys: Vec<TileKey> = pages
            .into_iter()
            .filter(|p| *p < self.page_count() && self.needs_thumb(*p))
            .map(|p| self.thumb_key(p))
            .filter(|k| !self.requested.contains(k))
            .collect();
        if !keys.is_empty() {
            self.requested.extend(keys.iter().copied());
            svc.request_tiles(keys, self.generation);
        }
    }

    // ---- text and links ---------------------------------------------------

    fn ensure_text(&mut self, svc: &RenderService, page: usize) {
        if self.text.contains_key(&page) {
            return;
        }
        let t = match svc.page_chars(self.info.id, page) {
            Ok(chars) => PageText {
                chars: chars.iter().map(|c| c.ch).collect(),
                boxes: chars.iter().map(|c| (c.rect.x, c.rect.y, c.rect.w, c.rect.h)).collect(),
            },
            Err(e) => {
                log::warn!("text of page {page} unavailable: {e}");
                PageText::default()
            }
        };
        self.text.insert(page, t);
    }

    fn ensure_links(&mut self, svc: &RenderService, page: usize) {
        if !self.links.contains_key(&page) {
            let links = svc.page_links(self.info.id, page).unwrap_or_default();
            self.links.insert(page, links);
        }
    }

    fn ensure_comments(&mut self, svc: &RenderService, page: usize) {
        if !self.comments.contains_key(&page) {
            let comments = svc.page_comments(self.info.id, page).unwrap_or_default();
            self.comments.insert(page, comments);
        }
    }

    fn ensure_fields(&mut self, svc: &RenderService, page: usize) {
        if self.info.has_form && !self.fields.contains_key(&page) {
            let fields = svc.page_fields(self.info.id, page).unwrap_or_default();
            self.fields.insert(page, fields);
        }
    }

    fn ensure_paras(&mut self, svc: &RenderService, page: usize) {
        if !self.paras.contains_key(&page) {
            let paras = svc.page_paragraphs(self.info.id, page).unwrap_or_default();
            self.paras.insert(page, paras);
        }
    }

    /// Where a page is on screen, for the copy and cover tools.
    fn page_map(&self, page: usize, page_screen: Rect) -> PageMap {
        let (w, h) = self.sizes[page];
        PageMap { min: page_screen.min, zoom: self.layout.zoom(), w, h, rot: self.rotation }
    }

    /// Switches what a click on a page does, dropping any edit in progress.
    pub fn set_tool(&mut self, tool: Tool) {
        if tool != self.tool {
            self.para_edit = None;
            self.new_text = None;
            self.area = None;
            self.area_replace = None;
            self.place = None;
            self.place_replace = None;
            self.smart_drag = None;
            self.smart_sample = None;
            self.redact_drag = None;
            self.redact_marks.clear();
            self.sketch.cancel();
            self.stamp_armed = None;
            self.tool = tool;
        }
    }

    /// Opens the earlier copy or cover at `index` in the history on its
    /// page, to change and place again. Returns false for other changes.
    pub fn reopen_area(&mut self, index: usize) -> bool {
        let Some(op) = self.edits.get(index).cloned() else { return false };
        let (page, mode, shape, sel, pieces, soft) = match op {
            EditOp::CoverArea { page, shape, dest, patches, soft } => (page, AreaMode::Cover, shape, dest, patches, Some(soft)),
            EditOp::CopyArea { page, shape, source, dest, .. } => (page, AreaMode::Copy, shape, source, vec![dest], None),
            _ => return false,
        };
        if page >= self.page_count() {
            return false;
        }
        self.set_tool(Tool::Area(mode));
        let a = AreaEdit::reopen(page, mode, &shape, sel, pieces);
        self.area_shape = a.kind();
        self.area = Some(a);
        self.area_replace = Some(index);
        if let Some(soft) = soft {
            self.area_feather = soft;
        }
        self.show_page(page);
        true
    }

    /// Whether the open area selection, picture or signature was reopened
    /// from the history.
    pub fn area_is_reopened(&self) -> bool {
        (self.area.is_some() && self.area_replace.is_some()) || (self.place.is_some() && self.place_replace.is_some())
    }

    /// Opens the earlier picture or signature at `index` in the history on
    /// its page, to move, resize and place again. Returns false for other
    /// changes.
    pub fn reopen_place(&mut self, index: usize) -> bool {
        let Some((page, rect, stamp)) = self.edits.get(index).and_then(Stamp::from_op) else { return false };
        if page >= self.page_count() {
            return false;
        }
        let (tool, kind) = match stamp {
            Stamp::Picture { .. } => (Tool::Image, StampKind::Picture),
            Stamp::Ink { .. } => (Tool::Sign, StampKind::Signature),
            Stamp::Smart { .. } => (Tool::SmartText, StampKind::Text),
            Stamp::Rubber { .. } => (Tool::Stamp, StampKind::Stamp),
        };
        self.set_tool(tool);
        self.place = Some(Placer::new(page, rect, stamp, kind));
        self.place_replace = Some(index);
        self.show_page(page);
        true
    }

    /// Starts placing `stamp` on the page in view, in the middle of the part
    /// that shows, `height` points high (at most `max_frac` of the page's
    /// width wide).
    pub fn start_place(&mut self, stamp: Stamp, kind: StampKind, height: f32, max_frac: f32) {
        let mut page = self.current_page.min(self.page_count().saturating_sub(1));
        let (w, h) = self.sizes.get(page).copied().unwrap_or((612.0, 792.0));
        let mut map = PageMap { min: Pos2::ZERO, zoom: 1.0, w, h, rot: self.rotation };
        let mut at = (w / 2.0, h / 2.0);
        if let Some((screens, view)) = &self.last_view {
            // The page that shows most, and the middle of what shows of it.
            let best = screens.iter().map(|&(p, r)| (p, r, r.intersect(*view))).max_by(|a, b| a.2.area().total_cmp(&b.2.area()));
            if let Some((p, r, shown)) = best
                && shown.is_positive()
            {
                page = p;
                map = self.page_map(p, r);
                at = map.to_page(shown.center());
            }
        }
        let (w, _) = self.sizes.get(page).copied().unwrap_or((612.0, 792.0));
        self.place = Some(Placer::centred(page, &map, at, stamp, kind, height, w * max_frac));
        self.place_replace = None;
    }

    /// With the Stamp tool and nothing being placed, a press on a page puts
    /// the chosen stamp there to place.
    fn arm_stamp_at(&mut self, page: usize, map: &PageMap, at: (f32, f32)) {
        if self.tool != Tool::Stamp || self.place.is_some() {
            return;
        }
        let Some((stamp, height)) = self.stamp_armed.clone() else { return };
        let (w, _) = self.sizes.get(page).copied().unwrap_or((612.0, 792.0));
        self.place = Some(Placer::centred(page, map, at, Stamp::Rubber { stamp }, StampKind::Stamp, height, w * 0.8));
        self.place_replace = None;
    }

    /// Starts placing `stamp` over `rect` on `page`, kept on the page.
    pub fn place_at(&mut self, page: usize, rect: PageRect, stamp: Stamp, kind: StampKind) {
        let Some(&(w, h)) = self.sizes.get(page) else { return };
        let map = PageMap { min: Pos2::ZERO, zoom: 1.0, w, h, rot: self.rotation };
        self.place = Some(Placer::new(page, crate::area::fit_page(&map, rect), stamp, kind));
        self.place_replace = None;
        self.show_page(page);
    }

    /// Whether a picture or signature is being placed, and what it is.
    pub fn placing(&self) -> Option<StampKind> {
        self.place.as_ref().map(|p| p.kind)
    }

    /// Enter places and Esc cancels the copy, cover, picture or signature
    /// being placed, unless a text field is being typed in. Read before the
    /// panels are drawn, so a button or check box that still has keyboard
    /// focus from a click doesn't take the key as a click of its own.
    pub fn keys_for_open_edit(&mut self, ctx: &egui::Context) {
        let place = self.place.is_some();
        let area = self.area.as_ref().is_some_and(|a| a.is_ready());
        if !(place || area) || ctx.text_edit_focused() {
            return;
        }
        let command = if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
            AreaCommand::Place
        } else if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            AreaCommand::Cancel
        } else {
            return;
        };
        ctx.memory_mut(|m| {
            if let Some(id) = m.focused() {
                m.surrender_focus(id);
            }
        });
        if place {
            self.place_command = Some(command);
        } else {
            self.area_command = Some(command);
        }
    }

    /// The picture or signature being placed.
    pub fn placer_mut(&mut self) -> Option<&mut Placer> {
        self.place.as_mut()
    }

    /// Where the copy or cover selection stands, if one is being drawn.
    pub fn area_status(&self) -> Option<AreaStatus> {
        self.area.as_ref().map(|a| AreaStatus { ready: a.is_ready(), patches: a.patches().len() })
    }

    /// Whether an edit is in progress on the page: an open text box, an
    /// area being drawn or something being placed.
    pub fn has_open_edit(&self) -> bool {
        self.para_edit.is_some()
            || self.new_text.is_some()
            || self.area.is_some()
            || self.place.is_some()
            || !self.redact_marks.is_empty()
            || self.sketch.is_drawing()
    }

    /// Drops an edit in progress (an open text box or an area selection).
    /// Returns false when there was none.
    pub fn cancel_open_edit(&mut self) -> bool {
        let open = self.has_open_edit();
        self.redact_marks.clear();
        self.redact_drag = None;
        self.sketch.cancel();
        self.para_edit = None;
        self.new_text = None;
        self.area = None;
        self.area_replace = None;
        self.place = None;
        self.place_replace = None;
        open
    }

    /// Changes the outline for the copy and cover tools, also for a
    /// selection already drawn (a freehand outline needs drawing anew).
    pub fn set_area_shape(&mut self, shape: ShapeKind) {
        self.area_shape = shape;
        if let Some(a) = self.area.as_mut() {
            a.set_kind(shape);
        }
    }

    fn add_text_request(&mut self, n: NewText) -> CanvasRequest {
        let face = self.text_choice.get(&n.text, self.text_font, self.text_face.as_ref()).face.clone();
        CanvasRequest::AddText {
            face,
            page: n.page,
            x: n.x,
            y: n.y,
            text: n.text.trim_end().to_string(),
            font: self.text_font,
            size: self.text_size,
            color: self.text_color,
        }
    }

    /// Draws the open editor over the paragraph being changed.
    fn para_editor(&mut self, ctx: &egui::Context, svc: &RenderService, page_screens: &[(usize, Rect)]) {
        let doc = self.info.id;
        let Some(edit) = self.para_edit.as_mut() else { return };
        let Some(&(_, screen)) = page_screens.iter().find(|(p, _)| *p == edit.page) else { return };
        let r = &edit.para;
        let (w, h) = self.sizes[edit.page];
        let z = self.layout.zoom();
        let (x, y, rw, rh) = self.rotation.rect_to_display(w, h, (r.rect.x, r.rect.y, r.rect.w, r.rect.h));
        let rect = Rect::from_min_size(screen.min + Vec2::new(x * z, y * z), Vec2::new(rw * z, rh * z));
        let font = egui::FontId::proportional((r.size * z * 0.95).clamp(9.0, 48.0));
        let multiline = r.lines > 1 || edit.text.contains('\n');
        // Letters the file's copy of the font lacks, checked when the text changes.
        if r.embedded && edit.checked.as_ref().is_none_or(|(t, _)| *t != edit.text) {
            let missing = svc.missing_glyphs(doc, edit.page, r.indices[0], &edit.text).unwrap_or_default();
            edit.checked = Some((edit.text.clone(), missing));
        }
        let missing = edit.checked.as_ref().map(|(_, m)| m.clone()).unwrap_or_default();
        edit.frames += 1;
        let mut done: Option<bool> = None;
        egui::Area::new(egui::Id::unique("para-editor"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min - Vec2::new(4.0, 4.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(3)).show(ui, |ui| {
                    // Ctrl+Enter keeps a paragraph; taken before the box adds a line break.
                    let keep = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
                    let id = egui::Id::unique(("para-edit", edit.page, r.indices[0]));
                    let te = if multiline {
                        egui::TextEdit::multiline(&mut edit.text).desired_rows(r.lines.max(2))
                    } else {
                        egui::TextEdit::singleline(&mut edit.text)
                    };
                    let resp = ui.add(te.id(id).font(font.clone()).desired_width((rect.width() + 40.0).max(160.0)));
                    if !edit.focused {
                        if ui.ctx().memory(|m| m.has_focus(resp.id)) {
                            edit.focused = true;
                        } else if edit.frames < 10 {
                            resp.request_focus();
                        } else {
                            done = Some(false);
                        }
                    } else if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                        done = Some(false);
                    } else if keep || resp.lost_focus() {
                        done = Some(true);
                    }
                    if !missing.is_empty() {
                        ui.colored_label(
                            Color32::from_rgb(200, 90, 0),
                            if missing.chars().count() == 1 {
                                format!("This file's copy of {} has no {missing}, so it may show as a box.", r.font)
                            } else {
                                format!("This file's copy of {} has no {missing}, so these may show as boxes.", r.font)
                            },
                        );
                    } else if multiline {
                        ui.weak("Lines rewrap to the paragraph's width. Ctrl+Enter or click outside to keep, Esc to cancel");
                    } else {
                        ui.weak("Enter to keep, Esc to cancel");
                    }
                });
            });
        if let Some(keep) = done {
            let (page, indices, old, lines) = (edit.page, r.indices.clone(), r.text.clone(), r.lines);
            let text = edit.text.clone();
            self.para_edit = None;
            if keep && text != old {
                self.request = Some(if indices.len() == 1 && lines == 1 && !text.contains('\n') {
                    CanvasRequest::ReplaceText { page, index: indices[0], text }
                } else {
                    CanvasRequest::ReplaceParagraph { page, indices, text }
                });
            }
        }
    }

    /// Draws new text where it will go, and the box to type it in.
    fn new_text_editor(&mut self, ctx: &egui::Context, painter: &egui::Painter, page_screens: &[(usize, Rect)]) {
        let Some(&(_, screen)) = self.new_text.as_ref().and_then(|n| page_screens.iter().find(|(p, _)| *p == n.page)) else {
            return;
        };
        let map = self.page_map(self.new_text.as_ref().map_or(0, |n| n.page), screen);
        let z = self.layout.zoom();
        let (font, size, [r, g, b]) = (self.text_font, self.text_size, self.text_color);
        let color = Color32::from_rgb(r, g, b);
        let typed = self.new_text.as_ref().map(|n| n.text.clone()).unwrap_or_default();
        let choice = self.text_choice.get(&typed, font, self.text_face.as_ref()).clone();
        let mut face_pick = self.text_face.clone();
        let Some(n) = self.new_text.as_mut() else { return };
        let lines: Vec<&str> = if n.text.is_empty() { vec![""] } else { n.text.lines().collect() };
        let anchor = map.to_screen(n.x, n.y);
        // A preview of the text at its place and size. Turned views show
        // only where it starts, since the screen text cannot turn.
        let family = match choice.face.as_ref().and_then(|f| crate::fontpick::preview_family(ctx, f)) {
            Some(f) => f,
            None if font == StdFont::Mono && choice.face.is_none() => egui::FontFamily::Monospace,
            None => egui::FontFamily::Proportional,
        };
        if self.rotation == Rotation::NONE {
            for (k, line) in lines.iter().enumerate() {
                let at = map.to_screen(n.x, n.y + k as f32 * 1.2 * size);
                painter.text(at, egui::Align2::LEFT_TOP, line, egui::FontId::new((size * z).max(1.0), family.clone()), color);
            }
        }
        let caret = Rect::from_min_size(anchor, Vec2::new(1.5, size * z));
        painter.rect_filled(caret, 0.0, Color32::from_rgb(30, 110, 240));
        let below = map.to_screen(n.x, n.y + lines.len() as f32 * 1.2 * size);

        n.frames += 1;
        let mut done: Option<bool> = None;
        let (mut font_pick, mut size_pick, mut color_pick) = (font, size, [r, g, b]);
        egui::Area::new(egui::Id::unique("new-text"))
            .order(egui::Order::Foreground)
            .fixed_pos(Pos2::new(anchor.x, below.y.max(anchor.y) + 6.0))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                    let add_key = ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
                    let resp = ui.add(
                        egui::TextEdit::multiline(&mut n.text)
                            .id(egui::Id::unique(("new-text-box", n.page)))
                            .hint_text("Type the new text")
                            .desired_rows(2)
                            .desired_width(260.0),
                    );
                    if !n.focused {
                        if ui.ctx().memory(|m| m.has_focus(resp.id)) {
                            n.focused = true;
                        } else if n.frames < 10 {
                            resp.request_focus();
                        }
                    }
                    ui.horizontal(|ui| {
                        crate::fontpick::menu(ui, "new-text-font", &mut font_pick, &mut face_pick, 120.0);
                        ui.add(egui::DragValue::new(&mut size_pick).range(4.0..=200.0).speed(0.25).suffix(" pt"))
                            .on_hover_text("Size");
                        ui.color_edit_button_srgb(&mut color_pick).on_hover_text("Colour");
                    });
                    if let Some(note) = &choice.note {
                        ui.label(RichText::new(note).small().weak());
                    }
                    if let Some(problem) = &choice.problem {
                        ui.colored_label(ui.visuals().warn_fg_color, problem);
                    }
                    if choice.pending {
                        ui.label(RichText::new("Finding a font for these letters…").small().weak());
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
                    }
                    ui.horizontal(|ui| {
                        let ok = !n.text.trim().is_empty() && choice.ok();
                        if ui.add_enabled(ok, egui::Button::new("Add")).clicked() || (ok && add_key) {
                            done = Some(true);
                        }
                        if ui.button("Cancel").clicked() {
                            done = Some(false);
                        }
                        ui.weak("Ctrl+Enter to add, Esc to cancel. Click the page to move it.");
                    });
                    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                        done = Some(false);
                    }
                });
            });
        self.text_font = font_pick;
        self.text_face = face_pick;
        self.text_size = size_pick;
        self.text_color = color_pick;
        if let Some(keep) = done
            && let Some(n) = self.new_text.take()
            && keep
        {
            self.request = Some(self.add_text_request(n));
        }
    }

    /// Draws the copy or cover selection and its Place and Cancel bar.
    fn area_overlay(&mut self, ctx: &egui::Context, painter: &egui::Painter, svc: &RenderService, page_screens: &[(usize, Rect)], ppp: f32) {
        let doc = self.info.id;
        let Some(page) = self.area.as_ref().map(|a| a.page) else { return };
        let Some(&(_, screen)) = page_screens.iter().find(|(p, _)| *p == page) else { return };
        let map = self.page_map(page, screen);
        let mut soft = self.area_feather;
        let Some(a) = self.area.as_mut() else { return };
        a.draw(painter, &map, svc, doc, ppp, soft);
        if !a.is_ready() {
            return;
        }
        let command = self.area_command.take();
        let mut place = command == Some(AreaCommand::Place);
        let mut cancel = command == Some(AreaCommand::Cancel);
        let (mut add, mut remove) = (command == Some(AreaCommand::AddPatch), command == Some(AreaCommand::RemovePatch));
        let typing = ctx.text_edit_focused();
        egui::Area::new(egui::Id::unique("area-bar"))
            .order(egui::Order::Foreground)
            .fixed_pos(a.bar_anchor(&map))
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                    ui.set_max_width(380.0);
                    let hint = match a.mode {
                        AreaMode::Copy => "Drag the orange copy where it should go. Its corners resize it (hold Shift to stretch). Zoom in to line it up.",
                        AreaMode::Cover => "Drag the orange patch onto clean background. A patch smaller than the blue area repeats to fill it; add more patches to mix them. What the blue area hides is removed from the page.",
                    };
                    ui.add(egui::Label::new(egui::RichText::new(hint).weak()).selectable(false));
                    if a.mode == AreaMode::Cover {
                        ui.horizontal(|ui| {
                            add |= ui.add_enabled(a.patches().len() < MAX_PATCHES, egui::Button::new(format!("{} Patch", crate::theme::icon::PLUS))).clicked();
                            remove |= ui.add_enabled(a.patches().len() > 1, egui::Button::new(format!("{} Patch", crate::theme::icon::MINUS))).clicked();
                            ui.add(egui::Slider::new(&mut soft, 0.0..=12.0).text("smoothing").suffix(" pt"));
                        });
                    }
                    ui.horizontal(|ui| {
                        let label = if a.mode == AreaMode::Copy { "Place copy" } else { "Cover" };
                        place |= ui.button(label).clicked();
                        cancel |= ui.button("Cancel").clicked();
                        ui.add(egui::Label::new(egui::RichText::new("Enter / Esc").weak()).selectable(false));
                    });
                });
            });
        if add {
            a.add_patch(&map);
        }
        if remove {
            a.remove_patch();
        }
        if !typing {
            place |= ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            cancel |= ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        }
        if place {
            let shape = a.shape();
            let replace = self.area_replace.take();
            self.request = Some(match a.mode {
                AreaMode::Copy => {
                    let (source, dest) = a.source_dest();
                    CanvasRequest::CopyArea { page, shape, source, dest, replace }
                }
                AreaMode::Cover => CanvasRequest::CoverArea { page, shape, dest: a.area(), patches: a.patches().to_vec(), soft, replace },
            });
            self.area = None;
        } else if cancel {
            self.area = None;
            self.area_replace = None;
        }
        self.area_feather = soft;
    }

    /// Outlines the smart text sample, and the one being dragged out.
    fn smart_overlay(&self, painter: &egui::Painter, page_screens: &[(usize, Rect)]) {
        if self.tool != Tool::SmartText {
            return;
        }
        let drag = self.smart_drag.map(|(p, a, b)| (p, PageRect { x: a.0.min(b.0), y: a.1.min(b.1), w: (a.0 - b.0).abs(), h: (a.1 - b.1).abs() }));
        for (page, r) in drag.into_iter().chain(self.smart_sample) {
            let Some(&(_, screen)) = page_screens.iter().find(|(p, _)| *p == page) else { continue };
            let map = self.page_map(page, screen);
            let corners = [(r.x, r.y), (r.x + r.w, r.y), (r.x + r.w, r.y + r.h), (r.x, r.y + r.h)];
            crate::area::stroke_outline(painter, &map, &corners, Color32::from_rgb(120, 80, 230), true);
        }
    }

    /// Draws the picture or signature being placed and its Place and Cancel bar.
    fn place_overlay(&mut self, ctx: &egui::Context, painter: &egui::Painter, page_screens: &[(usize, Rect)]) {
        let Some(page) = self.place.as_ref().map(|p| p.page) else { return };
        let Some(&(_, screen)) = page_screens.iter().find(|(p, _)| *p == page) else { return };
        let map = self.page_map(page, screen);
        let Some(pl) = self.place.as_mut() else { return };
        pl.draw(painter, &map);
        let command = self.place_command.take();
        let mut place = command == Some(AreaCommand::Place);
        let mut cancel = command == Some(AreaCommand::Cancel);
        let typing = ctx.text_edit_focused();
        let (at, pivot) = pl.bar_anchor(&map, painter.clip_rect(), 90.0);
        egui::Area::new(egui::Id::unique("place-bar"))
            .order(egui::Order::Foreground)
            .pivot(pivot)
            .fixed_pos(at)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                    ui.set_max_width(380.0);
                    let hint = format!(
                        "Drag the {} into place, or click where it should go. Its corners resize it (hold Shift to stretch).",
                        pl.kind.noun()
                    );
                    ui.add(egui::Label::new(egui::RichText::new(hint).weak()).selectable(false));
                    if pl.color_mut().is_some() {
                        ui.horizontal(|ui| {
                            if let Some(c) = pl.color_mut() {
                                ui.color_edit_button_srgb(c);
                                ui.label("colour");
                            }
                            if let Some(mut pt) = pl.pen_points()
                                && ui.add(egui::Slider::new(&mut pt, 0.3..=6.0).text("pen").suffix(" pt").fixed_decimals(1)).changed()
                            {
                                pl.set_pen_points(pt);
                            }
                        });
                    }
                    ui.horizontal(|ui| {
                        place |= ui.button(format!("Place {}", pl.kind.noun())).clicked();
                        cancel |= ui.button("Cancel").clicked();
                        ui.add(egui::Label::new(egui::RichText::new("Enter / Esc").weak()).selectable(false));
                    });
                });
            });
        if !typing {
            place |= ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            cancel |= ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        }
        if place {
            let op = pl.stamp.op(pl.page, pl.rect);
            self.request = Some(CanvasRequest::Place { op, replace: self.place_replace.take() });
            self.place = None;
        } else if cancel {
            self.place = None;
            self.place_replace = None;
        }
    }

    /// Starts filling in a field the user clicked. Boxes and buttons change
    /// at once; text and lists open an editor over the field.
    fn click_field(&mut self, page: usize, f: FormField) {
        let set = |value| Some(CanvasRequest::SetField { page, index: f.index, value });
        match f.kind {
            FieldKind::CheckBox => self.request = set(FieldValue::Checked(!f.checked)),
            FieldKind::Radio if !f.checked => self.request = set(FieldValue::Checked(true)),
            FieldKind::Radio => {}
            _ => {
                let text = f.value.replace("\r\n", "\n").replace('\r', "\n");
                self.field_edit = Some(FieldEdit { page, field: f, text, frames: 0, focused: false });
            }
        }
    }

    /// Draws the open field editor, if its page is on screen.
    fn field_editor(&mut self, ctx: &egui::Context, page_screens: &[(usize, Rect)]) {
        let Some(edit) = self.field_edit.as_mut() else { return };
        let Some(&(_, screen)) = page_screens.iter().find(|(p, _)| *p == edit.page) else { return };
        let f = &edit.field;
        let (w, h) = self.sizes[edit.page];
        let z = self.layout.zoom();
        let (x, y, rw, rh) = self.rotation.rect_to_display(w, h, (f.rect.x, f.rect.y, f.rect.w, f.rect.h));
        let rect = Rect::from_min_size(screen.min + Vec2::new(x * z, y * z), Vec2::new(rw * z, rh * z));
        let font = egui::FontId::proportional((11.0 * z).clamp(9.0, 28.0));
        let mut done: Option<Option<FieldValue>> = None;
        let (typed, multiline, password) = match f.kind {
            FieldKind::Text { multiline, password } => (true, multiline, password),
            FieldKind::ComboBox { editable: true } => (true, false, false),
            _ => (false, false, false),
        };
        let fresh = edit.frames == 0;
        edit.frames += 1;
        let area = egui::Area::new(egui::Id::unique("field-editor"))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .show(ctx, |ui| {
                if typed {
                    let te = if multiline {
                        egui::TextEdit::multiline(&mut edit.text).desired_rows(((rh * z) / 16.0).max(1.0) as usize)
                    } else {
                        egui::TextEdit::singleline(&mut edit.text)
                    };
                    let te = te
                        .id(egui::Id::unique(("field-edit", edit.page, f.index)))
                        .font(font.clone())
                        .desired_width(rect.width().max(60.0) - 8.0)
                        .margin(egui::Margin::same(3))
                        .password(password);
                    let r = ui.add(te);
                    if !edit.focused {
                        // Widget focus only: the window itself may not have
                        // the keyboard yet.
                        if ui.ctx().memory(|m| m.has_focus(r.id)) {
                            edit.focused = true;
                        } else if edit.frames < 10 {
                            r.request_focus();
                        } else {
                            done = Some(None);
                        }
                    } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        done = Some(None);
                    } else if r.lost_focus() {
                        // Enter in a one-line field, Tab, or a click elsewhere keeps the text.
                        done = Some((edit.text != f.value).then(|| FieldValue::Text(edit.text.clone())));
                    }
                } else {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_min_width(rect.width().max(120.0));
                        for (i, label) in f.options.iter().enumerate() {
                            let on = f.selected.contains(&i) || (f.selected.is_empty() && *label == f.value);
                            if ui.selectable_label(on, label).clicked() {
                                done = Some((!on).then_some(FieldValue::Choice(i)));
                            }
                        }
                        if f.options.is_empty() {
                            ui.weak("This list has no options");
                        }
                    });
                    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        done = Some(None);
                    }
                }
            });
        if done.is_none() && !fresh && !typed && area.response.clicked_elsewhere() {
            done = Some(None);
        }
        if let Some(value) = done {
            let (page, index) = (edit.page, f.index);
            self.field_edit = None;
            if let Some(value) = value {
                self.request = Some(CanvasRequest::SetField { page, index, value });
            }
        }
    }

    /// Point on the unrotated page (points, top-left origin) under a screen position.
    fn page_point(&self, page: usize, page_screen: Rect, pos: Pos2) -> (f32, f32) {
        let z = self.layout.zoom();
        let d = (pos - page_screen.min) / z;
        let (w, h) = self.sizes[page];
        self.rotation.to_page(w, h, d.x, d.y)
    }

    /// Screen rectangle of a box given on the unrotated page.
    fn screen_rect(&self, page: usize, page_screen: Rect, b: Box2) -> Rect {
        let z = self.layout.zoom();
        let (w, h) = self.sizes[page];
        let (x, y, rw, rh) = self.rotation.rect_to_display(w, h, b);
        Rect::from_min_size(page_screen.min + Vec2::new(x * z, y * z), Vec2::new(rw * z, rh * z))
    }

    fn caret_at(&mut self, svc: &RenderService, page: usize, page_screen: Rect, pos: Pos2) -> Option<TextPos> {
        self.ensure_text(svc, page);
        let (x, y) = self.page_point(page, page_screen, pos);
        let t = &self.text[&page];
        selection::caret_at(&t.boxes, x, y).map(|caret| TextPos { page, caret })
    }

    pub fn select_all(&mut self) {
        let last = self.page_count().saturating_sub(1);
        self.selection = Some(Selection {
            anchor: TextPos { page: 0, caret: 0 },
            focus: TextPos { page: last, caret: usize::MAX },
        });
    }

    /// The selected text. Whole pages in the middle of a long selection come
    /// from the engine's page text, so selecting everything stays quick.
    pub fn selected_text(&mut self, svc: &RenderService) -> String {
        let Some(sel) = self.selection.filter(|s| !s.is_empty()) else { return String::new() };
        let mut out = String::new();
        for page in sel.pages() {
            let whole = page > sel.start().page && page < sel.end().page
                || (sel.start() == TextPos { page, caret: 0 } && sel.end().page > page);
            let part = if whole && !self.text.contains_key(&page) {
                svc.page_text(self.info.id, page).map(|t| selection::text_of(t.chars())).unwrap_or_default()
            } else {
                self.ensure_text(svc, page);
                let t = &self.text[&page];
                match sel.range_on(page, t.chars.len()) {
                    Some(r) => selection::text_of(t.chars[r].iter().copied()),
                    None => String::new(),
                }
            };
            if !out.is_empty() && !part.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            out.push_str(&part);
        }
        out
    }

    fn follow(&mut self, target: &LinkTarget) {
        match target {
            LinkTarget::Page { page, top } => {
                let page = (*page).min(self.page_count().saturating_sub(1));
                self.push_history();
                let mut y = self.layout.scroll_offset_for_page(page);
                if let (Some(top), true) = (top, self.rotation == Rotation::NONE) {
                    let h = self.sizes[page].1;
                    y += top.clamp(0.0, h) * self.layout.zoom();
                }
                self.pending_scroll = Some(Vec2::new(self.last_offset.x, y));
                self.current_page = page;
            }
            LinkTarget::Uri(u) => self.request = Some(CanvasRequest::OpenUri(u.clone())),
            LinkTarget::Unsupported => self.request = Some(CanvasRequest::Unsupported),
        }
    }

    // ---- canvas -----------------------------------------------------------

    pub fn show_canvas(&mut self, ui: &mut egui::Ui, svc: &RenderService) {
        let ctx = ui.ctx().clone();
        let ppp = ctx.pixels_per_point();
        let avail = ui.available_size();

        // Fit modes follow the window; a changed factor needs a new layout.
        let scrollbar = ui.spacing().scroll.bar_width + 4.0;
        let mut z = self.zoom;
        let fit_w = match self.mode {
            LayoutMode::Continuous => self.max_w,
            LayoutMode::Facing => 2.0 * self.max_w + pe_core::layout::PAGE_GAP,
        };
        z.apply_fit(avail.x - scrollbar, avail.y, fit_w, self.max_h, pe_core::layout::MARGIN);
        if (z.factor - self.layout.zoom()).abs() > 1e-4 {
            if self.drawn_once && self.zoom_anchor.is_none() && self.zoom.fit != FitMode::None {
                // Window resize in a fit mode: keep the current page in place.
                let content = self.last_offset + self.viewport_size / 2.0 - self.centering_offset();
                if let Some((p, fx, fy)) = self.layout.anchor_at(content.x, content.y) {
                    self.zoom_anchor = Some((p, fx, fy, self.viewport_size / 2.0));
                }
            }
            self.zoom = z;
            self.relayout();
        } else {
            self.zoom = z;
        }
        self.viewport_size = avail;
        if self.canvas_shown && let Some(p) = self.restore_page.take() {
            self.go_to_page(p);
        }

        if let Some((p, fx, fy, anchor)) = self.zoom_anchor.take()
            && let Some((x, y)) = self.layout.point_for_anchor(p, fx, fy) {
                let c = self.centering_offset();
                let off = Vec2::new(x, y) + c - anchor;
                self.pending_scroll = Some(Vec2::new(off.x.max(0.0), off.y.max(0.0)));
            }

        let (cw, ch) = self.layout.content_size();
        // Pages are the content; egui's edge fade would wash out their margins.
        ui.spacing_mut().scroll.fade.strength = 0.0;
        let mut area = egui::ScrollArea::both()
            .id_salt("pdf-canvas")
            .auto_shrink(false)
            .animated(false);
        if let Some(off) = self.pending_scroll.take() {
            area = area.scroll_offset(off);
        }

        let mut ctrl_zoom: Option<(f32, Vec2)> = None;
        let mut drag_scroll = 0.0f32;
        let out = area.show_viewport(ui, |ui, viewport| {
            ui.set_min_size(Vec2::new(cw.max(viewport.width()), ch));
            let origin = ui.max_rect().min;
            let centre = self.centering_offset();
            let to_screen = |x: f32, y: f32| origin + centre + Vec2::new(x, y);
            let view_screen = viewport.translate(origin.to_vec2());

            // Drag selects text; Ctrl + wheel or pinch zooms at the pointer.
            let canvas_resp = ui.interact(view_screen, ui.scope_id().with("canvas"), egui::Sense::click_and_drag());
            if canvas_resp.hovered() {
                let zd = ui.input(|i| i.zoom_delta());
                if (zd - 1.0).abs() > 1e-3
                    && let Some(p) = ui.input(|i| i.pointer.hover_pos()) {
                        ctrl_zoom = Some((zd, p - (origin + viewport.min.to_vec2())));
                    }
            }

            let view = PixelRect::new(viewport.min.x - centre.x, viewport.min.y, viewport.width(), viewport.height());
            let visible = self.layout.visible(view);
            self.current_page = self.layout.current_page(view);
            let painter = ui.painter_at(view_screen);
            let scale = self.zoom.factor * ppp;
            let scale_milli = (scale * 1000.0).round().max(1.0) as u32;
            let rot = self.rotation.quarter_turns();

            let page_screens: Vec<(usize, Rect)> = visible
                .iter()
                .map(|&p| {
                    let r = self.layout.slot(p).expect("visible page has a slot").rect;
                    (p, Rect::from_min_size(to_screen(r.x, r.y), Vec2::new(r.w, r.h)))
                })
                .collect();

            // ---- pointer: links, selection, cursor ----
            let pointer = ui.input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos()));
            let under = pointer.and_then(|pos| page_screens.iter().find(|(_, r)| r.contains(pos)).copied());
            let mut hover_link: Option<LinkTarget> = None;
            let mut hover_comment: Option<Comment> = None;
            let mut hover_field: Option<(usize, FormField)> = None;
            let mut hover_para: Option<(usize, Paragraph)> = None;
            let plain = matches!(self.tool, Tool::Select | Tool::Note);
            // Smart text places like a picture once its look is picked.
            let placing_tool = matches!(self.tool, Tool::Image | Tool::Sign | Tool::Stamp) || (self.tool == Tool::SmartText && self.place.is_some());
            if let (Some(pos), Some((p, rect))) = (pointer, under)
                && (canvas_resp.hovered() || canvas_resp.dragged())
            {
                self.ensure_links(svc, p);
                let (x, y) = self.page_point(p, rect, pos);
                hover_link = self.links[&p].iter().find(|l| l.rect.contains(x, y)).map(|l| l.target.clone());
                self.ensure_comments(svc, p);
                hover_comment = self.comments[&p].iter().rev().find(|c| c.rect.contains(x, y)).cloned();
                self.ensure_fields(svc, p);
                hover_field = self
                    .fields
                    .get(&p)
                    .and_then(|fs| fs.iter().find(|f| f.is_fillable() && f.rect.contains(x, y)))
                    .map(|f| (p, f.clone()));
                if !plain {
                    hover_field = None;
                    hover_link = None;
                }
                if self.tool == Tool::EditText {
                    self.ensure_paras(svc, p);
                    // The smallest paragraph under the pointer, so a word in
                    // its own style inside a larger block can still be picked.
                    hover_para = self.paras[&p]
                        .iter()
                        .filter(|r| r.rect.contains(x, y))
                        .min_by(|a, b| (a.rect.w * a.rect.h).total_cmp(&(b.rect.w * b.rect.h)))
                        .map(|r| (p, r.clone()));
                    if hover_para.is_some() {
                        ctx.set_cursor_icon(CursorIcon::Text);
                    }
                } else if self.tool == Tool::AddText {
                    ctx.set_cursor_icon(CursorIcon::Text);
                } else if let Tool::Area(_) = self.tool {
                    let icon = match &self.area {
                        Some(a) if a.page == p => a.cursor(&self.page_map(p, rect), pos),
                        _ => CursorIcon::Crosshair,
                    };
                    ctx.set_cursor_icon(icon);
                } else if self.tool == Tool::SmartText && !placing_tool {
                    ctx.set_cursor_icon(CursorIcon::Crosshair);
                } else if placing_tool {
                    let icon = match &self.place {
                        Some(pl) if pl.page == p => pl.cursor(&self.page_map(p, rect), pos),
                        Some(_) => CursorIcon::Crosshair,
                        None if self.stamp_armed.is_some() => CursorIcon::Crosshair,
                        None => CursorIcon::Default,
                    };
                    ctx.set_cursor_icon(icon);
                } else if matches!(self.tool, Tool::Note | Tool::Redact | Tool::Draw) {
                    ctx.set_cursor_icon(CursorIcon::Crosshair);
                } else if !self.dragging {
                    if let Some((_, f)) = &hover_field {
                        let typed = matches!(f.kind, FieldKind::Text { .. } | FieldKind::ComboBox { editable: true });
                        ctx.set_cursor_icon(if typed { CursorIcon::Text } else { CursorIcon::PointingHand });
                    } else if hover_link.is_some() {
                        ctx.set_cursor_icon(CursorIcon::PointingHand);
                    } else if hover_comment.is_some() {
                        ctx.set_cursor_icon(CursorIcon::Help);
                    } else {
                        self.ensure_text(svc, p);
                        if self.text[&p].boxes.iter().any(|b| x >= b.0 && x <= b.0 + b.2 && y >= b.1 && y <= b.1 + b.3) {
                            ctx.set_cursor_icon(CursorIcon::Text);
                        }
                    }
                }
            }

            // A note's text, or the text attached to a highlight, shows on hover.
            if let Some(c) = hover_comment.filter(|_| !self.dragging && self.tool == Tool::Select) {
                canvas_resp.clone().on_hover_ui_at_pointer(|ui| {
                    ui.set_max_width(320.0);
                    if let Some(a) = &c.author {
                        ui.strong(a);
                    }
                    ui.label(&c.text);
                });
            }

            // A drag selects text even when it starts on a link; a plain click follows it.
            // The drag starts where the button went down, not where the
            // pointer is once it has moved far enough to count as a drag.
            let press = ui.input(|i| i.pointer.press_origin()).or(pointer);
            let press_page = press.and_then(|pos| page_screens.iter().find(|(_, r)| r.contains(pos)).copied());
            if canvas_resp.drag_started_by(egui::PointerButton::Primary)
                && hover_field.is_none()
                && plain
                && let (Some(pos), Some((p, rect))) = (press, press_page)
                    && let Some(c) = self.caret_at(svc, p, rect, pos)
                {
                    self.selection = Some(Selection::caret(c));
                    self.dragging = true;
                }
            if self.dragging {
                ctx.set_cursor_icon(CursorIcon::Text);
                if let Some(pos) = pointer {
                    // Between pages, the nearest page decides.
                    let nearest = page_screens.iter().min_by(|a, b| {
                        let da = a.1.distance_to_pos(pos);
                        let db = b.1.distance_to_pos(pos);
                        da.total_cmp(&db)
                    });
                    if let Some(&(p, rect)) = nearest
                        && let Some(c) = self.caret_at(svc, p, rect, pos)
                        && let Some(sel) = self.selection.as_mut()
                    {
                        sel.focus = c;
                    }
                    // Dragging past the top or bottom edge scrolls.
                    if pos.y < view_screen.top() + 16.0 {
                        drag_scroll = -(view_screen.top() + 16.0 - pos.y).clamp(4.0, 40.0);
                    } else if pos.y > view_screen.bottom() - 16.0 {
                        drag_scroll = (pos.y - view_screen.bottom() + 16.0).clamp(4.0, 40.0);
                    }
                }
                if !canvas_resp.dragged() {
                    self.dragging = false;
                }
            }

            // The copy and cover tools: a drag draws a selection, or moves and
            // resizes what is already there.
            if let Tool::Area(mode) = self.tool {
                let screen_of = |p: usize| {
                    self.layout.slot(p).map(|s| Rect::from_min_size(to_screen(s.rect.x, s.rect.y), Vec2::new(s.rect.w, s.rect.h)))
                };
                if canvas_resp.drag_started_by(egui::PointerButton::Primary)
                    && let (Some(pos), Some((p, rect))) = (press, press_page)
                {
                    self.selection = None;
                    let map = self.page_map(p, rect);
                    let grabbed = self.area.as_mut().is_some_and(|a| a.page == p && a.press(&map, pos));
                    if !grabbed {
                        self.area = Some(AreaEdit::start(p, mode, self.area_shape, map.to_page(pos)));
                    }
                }
                let shift = ui.input(|i| i.modifiers.shift);
                if let Some(a) = self.area.as_mut()
                    && a.is_dragging()
                    && let Some(screen) = screen_of(a.page)
                {
                    let (w, h) = self.sizes[a.page];
                    let map = PageMap { min: screen.min, zoom: self.layout.zoom(), w, h, rot: self.rotation };
                    if canvas_resp.dragged()
                        && let Some(pos) = pointer
                    {
                        a.drag(&map, pos, shift);
                    }
                    if !canvas_resp.dragged() && !a.release() {
                        self.area = None;
                    }
                }
            } else if self.tool == Tool::Draw {
                let step = 1.5 / self.layout.zoom();
                let shift = ui.input(|i| i.modifiers.shift);
                if self.sketch.mode == DrawMode::Eraser {
                    // A click or drag over a drawn stroke or shape takes it out.
                    if (canvas_resp.clicked() || canvas_resp.dragged())
                        && self.request.is_none()
                        && let (Some(pos), Some((p, rect))) = (pointer, under)
                    {
                        let at = self.page_map(p, rect).to_page(pos);
                        let slack = 4.0 / self.layout.zoom();
                        let hit = self.edits.iter().enumerate().rev().find_map(|(i, op)| match op {
                            EditOp::AddShapes { page, shapes } if *page == p && shapes.iter().any(|s| s.hit(at, slack)) => Some(i),
                            _ => None,
                        });
                        if let Some(index) = hit {
                            self.request = Some(CanvasRequest::Erase { index });
                        }
                    }
                } else {
                    if canvas_resp.drag_started_by(egui::PointerButton::Primary)
                        && let (Some(pos), Some((p, rect))) = (press, press_page)
                    {
                        self.selection = None;
                        let map = self.page_map(p, rect);
                        self.sketch.press(p, map.clamp(map.to_page(pos)));
                    }
                    if let Some(p) = self.sketch.live_page()
                        && let Some(pos) = pointer
                        && let Some(slot) = self.layout.slot(p)
                    {
                        let screen = Rect::from_min_size(to_screen(slot.rect.x, slot.rect.y), Vec2::new(slot.rect.w, slot.rect.h));
                        let (w, h) = self.sizes[p];
                        let map = PageMap { min: screen.min, zoom: self.layout.zoom(), w, h, rot: self.rotation };
                        if canvas_resp.dragged() {
                            self.sketch.drag(map.clamp(map.to_page(pos)), step);
                        }
                    }
                    if !canvas_resp.dragged()
                        && self.sketch.is_drawing()
                        && let Some((page, shape)) = self.sketch.release(shift)
                    {
                        self.request = Some(CanvasRequest::Place { op: EditOp::AddShapes { page, shapes: vec![shape] }, replace: None });
                    }
                    // A plain click with the pen leaves a dot.
                    if canvas_resp.clicked()
                        && matches!(self.sketch.mode, DrawMode::Pen | DrawMode::Highlighter)
                        && let (Some(pos), Some((p, rect))) = (pointer, under)
                    {
                        let map = self.page_map(p, rect);
                        self.sketch.press(p, map.to_page(pos));
                        if let Some((page, shape)) = self.sketch.release(false) {
                            self.request = Some(CanvasRequest::Place { op: EditOp::AddShapes { page, shapes: vec![shape] }, replace: None });
                        }
                    }
                }
            } else if self.tool == Tool::Redact {
                // A drag marks an area; a click on a mark drops it.
                if canvas_resp.drag_started_by(egui::PointerButton::Primary)
                    && let (Some(pos), Some((p, rect))) = (press, press_page)
                {
                    self.selection = None;
                    let at = self.page_map(p, rect).to_page(pos);
                    self.redact_drag = Some((p, at, at));
                }
                if let Some((p, _, end)) = self.redact_drag.as_mut()
                    && let Some(pos) = pointer
                    && let Some(slot) = self.layout.slot(*p)
                {
                    let screen = Rect::from_min_size(to_screen(slot.rect.x, slot.rect.y), Vec2::new(slot.rect.w, slot.rect.h));
                    let (w, h) = self.sizes[*p];
                    let map = PageMap { min: screen.min, zoom: self.layout.zoom(), w, h, rot: self.rotation };
                    *end = map.clamp(map.to_page(pos));
                }
                if !canvas_resp.dragged()
                    && let Some((p, a, b)) = self.redact_drag.take()
                {
                    let rect = PageRect { x: a.0.min(b.0), y: a.1.min(b.1), w: (a.0 - b.0).abs(), h: (a.1 - b.1).abs() };
                    if rect.w >= 2.0 && rect.h >= 2.0 {
                        self.redact_marks.push((p, rect));
                    }
                }
                if canvas_resp.clicked()
                    && let (Some(pos), Some((p, rect))) = (pointer, under)
                {
                    let (x, y) = self.page_map(p, rect).to_page(pos);
                    if let Some(i) = self.redact_marks.iter().rposition(|(mp, r)| *mp == p && r.contains(x, y)) {
                        self.redact_marks.remove(i);
                    }
                }
            } else if self.tool == Tool::SmartText && !placing_tool {
                // A drag picks the sample.
                if canvas_resp.drag_started_by(egui::PointerButton::Primary)
                    && let (Some(pos), Some((p, rect))) = (press, press_page)
                {
                    self.selection = None;
                    let at = self.page_map(p, rect).to_page(pos);
                    self.smart_drag = Some((p, at, at));
                }
                if let Some((p, _, end)) = self.smart_drag.as_mut()
                    && let Some(pos) = pointer
                    && let Some(slot) = self.layout.slot(*p)
                {
                    let screen = Rect::from_min_size(to_screen(slot.rect.x, slot.rect.y), Vec2::new(slot.rect.w, slot.rect.h));
                    let (w, h) = self.sizes[*p];
                    let map = PageMap { min: screen.min, zoom: self.layout.zoom(), w, h, rot: self.rotation };
                    *end = map.clamp(map.to_page(pos));
                }
                if !canvas_resp.dragged()
                    && let Some((p, a, b)) = self.smart_drag.take()
                {
                    let rect = PageRect { x: a.0.min(b.0), y: a.1.min(b.1), w: (a.0 - b.0).abs(), h: (a.1 - b.1).abs() };
                    if rect.w >= 4.0 && rect.h >= 4.0 {
                        self.smart_sample = Some((p, rect));
                        self.request = Some(CanvasRequest::SmartSample { page: p, rect });
                    }
                }
            } else if placing_tool {
                // A drag moves or resizes the box; a click elsewhere on a
                // page brings the box there.
                if canvas_resp.drag_started_by(egui::PointerButton::Primary)
                    && let (Some(pos), Some((p, rect))) = (press, press_page)
                {
                    self.selection = None;
                    let map = self.page_map(p, rect);
                    self.arm_stamp_at(p, &map, map.to_page(pos));
                    if let Some(pl) = self.place.as_mut()
                        && !(pl.page == p && pl.press(&map, pos))
                    {
                        pl.move_to(p, &map, map.to_page(pos));
                        pl.press(&map, pos);
                    }
                }
                if canvas_resp.clicked()
                    && let (Some(pos), Some((p, rect))) = (pointer, under)
                {
                    let map = self.page_map(p, rect);
                    self.arm_stamp_at(p, &map, map.to_page(pos));
                    if let Some(pl) = self.place.as_mut()
                        && !(pl.page == p && pl.rect.contains(map.to_page(pos).0, map.to_page(pos).1))
                    {
                        pl.move_to(p, &map, map.to_page(pos));
                    }
                }
                let shift = ui.input(|i| i.modifiers.shift);
                if let Some(pl) = self.place.as_mut()
                    && pl.is_dragging()
                    && let Some(slot) = self.layout.slot(pl.page)
                {
                    let screen = Rect::from_min_size(to_screen(slot.rect.x, slot.rect.y), Vec2::new(slot.rect.w, slot.rect.h));
                    let (w, h) = self.sizes[pl.page];
                    let map = PageMap { min: screen.min, zoom: self.layout.zoom(), w, h, rot: self.rotation };
                    if canvas_resp.dragged()
                        && let Some(pos) = pointer
                    {
                        pl.drag(&map, pos, shift);
                    }
                    if !canvas_resp.dragged() {
                        pl.release();
                    }
                }
            } else if self.tool == Tool::AddText {
                if canvas_resp.clicked()
                    && let (Some(pos), Some((p, rect))) = (pointer, under)
                {
                    self.selection = None;
                    let (x, y) = self.page_point(p, rect, pos);
                    match self.new_text.take() {
                        // A click elsewhere keeps typed text.
                        Some(n) if !n.text.trim().is_empty() => self.request = Some(self.add_text_request(n)),
                        // An empty box moves to the click.
                        Some(n) => self.new_text = Some(NewText { page: p, x, y, frames: 0, focused: false, ..n }),
                        None => self.new_text = Some(NewText { page: p, x, y, text: String::new(), frames: 0, focused: false }),
                    }
                }
            } else if self.tool == Tool::EditText {
                if canvas_resp.clicked() {
                    self.selection = None;
                    self.para_edit = hover_para.clone().map(|(page, para)| ParaEdit {
                        page,
                        text: para.text.clone(),
                        para,
                        frames: 0,
                        focused: false,
                        checked: None,
                    });
                }
            } else if canvas_resp.triple_clicked() || canvas_resp.double_clicked() {
                if let (Some(pos), Some((p, rect))) = (pointer, under) {
                    self.ensure_text(svc, p);
                    let (x, y) = self.page_point(p, rect, pos);
                    let t = &self.text[&p];
                    if let Some(i) = selection::nearest_char(&t.boxes, x, y) {
                        let r = if canvas_resp.triple_clicked() {
                            let brk = |c: &char| *c == '\n' || *c == '\r';
                            let s = t.chars[..i].iter().rposition(brk).map(|k| k + 1).unwrap_or(0);
                            let e = t.chars[i..].iter().position(brk).map(|k| k + i).unwrap_or(t.chars.len());
                            s..e
                        } else {
                            selection::word_at(&t.chars, i)
                        };
                        self.selection = Some(Selection {
                            anchor: TextPos { page: p, caret: r.start },
                            focus: TextPos { page: p, caret: r.end },
                        });
                    }
                }
            } else if canvas_resp.clicked() && self.tool == Tool::Note {
                if let (Some(pos), Some((p, rect))) = (pointer, under) {
                    let (x, y) = self.page_point(p, rect, pos);
                    self.request = Some(CanvasRequest::PlaceNote { page: p, x, y });
                }
            } else if canvas_resp.clicked() && hover_field.is_some() {
                if let Some((p, f)) = hover_field.clone() {
                    self.selection = None;
                    self.click_field(p, f);
                }
            } else if canvas_resp.clicked() && !matches!(self.tool, Tool::Redact | Tool::Draw | Tool::Stamp) {
                // A click on an earlier change opens it for changing; it wins
                // over a link underneath, since the change is drawn on top.
                let edit_hit = match (pointer, under) {
                    (Some(pos), Some((p, rect))) => {
                        let (x, y) = self.page_point(p, rect, pos);
                        history::hit(&self.edits, p, x, y)
                    }
                    _ => None,
                };
                match (edit_hit, hover_link.clone()) {
                    (Some(index), _) => {
                        self.selection = None;
                        self.request = Some(CanvasRequest::PickEdit { index });
                    }
                    (None, Some(target)) => self.follow(&target),
                    (None, None) => self.selection = None,
                }
            }

            // ---- drawing ----
            let mut wanted: Vec<TileKey> = Vec::new();
            for &(p, screen) in &page_screens {
                // A soft shadow all round and a thin border on every side, so
                // each page's edge shows clearly against the canvas. The border
                // sits just outside the page, where page pictures never reach.
                painter.rect_filled(screen.expand(3.0).translate(Vec2::new(0.0, 1.0)), 4.0, Color32::from_black_alpha(28));
                painter.rect_filled(screen.expand(1.5).translate(Vec2::new(0.0, 0.5)), 2.0, Color32::from_black_alpha(40));
                painter.rect_filled(screen, 0.0, Color32::WHITE);
                painter.rect_stroke(screen, 0.0, Stroke::new(1.5, Color32::from_gray(150)), StrokeKind::Outside);

                // Low-resolution placeholder, stretched, until sharp tiles land.
                if let Some((_, t)) = self.thumbs.get(&p) {
                    painter.image(t.id(), screen, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                }

                if let Some(why) = self.failed_pages.get(&p) {
                    painter.text(
                        screen.center(),
                        egui::Align2::CENTER_CENTER,
                        why,
                        egui::FontId::proportional(13.0),
                        Color32::from_gray(90),
                    );
                    continue;
                }

                // Sharp tiles in physical pixels of this page.
                let r = self.layout.slot(p).expect("visible page has a slot").rect;
                let pw = pe_core::pixel_extent(self.disp[p].0, scale);
                let ph = pe_core::pixel_extent(self.disp[p].1, scale);
                let vis_in_page = PixelRect::new(
                    (view.x - r.x) * ppp,
                    (view.y - r.y) * ppp,
                    view.w * ppp,
                    view.h * ppp,
                );
                for (tx, ty) in tiles_in_view(pw, ph, TILE_PX, vis_in_page) {
                    let key = TileKey { doc: self.info.id, page: p, scale_milli, tile_px: TILE_PX, tx, ty, rotation: rot };
                    if let Some(tex) = self.tiles.get(&key) {
                        let x0 = (tx * TILE_PX) as f32 / ppp;
                        let y0 = (ty * TILE_PX) as f32 / ppp;
                        let size = tex.resolution_vec2() / ppp;
                        let rect = Rect::from_min_size(screen.min + Vec2::new(x0, y0), size);
                        painter.image(tex.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    } else {
                        wanted.push(key);
                    }
                }

                // The change open in the edit pane.
                if let Some((hp, rects)) = self.picked.and_then(|i| history::region_now(&self.edits, i))
                    && hp == p
                    && !self.area_is_reopened()
                {
                    for r in rects {
                        let rr = self.screen_rect(p, screen, (r.x, r.y, r.w, r.h)).expand(3.0);
                        painter.rect_stroke(rr, 2.0, Stroke::new(1.5, Color32::from_rgb(40, 120, 255)), StrokeKind::Outside);
                    }
                }

                // Areas marked for redaction, and the one being drawn.
                let drawing = self.redact_drag.filter(|d| d.0 == p).map(|(_, a, b)| PageRect {
                    x: a.0.min(b.0),
                    y: a.1.min(b.1),
                    w: (a.0 - b.0).abs(),
                    h: (a.1 - b.1).abs(),
                });
                for r in self.redact_marks.iter().filter(|m| m.0 == p).map(|m| m.1).chain(drawing) {
                    let rr = self.screen_rect(p, screen, (r.x, r.y, r.w, r.h));
                    painter.rect_filled(rr, 0.0, Color32::from_rgba_unmultiplied(0, 0, 0, 120));
                    painter.rect_stroke(rr, 0.0, Stroke::new(1.5, Color32::from_rgb(220, 40, 40)), StrokeKind::Inside);
                }

                // The stroke or shape being drawn.
                if let Some((sp, shape)) = self.sketch.live_shape(ui.input(|i| i.modifiers.shift))
                    && sp == p
                {
                    crate::sketch::paint(&painter, &self.page_map(p, screen), &shape);
                }

                // Search highlights.
                for (i, hit) in self.search_hits.iter().enumerate().filter(|(_, h)| h.page == p) {
                    let current = self.search_current == Some(i);
                    let fill = if current {
                        Color32::from_rgba_unmultiplied(255, 140, 0, 110)
                    } else {
                        Color32::from_rgba_unmultiplied(255, 220, 0, 90)
                    };
                    for hr in &hit.rects {
                        let rr = self.screen_rect(p, screen, (hr.x, hr.y, hr.w, hr.h)).expand(1.5);
                        painter.rect_filled(rr, 1.0, fill);
                        if current {
                            painter.rect_stroke(rr, 1.0, Stroke::new(1.5, Color32::from_rgb(230, 100, 0)), StrokeKind::Outside);
                        }
                    }
                }

                // Form fields a person can fill in get a light tint, the way
                // other readers mark them; the one under the pointer gets a frame.
                if let Some(fields) = self.fields.get(&p) {
                    for f in fields.iter().filter(|f| f.is_fillable()) {
                        let rr = self.screen_rect(p, screen, (f.rect.x, f.rect.y, f.rect.w, f.rect.h));
                        painter.rect_filled(rr, 0.0, Color32::from_rgba_unmultiplied(40, 110, 255, 26));
                        let hovered = hover_field.as_ref().is_some_and(|(hp, h)| *hp == p && h.index == f.index);
                        if hovered {
                            painter.rect_stroke(rr, 0.0, Stroke::new(1.5, Color32::from_rgb(40, 110, 255)), StrokeKind::Outside);
                        } else if f.required {
                            painter.rect_stroke(rr, 0.0, Stroke::new(1.0, Color32::from_rgb(210, 60, 60)), StrokeKind::Outside);
                        }
                    }
                } else if self.info.has_form {
                    self.ensure_fields(svc, p);
                }

                // In text editing, every paragraph gets a faint frame and
                // the one under the pointer a strong one.
                if self.tool == Tool::EditText {
                    self.ensure_paras(svc, p);
                    for r in &self.paras[&p] {
                        let rr = self.screen_rect(p, screen, (r.rect.x, r.rect.y, r.rect.w, r.rect.h)).expand(1.0);
                        let hovered = hover_para.as_ref().is_some_and(|(hp, h)| *hp == p && h.indices == r.indices);
                        let editing = self.para_edit.as_ref().is_some_and(|e| e.page == p && e.para.indices == r.indices);
                        if hovered || editing {
                            painter.rect_filled(rr, 1.0, Color32::from_rgba_unmultiplied(255, 160, 0, 40));
                            painter.rect_stroke(rr, 1.0, Stroke::new(1.5, Color32::from_rgb(230, 120, 0)), StrokeKind::Outside);
                        } else {
                            painter.rect_stroke(rr, 1.0, Stroke::new(1.0, Color32::from_rgba_unmultiplied(230, 120, 0, 90)), StrokeKind::Outside);
                        }
                    }
                }

                // Selection.
                if let Some(sel) = self.selection.filter(|s| !s.is_empty() && s.pages().contains(&p)) {
                    self.ensure_text(svc, p);
                    let t = &self.text[&p];
                    if let Some(range) = sel.range_on(p, t.chars.len()) {
                        let fill = Color32::from_rgba_unmultiplied(0, 110, 230, 70);
                        for b in selection::line_boxes(t.boxes[range].iter().copied()) {
                            painter.rect_filled(self.screen_rect(p, screen, b), 0.0, fill);
                        }
                    }
                }
            }

            self.field_editor(&ctx, &page_screens);
            self.para_editor(&ctx, svc, &page_screens);
            self.new_text_editor(&ctx, &painter, &page_screens);
            self.area_overlay(&ctx, &painter, svc, &page_screens, ppp);
            self.place_overlay(&ctx, &painter, &page_screens);
            self.smart_overlay(&painter, &page_screens);
            self.last_view = Some((page_screens.clone(), view_screen));

            if let Some(target) = hover_link.filter(|_| !self.dragging && hover_field.is_none()) {
                let tip = match target {
                    LinkTarget::Page { page, .. } => format!("Go to page {}", page + 1),
                    LinkTarget::Uri(u) => u,
                    LinkTarget::Unsupported => "This link opens something Pagefern does not follow".into(),
                };
                canvas_resp.on_hover_text_at_pointer(tip);
            }

            // Thumbnails double as placeholders: fetch them for visible pages
            // and a few either side so fast scrolling never shows blank paper.
            let first = visible.first().copied().unwrap_or(0);
            let last = visible.last().copied().unwrap_or(0);
            let around = first.saturating_sub(PREFETCH_PAGES)..(last + PREFETCH_PAGES + 1).min(self.page_count());
            let mut thumb_keys: Vec<TileKey> = visible
                .iter()
                .copied()
                .chain(around)
                .filter(|p| self.needs_thumb(*p))
                .map(|p| self.thumb_key(p))
                .collect();
            thumb_keys.dedup();

            // Visible sharp tiles first, then placeholders.
            let mut all = wanted;
            all.extend(thumb_keys);
            self.schedule(all, svc);
            viewport
        });

        self.last_offset = out.inner.min.to_vec2();
        if !self.canvas_shown {
            self.canvas_shown = true;
            if self.restore_page.is_some() {
                ui.ctx().request_repaint();
            }
        }
        if drag_scroll != 0.0 {
            self.pending_scroll = Some(self.last_offset + Vec2::new(0.0, drag_scroll));
            ctx.request_repaint();
        }

        if let Some((zd, anchor)) = ctrl_zoom {
            let mut z = self.zoom;
            z.set(self.zoom.factor * zd);
            self.set_zoom(z, Some(anchor));
        }

        self.drawn_once = true;
        self.stats = Stats {
            tiles_cached: self.tiles.len(),
            tile_mb: self.tiles.used_bytes() as f32 / (1024.0 * 1024.0),
            in_flight: self.requested.len(),
        };
        if !self.requested.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
    }

    /// Sends missing tiles to the render thread. When work already queued is
    /// no longer wanted (the user scrolled or zoomed away), a new generation
    /// starts so the render thread drops the stale queue.
    fn schedule(&mut self, wanted: Vec<TileKey>, svc: &RenderService) {
        self.catch_up(svc);
        let wanted_set: HashSet<TileKey> = wanted.iter().copied().collect();
        // Only sharp tiles decide staleness; thumbnails are cheap and are
        // simply asked for again if a new generation dropped them.
        let stale = self
            .requested
            .iter()
            .any(|k| k.tile_px != THUMB_TILE_PX && !wanted_set.contains(k));
        if stale {
            self.generation = svc.next_generation();
            self.requested.clear();
        }
        let new: Vec<TileKey> = wanted.into_iter().filter(|k| !self.requested.contains(k)).collect();
        if !new.is_empty() {
            self.requested.extend(new.iter().copied());
            svc.request_tiles(new, self.generation);
        }
    }
}


#[cfg(test)]
mod tests {
    use super::*;
    use pe_render::testpdf;
    use std::time::{Duration, Instant};

    /// Draws frames of `viewer` until every tile it asked for has come back,
    /// or gives up after `limit`. Returns whether it settled.
    fn settle(ctx: &egui::Context, viewer: &mut Viewer, svc: &RenderService, limit: Duration) -> bool {
        let start = Instant::now();
        let input = || egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 700.0))),
            ..Default::default()
        };
        let mut frames = 0;
        while start.elapsed() < limit {
            let mut out = ctx.run_ui(input(), |ui| viewer.show_canvas(ui, svc));
            out.textures_delta.clear();
            frames += 1;
            for r in svc.results().try_iter() {
                viewer.accept(ctx, r);
            }
            if frames > 3 && viewer.stats.in_flight == 0 && viewer.stats.tiles_cached > 0 {
                return true;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        false
    }

    /// A view whose requests went out under a generation the renderer has
    /// already left behind notices and asks again, instead of waiting
    /// forever with blank pages.
    #[test]
    fn a_view_behind_the_renderer_asks_again() {
        let svc = RenderService::start(None).expect("PDFium must be available for these tests");
        let ctx = egui::Context::default();
        for _ in 0..3 {
            svc.next_generation();
        }
        let doc = svc.open_bytes(testpdf::build(&testpdf::letter_pages(3), false), None).unwrap();
        let mut viewer = Viewer::new(doc, 0);
        assert!(settle(&ctx, &mut viewer, &svc, Duration::from_secs(20)), "{} tiles never came back", viewer.stats.in_flight);
    }

    /// Opening a second document after the first was scrolled used to ask
    /// for its tiles under generation 0, which the renderer had already
    /// moved past, so it dropped them and the pages stayed blank.
    #[test]
    fn a_document_opened_after_scrolling_another_gets_drawn() {
        let svc = RenderService::start(None).expect("PDFium must be available for these tests");
        let ctx = egui::Context::default();
        let a = svc.open_bytes(testpdf::build(&testpdf::letter_pages(4), false), None).unwrap();
        let mut viewer = Viewer::new(a, svc.next_generation());
        assert!(settle(&ctx, &mut viewer, &svc, Duration::from_secs(20)), "first document never finished drawing");
        for round in 0..12 {
            // Scrolling and zooming start new generations.
            for _ in 0..=round % 3 {
                svc.next_generation();
            }
            let old = viewer.info.id;
            let generation = svc.next_generation();
            let next = svc.open_bytes(testpdf::build(&testpdf::letter_pages(3 + round % 4), false), None).unwrap();
            svc.close(old);
            viewer = Viewer::new(next, generation);
            if round % 2 == 1 {
                viewer.go_to_page(1);
            }
            assert!(
                settle(&ctx, &mut viewer, &svc, Duration::from_secs(20)),
                "round {round}: {} tiles still on their way, {} drawn",
                viewer.stats.in_flight,
                viewer.stats.tiles_cached
            );
        }
    }
}
