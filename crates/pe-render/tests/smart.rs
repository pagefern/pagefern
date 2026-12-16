//! Smart text: reading a sample's font and clarity, and drawing new text
//! that looks like it.

use pe_render::smart::{self, FontFace, FontSource, TextLook};
use pe_render::testpdf::{build, letter_pages};
use pe_render::{EditOp, PageRect, RenderService, StdFont};

fn service() -> RenderService {
    RenderService::start(None).expect("PDFium must be available for these tests")
}

/// Installed fonts with these names, in this order (those found).
fn fonts(names: &[&str]) -> Vec<FontFace> {
    names.iter().filter_map(|n| smart::system_fonts().iter().find(|f| f.name == *n).cloned()).collect()
}

const CANDIDATES: [&str; 10] = [
    "Liberation Serif",
    "Liberation Sans",
    "Liberation Mono",
    "DejaVu Sans",
    "DejaVu Serif",
    "Caladea",
    "Carlito",
    "FreeSerif",
    "FreeSans",
    "Bitstream Charter",
];

#[test]
fn drawing_follows_the_look() {
    let Some(font) = smart::system_fonts().first().map(FontFace::source) else { return };
    let plain = TextLook::plain(font, 20.0);
    let (img, w, h) = smart::render_look(&plain, "Hello\nworld").unwrap();
    assert!(w > 40.0 && h > 40.0, "{w} x {h}");
    let ink = |img: &pe_render::RgbaImage| img.pixels.as_chunks::<4>().0.iter().map(|p| p[3] as f32).sum::<f32>();
    let fat = TextLook { spread: 0.6, ..plain.clone() };
    let (img_fat, ..) = smart::render_look(&fat, "Hello\nworld").unwrap();
    assert!(ink(&img_fat) > ink(&img) * 1.15);
    let coarse = TextLook { dpi: 100.0, ..plain.clone() };
    let (img_coarse, ..) = smart::render_look(&coarse, "Hello\nworld").unwrap();
    assert!(img_coarse.width * 4 < img.width);
    let paper = TextLook { paper: Some([230, 225, 210]), noise: 0.5, ..coarse };
    let (a, ..) = smart::render_look(&paper, "Hello").unwrap();
    let (b, ..) = smart::render_look(&paper, "Hello").unwrap();
    assert_eq!(a.pixels, b.pixels, "the same text draws the same");
    assert!(a.pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
}

#[test]
fn a_scanned_line_is_matched_to_its_font_size_and_clarity() {
    let cands = fonts(&CANDIDATES);
    if cands.len() < 4 || cands[0].name != "Liberation Serif" {
        eprintln!("skipped: needs Liberation Serif and three other fonts");
        return;
    }
    let words = "The quick brown fox jumps over";
    let truth = TextLook {
        font: cands[0].source(),
        size: 14.0,
        color: [40, 40, 60],
        paper: Some([236, 232, 220]),
        dpi: 150.0,
        blur: 0.35,
        spread: 0.1,
        noise: 0.15,
        line_gap: 0.0,
    };
    let (png, w, h) = smart::render_png(&truth, words).unwrap();
    let svc = service();
    let doc = svc.open_bytes(build(&letter_pages(1), false), None).unwrap().id;
    let rect = PageRect { x: 120.0, y: 300.0, w, h };
    svc.edit(doc, EditOp::AddImage { page: 0, rect, data: png }).unwrap();

    let sample = svc.smart_sample(doc, 0, rect).unwrap();
    let dpi = sample.info.native_dpi.expect("the picture's resolution");
    assert!((dpi - 150.0).abs() < 8.0, "{dpi}");
    let found = smart::analyse(&sample, Some(words), Some(&cands)).unwrap();
    assert!(!found.vector);
    let best = &found.matches[0];
    assert_eq!(best.label, "Liberation Serif", "{:?}", found.matches.iter().map(|m| (&m.label, m.score)).collect::<Vec<_>>());
    let look = &found.look;
    assert!((look.size - 14.0).abs() < 1.0, "size {}", look.size);
    assert!((look.dpi - 150.0).abs() < 8.0);
    assert!(look.blur < 0.9, "blur {}", look.blur);
    assert!(look.color.iter().zip([40, 40, 60]).all(|(a, b)| (*a as i32 - b).abs() < 45), "{:?}", look.color);
    let paper = look.paper.expect("the paper colour");
    assert!(paper.iter().zip([236, 232, 220]).all(|(a, b)| (*a as i32 - b).abs() < 12), "{paper:?}");

    // Among every font on this computer, too.
    let t = std::time::Instant::now();
    let all = smart::analyse(&sample, Some(words), None).unwrap();
    eprintln!("all fonts: {:?} in {:?}", all.matches.iter().take(4).map(|m| (&m.label, m.score)).collect::<Vec<_>>(), t.elapsed());
    assert_eq!(all.matches[0].label, "Liberation Serif");
    // Liberation Serif is a common font, so the common fonts settle it.
    assert!(smart::common_fonts().iter().any(|f| f.name == "Liberation Serif"));
    assert!(all.sure(), "{}", all.matches[0].score);

    // Without the words, the size still comes out of the x-height.
    let blind = smart::analyse(&sample, None, Some(&cands)).unwrap();
    assert!(blind.sample_text.is_empty());
    assert!(blind.matches.iter().any(|m| m.label == "Liberation Serif"));
    let serif = blind.matches.iter().find(|m| m.label == "Liberation Serif").unwrap();
    assert!((serif.size - 14.0).abs() < 2.0, "{}", serif.size);
}

#[test]
fn type_in_the_pdf_is_matched_by_name_and_shape() {
    let svc = service();
    let doc = svc.open_bytes(build(&letter_pages(1), false), None).unwrap().id;
    let words = "Smart text matches this";
    svc.edit(doc, EditOp::AddText { page: 0, x: 72.0, y: 400.0, text: words.into(), font: StdFont::Serif, size: 18.0, color: [10, 20, 160], face: None })
        .unwrap();
    let rect = PageRect { x: 68.0, y: 396.0, w: 230.0, h: 28.0 };
    let sample = svc.smart_sample(doc, 0, rect).unwrap();
    assert!(sample.info.native_dpi.is_none());
    assert!(sample.info.text.contains("Smart text"), "{:?}", sample.info.text);
    assert_eq!(sample.info.runs.len(), 1);
    let found = smart::analyse(&sample, None, None).unwrap();
    assert!(found.vector);
    assert_eq!(found.look.color, [10, 20, 160]);
    assert_eq!(found.look.dpi, 0.0);
    assert!((found.look.size - 18.0).abs() < 1.0, "{}", found.look.size);
    let fam = smart::parse_pdf_font_name(&found.matches[0].label).family;
    let times_like = ["times", "timesnewroman", "liberationserif", "tinos", "nimbusroman", "freeserif", "texgyretermes"];
    if smart::system_fonts().iter().any(|f| f.family.contains("Liberation Serif") || f.family.contains("Times")) {
        assert!(times_like.iter().any(|t| fam.starts_with(t)), "{:?}", found.matches[0].label);
    }
}

#[test]
fn smart_text_is_added_undone_and_redone() {
    let Some(font) = smart::system_fonts().iter().find(|f| !f.mono).map(FontFace::source) else { return };
    let svc = service();
    let doc = svc.open_bytes(build(&letter_pages(1), false), None).unwrap().id;
    let look = TextLook { color: [0, 0, 0], dpi: 200.0, blur: 0.2, ..TextLook::plain(font, 24.0) };
    let (_, w, h) = smart::render_look(&look, "Added").unwrap();
    let rect = PageRect { x: 300.0, y: 600.0, w, h };
    let dark = |svc: &RenderService| {
        let img = svc.render_area(doc, 0, rect, 2.0).unwrap();
        img.pixels.as_chunks::<4>().0.iter().filter(|p| p[0] < 100).count()
    };
    let before = dark(&svc);
    svc.edit(doc, EditOp::AddSmartText { page: 0, rect, text: "Added".into(), look: look.clone() }).unwrap();
    let after = dark(&svc);
    assert!(after > before + 200, "{before} -> {after}");
    svc.undo(doc).unwrap();
    assert_eq!(dark(&svc), before);
    svc.redo(doc).unwrap();
    assert_eq!(dark(&svc), after);
    // A font missing from this computer is refused, not drawn blank.
    let gone = TextLook { font: FontSource::File { path: "/no/such/font.ttf".into(), index: 0 }, ..look };
    assert!(svc.edit(doc, EditOp::AddSmartText { page: 0, rect, text: "x".into(), look: gone }).is_err());
}
