//! Page-level editing: duplicating, inserting pages from another file,
//! cropping, several changes as one undo step, and saving a range of pages
//! as a new file.

use pe_render::testpdf::{build, letter_pages};
use pe_render::{DocId, EditOp, RenderService, SaveMode};

fn service() -> RenderService {
    RenderService::start(None).expect("PDFium must be available for these tests")
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("pe-pages-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

/// The text of every page, trimmed.
fn texts(svc: &RenderService, doc: DocId, count: usize) -> Vec<String> {
    (0..count).map(|p| svc.page_text(doc, p).unwrap().trim().to_string()).collect()
}

#[test]
fn a_duplicated_page_follows_its_original() {
    let svc = service();
    let doc = svc.open_bytes(build(&letter_pages(3), false), None).unwrap().id;
    let (info, _) = svc.edit(doc, EditOp::DuplicatePage { page: 1 }).unwrap();
    assert_eq!(texts(&svc, doc, info.page_count), ["Page 1", "Page 2", "Page 2", "Page 3"]);
    let (info, _) = svc.undo(doc).unwrap();
    assert_eq!(info.page_count, 3);
}

#[test]
fn pages_from_another_file_go_in_where_asked() {
    let svc = service();
    let other = scratch("other.pdf");
    std::fs::write(&other, build(&letter_pages(4), false)).unwrap();
    let doc = svc.open_bytes(build(&letter_pages(2), false), None).unwrap().id;

    let (info, _) = svc.edit(doc, EditOp::InsertPages { at: 1, path: other.clone(), pages: "4,2-3".into(), password: None }).unwrap();
    assert_eq!(texts(&svc, doc, info.page_count), ["Page 1", "Page 4", "Page 2", "Page 3", "Page 2"]);

    let (info, _) = svc.edit(doc, EditOp::InsertPages { at: 99, path: other.clone(), pages: String::new(), password: None }).unwrap();
    assert_eq!(info.page_count, 9, "an empty range takes every page, and a place past the end means the end");

    let err = svc.edit(doc, EditOp::InsertPages { at: 0, path: other.clone(), pages: "7".into(), password: None });
    assert!(err.is_err(), "a page the other file doesn't have is refused");
    let err = svc.edit(doc, EditOp::InsertPages { at: 0, path: scratch("missing.pdf"), pages: String::new(), password: None });
    assert!(err.is_err(), "a missing file is refused");
    assert_eq!(svc.page_text(doc, 0).unwrap().trim(), "Page 1", "a refused insert changes nothing");
}

#[test]
fn cropping_hides_the_margins_and_zero_margins_undo_it() {
    let svc = service();
    let doc = svc.open_bytes(build(&letter_pages(2), false), None).unwrap().id;
    let (info, _) = svc.edit(doc, EditOp::CropPage { page: 0, margins: [36.0, 72.0, 36.0, 0.0] }).unwrap();
    let s = info.page_sizes[0];
    assert!((s.width - 540.0).abs() < 0.5 && (s.height - 720.0).abs() < 0.5, "cropped to {s:?}");
    assert!((info.page_sizes[1].width - 612.0).abs() < 0.5, "other pages keep their size");

    // On a turned page, the margins follow the page as shown.
    svc.edit(doc, EditOp::RotatePage { page: 1, quarter_turns: 1 }).unwrap();
    let (info, _) = svc.edit(doc, EditOp::CropPage { page: 1, margins: [0.0, 0.0, 100.0, 0.0] }).unwrap();
    let s = info.page_sizes[1];
    assert!((s.width - 692.0).abs() < 0.5 && (s.height - 612.0).abs() < 0.5, "turned page cropped on its shown right side: {s:?}");

    let (info, _) = svc.edit(doc, EditOp::CropPage { page: 0, margins: [0.0; 4] }).unwrap();
    assert!((info.page_sizes[0].width - 612.0).abs() < 0.5, "zero margins show the whole sheet");

    assert!(svc.edit(doc, EditOp::CropPage { page: 0, margins: [300.0, 0.0, 300.0, 0.0] }).is_err(), "nothing left is refused");

    // The crop survives a save.
    let out = scratch("cropped.pdf");
    svc.edit(doc, EditOp::CropPage { page: 0, margins: [10.0, 10.0, 10.0, 10.0] }).unwrap();
    svc.save(doc, &out, SaveMode::Full).unwrap();
    let again = svc.open_file(&out, None).unwrap();
    assert!((again.page_sizes[0].width - 592.0).abs() < 0.5);
}

#[test]
fn a_batch_is_one_undo_step_and_a_failed_batch_changes_nothing() {
    let svc = service();
    let doc = svc.open_bytes(build(&letter_pages(3), false), None).unwrap().id;
    let turn_all = EditOp::Batch { ops: (0..3).map(|page| EditOp::RotatePage { page, quarter_turns: 1 }).collect() };
    let (info, _) = svc.edit(doc, turn_all).unwrap();
    assert!(info.page_sizes.iter().all(|s| s.width > s.height), "every page turned");
    let (info, _) = svc.undo(doc).unwrap();
    assert!(info.page_sizes.iter().all(|s| s.width < s.height), "one undo turns them all back");

    let bad = EditOp::Batch { ops: vec![EditOp::DeletePage { page: 0 }, EditOp::DeletePage { page: 9 }] };
    assert!(svc.edit(doc, bad).is_err());
    assert_eq!(texts(&svc, doc, 3), ["Page 1", "Page 2", "Page 3"], "the half-run batch was taken back");
    let (info, _) = svc.redo(doc).unwrap();
    assert!(info.page_sizes.iter().all(|s| s.width > s.height), "redo still holds the turn");
}

#[test]
fn chosen_pages_save_as_a_new_file_with_their_edits() {
    let svc = service();
    let doc = svc.open_bytes(build(&letter_pages(5), false), None).unwrap().id;
    svc.edit(doc, EditOp::RotatePage { page: 3, quarter_turns: 1 }).unwrap();
    let pages = RenderService::page_range("4, 2", 5).unwrap();
    let out = scratch("extract.pdf");
    svc.save_pages(doc, pages, &out).unwrap();
    let part = svc.open_file(&out, None).unwrap();
    assert_eq!(texts(&svc, part.id, part.page_count), ["Page 4", "Page 2"]);
    assert!(part.page_sizes[0].width > part.page_sizes[0].height, "the turn came along");
    assert_eq!(svc.page_text(doc, 0).unwrap().trim(), "Page 1", "the document itself is unchanged");

    assert_eq!(RenderService::page_range("", 3).unwrap(), [0, 1, 2]);
    assert_eq!(RenderService::page_range("3-1", 3).unwrap(), [2, 1, 0]);
    assert_eq!(RenderService::page_range("2-", 4).unwrap(), [1, 2, 3]);
    assert!(RenderService::page_range("0", 3).is_err() && RenderService::page_range("x", 3).is_err() && RenderService::page_range("4", 3).is_err());
}
