//! Drawing on a page: pen and highlighter strokes, lines and arrows,
//! rectangles and ovals, and rubber stamps.

use pe_render::draw::{RubberStamp, STAMP_GREEN, STAMP_RED, Shape, ShapeKind, StampFace};
use pe_render::testpdf::{build, build_paragraph, letter_pages};
use pe_render::{EditOp, PageRect, RenderService, RgbaImage, SaveMode};

fn service() -> RenderService {
    RenderService::start(None).expect("PDFium must be available for these tests")
}

const SCALE: f32 = 2.0;

fn px(img: &RgbaImage, x: f32, y: f32) -> [u8; 4] {
    let (ix, iy) = ((x * SCALE) as usize, (y * SCALE) as usize);
    let i = (iy * img.width as usize + ix) * 4;
    img.pixels[i..i + 4].try_into().unwrap()
}

fn white(p: [u8; 4]) -> bool {
    p[0] > 245 && p[1] > 245 && p[2] > 245
}

fn dark(p: [u8; 4]) -> bool {
    p[0] < 80 && p[1] < 80 && p[2] < 80
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("pe-draw-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

#[test]
fn pen_strokes_lines_and_shapes_land_where_drawn_and_survive_saving() {
    let svc = service();
    let original = build(&letter_pages(1), false);
    let doc = svc.open_bytes(original.clone(), None).unwrap().id;
    let before = svc.render_blocking(doc, 0, SCALE).unwrap();
    let pen = Shape::new(ShapeKind::Pen(vec![(100.0, 300.0), (150.0, 310.0), (200.0, 300.0)]), [0, 0, 0], 3.0);
    let mut box_ = Shape::new(ShapeKind::Rect(PageRect { x: 300.0, y: 300.0, w: 100.0, h: 60.0 }), [200, 0, 0], 2.0);
    box_.fill = Some([0, 0, 255]);
    box_.opacity = 0.5;
    let oval = Shape::new(ShapeKind::Ellipse(PageRect { x: 100.0, y: 450.0, w: 120.0, h: 60.0 }), [0, 0, 0], 4.0);
    let mut dashed = Shape::new(ShapeKind::Line { from: (300.0, 450.0), to: (500.0, 450.0), start_arrow: false, end_arrow: true }, [0, 0, 0], 2.0);
    dashed.dashed = true;
    svc.edit(doc, EditOp::AddShapes { page: 0, shapes: vec![pen, box_, oval, dashed] }).unwrap();
    let img = svc.render_blocking(doc, 0, SCALE).unwrap();

    assert!(dark(px(&img, 100.5, 300.0)) && dark(px(&img, 200.0, 300.5)), "the stroke runs through its points");
    assert!(white(px(&img, 150.0, 330.0)), "and nowhere else");
    let inside = px(&img, 350.0, 330.0);
    assert!(inside[2] > 200 && inside[0] > 100 && inside[0] < 160, "half see-through blue inside: {inside:?}");
    let edge = px(&img, 300.0, 330.0);
    assert!(edge[0] > edge[1] + 60, "a red edge: {edge:?}");
    assert!(dark(px(&img, 100.5, 480.0)) && dark(px(&img, 160.0, 450.5)), "the oval's line");
    assert!(white(px(&img, 160.0, 480.0)), "an empty oval is clear inside");
    assert!(dark(px(&img, 498.0, 450.0)), "the arrowhead is solid at the tip");
    let gaps = (0..60).filter(|i| white(px(&img, 320.0 + *i as f32, 450.0))).count();
    assert!(gaps > 10, "a dashed line has gaps: {gaps}");

    let out = scratch("shapes.pdf");
    svc.save(doc, out.clone(), SaveMode::Incremental).unwrap();
    assert_eq!(&std::fs::read(&out).unwrap()[..original.len()], &original[..], "earlier bytes untouched");
    let re = svc.open_file(out, None).unwrap().id;
    assert_eq!(svc.render_blocking(re, 0, SCALE).unwrap().pixels, img.pixels);

    svc.undo(doc).unwrap();
    assert_eq!(svc.render_blocking(doc, 0, SCALE).unwrap().pixels, before.pixels);
}

#[test]
fn a_highlighter_keeps_the_text_under_it_dark() {
    let svc = service();
    let doc = svc.open_bytes(build_paragraph(), None).unwrap().id;
    let runs = svc.page_text_runs(doc, 0).unwrap();
    let r = runs.iter().find(|r| r.text.trim().len() > 10).unwrap().rect;
    let y = r.y + r.h / 2.0;
    let before = svc.render_blocking(doc, 0, SCALE).unwrap();
    let ink = (0..(r.w as usize)).map(|i| r.x + i as f32).find(|&x| dark(px(&before, x, y))).expect("a dark letter");
    let mut hl = Shape::new(ShapeKind::Pen(vec![(r.x, y), (r.x + r.w, y)]), [255, 230, 0], r.h);
    hl.highlighter = true;
    hl.opacity = 0.6;
    svc.edit(doc, EditOp::AddShapes { page: 0, shapes: vec![hl] }).unwrap();
    let img = svc.render_blocking(doc, 0, SCALE).unwrap();
    let under = px(&img, ink, y);
    assert!(under[0] < 120 && under[2] < 120, "the letter stays dark: {under:?}");
    let paper = (0..(r.w as usize)).map(|i| r.x + i as f32).find(|&x| white(px(&before, x, y))).expect("paper between letters");
    let p = px(&img, paper, y);
    assert!(p[0] > 200 && p[1] > 180 && p[2] < 170, "yellow over the paper: {p:?}");
}

#[test]
fn a_stamp_is_drawn_in_its_box_and_its_words_can_be_found() {
    let svc = service();
    let doc = svc.open_bytes(build(&letter_pages(1), false), None).unwrap().id;
    let stamp = RubberStamp::words("Approved", "Asha · 16 Dec 2026", STAMP_GREEN);
    let h = 60.0;
    let rect = PageRect { x: 200.0, y: 500.0, w: h * stamp.aspect(), h };
    svc.edit(doc, EditOp::AddStamp { page: 0, rect, stamp }).unwrap();
    let hits = svc.search(doc, "APPROVED", false).unwrap();
    assert_eq!(hits.len(), 1);
    let found = hits[0].rects[0];
    assert!(found.x > rect.x && found.x + found.w < rect.x + rect.w && found.y > rect.y && found.y < rect.y + rect.h * 0.6, "words inside the frame, in its upper part: {found:?}");
    assert_eq!(svc.search(doc, "16 Dec 2026", false).unwrap().len(), 1);
    let img = svc.render_blocking(doc, 0, SCALE).unwrap();
    let frame = px(&img, rect.x + rect.w / 2.0, rect.y + 2.0);
    assert!(frame[1] > frame[0] + 50 && frame[1] > frame[2] + 30, "a green frame: {frame:?}");
    assert!(white(px(&img, rect.x - 3.0, rect.y + h / 2.0)), "nothing outside it");

    let check = RubberStamp { face: StampFace::Check, color: STAMP_RED };
    let sq = PageRect { x: 400.0, y: 150.0, w: 40.0, h: 40.0 };
    svc.edit(doc, EditOp::AddStamp { page: 0, rect: sq, stamp: check }).unwrap();
    let img = svc.render_blocking(doc, 0, SCALE).unwrap();
    if let Ok(dir) = std::env::var("PE_DRAW_DUMP") {
        img.save_png(format!("{dir}/stamp.png")).unwrap();
        let _ = &img;
    }
    let joint = px(&img, 400.0 + 0.4 * 40.0, 150.0 + 0.82 * 40.0 - 1.0);
    assert!(joint[0] > 150 && joint[1] < 80, "the check mark's bottom is red: {joint:?}");
    assert!(white(px(&img, 404.0, 154.0)), "its top-left corner is clear");

    // Letters the built-in fonts lack are set in an installed font that has
    // them (see tests/writing.rs). Private-use letters and noncharacters
    // mean nothing by themselves (macOS and Windows fonts draw icons for
    // some of them), so no font is picked for them and the stamp is refused.
    for odd in ["\u{E000}\u{E001}", "\u{F8FF}", "\u{FDD0}", "OK \u{10FFFD}"] {
        let unwritable = RubberStamp::words(odd, "", STAMP_RED);
        assert!(svc.edit(doc, EditOp::AddStamp { page: 0, rect: sq, stamp: unwritable }).is_err(), "letters with no fixed meaning are refused: {odd:?}");
    }
}

#[test]
fn shapes_land_where_shown_on_a_turned_page() {
    let svc = service();
    let doc = svc.open_bytes(build(&letter_pages(1), false), None).unwrap().id;
    svc.edit(doc, EditOp::RotatePage { page: 0, quarter_turns: 1 }).unwrap();
    let mut r = Shape::new(ShapeKind::Rect(PageRect { x: 50.0, y: 60.0, w: 200.0, h: 40.0 }), [0, 0, 0], 1.0);
    r.fill = Some([0, 0, 0]);
    svc.edit(doc, EditOp::AddShapes { page: 0, shapes: vec![r] }).unwrap();
    let img = svc.render_blocking(doc, 0, SCALE).unwrap();
    assert_eq!(img.width as f32, 792.0 * SCALE, "shown turned");
    assert!(dark(px(&img, 150.0, 80.0)) && dark(px(&img, 245.0, 95.0)));
    assert!(white(px(&img, 150.0, 110.0)) && white(px(&img, 260.0, 80.0)));
}

#[test]
fn bad_shapes_are_refused() {
    let svc = service();
    let doc = svc.open_bytes(build(&letter_pages(1), false), None).unwrap().id;
    let wide = Shape::new(ShapeKind::Pen(vec![(1.0, 1.0)]), [0; 3], 500.0);
    assert!(svc.edit(doc, EditOp::AddShapes { page: 0, shapes: vec![wide] }).is_err());
    let nan = Shape::new(ShapeKind::Line { from: (f32::NAN, 0.0), to: (1.0, 1.0), start_arrow: false, end_arrow: false }, [0; 3], 1.0);
    assert!(svc.edit(doc, EditOp::AddShapes { page: 0, shapes: vec![nan] }).is_err());
    assert!(svc.edit(doc, EditOp::AddShapes { page: 0, shapes: vec![] }).is_err());
    assert!(svc.edit(doc, EditOp::AddShapes { page: 3, shapes: vec![Shape::new(ShapeKind::Pen(vec![(1.0, 1.0)]), [0; 3], 1.0)] }).is_err());
}
