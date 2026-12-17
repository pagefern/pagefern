//! Templates made from existing PDFs: the sample 13-from-pdf is what
//! importing tests/data/form.pdf gives, and its fields land where the
//! form's fields were.

use pagefern_render::bundle::Bundle;
use pagefern_render::engine::{Engine, Env};
use pagefern_render::import::{self, from_pdf};
use pagefern_render::loader::{Cache, Policy};
use pe_layout::Item;
use serde_json::Value as J;
use std::path::Path;

fn data(name: &str) -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)).unwrap()
}

fn sample() -> Bundle {
    Bundle::load(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/samples/13-from-pdf")).unwrap()
}

#[test]
fn importing_the_form_gives_the_sample() {
    let im = from_pdf(&data("form.pdf"), "form.pdf").unwrap();
    assert_eq!((im.pages, im.fields), (2, 15));
    let want = sample();
    let mut tpl = want.template.clone();
    tpl.as_object_mut().unwrap().remove("$schema");
    // Run `pagefern-render import crates/pagefern-render/tests/data/form.pdf
    // -o templates/samples/13-from-pdf` again (and put "$schema" back) if
    // this changes on purpose.
    assert_eq!(im.bundle.template, tpl, "the sample 13-from-pdf is out of date");
    assert_eq!(im.bundle.files.keys().collect::<Vec<_>>(), want.files.keys().collect::<Vec<_>>());
    for (k, v) in &im.bundle.files {
        let got: &[u8] = v;
        let want: &[u8] = &want.files[k];
        if k.ends_with(".json") {
            assert_eq!(serde_json::from_slice::<J>(got).unwrap(), serde_json::from_slice::<J>(want).unwrap(), "{k}");
        } else {
            assert!(got == want, "{k} differs from the sample");
        }
    }
    // The background keeps no form, so the values the form held are gone.
    let bg = lopdf::Document::load_mem(&im.bundle.files["assets/form.pdf"]).unwrap();
    assert!(bg.catalog().unwrap().get(b"AcroForm").is_err());
    assert_eq!(bg.get_pages().len(), 2);
}

/// The text of each text item and where it starts, page by page.
fn texts(doc: &pe_layout::Doc) -> Vec<Vec<(String, f32, f32)>> {
    doc.pages
        .iter()
        .map(|p| {
            p.items
                .iter()
                .filter_map(|i| match i {
                    Item::Text { glyphs, .. } => Some((glyphs.iter().filter_map(|g| g.text.as_deref()).collect::<String>(), glyphs[0].x, glyphs[0].y)),
                    _ => None,
                })
                .collect()
        })
        .collect()
}

#[test]
fn values_land_in_their_fields() {
    let e = Engine::new(sample(), None, &Env::default()).unwrap();
    let mut input = e.sample("sample").unwrap().1.unwrap();
    input["supplier"]["kind"] = "trader".into();
    input["cert"]["haccp"] = false.into();
    let doc = e.layout(&input, &Env::default(), &Policy::new(Vec::new(), Vec::new()).unwrap(), &Cache::default()).unwrap();
    assert_eq!(doc.pages.len(), 2);
    let t = texts(&doc);
    let find = |p: usize, s: &str| t[p].iter().find(|(x, ..)| x == s).map(|(_, x, y)| (*x, *y)).unwrap_or_else(|| panic!("{s:?} is not on page {}: {:?}", p + 1, t[p]));
    // The name field's box runs from x 48 to 547, 132 to 152 from the top.
    let (x, y) = find(0, "Vembanad Seafood Processors Pvt Ltd");
    assert!((48.0..60.0).contains(&x) && (132.0..152.0).contains(&y), "{x} {y}");
    // Comb boxes: the GSTIN's 15 letters fill its 240pt box.
    let (x, _) = find(0, "32AAACV1234F1Z5");
    assert!((48.0..60.0).contains(&x), "{x}");
    // Page 2's fields are on page 2.
    let (x, y) = find(1, "FDRL0001234");
    assert!(x > 370.0 && (176.0..196.0).contains(&y), "{x} {y}");
    // Marks follow the data: FSSAI ticked, HACCP not; the trader button on.
    let marks: Vec<f32> = t[0].iter().filter(|(s, ..)| s == "X").map(|(_, x, _)| *x).collect();
    assert_eq!(marks.len(), 1);
    assert!((48.0..60.0).contains(&marks[0]), "{marks:?}");
    let dots: Vec<f32> = t[0].iter().filter(|(s, ..)| s == "●").map(|(_, x, _)| *x).collect();
    assert!(dots.len() == 1 && (388.0..400.0).contains(&dots[0]), "{dots:?}");
    // The signature field keeps its name, for signing.
    assert_eq!(pagefern_render::sign::fields(&doc), vec![("signed.by".to_owned(), None, None)]);
}

#[test]
fn a_pdf_without_fields_is_its_pages() {
    let lh = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../templates/samples/09-header-footer/assets/letterhead.pdf")).unwrap();
    let im = from_pdf(&lh, "letterhead.pdf").unwrap();
    assert_eq!((im.pages, im.fields), (1, 0));
    assert!(im.notes.iter().any(|n| n.contains("no form fields")));
    let e = Engine::new(im.bundle, None, &Env::default()).unwrap();
    let r = e.render(&serde_json::json!({}), &Env::default(), &Policy::new(Vec::new(), Vec::new()).unwrap(), &Cache::default()).unwrap();
    assert_eq!(r.pages, 1);
}

#[test]
fn refuses_what_is_not_a_pdf() {
    assert!(from_pdf(b"hello", "x.pdf").is_err());
    assert_eq!(import::pretty(&serde_json::json!({"a": 1})), b"{\n  \"a\": 1\n}\n");
}

#[test]
fn damaged_files_never_crash_the_import() {
    let form = data("form.pdf");
    let mut seed: u64 = 7;
    let mut next = move || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as usize
    };
    for _ in 0..300 {
        let mut d = form.clone();
        for _ in 0..(1 + next() % 8) {
            let i = next() % d.len();
            match next() % 3 {
                0 => d[i] = next() as u8,
                1 => d.truncate(i.max(1)),
                _ => d.insert(i, b"0123456789 []<>/R"[next() % 17]),
            }
        }
        if let Ok(im) = from_pdf(&d, "x.pdf") {
            let _ = Engine::new(im.bundle, None, &Env::default());
        }
    }
}
