//! Edits made through the isolated renderer survive a renderer crash: the
//! restarted host reopens the document and replays the changes in order.

use pe_render::testpdf::{build, letter_pages};
use pe_render::{EditOp, HostExe, RenderError, RenderService};
use std::path::PathBuf;

#[test]
fn edits_are_replayed_after_a_crash() {
    let host = HostExe::Path(PathBuf::from(env!("CARGO_BIN_EXE_pe-render-host")));
    let svc = RenderService::start_isolated(None, host).expect("PDFium must be available");
    let info = svc.open_bytes(build(&letter_pages(4), false), None).unwrap();
    let doc = info.id;

    svc.edit(doc, EditOp::DeletePage { page: 0 }).unwrap();
    svc.edit(doc, EditOp::MovePage { from: 0, to: 2 }).unwrap();
    svc.edit(doc, EditOp::DeletePage { page: 0 }).unwrap();
    svc.undo(doc).unwrap();
    let text = |p| svc.page_text(doc, p).unwrap().trim().to_owned();
    assert_eq!([text(0), text(1), text(2)], ["Page 3", "Page 4", "Page 2"]);

    assert_eq!(svc.crash_for_test(), Err(RenderError::RendererCrashed));
    assert_eq!(svc.restart_count(), 1);
    assert_eq!([text(0), text(1), text(2)], ["Page 3", "Page 4", "Page 2"]);
    // The undo history came back too.
    let (i, s) = svc.redo(doc).unwrap();
    assert_eq!(i.page_count, 2);
    assert_eq!(s.changes, 3);
    let (i, _) = svc.undo(doc).unwrap();
    assert_eq!(i.page_count, 3);
}
