//! Packs the sample templates (templates/samples/) into the app, so the
//! template designer can start from one with no files beside the app.

use std::fmt::Write;
use std::path::{Path, PathBuf};

fn files(dir: &Path, base: &Path, out: &mut Vec<(String, PathBuf)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if name.starts_with('.') {
            continue;
        }
        if p.is_dir() {
            files(&p, base, out);
        } else if let Ok(rel) = p.strip_prefix(base) {
            let rel = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
            out.push((rel, p.clone()));
        }
    }
}

fn main() {
    let root = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("../../templates/samples");
    println!("cargo:rerun-if-changed={}", root.display());
    let mut code = String::from("/// A sample's files: (path in the template, bytes).\npub type SampleFiles = &'static [(&'static str, &'static [u8])];\n/// The sample templates: folder name and its files.\npub static SAMPLES: &[(&str, SampleFiles)] = &[\n");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&root).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default();
    dirs.sort();
    for d in dirs {
        let name = d.file_name().unwrap().to_string_lossy().into_owned();
        println!("cargo:rerun-if-changed={}", d.display());
        let mut list = Vec::new();
        files(&d, &d, &mut list);
        if !list.iter().any(|(r, _)| r == "template.json") {
            continue;
        }
        writeln!(code, "    ({name:?}, &[").unwrap();
        for (rel, abs) in list {
            println!("cargo:rerun-if-changed={}", abs.display());
            writeln!(code, "        ({rel:?}, include_bytes!({:?})),", abs.display().to_string()).unwrap();
        }
        code.push_str("    ]),\n");
    }
    code.push_str("];\n");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("samples.rs");
    std::fs::write(out, code).unwrap();
}
