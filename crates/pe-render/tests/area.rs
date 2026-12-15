//! Copying a shaped piece of a page elsewhere, and covering an area with a
//! patch copied from clean background.

use pe_render::testpdf::{build, build_paragraph, letter_pages};
use pe_render::{AreaShape, EditOp, PageRect, RenderService, RgbaImage, SaveMode};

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

fn dark(p: [u8; 4]) -> bool {
    p[0] < 60 && p[1] < 60 && p[2] < 60
}

fn white(p: [u8; 4]) -> bool {
    p[0] > 245 && p[1] > 245 && p[2] > 245
}

/// Mean difference between two areas of the same size, per channel.
fn diff(a: &RgbaImage, ra: PageRect, b: &RgbaImage, rb: PageRect) -> f32 {
    let (w, h) = ((ra.w * SCALE) as usize, (ra.h * SCALE) as usize);
    let mut total = 0u64;
    for y in 0..h {
        for x in 0..w {
            let pa = px(a, ra.x + x as f32 / SCALE, ra.y + y as f32 / SCALE);
            let pb = px(b, rb.x + x as f32 / SCALE, rb.y + y as f32 / SCALE);
            total += (0..3).map(|c| (pa[c] as i32 - pb[c] as i32).unsigned_abs() as u64).sum::<u64>();
        }
    }
    total as f32 / (w * h * 3) as f32
}

#[test]
fn a_rectangle_is_copied_exactly_and_undone() {
    let svc = service();
    let doc = svc.open_bytes(build_paragraph(), None).unwrap().id;
    let before = svc.render_blocking(doc, 0, SCALE).unwrap();
    // The heading sits on the baseline y = 720 (72 from the top), 18 points high.
    let source = PageRect { x: 70.0, y: 52.0, w: 150.0, h: 26.0 };
    let dest = PageRect { x: 300.0, y: 400.0, w: 150.0, h: 26.0 };
    assert!(diff(&before, source, &before, dest) > 5.0, "the source has something to copy");

    svc.edit(doc, EditOp::CopyArea { page: 0, shape: AreaShape::Rect, source, dest, feather: 0.0, redact: false }).unwrap();
    let after = svc.render_blocking(doc, 0, SCALE).unwrap();
    assert!(diff(&before, source, &after, dest) < 4.0, "copy matches: {}", diff(&before, source, &after, dest));
    assert!(diff(&before, source, &after, source) < 0.5, "the source is untouched");
    // Drawn text is copied as text, so the copy is as sharp as the original
    // at any zoom: the words are now found twice.
    assert_eq!(svc.search(doc, "short heading", false).unwrap().len(), 2);

    svc.undo(doc).unwrap();
    assert_eq!(svc.render_blocking(doc, 0, SCALE).unwrap().pixels, before.pixels);
}

#[test]
fn an_oval_copy_leaves_the_corners_see_through_and_can_be_enlarged() {
    let svc = service();
    let doc = svc.open_bytes(build(&letter_pages(1), false), None).unwrap().id;
    // The black square: 72 points at (36, 36).
    let source = PageRect { x: 36.0, y: 36.0, w: 72.0, h: 72.0 };
    let dest = PageRect { x: 300.0, y: 300.0, w: 144.0, h: 144.0 };
    svc.edit(doc, EditOp::CopyArea { page: 0, shape: AreaShape::Ellipse, source, dest, feather: 0.0, redact: false }).unwrap();
    let img = svc.render_blocking(doc, 0, SCALE).unwrap();
    assert!(dark(px(&img, 372.0, 372.0)), "centre");
    assert!(dark(px(&img, 372.0, 305.0)) && dark(px(&img, 305.0, 372.0)), "edges of the oval");
    assert!(white(px(&img, 305.0, 305.0)) && white(px(&img, 440.0, 440.0)), "corners outside the oval show the page");

    let round = AreaShape::RoundRect { radius: 0.25 };
    let dest2 = PageRect { x: 300.0, y: 500.0, w: 72.0, h: 72.0 };
    svc.edit(doc, EditOp::CopyArea { page: 0, shape: round, source, dest: dest2, feather: 0.0, redact: false }).unwrap();
    let img = svc.render_blocking(doc, 0, SCALE).unwrap();
    assert!(white(px(&img, 301.0, 501.0)), "rounded corner");
    assert!(dark(px(&img, 310.0, 536.0)) && dark(px(&img, 336.0, 501.5)), "straight sides");

    // A freehand triangle: top-left, top-right, bottom-left.
    let tri = AreaShape::Polygon(vec![(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)]);
    let dest3 = PageRect { x: 450.0, y: 500.0, w: 72.0, h: 72.0 };
    svc.edit(doc, EditOp::CopyArea { page: 0, shape: tri, source, dest: dest3, feather: 0.0, redact: false }).unwrap();
    let img = svc.render_blocking(doc, 0, SCALE).unwrap();
    assert!(dark(px(&img, 460.0, 510.0)) && white(px(&img, 515.0, 565.0)));
}

#[test]
fn an_area_is_covered_with_clean_background_on_a_turned_page() {
    let svc = service();
    let original = build_paragraph();
    let doc = svc.open_bytes(original.clone(), None).unwrap().id;
    svc.edit(doc, EditOp::RotatePage { page: 0, quarter_turns: 1 }).unwrap();
    // Turned clockwise, the heading runs down the right side of the page.
    let runs = svc.page_text_runs(doc, 0).unwrap();
    let heading = runs.iter().find(|r| r.text.contains("heading")).unwrap().rect;
    let cover = PageRect { x: heading.x - 2.0, y: heading.y - 2.0, w: heading.w + 4.0, h: heading.h + 4.0 };
    let clean = PageRect { x: 300.0, y: cover.y, w: cover.w, h: cover.h };
    let before = svc.render_blocking(doc, 0, SCALE).unwrap();
    assert!(!(0..cover.h as usize).all(|y| white(px(&before, cover.x + cover.w / 2.0, cover.y + y as f32))));

    svc.edit(doc, EditOp::CopyArea { page: 0, shape: AreaShape::Rect, source: clean, dest: cover, feather: 1.0, redact: false }).unwrap();
    let after = svc.render_blocking(doc, 0, SCALE).unwrap();
    let inner = PageRect { x: cover.x + 1.5, y: cover.y + 1.5, w: cover.w - 3.0, h: cover.h - 3.0 };
    let d = diff(&after, inner, &before, PageRect { x: clean.x + 1.5, y: clean.y + 1.5, ..inner });
    assert!(d < 2.0);

    let dir = std::env::temp_dir().join(format!("pe-area-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("covered.pdf");
    svc.save(doc, out.clone(), SaveMode::Incremental).unwrap();
    assert_eq!(&std::fs::read(&out).unwrap()[..original.len()], &original[..]);
    let re = svc.open_file(out, None).unwrap().id;
    assert_eq!(svc.render_blocking(re, 0, SCALE).unwrap().pixels, after.pixels);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn shapes_measure_coverage() {
    let e = AreaShape::Ellipse;
    assert_eq!(e.coverage(50.0, 50.0, 100.0, 100.0, 0.0), 1.0);
    assert_eq!(e.coverage(2.0, 2.0, 100.0, 100.0, 0.0), 0.0);
    let half = e.coverage(50.0, 0.0, 100.0, 100.0, 0.0);
    assert!((half - 0.5).abs() < 0.01, "{half}");
    // Feathering widens the soft edge.
    assert!(AreaShape::Rect.coverage(3.0, 50.0, 100.0, 100.0, 8.0) < 1.0);
    assert_eq!(AreaShape::Rect.coverage(3.0, 50.0, 100.0, 100.0, 0.0), 1.0);
}

/// Mean difference, per channel, between pixel blocks of two renders, with
/// a block's corner given in pixels.
fn block_diff(a: &RgbaImage, (ax, ay): (usize, usize), b: &RgbaImage, (bx, by): (usize, usize), (w, h): (usize, usize)) -> f32 {
    let mut total = 0u64;
    for y in 0..h {
        for x in 0..w {
            let i = ((ay + y) * a.width as usize + ax + x) * 4;
            let j = ((by + y) * b.width as usize + bx + x) * 4;
            total += (0..3).map(|c| (a.pixels[i + c] as i32 - b.pixels[j + c] as i32).unsigned_abs() as u64).sum::<u64>();
        }
    }
    total as f32 / (w * h * 3) as f32
}

#[test]
fn a_scan_is_copied_and_patched_pixel_for_pixel() {
    use pe_render::testpdf::{NOISY_SCAN_SCALE as S, build_noisy_scan};
    let svc = service();
    let doc = svc.open_bytes(build_noisy_scan(), None).unwrap().id;
    let before = svc.render_blocking(doc, 0, S).unwrap();
    // Positions off the scan's pixel grid on purpose: the copy snaps to it.
    let source = PageRect { x: 20.3, y: 15.7, w: 80.2, h: 40.1 };
    let dest = PageRect { x: 150.6, y: 110.2, w: 80.2, h: 40.1 };
    let px = |v: f32| (v * S).round() as usize;
    let size = (px(source.x + source.w) - px(source.x) - 2, px(source.y + source.h) - px(source.y) - 2);
    let from = (px(source.x) + 1, px(source.y) + 1);
    let to = (px(dest.x) + 1, px(dest.y) + 1);
    assert!(block_diff(&before, from, &before, to, size) > 20.0, "the two places differ to start with");

    svc.edit(doc, EditOp::CopyArea { page: 0, shape: AreaShape::Rect, source, dest, feather: 0.0, redact: false }).unwrap();
    let after = svc.render_blocking(doc, 0, S).unwrap();
    let d = block_diff(&before, from, &after, to, size);
    assert!(d < 0.05, "the copy keeps the scan's own pixels: {d}");
    svc.undo(doc).unwrap();

    svc.edit(doc, EditOp::CoverArea { page: 0, shape: AreaShape::Rect, dest, patches: vec![source], soft: 0.0 }).unwrap();
    let after = svc.render_blocking(doc, 0, S).unwrap();
    let d = block_diff(&before, from, &after, to, size);
    assert!(d < 0.05, "the patch keeps the scan's own pixels: {d}");
}

#[test]
fn copied_text_stays_sharp_when_zoomed_in() {
    let svc = service();
    let doc = svc.open_bytes(build_paragraph(), None).unwrap().id;
    let source = PageRect { x: 70.0, y: 52.0, w: 150.0, h: 26.0 };
    let dest = PageRect { x: 300.0, y: 400.0, w: 150.0, h: 26.0 };
    svc.edit(doc, EditOp::CopyArea { page: 0, shape: AreaShape::Rect, source, dest, feather: 0.0, redact: false }).unwrap();
    // Far finer than any picture we'd store: only a copy of the drawing matches.
    let zoom = 16.0;
    let img = svc.render_blocking(doc, 0, zoom).unwrap();
    let px = |v: f32| (v * zoom).round() as usize;
    let d = block_diff(&img, (px(source.x), px(source.y)), &img, (px(dest.x), px(dest.y)), (px(source.w), px(source.h)));
    assert!(d < 0.5, "copy matches the original at 1152 dpi: {d}");
}
