//! Headless proof that the rendering path works end to end with a real
//! PDFium library. Set PDFIUM_LIB_PATH, or unpack PDFium into ./pdfium
//! (see scripts/fetch-pdfium.sh), before running.

use pe_render::testpdf::{build, letter_pages, TestPage};
use pe_render::{LinkTarget, RenderError, RenderService, Rotation, TileKey};
use std::time::Duration;

fn service() -> RenderService {
    RenderService::start(None).expect("PDFium must be available for these tests")
}

fn dark_fraction(px: &[u8]) -> f32 {
    let dark = px.chunks(4).filter(|p| p[0] < 64 && p[1] < 64 && p[2] < 64).count();
    dark as f32 / (px.len() / 4) as f32
}

#[test]
fn opens_and_reports_pages_title_and_outline() {
    let svc = service();
    let info = svc.open_bytes(build(&letter_pages(5), true), None).unwrap();
    assert_eq!(info.page_count, 5);
    assert_eq!(info.page_sizes[0].width, 612.0);
    assert_eq!(info.page_sizes[0].height, 792.0);
    assert_eq!(info.title.as_deref(), Some("Generated sample"));
    assert_eq!(info.outline.len(), 5);
    assert_eq!(info.outline[2].title, "Chapter 3");
    assert_eq!(info.outline[2].page, Some(2));
}

#[test]
fn renders_full_page_at_scale() {
    let svc = service();
    let info = svc.open_bytes(build(&letter_pages(2), false), None).unwrap();
    let img = svc.render_blocking(info.id, 0, 1.5).unwrap();
    assert_eq!((img.width, img.height), (918, 1188));
    // The black square sits at points (36..108, 36..108) from the top-left.
    let at = |x: u32, y: u32| {
        let i = ((y * img.width + x) * 4) as usize;
        [img.pixels[i], img.pixels[i + 1], img.pixels[i + 2]]
    };
    assert_eq!(at(108, 108), [0, 0, 0], "inside the square should be black");
    assert_eq!(at(400, 600), [255, 255, 255], "empty area should be white");
    let out = std::env::temp_dir().join("pe-render-page1.png");
    img.save_png(&out).unwrap();
    assert!(std::fs::metadata(&out).unwrap().len() > 1000);
}

#[test]
fn tiles_match_the_full_render() {
    let svc = service();
    let info = svc.open_bytes(build(&letter_pages(1), false), None).unwrap();
    let full = svc.render_blocking(info.id, 0, 2.0).unwrap(); // 1224 x 1584
    let generation = svc.next_generation();
    let tile = 512;
    let keys: Vec<TileKey> = (0..4)
        .flat_map(|ty| (0..3).map(move |tx| (tx, ty)))
        .map(|(tx, ty)| TileKey {
            doc: info.id,
            page: 0,
            scale_milli: 2000,
            tile_px: tile,
            tx,
            ty,
            rotation: 0,
        })
        .collect();
    let n = keys.len();
    svc.request_tiles(keys, generation);
    let mut got = 0;
    while got < n {
        let r = svc
            .results()
            .recv_timeout(Duration::from_secs(20))
            .expect("tile timed out");
        let img = r.image.expect("tile rendered");
        let (x0, y0) = (r.key.tx * tile, r.key.ty * tile);
        assert_eq!(img.width, tile.min(full.width - x0));
        assert_eq!(img.height, tile.min(full.height - y0));
        for y in (0..img.height).step_by(7) {
            for x in (0..img.width).step_by(7) {
                let ti = ((y * img.width + x) * 4) as usize;
                let fi = (((y0 + y) * full.width + x0 + x) * 4) as usize;
                let d: i32 = (0..3)
                    .map(|c| (img.pixels[ti + c] as i32 - full.pixels[fi + c] as i32).abs())
                    .max()
                    .unwrap();
                assert!(d <= 48, "tile ({},{}) differs at {x},{y} by {d}", r.key.tx, r.key.ty);
            }
        }
        got += 1;
    }
}

#[test]
fn stale_generations_are_dropped() {
    let svc = service();
    let info = svc.open_bytes(build(&letter_pages(30), false), None).unwrap();
    let old = svc.next_generation();
    let keys: Vec<TileKey> = (0..30)
        .map(|p| TileKey { doc: info.id, page: p, scale_milli: 3000, tile_px: 256, tx: 0, ty: 0, rotation: 0 })
        .collect();
    svc.request_tiles(keys, old);
    let new = svc.next_generation();
    svc.request_tiles(
        vec![TileKey { doc: info.id, page: 0, scale_milli: 1000, tile_px: 256, tx: 0, ty: 0, rotation: 0 }],
        new,
    );
    // The new tile must arrive; at most a couple of old ones that were
    // already being rendered may slip through, never all 30.
    let mut old_seen = 0;
    loop {
        let r = svc.results().recv_timeout(Duration::from_secs(20)).expect("timed out");
        if r.generation == new {
            break;
        }
        old_seen += 1;
    }
    std::thread::sleep(Duration::from_millis(300));
    old_seen += svc.results().try_iter().count();
    assert!(old_seen < 30, "stale tiles were not dropped ({old_seen})");
}

#[test]
fn text_and_search() {
    let svc = service();
    let info = svc.open_bytes(build(&letter_pages(12), false), None).unwrap();
    assert!(svc.page_text(info.id, 3).unwrap().contains("Page 4"));
    let hits = svc.search(info.id, "Page 1", false).unwrap();
    // "Page 1", "Page 10", "Page 11", "Page 12".
    let pages: Vec<usize> = hits.iter().map(|h| h.page).collect();
    assert_eq!(pages, vec![0, 9, 10, 11]);
    let r = hits[0].rects[0];
    // Text baseline is 148 pt below the top; the hit box must be around there.
    assert!(r.y > 110.0 && r.y < 160.0, "unexpected hit rect {r:?}");
    assert!(svc.search(info.id, "nothing like this", false).unwrap().is_empty());
}

#[test]
fn mixed_page_sizes_and_bad_input() {
    let svc = service();
    let pages = vec![
        TestPage { width: 842.0, height: 595.0, text: "Landscape A4".into() },
        TestPage { width: 300.0, height: 300.0, text: "Square".into() },
    ];
    let info = svc.open_bytes(build(&pages, false), None).unwrap();
    assert_eq!(info.page_sizes[0].width, 842.0);
    let img = svc.render_blocking(info.id, 1, 1.0).unwrap();
    assert_eq!((img.width, img.height), (300, 300));
    assert!(dark_fraction(&img.pixels) > 0.03);
    assert!(matches!(svc.render_blocking(info.id, 9, 1.0), Err(RenderError::PageOutOfRange(9))));
    assert!(svc.open_bytes(b"not a pdf at all".to_vec(), None).is_err());
}

#[test]
fn rotated_render_is_the_unrotated_render_turned() {
    let svc = service();
    let info = svc.open_bytes(build(&letter_pages(1), false), None).unwrap();
    let base = svc.render_blocking(info.id, 0, 0.5).unwrap(); // 306 x 396
    let px = |img: &pe_render::RgbaImage, x: u32, y: u32| {
        let i = ((y * img.width + x) * 4) as usize;
        img.pixels[i]
    };
    for q in 1..4 {
        let rot = Rotation::from_quarter_turns(q);
        let img = svc.render_blocking_rotated(info.id, 0, 0.5, rot).unwrap();
        let (w, h) = rot.size(base.width as f32, base.height as f32);
        assert_eq!((img.width, img.height), (w as u32, h as u32), "size at {q} turns");
        // Compare a grid of points through the rotation map, away from edges
        // where anti-aliasing may differ by a pixel.
        let mut mismatches = 0;
        for y in (5..base.height - 5).step_by(7) {
            for x in (5..base.width - 5).step_by(7) {
                let (u, v) = rot.to_display(base.width as f32, base.height as f32, x as f32 + 0.5, y as f32 + 0.5);
                let a = px(&base, x, y);
                let b = px(&img, u.floor() as u32, v.floor() as u32);
                if (a as i32 - b as i32).abs() > 96 {
                    mismatches += 1;
                }
            }
        }
        assert!(mismatches < 10, "{mismatches} mismatches at {q} turns");
    }
    // Rotated tiles stitch into the rotated full page too.
    let rot = Rotation::from_quarter_turns(1);
    let full = svc.render_blocking_rotated(info.id, 0, 1.0, rot).unwrap(); // 792 x 612
    let generation = svc.next_generation();
    let key = TileKey { doc: info.id, page: 0, scale_milli: 1000, tile_px: 512, tx: 1, ty: 1, rotation: 1 };
    svc.request_tiles(vec![key], generation);
    let r = svc.results().recv_timeout(Duration::from_secs(10)).unwrap();
    let tile = r.image.unwrap();
    assert_eq!((tile.width, tile.height), (792 - 512, 612 - 512));
    for y in 0..tile.height {
        let a = &tile.pixels[(y * tile.width * 4) as usize..((y + 1) * tile.width * 4) as usize];
        let start = (((y + 512) * full.width + 512) * 4) as usize;
        assert_eq!(a, &full.pixels[start..start + a.len()], "row {y}");
    }
}

#[test]
fn chars_cover_the_text_and_links_are_found() {
    let svc = service();
    let info = svc.open_bytes(build(&letter_pages(3), false), None).unwrap();
    let chars = svc.page_chars(info.id, 1).unwrap();
    let text: String = chars.iter().map(|c| c.ch).collect();
    assert_eq!(text.trim(), "Page 2");
    // The text baseline is 148 pt from the top, 24 pt Helvetica.
    let p = chars.iter().find(|c| c.ch == 'P').unwrap();
    assert!((p.rect.x - 36.0).abs() < 3.0, "{:?}", p.rect);
    assert!(p.rect.y > 110.0 && p.rect.y < 140.0, "{:?}", p.rect);
    assert!(p.rect.y + p.rect.h > 140.0 && p.rect.y + p.rect.h < 160.0, "{:?}", p.rect);

    let links = svc.page_links(info.id, 0).unwrap();
    assert_eq!(links.len(), 2, "{links:?}");
    let goto = links.iter().find(|l| matches!(l.target, LinkTarget::Page { .. })).unwrap();
    assert_eq!(goto.target, LinkTarget::Page { page: 1, top: Some(100.0) });
    assert!(goto.rect.contains(100.0, 140.0), "{:?}", goto.rect);
    let uri = links.iter().find(|l| matches!(l.target, LinkTarget::Uri(_))).unwrap();
    assert_eq!(uri.target, LinkTarget::Uri("https://example.com/".into()));
    assert!(uri.rect.contains(100.0, 792.0 - 50.0), "{:?}", uri.rect);
    // The last page links back to the first, with no target position.
    let last = svc.page_links(info.id, 2).unwrap();
    assert_eq!(last[0].target, LinkTarget::Page { page: 0, top: None });
}

#[test]
fn a_thousand_pages_open_and_show_quickly() {
    let svc = service();
    let bytes = build(&letter_pages(1000), true);
    let t = std::time::Instant::now();
    let info = svc.open_bytes(bytes, None).unwrap();
    let img = svc.render_blocking(info.id, 0, 1.0).unwrap();
    let elapsed = t.elapsed();
    assert_eq!(info.page_count, 1000);
    assert_eq!(img.width, 612);
    // Budget from the plan: first page visible under 300 ms. Debug builds of
    // our own code get more room; PDFium itself is always optimised.
    let budget = if cfg!(debug_assertions) { 1500 } else { 300 };
    assert!(elapsed.as_millis() < budget, "took {elapsed:?}");
}
