//! The list of changes: every edit stays in it, and an earlier one can be
//! changed or taken out, with every later change kept and undo working.

use pe_render::testpdf::{build, letter_pages};
use pe_render::{EditOp, HostExe, RenderError, RenderService, SaveMode, StdFont};
use std::path::PathBuf;

fn add_text(text: &str, y: f32) -> EditOp {
    EditOp::AddText { page: 0, x: 72.0, y, text: text.into(), font: StdFont::Sans, size: 14.0, color: [0, 0, 0], face: None }
}

fn has(svc: &RenderService, doc: pe_render::DocId, q: &str) -> bool {
    !svc.search(doc, q, false).unwrap().is_empty()
}

#[test]
fn an_earlier_change_can_be_changed_and_taken_out() {
    let svc = RenderService::start(None).unwrap();
    let doc = svc.open_bytes(build(&letter_pages(3), false), None).unwrap().id;
    assert!(svc.edit_history(doc).unwrap().is_empty());

    svc.edit(doc, add_text("Alpha note", 300.0)).unwrap();
    svc.edit(doc, EditOp::RotatePage { page: 2, quarter_turns: 1 }).unwrap();
    svc.edit(doc, add_text("Bravo note", 400.0)).unwrap();
    let h = svc.edit_history(doc).unwrap();
    assert_eq!(h.len(), 3);
    assert_eq!(h[0], add_text("Alpha note", 300.0));

    // Change the first one: the later ones stay.
    let (info, state) = svc.replace_edit(doc, 0, add_text("Charlie note", 300.0)).unwrap();
    assert!(has(&svc, doc, "Charlie note") && !has(&svc, doc, "Alpha note") && has(&svc, doc, "Bravo note"));
    assert!(info.page_sizes[2].width > info.page_sizes[2].height, "the turn stayed");
    assert_eq!(state.changes, 3);
    assert_eq!(svc.edit_history(doc).unwrap()[0], add_text("Charlie note", 300.0));

    // Undo puts the old one back; redo the new one.
    svc.undo(doc).unwrap();
    assert!(has(&svc, doc, "Alpha note") && !has(&svc, doc, "Charlie note") && has(&svc, doc, "Bravo note"));
    svc.redo(doc).unwrap();
    assert!(has(&svc, doc, "Charlie note"));

    // Take out the turn.
    let (info, _) = svc.remove_edit(doc, 1).unwrap();
    assert!(info.page_sizes[2].width < info.page_sizes[2].height);
    assert_eq!(svc.edit_history(doc).unwrap().len(), 2);
    let (info, _) = svc.undo(doc).unwrap();
    assert!(info.page_sizes[2].width > info.page_sizes[2].height, "undo brings it back");

    assert!(svc.replace_edit(doc, 9, add_text("x", 1.0)).is_err());
}

#[test]
fn a_change_that_breaks_a_later_one_is_refused_and_changes_nothing() {
    let svc = RenderService::start(None).unwrap();
    let doc = svc.open_bytes(build(&letter_pages(3), false), None).unwrap().id;
    svc.edit(doc, EditOp::InsertBlankPage { at: 3, width: 300.0, height: 300.0 }).unwrap();
    svc.edit(doc, EditOp::RotatePage { page: 3, quarter_turns: 1 }).unwrap();
    // Without the new page, the turn of page 4 has no page to act on.
    let err = svc.remove_edit(doc, 0);
    assert!(matches!(err, Err(RenderError::PageOutOfRange(3))), "{err:?}");
    let h = svc.edit_history(doc).unwrap();
    assert_eq!(h.len(), 2, "the list is as it was");
    assert_eq!(svc.page_text(doc, 3).unwrap().trim(), "", "and so is the document: the blank page is there");
}

#[test]
fn saved_state_follows_the_list_not_its_length() {
    let svc = RenderService::start(None).unwrap();
    let doc = svc.open_bytes(build(&letter_pages(1), false), None).unwrap().id;
    svc.edit(doc, add_text("Delta note", 300.0)).unwrap();
    let out = std::env::temp_dir().join(format!("pe-history-{}.pdf", std::process::id()));
    let state = svc.save(doc, &out, SaveMode::Full).unwrap();
    assert!(!state.dirty);
    let (_, state) = svc.replace_edit(doc, 0, add_text("Echo note", 300.0)).unwrap();
    assert!(state.dirty, "same number of changes, but a different one");
    let (_, state) = svc.undo(doc).unwrap();
    assert!(!state.dirty, "back to what was saved");
    let _ = std::fs::remove_file(out);
}

#[test]
fn history_changes_survive_a_renderer_crash() {
    let host = HostExe::Path(PathBuf::from(env!("CARGO_BIN_EXE_pe-render-host")));
    let svc = RenderService::start_isolated(None, host).unwrap();
    let doc = svc.open_bytes(build(&letter_pages(2), false), None).unwrap().id;
    svc.edit(doc, add_text("Foxtrot note", 300.0)).unwrap();
    svc.edit(doc, add_text("Golf note", 400.0)).unwrap();
    svc.replace_edit(doc, 0, add_text("Hotel note", 300.0)).unwrap();
    svc.remove_edit(doc, 1).unwrap();
    assert_eq!(svc.crash_for_test(), Err(RenderError::RendererCrashed));
    assert!(has(&svc, doc, "Hotel note") && !has(&svc, doc, "Golf note") && !has(&svc, doc, "Foxtrot note"));
    assert_eq!(svc.edit_history(doc).unwrap(), [add_text("Hotel note", 300.0)]);
}
