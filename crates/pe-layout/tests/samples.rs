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

/// Lays out a sample with one of its themes.
fn render_themed(dir: &Path, input: &str, theme: &str) -> pe_layout::Doc {
    let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("template.json")).unwrap()).unwrap();
    let j = pe_template::theme::with(&j, Some(theme));
    let (t, d) = model::parse(&j);
    let t = t.unwrap_or_else(|| panic!("{theme}: {d:#?}"));
    let i: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join(input)).unwrap()).unwrap();
    let data = bind(&t, &i, &RenderEnv { date: "2026-12-16".into(), ..RenderEnv::default() }).unwrap();
    compute_vars(&t, &data).unwrap();
    let mut book = FontBook::new();
    book.set_fallbacks(t.fallback_fonts.clone());
    layout(&t, &data, &book, &Dir(dir.to_owned())).unwrap_or_else(|e| panic!("{}/{input} {theme}: {e:#?}", dir.display()))
}

fn fills(items: &[Item], out: &mut Vec<[u8; 4]>) {
    for i in items {
        match i {
            Item::Rect { fill: Some(f), .. } => out.push(*f),
            Item::Group { items, .. } => fills(items, out),
            _ => {}
        }
    }
}

#[test]
fn every_invoice_lays_out_in_every_theme() {
    let mut seen = 0;
    for (name, dir, input) in samples() {
        let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("template.json")).unwrap()).unwrap();
        let themes = pe_template::theme::list(&j);
        if themes.is_empty() {
            continue;
        }
        assert_eq!(themes.iter().map(|t| t.key.as_str()).collect::<Vec<_>>(), ["classic", "ink", "navy", "forest", "sunset"], "{name}");
        let plain = render(&dir, &input);
        for th in &themes {
            let doc = render_themed(&dir, &input, &th.key);
            assert!(doc.warnings.is_empty(), "{name}/{input} {}: {:?}", th.key, doc.warnings);
            // The data is the same, so the page count is too (the margin
            // may differ, so allow one page either way).
            assert!(doc.pages.len().abs_diff(plain.pages.len()) <= 1, "{name}/{input} {}", th.key);
            seen += 1;
        }
        // The navy theme fills its banner and table header with navy.
        let navy = render_themed(&dir, &input, "navy");
        let mut f = Vec::new();
        fills(&navy.pages[0].items, &mut f);
        assert!(f.contains(&[0x1e, 0x3a, 0x5f, 0xff]), "{name}/{input}: no navy fill in {f:?}");
        let mut f = Vec::new();
        fills(&plain.pages[0].items, &mut f);
        assert!(!f.contains(&[0x1e, 0x3a, 0x5f, 0xff]), "{name}/{input}: navy without the theme");
    }
    assert_eq!(seen, 7 * 2 * 5, "seven invoice templates, two inputs, five themes");
}

/// A theme must never stack a second copy of a block: no three lines of
/// text in a row show twice on an invoice's first page, in any
/// theme. (One line may repeat: a column heading in two tables, or the
/// seller's name in the header and by the signature.) This caught the GST
/// invoice drawing its seller header twice.
#[test]
fn no_invoice_shows_a_block_twice() {
    let mut seen = 0;
    for (name, dir, input) in samples() {
        let j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("template.json")).unwrap()).unwrap();
        for th in pe_template::theme::list(&j) {
            let doc = render_themed(&dir, &input, &th.key);
            assert_eq!(repeated_runs(&doc.pages[0].items), Vec::<String>::new(), "{name}/{input} {}: shown twice", th.key);
            seen += 1;
        }
    }
    assert_eq!(seen, 7 * 2 * 5);
}

fn glyph_runs(items: &[Item], out: &mut Vec<(f32, f32, String)>) {
    for i in items {
        match i {
            Item::Text { glyphs, .. } => {
                if let Some(g) = glyphs.first() {
                    out.push((g.y, g.x, glyphs.iter().filter_map(|g| g.text.as_deref()).collect()));
                }
            }
            Item::Group { items, .. } => glyph_runs(items, out),
            _ => {}
        }
    }
}

/// The page's text as lines (runs on one baseline, left to right), then
/// every three lines in a row that show up more than once. A repeated
/// table row differs somewhere on its line, a copied block does not.
fn repeated_runs(items: &[Item]) -> Vec<String> {
    let mut runs = Vec::new();
    glyph_runs(items, &mut runs);
    runs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut lines: Vec<(f32, String)> = Vec::new();
    for (y, _, s) in runs {
        match lines.last_mut() {
            Some((ly, l)) if (y - *ly).abs() < 0.5 => {
                l.push(' ');
                l.push_str(&s);
            }
            _ => lines.push((y, s)),
        }
    }
    let lines: Vec<String> = lines.into_iter().map(|(_, l)| l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty()).collect();
    let mut count = std::collections::BTreeMap::<String, usize>::new();
    for w in lines.windows(3) {
        *count.entry(w.join(" / ")).or_default() += 1;
    }
    count.into_iter().filter(|(_, n)| *n > 1).map(|(k, _)| k).collect()
}

/// The check itself: a template with its header block copied twice fails it.
#[test]
fn a_doubled_header_is_caught() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/samples/10-invoice");
    let mut j: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("template.json")).unwrap()).unwrap();
    let body = j["body"].as_array_mut().unwrap();
    let mut head = body[0].clone();
    head.as_object_mut().unwrap().remove("id");
    body.insert(1, head);
    let tmp = std::env::temp_dir().join(format!("pf-doubled-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).unwrap();
    for e in std::fs::read_dir(&dir).unwrap() {
        let e = e.unwrap();
        if e.file_type().unwrap().is_file() {
            std::fs::copy(e.path(), tmp.join(e.file_name())).unwrap();
        } else {
            copy_dir(&e.path(), &tmp.join(e.file_name()));
        }
    }
    std::fs::write(tmp.join("template.json"), serde_json::to_string(&j).unwrap()).unwrap();
    let doc = render_themed(&tmp, "input.json", "classic");
    assert!(!repeated_runs(&doc.pages[0].items).is_empty());
    let _ = std::fs::remove_dir_all(&tmp);
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &to.join(e.file_name()));
        } else {
            std::fs::copy(e.path(), to.join(e.file_name())).unwrap();
        }
    }
}
