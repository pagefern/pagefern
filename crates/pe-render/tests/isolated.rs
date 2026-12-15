//! The isolated renderer: same API as in process, and it survives crashes.
//! One test function, because the isolated proxy is shared by the process.

use pe_render::testpdf::{build, letter_pages};
use pe_render::{HostExe, RenderError, RenderService, TileKey};
use std::path::PathBuf;
use std::time::Duration;

fn host() -> HostExe {
    HostExe::Path(PathBuf::from(env!("CARGO_BIN_EXE_pe-render-host")))
}

fn key(doc: pe_render::DocId, page: usize) -> TileKey {
    TileKey { doc, page, scale_milli: 500, tile_px: 512, tx: 0, ty: 0, rotation: 0 }
}

#[test]
fn isolated_renderer_works_and_recovers_from_crashes() {
    let svc = RenderService::start_isolated(None, host()).expect("PDFium must be available");
    assert!(svc.is_isolated());

    // Same results as in process.
    let info = svc.open_bytes(build(&letter_pages(6), true), None).unwrap();
    assert_eq!(info.page_count, 6);
    assert_eq!(info.outline.len(), 6);
    let img = svc.render_blocking(info.id, 0, 1.0).unwrap();
    assert_eq!((img.width, img.height), (612, 792));
    assert_eq!(svc.page_text(info.id, 2).unwrap().trim(), "Page 3");
    assert_eq!(svc.search(info.id, "Page 4", false).unwrap().len(), 1);
    assert_eq!(svc.page_links(info.id, 0).unwrap().len(), 2);
    assert!(matches!(svc.open_bytes(b"not a pdf".to_vec(), None), Err(RenderError::Pdfium(_))));

    let generation = svc.next_generation();
    svc.request_tiles((0..3).map(|p| key(info.id, p)).collect(), generation);
    for _ in 0..3 {
        let r = svc.results().recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(r.image.is_ok());
    }

    // A crash during a request fails that request only.
    assert_eq!(svc.crash_for_test(), Err(RenderError::RendererCrashed));
    assert_eq!(svc.restart_count(), 1);
    // The document was reopened under the same id.
    let img = svc.render_blocking(info.id, 1, 0.5).unwrap();
    assert_eq!(img.width, 306);
    assert_eq!(svc.page_text(info.id, 5).unwrap().trim(), "Page 6");

    // A crash while rendering a tile marks that page as failed; tiles of
    // other pages queued alongside still arrive.
    svc.crash_on_page_for_test(4).unwrap();
    let generation = svc.next_generation();
    svc.request_tiles(vec![key(info.id, 4), key(info.id, 3), key(info.id, 5)], generation);
    let mut ok_pages = Vec::new();
    let mut failed_pages = Vec::new();
    for _ in 0..3 {
        let r = svc.results().recv_timeout(Duration::from_secs(10)).expect("every tile gets an answer");
        match r.image {
            Ok(_) => ok_pages.push(r.key.page),
            Err(_) => failed_pages.push(r.key.page),
        }
    }
    ok_pages.sort();
    assert_eq!(failed_pages, vec![4]);
    assert_eq!(ok_pages, vec![3, 5]);
    assert_eq!(svc.restart_count(), 2);
    assert_eq!(svc.render_blocking(info.id, 4, 0.5).unwrap_err(), RenderError::PageFailed(4));
    assert!(svc.render_blocking(info.id, 3, 0.5).is_ok());
    svc.ping().unwrap();
}
