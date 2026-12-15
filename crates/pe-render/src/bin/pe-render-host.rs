//! Stand-alone render host for the isolated renderer. Apps normally re-run
//! their own executable instead; this binary exists for tests and for
//! programs that cannot call `run_host_if_requested` themselves.

fn main() {
    pe_render::run_host_if_requested();
    eprintln!("pe-render-host is started by pe-render; run it with {}", pe_render::HOST_FLAG);
    std::process::exit(2);
}
