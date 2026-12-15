//! Covering an area removes what it hides: covered letters leave the page,
//! covered pixels of pictures are painted over, and the saved file keeps
//! neither, while everything around the area stays where it was.

use std::io::Read;

use pe_render::testpdf::{build_paragraph, build_scan, SCAN_DPI_SCALE};
use pe_render::{AreaShape, EditOp, PageRect, RenderService, RgbaImage, SaveMode};

fn service() -> RenderService {
    RenderService::start(None).expect("PDFium must be available for these tests")
}

const SCALE: f32 = 2.0;

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("pe-redact-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

/// The one rectangle a search finds for `q`.
fn find(svc: &RenderService, doc: pe_render::DocId, q: &str) -> PageRect {
    let hits = svc.search(doc, q, false).unwrap();
    assert_eq!(hits.len(), 1, "{q} should be found once");
    let r = &hits[0].rects;
    let (x0, y0) = r.iter().fold((f32::MAX, f32::MAX), |a, r| (a.0.min(r.x), a.1.min(r.y)));
    let (x1, y1) = r.iter().fold((f32::MIN, f32::MIN), |a, r| (a.0.max(r.x + r.w), a.1.max(r.y + r.h)));
    PageRect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
}

fn found(svc: &RenderService, doc: pe_render::DocId, q: &str) -> usize {
    svc.search(doc, q, false).unwrap().len()
}

fn grow(r: PageRect, by: f32) -> PageRect {
    PageRect { x: r.x - by, y: r.y - by, w: r.w + 2.0 * by, h: r.h + 2.0 * by }
}

fn near(a: PageRect, b: PageRect) -> bool {
    (a.x - b.x).abs() < 0.5 && (a.y - b.y).abs() < 0.5 && (a.w - b.w).abs() < 0.5 && (a.h - b.h).abs() < 0.5
}

/// Mean difference between the same area of two renders, per channel.
fn diff(a: &RgbaImage, b: &RgbaImage, r: PageRect) -> f32 {
    let (x0, y0) = ((r.x * SCALE) as usize, (r.y * SCALE) as usize);
    let (w, h) = ((r.w * SCALE) as usize, (r.h * SCALE) as usize);
    let mut total = 0u64;
    for y in y0..y0 + h {
        for x in x0..x0 + w {
            let i = (y * a.width as usize + x) * 4;
            total += (0..3).map(|c| (a.pixels[i + c] as i32 - b.pixels[i + c] as i32).unsigned_abs() as u64).sum::<u64>();
        }
    }
    total as f32 / (w * h * 3) as f32
}

/// Every stream in a PDF file, as (dictionary, decoded data), unpacking
/// Flate. Enough for files PDFium writes.
fn streams(file: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(k) = find_bytes(&file[at..], b"stream") {
        let start = at + k;
        at = start + 6;
        if file[..start].ends_with(b"end") {
            continue;
        }
        let dict_from = file[..start].windows(3).rposition(|w| w == b"obj").map_or(0, |p| p + 3);
        let dict = String::from_utf8_lossy(&file[dict_from..start]).into_owned();
        let mut data_from = start + 6;
        while matches!(file.get(data_from), Some(b'\r' | b'\n')) {
            data_from += 1;
        }
        let Some(len) = find_bytes(&file[data_from..], b"endstream") else { break };
        let raw = &file[data_from..data_from + len];
        let data = if dict.contains("FlateDecode") {
            let mut d = Vec::new();
            flate2::read::ZlibDecoder::new(raw).read_to_end(&mut d).map(|_| d).unwrap_or_else(|_| raw.to_vec())
        } else {
            raw.to_vec()
        };
        out.push((dict, data));
        at = data_from + len + 9;
    }
    out
}

fn find_bytes(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

fn mentions(file: &[u8], word: &str) -> bool {
    find_bytes(file, word.as_bytes()).is_some() || streams(file).iter().any(|(_, d)| find_bytes(d, word.as_bytes()).is_some())
}

#[test]
fn covered_words_leave_the_page_and_the_words_around_them_stay_put() {
    let svc = service();
    let original = build_paragraph();
    let doc = svc.open_bytes(original.clone(), None).unwrap().id;
    let target = find(&svc, doc, "brown fox");
    let quick = find(&svc, doc, "quick");
    let jumps = find(&svc, doc, "jumps");
    let farmer = find(&svc, doc, "farmer");
    let before = svc.render_blocking(doc, 0, SCALE).unwrap();

    let dest = grow(target, 1.0);
    let source = PageRect { x: 300.0, y: 400.0, ..dest };
    let (_, state) = svc
        .edit(doc, EditOp::CopyArea { page: 0, shape: AreaShape::Rect, source, dest, feather: 1.0, redact: true })
        .unwrap();
    assert!(state.removes_content);

    assert_eq!(found(&svc, doc, "brown"), 0);
    assert_eq!(found(&svc, doc, "fox"), 0);
    assert!(near(find(&svc, doc, "quick"), quick), "the letters before the cover keep their place");
    assert!(near(find(&svc, doc, "jumps"), jumps), "the letters after the cover keep their place");
    assert!(near(find(&svc, doc, "farmer"), farmer), "other lines are untouched");
    let text = svc.page_text(doc, 0).unwrap();
    assert!(!text.contains("brown"), "{text}");
    let first_line = text.lines().find(|l| l.contains("quick")).unwrap();
    assert!(first_line.contains("jumps over the lazy dog"), "the line still reads in order: {first_line}");

    // The rest of the line looks exactly as before.
    let after = svc.render_blocking(doc, 0, SCALE).unwrap();
    let left = PageRect { x: 70.0, y: dest.y, w: dest.x - 71.0, h: dest.h };
    let right = PageRect { x: dest.x + dest.w + 1.0, y: dest.y, w: 500.0 - dest.x - dest.w, h: dest.h };
    assert!(diff(&before, &after, left) < 1.0, "left of the cover: {}", diff(&before, &after, left));
    assert!(diff(&before, &after, right) < 1.0, "right of the cover: {}", diff(&before, &after, right));

    // Asked for an incremental save, it still writes a fresh file, and the
    // words are nowhere in it.
    let out = scratch("covered.pdf");
    let saved_state = svc.save(doc, out.clone(), SaveMode::Incremental).unwrap();
    assert!(!saved_state.dirty);
    let bytes = std::fs::read(&out).unwrap();
    assert!(!bytes.starts_with(&original), "the original bytes must not be kept");
    assert!(!mentions(&bytes, "brown") && !mentions(&bytes, "fox"));
    let re = svc.open_file(out, None).unwrap().id;
    assert_eq!(found(&svc, re, "brown"), 0);
    assert!(near(find(&svc, re, "jumps"), jumps));
    assert!(diff(&after, &svc.render_blocking(re, 0, SCALE).unwrap(), PageRect { x: 0.0, y: 0.0, w: 612.0, h: 792.0 }) < 0.01);

    let (_, state) = svc.undo(doc).unwrap();
    assert!(!state.removes_content);
    assert_eq!(found(&svc, doc, "brown fox"), 1);
}

#[test]
fn an_oval_cover_on_a_turned_page_removes_only_what_it_hides() {
    let svc = service();
    let doc = svc.open_bytes(build_paragraph(), None).unwrap().id;
    svc.edit(doc, EditOp::RotatePage { page: 0, quarter_turns: 1 }).unwrap();
    let heading = find(&svc, doc, "heading");
    let short = find(&svc, doc, "short");
    // An oval around "heading" only: its corners would reach "short".
    let dest = grow(heading, 2.0);
    let source = PageRect { x: 200.0, y: dest.y, ..dest };
    svc.edit(doc, EditOp::CopyArea { page: 0, shape: AreaShape::Ellipse, source, dest, feather: 0.0, redact: true }).unwrap();
    assert_eq!(found(&svc, doc, "heading"), 0);
    assert!(near(find(&svc, doc, "short"), short));
    assert_eq!(found(&svc, doc, "A short"), 1);
}

#[test]
fn a_scan_loses_the_covered_words_and_pixels() {
    let svc = service();
    let original = build_scan();
    let doc = svc.open_bytes(original, None).unwrap().id;
    let target = find(&svc, doc, "1234 5678");
    let dest = grow(target, 1.0);
    let source = PageRect { x: 300.0, y: 400.0, ..dest };
    svc.edit(doc, EditOp::CopyArea { page: 0, shape: AreaShape::Rect, source, dest, feather: 1.0, redact: true }).unwrap();
    assert_eq!(found(&svc, doc, "1234"), 0);
    assert_eq!(found(&svc, doc, "5678"), 0);
    assert_eq!(found(&svc, doc, "Account number"), 1);
    assert_eq!(found(&svc, doc, "Lovelace"), 1);

    let out = scratch("scan.pdf");
    svc.save(doc, out.clone(), SaveMode::Full).unwrap();
    let bytes = std::fs::read(&out).unwrap();
    assert!(!mentions(&bytes, "5678"));
    let re = svc.open_file(out, None).unwrap().id;
    assert_eq!(found(&svc, re, "5678"), 0);

    // The scan itself: the dark bar is gone under the cover, kept beside it.
    let (_, pixels) = streams(&bytes).into_iter().find(|(d, _)| d.contains("/Width 306")).expect("the scan is still there");
    let width = (612.0 * SCAN_DPI_SCALE) as usize;
    let at = |x: f32, y: f32| pixels[(y * SCAN_DPI_SCALE) as usize * width + (x * SCAN_DPI_SCALE) as usize];
    let row = target.y + target.h / 2.0;
    let paper = at(300.0, 300.0);
    assert_eq!(at(target.x + target.w / 2.0, row), paper, "covered pixels are painted over");
    assert_eq!(at(target.x + 2.0, row), paper);
    assert_ne!(at(80.0, row), paper, "the bar before the cover is still there");
}

#[test]
fn letters_in_an_embedded_font_are_kept_as_text_and_look_the_same() {
    let svc = service();
    let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/embedded-font.pdf")).unwrap();
    let doc = svc.open_bytes(bytes, None).unwrap().id;
    let before = svc.render_blocking(doc, 0, SCALE).unwrap();
    let target = find(&svc, doc, "1,250");
    let dest = grow(target, 1.0);
    let source = PageRect { x: 300.0, y: 300.0, ..dest };
    svc.edit(doc, EditOp::CopyArea { page: 0, shape: AreaShape::Rect, source, dest, feather: 1.0, redact: true }).unwrap();
    assert_eq!(found(&svc, doc, "1,250"), 0);
    assert_eq!(found(&svc, doc, "Invoice total"), 1);
    assert_eq!(found(&svc, doc, "INR"), 1);
    let after = svc.render_blocking(doc, 0, SCALE).unwrap();
    let left = PageRect { x: 20.0, y: dest.y, w: dest.x - 21.0, h: dest.h };
    let right = PageRect { x: dest.x + dest.w + 1.0, y: dest.y, w: 100.0, h: dest.h };
    assert!(diff(&before, &after, left) < 0.5 && diff(&before, &after, right) < 0.5);
}

#[test]
fn small_patches_repeat_to_fill_a_large_cover() {
    let svc = service();
    let doc = svc.open_bytes(build_scan(), None).unwrap().id;
    let line = find(&svc, doc, "Account number 4417 1234 5678 9113");
    let dest = grow(line, 3.0);
    // Two small squares of paper, much smaller than the line.
    let patches = vec![PageRect { x: 300.0, y: 400.0, w: 12.0, h: 12.0 }, PageRect { x: 100.0, y: 500.0, w: 16.0, h: 10.0 }];
    let (_, state) = svc.edit(doc, EditOp::CoverArea { page: 0, shape: AreaShape::RoundRect { radius: 0.2 }, dest, patches, soft: 2.0 }).unwrap();
    assert!(state.removes_content);
    assert_eq!(found(&svc, doc, "Account"), 0);
    assert_eq!(found(&svc, doc, "Lovelace"), 1);
    let img = svc.render_blocking(doc, 0, SCALE).unwrap();
    // Inside the cover the page is paper all through: no dark bar, no seams.
    let paper = img.pixels[((400.0 * SCALE) as usize * img.width as usize + (300.0 * SCALE) as usize) * 4] as i32;
    let inner = PageRect { x: dest.x + 3.0, y: dest.y + 3.0, w: dest.w - 6.0, h: dest.h - 6.0 };
    for y in (inner.y * SCALE) as usize..((inner.y + inner.h) * SCALE) as usize {
        for x in (inner.x * SCALE) as usize..((inner.x + inner.w) * SCALE) as usize {
            let v = img.pixels[(y * img.width as usize + x) * 4] as i32;
            assert!((v - paper).abs() <= 3, "pixel {x},{y} is {v}, paper is {paper}");
        }
    }
    // A single patch the size of the area is placed as it is.
    svc.undo(doc).unwrap();
    let before = svc.render_blocking(doc, 0, SCALE).unwrap();
    let clean = PageRect { x: 300.0, y: 300.0, ..dest };
    svc.edit(doc, EditOp::CoverArea { page: 0, shape: AreaShape::Rect, dest, patches: vec![clean], soft: 0.0 }).unwrap();
    let after = svc.render_blocking(doc, 0, SCALE).unwrap();
    let mut worst = 0;
    for y in 0..(dest.h * SCALE) as usize - 2 {
        for x in 0..(dest.w * SCALE) as usize - 2 {
            let a = after.pixels[(((dest.y * SCALE) as usize + 1 + y) * after.width as usize + (dest.x * SCALE) as usize + 1 + x) * 4] as i32;
            let b = before.pixels[(((clean.y * SCALE) as usize + 1 + y) * before.width as usize + (clean.x * SCALE) as usize + 1 + x) * 4] as i32;
            worst = worst.max((a - b).abs());
        }
    }
    assert!(worst <= 8, "{worst}");
}
