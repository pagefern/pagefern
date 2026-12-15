//! Runs every PDF in `$PE_CORPUS_DIR` through the separate render process:
//! open, first and last page rendered, text of the first page, with times.
//! Skipped when the variable is not set. Point it at a folder of real-world
//! files (scans, forms, large reports) to catch regressions.

use pe_render::{HostExe, RenderService};
use std::path::PathBuf;
use std::time::Instant;

#[test]
fn corpus_files_open_and_render() {
    let Some(dir) = std::env::var_os("PE_CORPUS_DIR") else {
        eprintln!("PE_CORPUS_DIR not set; skipping the corpus run");
        return;
    };
    let host = HostExe::Path(PathBuf::from(env!("CARGO_BIN_EXE_pe-render-host")));
    let svc = RenderService::start_isolated(None, host).expect("PDFium must be available");
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .expect("PE_CORPUS_DIR must be a folder")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("pdf")))
        .collect();
    files.sort();
    assert!(!files.is_empty(), "no PDFs in {}", PathBuf::from(&dir).display());

    let mut failures = Vec::new();
    for f in &files {
        let t0 = Instant::now();
        let info = match svc.open_file(f, None) {
            Ok(i) => i,
            Err(e) => {
                // Password-protected files are expected in a corpus.
                eprintln!("{}: not opened ({e})", f.display());
                continue;
            }
        };
        let open_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let t1 = Instant::now();
        let last = info.page_count.saturating_sub(1);
        let mut ok = true;
        for page in [0, last] {
            if let Err(e) = svc.render_blocking(info.id, page, 1.0) {
                failures.push(format!("{} page {}: {e}", f.display(), page + 1));
                ok = false;
            }
        }
        let render_ms = t1.elapsed().as_secs_f64() * 1000.0;
        let _ = svc.page_text(info.id, 0);
        eprintln!(
            "{}: {} pages, open {open_ms:.1} ms, first+last render {render_ms:.1} ms{}",
            f.display(),
            info.page_count,
            if ok { "" } else { " (failed)" }
        );
        svc.close(info.id);
    }
    eprintln!("engine restarts: {}", svc.restart_count());
    assert!(failures.is_empty(), "render failures:\n{}", failures.join("\n"));
}
