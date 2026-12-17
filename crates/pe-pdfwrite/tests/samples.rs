//! Every sample becomes a PDF, the same bytes every time.

use pe_layout::{Assets, ImageData, decode_image, layout};
use pe_template::{RenderEnv, bind, compute_vars, model};
use pe_text::FontBook;
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Dir(PathBuf);

impl Dir {
    fn read(&self, src: &str) -> Result<Vec<u8>, String> {
        if src.contains("..") || src.contains("://") {
            return Err("is not in the bundle".into());
        }
        std::fs::read(self.0.join(src)).map_err(|_| "was not found".into())
    }
}

impl Assets for Dir {
    fn image(&self, src: &str) -> Result<Arc<ImageData>, String> {
        decode_image(&self.read(src)?).map(Arc::new)
    }
    fn pdf(&self, src: &str) -> Result<Arc<Vec<u8>>, String> {
        self.read(src).map(Arc::new)
    }
}

fn samples() -> Vec<(String, PathBuf, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/samples");
    let mut out = Vec::new();
    let mut dirs: Vec<_> = std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().path()).collect();
    dirs.sort();
    for d in dirs {
        let mut inputs: Vec<_> = std::fs::read_dir(&d).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).filter(|n| n.starts_with("input") && n.ends_with(".json")).collect();
        inputs.sort();
        for i in inputs {
            out.push((d.file_name().unwrap().to_string_lossy().into_owned(), d.clone(), i));
        }
    }
    out
}

fn layout_sample(dir: &Path, input: &str) -> (pe_layout::Doc, FontBook) {
    let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("template.json")).unwrap()).unwrap();
    let (t, d) = model::parse(&j);
    let t = t.unwrap_or_else(|| panic!("{d:#?}"));
    let i: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join(input)).unwrap()).unwrap();
    let data = bind(&t, &i, &RenderEnv { date: "2026-12-16".into(), ..RenderEnv::default() }).unwrap_or_else(|e| panic!("{e:#?}"));
    compute_vars(&t, &data).unwrap_or_else(|e| panic!("{e:#?}"));
    let mut book = FontBook::new();
    book.set_fallbacks(t.fallback_fonts.clone());
    let doc = layout(&t, &data, &book, &Dir(dir.to_owned())).unwrap_or_else(|e| panic!("{}/{input}: {e:#?}", dir.display()));
    (doc, book)
}

#[test]
fn every_sample_writes_the_same_pdf_twice() {
    let out = std::env::var_os("PAGEFERN_SAMPLE_OUT").map(PathBuf::from);
    let opts = pe_pdfwrite::Options { date: Some("2026-12-16".into()), producer: "Pagefern test".into() };
    for (name, dir, input) in samples() {
        let (doc, book) = layout_sample(&dir, &input);
        let a = pe_pdfwrite::write(&doc, &book, &opts).unwrap();
        let (doc2, book2) = layout_sample(&dir, &input);
        let b = pe_pdfwrite::write(&doc2, &book2, &opts).unwrap();
        assert!(a == b, "{name}/{input} differs between runs");
        assert!(a.starts_with(b"%PDF-1.7"));
        if let Some(o) = &out {
            std::fs::create_dir_all(o).unwrap();
            std::fs::write(o.join(format!("{name}--{}.pdf", input.trim_end_matches(".json"))), &a).unwrap();
        }
    }
}
