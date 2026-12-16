//! Reading a page that is only a picture and adding the hidden text layer.

use pe_ocr::{Reader, has_text, scale_for, text_layer};
use pe_render::testpdf::{PARAGRAPH_LINES, build, build_paragraph, letter_pages};
use pe_render::{EditOp, PageRect, RenderService, SaveMode};

fn service() -> RenderService {
    RenderService::start(None).expect("PDFium must be available for these tests")
}

fn png(img: &pe_render::RgbaImage) -> Vec<u8> {
    let buf = image::RgbaImage::from_raw(img.width, img.height, img.pixels.clone()).unwrap();
    let mut out = std::io::Cursor::new(Vec::new());
    buf.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

fn words(s: &str) -> Vec<String> {
    s.split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()).filter(|w| !w.is_empty()).collect()
}

#[test]
fn a_scanned_page_becomes_searchable() {
    let svc = service();
    // A picture of the paragraph page, 150 dpi, as a scanner would make it.
    let original = svc.open_bytes(build_paragraph(), None).unwrap();
    let picture = png(&svc.render_blocking(original.id, 0, 150.0 / 72.0).unwrap());
    let fox = svc.search(original.id, "quick brown fox", false).unwrap();
    assert_eq!(fox.len(), 1);
    let fox_rect = fox[0].rects[0];

    // A document whose first page is only that picture.
    let doc = svc.open_bytes(build(&letter_pages(1), false), None).unwrap();
    svc.edit(doc.id, EditOp::InsertBlankPage { at: 0, width: 612.0, height: 792.0 }).unwrap();
    svc.edit(doc.id, EditOp::AddImage { page: 0, rect: PageRect { x: 0.0, y: 0.0, w: 612.0, h: 792.0 }, data: picture }).unwrap();
    assert!(!has_text(&svc.page_text(doc.id, 0).unwrap()));
    assert!(has_text(&svc.page_text(doc.id, 1).unwrap()));

    let reader = Reader::new().unwrap();
    let scale = scale_for(612.0, 792.0);
    let lines = reader.read_rendered(&svc.render_blocking(doc.id, 0, scale).unwrap()).unwrap();
    let read: Vec<String> = lines.iter().flat_map(|l| words(&l.text)).collect();
    let expected: Vec<String> = PARAGRAPH_LINES.iter().flat_map(|l| words(l)).collect();
    let found = expected.iter().filter(|w| read.contains(w)).count();
    assert!(found * 100 >= expected.len() * 95, "read {read:?}");

    let op = text_layer(0, &lines, scale).expect("something was read");
    svc.edit(doc.id, op).unwrap();
    let text = svc.page_text(doc.id, 0).unwrap();
    assert!(text.contains("quick brown fox"), "page text: {text}");
    // The words are found where they are drawn.
    let hits = svc.search(doc.id, "quick brown fox", false).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].page, 0);
    // One box per word: together they cover the phrase.
    let r = union(&hits[0].rects);
    assert!((r.x - fox_rect.x).abs() < 6.0 && (r.y - fox_rect.y).abs() < 6.0, "{r:?} vs {fox_rect:?}");
    assert!((r.w - fox_rect.w).abs() < 0.2 * fox_rect.w, "{r:?} vs {fox_rect:?}");

    // The page looks the same as before: the text is not drawn.
    let before = svc.render_blocking(original.id, 0, 1.0).unwrap();
    let after = svc.render_blocking(doc.id, 0, 1.0).unwrap();
    let diff = before.pixels.iter().zip(&after.pixels).filter(|(a, b)| a.abs_diff(**b) > 60).count();
    assert!(diff < before.pixels.len() / 200, "{diff} pixels changed");

    // And it survives a save.
    let dir = std::env::temp_dir().join(format!("pe-ocr-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("searchable.pdf");
    svc.save(doc.id, &path, SaveMode::Full).unwrap();
    let again = svc.open_file(&path, None).unwrap();
    assert_eq!(svc.search(again.id, "lazy dog", false).unwrap().len(), 1);
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(&dir).unwrap();
}

#[test]
fn letters_the_font_lacks_are_left_out() {
    let svc = service();
    let doc = svc.open_bytes(build(&letter_pages(1), false), None).unwrap();
    let line = |text: &str, y: f32| pe_render::HiddenLine { text: text.into(), x: 72.0, y, width: 200.0, height: 14.0, angle: 0.0 };
    svc.edit(doc.id, EditOp::AddHiddenText { page: 0, lines: vec![line("Café 価格 total", 400.0), line("中文", 430.0)] }).unwrap();
    let text = svc.page_text(doc.id, 0).unwrap();
    assert!(text.contains("Café"), "{text}");
    assert!(text.contains("total"), "{text}");
    assert!(!text.contains('価'));
    // A layer with nothing it can write is refused.
    assert!(svc.edit(doc.id, EditOp::AddHiddenText { page: 0, lines: vec![line("中文", 430.0)] }).is_err());
}

fn union(rects: &[PageRect]) -> PageRect {
    let x0 = rects.iter().map(|r| r.x).fold(f32::MAX, f32::min);
    let y0 = rects.iter().map(|r| r.y).fold(f32::MAX, f32::min);
    let x1 = rects.iter().map(|r| r.x + r.w).fold(f32::MIN, f32::max);
    let y1 = rects.iter().map(|r| r.y + r.h).fold(f32::MIN, f32::max);
    PageRect { x: x0, y: y0, w: x1 - x0, h: y1 - y0 }
}
