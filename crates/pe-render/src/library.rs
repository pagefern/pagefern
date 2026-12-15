use pdfium_render::prelude::Pdfium;
use std::path::{Path, PathBuf};

/// Environment variable naming the PDFium shared library, or the directory
/// that holds it.
pub const PDFIUM_ENV_VAR: &str = "PDFIUM_LIB_PATH";

/// Looks for the PDFium shared library (`pdfium.dll`, `libpdfium.dylib` or
/// `libpdfium.so`) in, in order:
/// 1. `$PDFIUM_LIB_PATH` (a file, or a directory containing the library);
/// 2. the directory of the running executable, and its `lib/` subdirectory;
/// 3. `./pdfium/lib` and `./pdfium/bin` relative to the working directory and
///    to every ancestor of the executable (covers `cargo run` from the repo,
///    after `scripts/fetch-pdfium` has unpacked the binaries there).
///
/// Returns `None` if nothing was found; the caller then falls back to the
/// system library search path.
pub fn find_pdfium_library() -> Option<PathBuf> {
    let name = Pdfium::pdfium_platform_library_name();
    let check_dir = |dir: &Path| -> Option<PathBuf> {
        let candidate = dir.join(&name);
        candidate.is_file().then_some(candidate)
    };

    if let Some(v) = std::env::var_os(PDFIUM_ENV_VAR) {
        let p = PathBuf::from(v);
        if p.is_file() {
            return Some(p);
        }
        if let Some(found) = check_dir(&p) {
            return Some(found);
        }
    }

    let mut roots: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent() {
            if let Some(f) = check_dir(dir) {
                return Some(f);
            }
            if let Some(f) = check_dir(&dir.join("lib")) {
                return Some(f);
            }
            roots.extend(dir.ancestors().map(Path::to_path_buf));
        }
    if let Ok(cwd) = std::env::current_dir() {
        roots.insert(0, cwd);
    }
    for root in roots {
        for sub in ["pdfium/lib", "pdfium/bin"] {
            if let Some(f) = check_dir(&root.join(sub)) {
                return Some(f);
            }
        }
    }
    None
}
