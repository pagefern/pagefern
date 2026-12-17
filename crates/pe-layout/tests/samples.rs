//! Every sample lays out without errors.

use pe_layout::{Assets, ImageData, Item, decode_image, layout};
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

pub fn render(dir: &Path, input: &str) -> pe_layout::Doc {
    let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("template.json")).unwrap()).unwrap();
    let (t, d) = model::parse(&j);
    let t = t.unwrap_or_else(|| panic!("{d:#?}"));
    let i: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join(input)).unwrap()).unwrap();
    let data = bind(&t, &i, &RenderEnv { date: "2026-12-16".into(), ..RenderEnv::default() }).unwrap_or_else(|e| panic!("{e:#?}"));
    compute_vars(&t, &data).unwrap_or_else(|e| panic!("{e:#?}"));
    let mut book = FontBook::new();
    book.set_fallbacks(t.fallback_fonts.clone());
    layout(&t, &data, &book, &Dir(dir.to_owned())).unwrap_or_else(|e| panic!("{}/{input}: {e:#?}", dir.display()))
}

#[test]
fn every_sample_lays_out() {
    for (name, dir, input) in samples() {
        let doc = render(&dir, &input);
        let items: usize = doc.pages.iter().map(|p| p.items.len()).sum();
        let texts: usize = doc.pages.iter().flat_map(|p| &p.items).filter(|i| matches!(i, Item::Text { .. })).count();
        println!("{name}/{input}: {} pages, {items} items, {texts} text runs, {} warnings", doc.pages.len(), doc.warnings.len());
        for w in &doc.warnings {
            println!("    {w}");
        }
        assert!(texts > 0, "{name}/{input} has no text");
    }
}

#[test]
fn a_grid_sets_blocks_in_equal_cells() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/samples/14-layout");
    let doc = render(&dir, "input.json");
    // The six number cards: rounded boxes narrower than the page.
    let cards: Vec<(f32, f32, f32)> = doc.pages[0]
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Rect { x, y, w, radius, stroke: Some(_), .. } if *radius == 4.0 && *w < 300.0 => Some((*x, *y, *w)),
            _ => None,
        })
        .collect();
    assert_eq!(cards.len(), 6, "{cards:?}");
    let cell = (595.276 - 64.0 - 2.0 * 8.0) / 3.0;
    for (i, (x, y, w)) in cards.iter().enumerate() {
        assert!((w - cell).abs() < 0.5, "card {i} is {w} wide");
        assert!((x - (32.0 + (i % 3) as f32 * (cell + 8.0))).abs() < 0.5, "card {i} at x {x}");
        assert!((y - cards[(i / 3) * 3].1).abs() < 0.01, "card {i} is not on its line");
    }
    assert!(cards[3].1 > cards[0].1 + 30.0, "the second line is below the first");
}

#[test]
fn full_width_and_percent_columns() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/samples/14-layout");
    let doc = render(&dir, "input.json");
    let fills: Vec<(f32, f32)> = doc.pages[0]
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Rect { x, w, fill: Some(_), .. } => Some((*x, *w)),
            _ => None,
        })
        .collect();
    // The title band spans the page; the week box is 30% of the row less its share of the gap.
    assert!(fills.iter().any(|(x, w)| (*x - 32.0).abs() < 0.5 && (*w - 531.276).abs() < 0.5), "{fills:?}");
    assert!(fills.iter().any(|(x, w)| (*x - 32.0).abs() < 0.5 && (*w - (531.276 - 12.0) * 0.3).abs() < 1.0), "{fills:?}");
}

#[test]
fn grid_cells_on_one_line_share_the_tallest_height() {
    let dir = std::env::temp_dir().join(format!("pf-grid-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let card = |text: &str| {
        serde_json::json!({
            "type": "group",
            "padding": 6,
            "margin": [0, 0, 4, 0],
            "background": "#eef6f6",
            "border": { "width": 0.5, "color": "#999999" },
            "blocks": [{ "type": "text", "text": text }]
        })
    };
    let t = serde_json::json!({
        "format": "pagefern-template/1",
        "page": { "size": "A4", "margin": 32 },
        "body": [{
            "type": "grid",
            "columns": 3,
            "blocks": [
                card("Short"),
                card("A much longer note that wraps over several lines because the cell is only a third of the page wide, so it is the tallest of the three."),
                card("Two lines\nof text"),
                card("Alone on the second line")
            ]
        }]
    });
    std::fs::write(dir.join("template.json"), t.to_string()).unwrap();
    std::fs::write(dir.join("input.json"), "{}").unwrap();
    let doc = render(&dir, "input.json");
    std::fs::remove_dir_all(&dir).ok();
    let boxes: Vec<(f32, f32, f32)> = doc.pages[0]
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Rect { x, y, h, fill: Some(_), .. } => Some((*x, *y, *h)),
            _ => None,
        })
        .collect();
    assert_eq!(boxes.len(), 4, "{boxes:?}");
    let first: Vec<_> = boxes.iter().filter(|b| (b.1 - boxes[0].1).abs() < 0.01).collect();
    assert_eq!(first.len(), 3, "{boxes:?}");
    for b in &first {
        assert!((b.2 - first[1].2).abs() < 0.01, "cells on one line differ in height: {boxes:?}");
    }
    assert!(first[0].2 > 40.0, "the short card was stretched: {boxes:?}");
    // The lone card on the next line keeps its own height.
    let last = boxes.iter().find(|b| (b.1 - boxes[0].1).abs() > 0.01).unwrap();
    assert!(last.2 < first[0].2, "{boxes:?}");
}
