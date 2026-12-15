//! Damaged and hostile input never takes the app down. Each file is opened,
//! and where it opens, every page is rendered and its text read, through the
//! separate render process. Whatever happens inside it, the service answers
//! afterwards.

use pe_render::testpdf::{build, letter_pages};
use pe_render::{HostExe, RenderService};
use std::path::PathBuf;

/// A small xorshift generator, so the "random" files are the same on every run.
fn noise(seed: u64, n: usize) -> Vec<u8> {
    let mut x = seed.max(1);
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x as u8
        })
        .collect()
}

fn samples() -> Vec<(String, Vec<u8>)> {
    let good = build(&letter_pages(4), true);
    let mut out = vec![
        ("empty".to_string(), Vec::new()),
        ("header only".into(), b"%PDF-1.7\n".to_vec()),
        ("noise".into(), noise(7, 4096)),
        ("noise after header".into(), [b"%PDF-1.4\n".as_slice(), &noise(11, 8192)].concat()),
    ];
    for cut in [good.len() / 4, good.len() / 2, good.len() - 40] {
        out.push((format!("cut at {cut}"), good[..cut].to_vec()));
    }
    // Flip bytes through the body, the xref table and the trailer.
    for (i, seed) in (1u64..=16).enumerate() {
        let mut bad = good.clone();
        let flips = noise(seed * 7919, 3);
        for (j, b) in flips.iter().enumerate() {
            // Keep the header so the engine tries to read the damaged body.
            let at = 16 + (j * 997 + i * 389 + seed as usize * 61) % (bad.len() - 16);
            bad[at] ^= b | 1;
        }
        out.push((format!("flipped {seed}"), bad));
    }
    // Absurd page sizes and a page tree that points at itself.
    out.push((
        "self-referencing pages".into(),
        b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[2 0 R]/Count 1>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF".to_vec(),
    ));
    out.push((
        "huge mediabox".into(),
        b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 99999999 99999999]>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF".to_vec(),
    ));
    out
}

#[test]
fn damaged_files_never_stop_the_service() {
    let host = HostExe::Path(PathBuf::from(env!("CARGO_BIN_EXE_pe-render-host")));
    let svc = RenderService::start_isolated(None, host).expect("PDFium must be available");
    let mut opened = 0;
    for (name, bytes) in samples() {
        match svc.open_bytes(bytes, None) {
            Ok(info) => {
                opened += 1;
                for page in 0..info.page_count.min(8) {
                    // Rendering a damaged or giant page may fail; it must not hang or kill us.
                    let size = info.page_sizes[page];
                    let scale = (2000.0 / size.width.max(size.height).max(1.0)).min(1.0);
                    let _ = svc.render_blocking(info.id, page, scale);
                    let _ = svc.page_text(info.id, page);
                    let _ = svc.page_links(info.id, page);
                }
                svc.close(info.id);
            }
            Err(e) => eprintln!("{name}: refused ({e})"),
        }
        svc.ping().unwrap_or_else(|e| panic!("service stopped answering after {name}: {e}"));
    }
    eprintln!("{opened} damaged files opened; engine restarts: {}", svc.restart_count());
}
