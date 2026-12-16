//! Changing a page's own text in place (text editing, stage 1).

use pe_render::testpdf::{build, letter_pages};
use pe_render::{EditOp, RenderService, SaveMode};

fn service() -> RenderService {
    RenderService::start(None).expect("PDFium must be available for these tests")
}

#[test]
fn a_run_of_text_is_replaced_in_place() {
    let svc = service();
    let original = build(&letter_pages(2), false);
    let info = svc.open_bytes(original.clone(), None).unwrap();
    let doc = info.id;

    let runs = svc.page_text_runs(doc, 0).unwrap();
    assert_eq!(runs.len(), 1, "{runs:?}");
    let run = &runs[0];
    assert_eq!(run.text.trim(), "Page 1");
    assert_eq!(run.font, "Helvetica");
    assert!((run.size - 24.0).abs() < 0.1);
    assert!(!run.embedded);
    // A font the file doesn't carry is drawn by the reader: nothing is missing.
    assert_eq!(svc.missing_glyphs(doc, 0, run.index, "Ünïcode €").unwrap(), "");
    let before = svc.render_blocking(doc, 0, 1.0).unwrap();

    svc.edit(doc, EditOp::ReplaceText { page: 0, index: run.index, text: "Edited heading".into() }).unwrap();
    assert_eq!(svc.page_text(doc, 0).unwrap().trim(), "Edited heading");
    let runs2 = svc.page_text_runs(doc, 0).unwrap();
    assert_eq!(runs2[0].index, run.index);
    assert_eq!(runs2[0].font, "Helvetica");
    // Same starting point and size; wider, since the text is longer.
    assert!((runs2[0].rect.x - run.rect.x).abs() < 0.5 && (runs2[0].rect.h - run.rect.h).abs() < 2.0, "{:?} vs {:?}", runs2[0].rect, run.rect);
    assert!(runs2[0].rect.w > run.rect.w);
    let after = svc.render_blocking(doc, 0, 1.0).unwrap();
    assert_ne!(before.pixels, after.pixels);
    // Search finds the new words; page 2 is untouched.
    assert_eq!(svc.search(doc, "Edited", false).unwrap().len(), 1);
    assert_eq!(svc.page_text(doc, 1).unwrap().trim(), "Page 2");

    // Not a text object: the black square is a path.
    let all: Vec<usize> = runs.iter().map(|r| r.index).collect();
    let other = (0..4).find(|i| !all.contains(i)).unwrap();
    assert!(svc.edit(doc, EditOp::ReplaceText { page: 0, index: other, text: "x".into() }).is_err());

    // Undo brings the old words back; redo and save keep the new ones.
    svc.undo(doc).unwrap();
    assert_eq!(svc.page_text(doc, 0).unwrap().trim(), "Page 1");
    svc.redo(doc).unwrap();
    let dir = std::env::temp_dir().join(format!("pe-text-edit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("edited.pdf");
    svc.save(doc, &out, SaveMode::Incremental).unwrap();
    let bytes = std::fs::read(&out).unwrap();
    assert!(bytes.starts_with(&original));
    let re = svc.open_file(out.clone(), None).unwrap();
    assert_eq!(svc.page_text(re.id, 0).unwrap().trim(), "Edited heading");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn letters_missing_from_an_embedded_font_are_reported() {
    let svc = service();
    let bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/embedded-font.pdf")).unwrap();
    let doc = svc.open_bytes(bytes, None).unwrap().id;
    let runs = svc.page_text_runs(doc, 0).unwrap();
    let total = runs.iter().find(|r| r.text.contains("1,250")).unwrap();
    assert!(total.embedded);
    assert_eq!(total.font, "DejaVuSans", "the subset tag is dropped");
    let due = runs.iter().find(|r| r.text.contains("January")).unwrap();
    assert!(!due.embedded);

    assert_eq!(svc.missing_glyphs(doc, 0, total.index, "9,999 INR").unwrap(), "");
    assert_eq!(svc.missing_glyphs(doc, 0, total.index, "Ω 9 €").unwrap(), "Ω€");
    assert_eq!(svc.missing_glyphs(doc, 0, due.index, "Ω").unwrap(), "");
    // Asking about something that isn't text is an error, not a guess.
    assert!(svc.missing_glyphs(doc, 0, 999, "x").is_err());

    svc.edit(doc, EditOp::ReplaceText { page: 0, index: total.index, text: "Invoice total: 9,999 INR".into() }).unwrap();
    assert!(svc.page_text(doc, 0).unwrap().contains("9,999"));
}

#[test]
fn a_paragraph_is_found_rewrapped_and_undone() {
    use pe_render::testpdf::{build_paragraph, PARAGRAPH_LINES};
    let svc = service();
    let original = build_paragraph();
    let doc = svc.open_bytes(original.clone(), None).unwrap().id;
    let before_text = svc.page_text(doc, 0).unwrap();

    let paras = svc.page_paragraphs(doc, 0).unwrap();
    assert_eq!(paras.len(), 3, "{paras:#?}");
    let para = &paras[1];
    assert_eq!(para.lines, 4);
    assert_eq!(para.indices.len(), 4);
    assert_eq!(para.text, PARAGRAPH_LINES.join(" "));
    assert!((para.size - 12.0).abs() < 0.1);
    assert!(para.rect.x > 71.0 && para.rect.x < 73.0, "{:?}", para.rect);
    assert_eq!(paras[0].text, "A short heading");
    assert_eq!(paras[2].text, "Page footer");

    // A longer text wraps to more lines, no wider than the old paragraph.
    let longer = format!("{} Then the sun went down and everyone went inside for supper.", para.text);
    svc.edit(doc, EditOp::ReplaceParagraph { page: 0, indices: para.indices.clone(), text: longer.clone() }).unwrap();
    let after = svc.page_paragraphs(doc, 0).unwrap();
    let new = after.iter().find(|p| p.text.contains("supper")).expect("new paragraph is found again");
    assert_eq!(new.text, longer);
    assert!(new.lines >= 5, "{new:?}");
    assert!((new.rect.x - para.rect.x).abs() < 0.5 && (new.rect.y - para.rect.y).abs() < 1.0, "{:?} vs {:?}", new.rect, para.rect);
    assert!(new.rect.w <= para.rect.w + 2.0, "{:?} vs {:?}", new.rect, para.rect);
    assert!((new.size - 12.0).abs() < 0.1);
    assert!(svc.page_text(doc, 0).unwrap().contains("Page footer"));

    // A newline forces a break.
    let latest = svc.page_paragraphs(doc, 0).unwrap();
    let cur = latest.iter().find(|p| p.text.contains("supper")).unwrap();
    svc.edit(doc, EditOp::ReplaceParagraph { page: 0, indices: cur.indices.clone(), text: "One\nTwo".into() }).unwrap();
    let runs = svc.page_text_runs(doc, 0).unwrap();
    let one = runs.iter().find(|r| r.text == "One").unwrap();
    let two = runs.iter().find(|r| r.text == "Two").unwrap();
    assert!((two.rect.y - one.rect.y - 14.4).abs() < 0.6, "{:?} {:?}", one.rect, two.rect);

    svc.undo(doc).unwrap();
    svc.undo(doc).unwrap();
    assert_eq!(svc.page_text(doc, 0).unwrap(), before_text);

    svc.redo(doc).unwrap();
    let dir = std::env::temp_dir().join(format!("pe-para-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("para.pdf");
    svc.save(doc, &out, SaveMode::Incremental).unwrap();
    let saved = std::fs::read(&out).unwrap();
    assert_eq!(&saved[..original.len()], &original[..]);
    let re = svc.open_file(out.clone(), None).unwrap().id;
    assert!(svc.page_text(re, 0).unwrap().contains("supper"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn new_text_is_added_upright_even_on_turned_pages() {
    use pe_render::StdFont;
    let svc = service();
    let doc = svc.open_bytes(build(&letter_pages(1), false), None).unwrap().id;
    for turn in 0..2 {
        if turn == 1 {
            svc.edit(doc, EditOp::RotatePage { page: 0, quarter_turns: 1 }).unwrap();
        }
        let text = format!("Added text {turn}\nsecond line");
        svc.edit(doc, EditOp::AddText { page: 0, x: 100.0, y: 150.0, text, font: StdFont::Serif, size: 20.0, color: [200, 0, 0], face: None }).unwrap();
        let runs = svc.page_text_runs(doc, 0).unwrap();
        let r = runs.iter().find(|r| r.text.trim() == format!("Added text {turn}")).unwrap_or_else(|| panic!("{runs:?}"));
        assert_eq!(r.font, "Times-Roman");
        // Its top-left corner is where it was asked for, and it reads across.
        assert!((r.rect.x - 100.0).abs() < 3.0 && (r.rect.y - 150.0).abs() < 4.0, "turn {turn}: {:?}", r.rect);
        assert!(r.rect.w > 2.0 * r.rect.h, "turn {turn}: {:?}", r.rect);
        let second = runs.iter().rfind(|r| r.text.trim() == "second line").unwrap();
        assert!((second.rect.y - r.rect.y - 24.0).abs() < 3.0, "turn {turn}: {:?}", second.rect);
    }
    assert!(svc.edit(doc, EditOp::AddText { page: 0, x: 0.0, y: 0.0, text: "  ".into(), font: StdFont::Sans, size: 12.0, color: [0; 3], face: None }).is_err());
    assert_eq!(StdFont::missing("Café 10 € — Ωx"), "Ω");
}
