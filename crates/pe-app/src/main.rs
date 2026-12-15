//! pdfeditor: desktop PDF viewer (preview MVP of the editor).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//!
//! Usage: `pdfeditor [file.pdf]`

mod app;
mod area;
mod history;
mod print;
mod viewer;

fn options(renderer: eframe::Renderer) -> eframe::NativeOptions {
    eframe::NativeOptions {
        renderer,
        viewport: egui::ViewportBuilder::default()
            .with_title("pdfeditor")
            .with_inner_size([1200.0, 860.0])
            .with_min_inner_size([480.0, 360.0])
            .with_drag_and_drop(true),
        ..Default::default()
    }
}

fn run(renderer: eframe::Renderer, initial: Option<std::path::PathBuf>) -> eframe::Result {
    eframe::run_native(
        "pdfeditor",
        options(renderer),
        Box::new(move |cc| Ok(Box::new(app::PdfEditorApp::new(cc, initial)))),
    )
}

/// Starts on the GPU renderer (wgpu: Vulkan, Metal or Direct3D 12). Machines
/// without a usable GPU driver, such as some VMs and remote desktops, fall
/// back to OpenGL. `PDFEDITOR_RENDERER=glow` forces OpenGL from the start.
fn main() -> eframe::Result {
    // The same executable doubles as the separate render process.
    pe_render::run_host_if_requested();
    env_logger::init();
    let initial = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let force_glow = std::env::var("PDFEDITOR_RENDERER").is_ok_and(|v| v.eq_ignore_ascii_case("glow"));
    if force_glow {
        return run(eframe::Renderer::Glow, initial);
    }
    match run(eframe::Renderer::Wgpu, initial.clone()) {
        Err(eframe::Error::Wgpu(e)) => {
            log::warn!("GPU renderer unavailable ({e}); falling back to OpenGL");
            run(eframe::Renderer::Glow, initial)
        }
        other => other,
    }
}
