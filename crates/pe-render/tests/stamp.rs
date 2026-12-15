//! Adding pictures and drawn or typed signatures to a page.

use pe_render::testpdf::{build, letter_pages};
use pe_render::{EditOp, PageRect, RenderService, RgbaImage, SaveMode};

fn service() -> RenderService {
    RenderService::start(None).expect("PDFium must be available for these tests")
}

const SCALE: f32 = 2.0;

/// RGBA of the pixel at page point (x, y) in a render at SCALE.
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

/// A PNG `w` × `h`: its left half opaque red, its right half see-through.
fn half_clear_png(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbaImage::from_fn(w, h, |x, _| if x < w / 2 { image::Rgba([220, 20, 20, 255]) } else { image::Rgba([0, 0, 255, 0]) });
    let mut out = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
    out
}

/// A plain green JPEG.
fn green_jpeg(w: u32, h: u32) -> Vec<u8> {
    let img = image::RgbImage::from_pixel(w, h, image::Rgb([30, 160, 60]));
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 90).encode_image(&img).unwrap();
    out
}

#[test]
fn a_picture_lands_in_its_box_keeps_its_see_through_part_and_survives_saving() {
    let svc = service();
    let original = build(&letter_pages(1), false);
    let doc = svc.open_bytes(original.clone(), None).unwrap().id;
    let before = svc.render_blocking(doc, 0, SCALE).unwrap();
    let rect = PageRect { x: 100.0, y: 300.0, w: 160.0, h: 80.0 };
    svc.edit(doc, EditOp::AddImage { page: 0, rect, data: half_clear_png(40, 20) }).unwrap();
    let after = svc.render_blocking(doc, 0, SCALE).unwrap();
    let red = px(&after, 140.0, 340.0);
    assert!(red[0] > 180 && red[1] < 60 && red[2] < 60, "left half is red: {red:?}");
    assert!(white(px(&after, 220.0, 340.0)), "right half lets the page show through");
    assert!(white(px(&after, 95.0, 340.0)) && white(px(&after, 140.0, 295.0)), "nothing outside the box");

    // Saved incrementally, the original bytes stay as they were and the
    // picture comes back the same.
    let dir = std::env::temp_dir().join(format!("pe-stamp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("picture.pdf");
    svc.save(doc, out.clone(), SaveMode::Incremental).unwrap();
    assert_eq!(&std::fs::read(&out).unwrap()[..original.len()], &original[..]);
    let re = svc.open_file(out, None).unwrap().id;
    assert_eq!(svc.render_blocking(re, 0, SCALE).unwrap().pixels, after.pixels);
    std::fs::remove_dir_all(&dir).unwrap();

    svc.undo(doc).unwrap();
    assert_eq!(svc.render_blocking(doc, 0, SCALE).unwrap().pixels, before.pixels);
}

#[test]
fn a_jpeg_is_placed_as_it_is() {
    let svc = service();
    let doc = svc.open_bytes(build(&letter_pages(1), false), None).unwrap().id;
    let rect = PageRect { x: 300.0, y: 400.0, w: 60.0, h: 60.0 };
    svc.edit(doc, EditOp::AddImage { page: 0, rect, data: green_jpeg(32, 32) }).unwrap();
    let img = svc.render_blocking(doc, 0, SCALE).unwrap();
    let g = px(&img, 330.0, 430.0);
    assert!(g[1] > 130 && g[0] < 70 && g[2] < 90, "green inside: {g:?}");
    assert!(white(px(&img, 365.0, 430.0)), "nothing outside the box");
}

#[test]
fn a_file_that_is_not_a_picture_is_refused_and_changes_nothing() {
    let svc = service();
    let doc = svc.open_bytes(build(&letter_pages(1), false), None).unwrap().id;
    let before = svc.render_blocking(doc, 0, SCALE).unwrap();
    let rect = PageRect { x: 100.0, y: 100.0, w: 50.0, h: 50.0 };
    assert!(svc.edit(doc, EditOp::AddImage { page: 0, rect, data: b"not a picture".to_vec() }).is_err());
    assert_eq!(svc.render_blocking(doc, 0, SCALE).unwrap().pixels, before.pixels);
}

#[test]
fn drawn_and_typed_signatures_are_drawn_as_vector_ink() {
    let svc = service();
    let doc = svc.open_bytes(build(&letter_pages(1), false), None).unwrap().id;
    // A drawn stroke across the middle of its box, 0.2 of the box high.
    let line = PageRect { x: 100.0, y: 500.0, w: 200.0, h: 20.0 };
    let strokes = vec![vec![(0.0, 0.5), (0.5, 0.5), (1.0, 0.5)]];
    svc.edit(doc, EditOp::AddInk { page: 0, rect: line, strokes, pen: 0.2, color: [0, 0, 0], filled: false }).unwrap();
    // A typed letter is an outline, filled; this one is a square with a
    // square hole, as the inner contour runs the other way.
    let mark = PageRect { x: 350.0, y: 500.0, w: 60.0, h: 60.0 };
    let outer = vec![(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)];
    let hole = vec![(0.3, 0.3), (0.3, 0.7), (0.7, 0.7), (0.7, 0.3)];
    svc.edit(doc, EditOp::AddInk { page: 0, rect: mark, strokes: vec![outer, hole], pen: 0.0, color: [0, 0, 0], filled: true }).unwrap();
    let img = svc.render_blocking(doc, 0, SCALE).unwrap();
    assert!(dark(px(&img, 200.0, 510.0)), "the stroke is drawn");
    assert!(white(px(&img, 200.0, 503.0)) && white(px(&img, 200.0, 517.0)), "the stroke is as thick as the pen");
    assert!(dark(px(&img, 355.0, 530.0)), "the filled outline");
    assert!(white(px(&img, 380.0, 530.0)), "the hole stays open");

    // Ink outside the box or a box off the page is refused.
    let bad = vec![vec![(0.0, 0.0), (1.5, 0.5)]];
    assert!(svc.edit(doc, EditOp::AddInk { page: 0, rect: line, strokes: bad, pen: 0.1, color: [0, 0, 0], filled: false }).is_err());
    assert!(svc.edit(doc, EditOp::AddInk { page: 3, rect: line, strokes: vec![vec![(0.0, 0.0)]], pen: 0.1, color: [0, 0, 0], filled: false }).is_err());
}
