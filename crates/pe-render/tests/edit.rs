//! Editing: page operations, markup, notes, undo and redo, and both kinds of
//! save, checked by reading the result back through PDFium.

use pe_render::testpdf::{build, letter_pages};
use pe_render::{EditOp, MarkupKind, PageRect, RenderService, SaveMode};
use std::path::PathBuf;

fn service() -> RenderService {
    RenderService::start(None).expect("PDFium must be available for these tests")
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pe-edit-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn texts(svc: &RenderService, doc: pe_render::DocId, n: usize) -> Vec<String> {
    (0..n).map(|p| svc.page_text(doc, p).unwrap().trim().to_owned()).collect()
}

/// Pixel at page point (x, y) of a page rendered at 1 pixel per point.
fn pixel(img: &pe_render::RgbaImage, x: f32, y: f32) -> [u8; 3] {
    let i = ((y as u32 * img.width + x as u32) * 4) as usize;
    [img.pixels[i], img.pixels[i + 1], img.pixels[i + 2]]
}

/// Share of pixels inside `r` that are yellow.
fn yellow(img: &pe_render::RgbaImage, r: PageRect) -> f32 {
    let (mut n, mut y) = (0, 0);
    for py in r.y.ceil() as u32..(r.y + r.h) as u32 {
        for px in r.x.ceil() as u32..(r.x + r.w) as u32 {
            let [red, green, blue] = pixel(img, px as f32, py as f32);
            n += 1;
            if red > 200 && green > 180 && blue < 100 {
                y += 1;
            }
        }
    }
    y as f32 / n.max(1) as f32
}

fn squash(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).split_whitespace().collect()
}

#[test]
fn page_operations_and_exact_undo() {
    let svc = service();
    let info = svc.open_bytes(build(&letter_pages(5), false), None).unwrap();
    let doc = info.id;

    let (i, s) = svc.edit(doc, EditOp::RotatePage { page: 0, quarter_turns: 1 }).unwrap();
    assert_eq!((i.page_sizes[0].width, i.page_sizes[0].height), (792.0, 612.0));
    assert!(s.dirty && s.can_undo && !s.can_redo);

    let (i, _) = svc.edit(doc, EditOp::DeletePage { page: 2 }).unwrap();
    assert_eq!(i.page_count, 4);
    assert_eq!(texts(&svc, doc, 4), ["Page 1", "Page 2", "Page 4", "Page 5"]);

    let (_, _) = svc.edit(doc, EditOp::MovePage { from: 0, to: 3 }).unwrap();
    assert_eq!(texts(&svc, doc, 4), ["Page 2", "Page 4", "Page 5", "Page 1"]);

    let (i, s) = svc.edit(doc, EditOp::InsertBlankPage { at: 1, width: 300.0, height: 400.0 }).unwrap();
    assert_eq!(i.page_count, 5);
    assert_eq!(texts(&svc, doc, 5), ["Page 2", "", "Page 4", "Page 5", "Page 1"]);
    assert_eq!((i.page_sizes[1].width, i.page_sizes[1].height), (300.0, 400.0));
    assert_eq!(s.changes, 4);

    // Bad requests fail and change nothing.
    assert!(svc.edit(doc, EditOp::DeletePage { page: 9 }).is_err());
    let (i, s) = svc.undo(doc).unwrap();
    assert_eq!(i.page_count, 4);
    assert_eq!(s.changes, 3);

    // Undo everything: back to the original document.
    for _ in 0..3 {
        svc.undo(doc).unwrap();
    }
    let (i, s) = svc.undo(doc).unwrap(); // nothing left: no-op
    assert_eq!(i.page_count, 5);
    assert_eq!(texts(&svc, doc, 5), ["Page 1", "Page 2", "Page 3", "Page 4", "Page 5"]);
    assert_eq!((i.page_sizes[0].width, i.page_sizes[0].height), (612.0, 792.0));
    assert!(!s.dirty && !s.can_undo && s.can_redo);

    // Redo brings the changes back in order.
    for _ in 0..3 {
        svc.redo(doc).unwrap();
    }
    assert_eq!(texts(&svc, doc, 4), ["Page 2", "Page 4", "Page 5", "Page 1"]);

    // A new change drops what was left to redo.
    svc.redo(doc).unwrap();
    svc.undo(doc).unwrap();
    let (_, s) = svc.edit(doc, EditOp::DeletePage { page: 0 }).unwrap();
    assert!(!s.can_redo);
    assert!(svc.edit(doc, EditOp::DeletePage { page: 0 }).is_ok());
    assert!(svc.edit(doc, EditOp::DeletePage { page: 0 }).is_ok());
    // The last page cannot go.
    assert!(svc.edit(doc, EditOp::DeletePage { page: 0 }).is_err());
}

#[test]
fn markup_and_notes_render_and_survive_a_full_save() {
    let svc = service();
    let info = svc.open_bytes(build(&letter_pages(2), false), None).unwrap();
    let doc = info.id;
    let hit = svc.search(doc, "Page 1", false).unwrap().remove(0);
    let r = hit.rects[0];

    let before = svc.render_blocking(doc, 0, 1.0).unwrap();
    assert_eq!(yellow(&before, r), 0.0);

    let op = EditOp::Markup { page: 0, kind: MarkupKind::Highlight, rects: hit.rects.clone(), color: [255, 230, 0, 255] };
    svc.edit(doc, op).unwrap();
    let after = svc.render_blocking(doc, 0, 1.0).unwrap();
    assert!(yellow(&after, r) > 0.4, "highlight not drawn: {}", yellow(&after, r));

    svc.edit(doc, EditOp::Markup { page: 0, kind: MarkupKind::Underline, rects: hit.rects.clone(), color: [0, 0, 255, 255] }).unwrap();
    svc.edit(doc, EditOp::Markup { page: 1, kind: MarkupKind::StrikeOut, rects: vec![PageRect { x: 100.0, y: 100.0, w: 50.0, h: 20.0 }], color: [255, 0, 0, 255] }).unwrap();
    svc.edit(doc, EditOp::Note { page: 1, x: 400.0, y: 300.0, text: "Check this — ünïcode".into(), color: [255, 200, 0] }).unwrap();
    assert!(svc.edit(doc, EditOp::Markup { page: 0, kind: MarkupKind::Highlight, rects: vec![], color: [0; 4] }).is_err());

    let out = scratch("annotated.pdf");
    let s = svc.save(doc, &out, SaveMode::Full).unwrap();
    assert!(!s.dirty);
    let bytes = std::fs::read(&out).unwrap();
    let flat = squash(&bytes);
    for subtype in ["/Highlight", "/Underline", "/StrikeOut", "/Text"] {
        assert!(flat.contains(&format!("/Subtype{subtype}")), "missing {subtype}");
    }
    assert!(flat.contains("/QuadPoints"));
    assert!(!dir_has_temp_files(&out), "the temporary file was left behind");

    // Reopened, the highlight is still drawn.
    let re = svc.open_file(&out, None).unwrap();
    assert_eq!(re.page_count, 2);
    let img = svc.render_blocking(re.id, 0, 1.0).unwrap();
    assert!(yellow(&img, r) > 0.4);

    // The note's text can be read back, at the point where it was placed.
    let comments = svc.page_comments(re.id, 1).unwrap();
    assert_eq!(comments.len(), 1, "{comments:?}");
    assert_eq!(comments[0].kind, "Text");
    assert_eq!(comments[0].text, "Check this — ünïcode");
    assert!(comments[0].rect.contains(405.0, 305.0), "{:?}", comments[0].rect);
    assert!(svc.page_comments(re.id, 0).unwrap().is_empty(), "markup without text is not a comment");
}

/// Whether a temporary file from saving `path` is still there. Only this
/// file's own temporary files count: the tests run at the same time and save
/// other files into the same folder, so another test's save may be under way.
fn dir_has_temp_files(path: &std::path::Path) -> bool {
    let prefix = format!(".{}.", path.file_name().unwrap().to_string_lossy());
    std::fs::read_dir(path.parent().unwrap()).unwrap().any(|e| {
        let name = e.unwrap().file_name().to_string_lossy().into_owned();
        name.starts_with(&prefix) && name.ends_with(".pe-saving")
    })
}

#[test]
fn incremental_save_appends_to_the_original_file() {
    let svc = service();
    let original = build(&letter_pages(3), true);
    let path = scratch("incremental.pdf");
    std::fs::write(&path, &original).unwrap();

    let info = svc.open_file(&path, None).unwrap();
    svc.edit(info.id, EditOp::DeletePage { page: 1 }).unwrap();
    svc.edit(info.id, EditOp::RotatePage { page: 0, quarter_turns: 2 }).unwrap();
    let s = svc.save(info.id, &path, SaveMode::Incremental).unwrap();
    assert!(!s.dirty && s.can_undo);

    let saved = std::fs::read(&path).unwrap();
    assert!(saved.len() > original.len());
    assert_eq!(&saved[..original.len()], &original[..], "incremental save must keep the original bytes");
    svc.close(info.id);

    let re = svc.open_file(&path, None).unwrap();
    assert_eq!(re.page_count, 2);
    assert_eq!(texts(&svc, re.id, 2), ["Page 1", "Page 3"]);
    // Rotated 180°: the black square from the top-left is now bottom-right.
    let img = svc.render_blocking(re.id, 0, 1.0).unwrap();
    assert_eq!(pixel(&img, 612.0 - 72.0, 792.0 - 72.0), [0, 0, 0]);
    assert_eq!(pixel(&img, 72.0, 72.0), [255, 255, 255]);

    // A full save of the same changes is a smaller, standalone file.
    let full = scratch("full.pdf");
    svc.edit(re.id, EditOp::DeletePage { page: 1 }).unwrap();
    svc.save(re.id, &full, SaveMode::Full).unwrap();
    let re2 = svc.open_file(&full, None).unwrap();
    assert_eq!(re2.page_count, 1);
}

#[test]
fn text_positions_follow_a_rotated_page() {
    let svc = service();
    let info = svc.open_bytes(build(&letter_pages(1), false), None).unwrap();
    let doc = info.id;
    let up = svc.search(doc, "Page 1", false).unwrap().remove(0).rects[0];

    let (i, _) = svc.edit(doc, EditOp::RotatePage { page: 0, quarter_turns: 1 }).unwrap();
    let (w, h) = (i.page_sizes[0].width, i.page_sizes[0].height);
    assert_eq!((w, h), (792.0, 612.0));
    let turned = svc.search(doc, "Page 1", false).unwrap().remove(0).rects[0];
    // Turning clockwise maps (x, y) to (H - y, x) with H the unrotated height.
    assert!((turned.x - (792.0 - up.y - up.h)).abs() < 0.5, "{turned:?} from {up:?}");
    assert!((turned.y - up.x).abs() < 0.5);
    assert!((turned.w - up.h).abs() < 0.5 && (turned.h - up.w).abs() < 0.5);

    // Characters agree with search, and a highlight lands where the text is drawn.
    let chars = svc.page_chars(doc, 0).unwrap();
    let p = chars.iter().find(|c| c.ch == 'P').unwrap().rect;
    assert!(turned.contains(p.x + p.w / 2.0, p.y + p.h / 2.0));
    let op = EditOp::Markup { page: 0, kind: MarkupKind::Highlight, rects: vec![turned], color: [255, 230, 0, 255] };
    svc.edit(doc, op).unwrap();
    let img = svc.render_blocking(doc, 0, 1.0).unwrap();
    assert_eq!((img.width, img.height), (792, 612));
    assert!(yellow(&img, turned) > 0.4, "highlight not where the text is: {}", yellow(&img, turned));
}

/// `fixtures/signed.pdf` comes from `scripts/make-signed-fixture.py`: a
/// sample file signed with a throwaway certificate. An incremental save after
/// edits must keep the signature and the signed bytes untouched.
#[test]
fn signatures_are_counted_and_kept_by_incremental_save() {
    let svc = service();
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/signed.pdf");
    let original = std::fs::read(&src).unwrap();
    let info = svc.open_file(&src, None).unwrap();
    assert_eq!(info.signature_count, 1);
    let (_, state) = svc
        .edit(info.id, EditOp::Note { page: 0, x: 72.0, y: 72.0, text: "Checked".into(), color: [255, 196, 0] })
        .unwrap();
    assert!(state.dirty);
    let out = scratch("signed-inc.pdf");
    svc.save(info.id, &out, SaveMode::Incremental).unwrap();
    let saved = std::fs::read(&out).unwrap();
    assert!(saved.starts_with(&original), "the signed bytes must stay as they were");
    let again = svc.open_file(&out, None).unwrap();
    assert_eq!(again.signature_count, 1);

    let plain = svc.open_bytes(build(&letter_pages(1), false), None).unwrap();
    assert_eq!(plain.signature_count, 0);
}
