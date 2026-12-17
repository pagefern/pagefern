//! Pagefern: desktop PDF viewer and editor (the `pdfeditor` binary).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//!
//! Usage: `pdfeditor [file.pdf]`. On macOS, Finder can also open PDFs in it
//! (double-click, Open With, or a drop on the Dock icon); see
//! `open_requests`.

mod app;
mod designer;
mod area;
mod fontpick;
mod history;
mod open_requests;
mod place;
mod theme;
mod print;
mod sketch;
mod terms;
mod usage;
mod viewer;

/// The product name shown in the title bar.
pub(crate) const PRODUCT_NAME: &str = "Pagefern";
/// The id the desktop knows the app by. It matches the Linux desktop file
/// (`packaging/linux/app.desktop.in`, installed as `APP_ID.desktop`), the
/// macOS bundle identifier and `APP_ID` in `packaging/product.env`.
const APP_ID: &str = "io.github.pagefern.pagefern";

/// Settings stay where earlier versions kept them (the folder named after
/// the binary), so setting the app id doesn't reset them.
fn persistence_path() -> Option<std::path::PathBuf> {
    let dir = eframe::storage_dir("pdfeditor")?;
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir.join("app.ron"))
}

fn options(renderer: eframe::Renderer) -> eframe::NativeOptions {
    eframe::NativeOptions {
        renderer,
        persistence_path: persistence_path(),
        viewport: egui::ViewportBuilder::default()
            .with_title(PRODUCT_NAME)
            .with_app_id(APP_ID)
            .with_inner_size([1200.0, 860.0])
            .with_min_inner_size([480.0, 360.0])
            .with_drag_and_drop(true),
        ..Default::default()
    }
}

fn run(renderer: eframe::Renderer) -> eframe::Result {
    eframe::run_native(
        PRODUCT_NAME,
        options(renderer),
        Box::new(|cc| Ok(Box::new(app::PdfEditorApp::new(cc)))),
    )
}

/// Starts on the GPU renderer (wgpu: Vulkan, Metal or Direct3D 12). Machines
/// without a usable GPU driver, such as some VMs and remote desktops, fall
/// back to OpenGL. `PDFEDITOR_RENDERER=glow` forces OpenGL from the start.
fn main() -> eframe::Result {
    // The same executable doubles as the separate render process.
    pe_render::run_host_if_requested();
    env_logger::init();
    open_requests::push(open_requests::paths_from_args(std::env::args_os().skip(1)));
    open_requests::listen();
    let force_glow = std::env::var("PDFEDITOR_RENDERER").is_ok_and(|v| v.eq_ignore_ascii_case("glow"));
    if force_glow {
        return run(eframe::Renderer::Glow);
    }
    match run(eframe::Renderer::Wgpu) {
        Err(eframe::Error::Wgpu(e)) => {
            log::warn!("GPU renderer unavailable ({e}); falling back to OpenGL");
            run(eframe::Renderer::Glow)
        }
        other => other,
    }
}
