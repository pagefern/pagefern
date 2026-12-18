//! The parts of pagefern-render that the Pagefern app shares: template
//! bundles, where pictures may come from, fonts, the render pipeline and
//! the input schema. The command line and the HTTP server are in the
//! binary.

pub mod bundle;
pub mod engine;
pub mod fonts;
pub mod import;
pub mod loader;
#[cfg(feature = "net")]
pub mod net;
#[cfg(not(feature = "net"))]
#[path = "net_off.rs"]
pub mod net;
pub mod schema;
pub mod sign;

use pe_template::Diag;
use serde_json::{Value as J, json};

pub fn diag_line(d: &Diag) -> String {
    if d.path.is_empty() { format!("{} {}", d.code, d.message) } else { format!("{} {}: {}", d.code, d.path, d.message) }
}

pub fn diags_json<'a>(d: impl Iterator<Item = &'a Diag>) -> Vec<J> {
    d.map(|d| json!({ "code": d.code, "path": d.path, "message": d.message })).collect()
}
