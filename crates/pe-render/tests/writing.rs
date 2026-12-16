//! New text in installed fonts and any script: shaped, embedded, and
//! searchable before and after saving. These tests use whatever fonts the
//! computer has, and skip a script none of them can write.

use pe_render::smart::FontSource;
use pe_render::testpdf::{build, letter_pages};
use pe_render::writing::{self, font_for, typeset};
use pe_render::{EditOp, RenderService, SaveMode, StdFont};

fn service() -> RenderService {
    RenderService::start(None).expect("PDFium must be available for these tests")
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("pe-writing-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn add(font: &FontSource, text: &str, y: f32) -> EditOp {
    EditOp::AddText { page: 0, x: 72.0, y, text: text.into(), font: StdFont::Sans, size: 20.0, color: [10, 20, 160], face: Some(font.clone()) }
}

/// Without spaces and line breaks, which readers may add or drop.
fn squash(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

fn dark_pixels(img: &pe_render::RgbaImage) -> usize {
    img.pixels.chunks(4).filter(|p| p[0] < 150 && p[2] > 100 && p[1] < 150).count()
}

/// Adds each sample in a font that can write it, then checks the words can
/// be found and copied, and look the same after saving.
fn check_samples(samples: &[(&str, &str)]) {
    let svc = service();
    let doc = svc.open_bytes(build(&letter_pages(1), false), None).unwrap().id;
    let before = dark_pixels(&svc.render_blocking(doc, 0, 1.0).unwrap());
    let mut added = Vec::new();
    for (k, (text, word)) in samples.iter().enumerate() {
        let Some(font) = font_for(text, false) else {
            eprintln!("skipping {text:?}: no installed font writes it");
            continue;
        };
        eprintln!("{text:?} in {}", font.name);
        svc.edit(doc, add(&font.source(), text, 120.0 + k as f32 * 60.0)).unwrap();
        added.push((text, word));
    }
    if added.is_empty() {
        return;
    }
    let after = dark_pixels(&svc.render_blocking(doc, 0, 1.0).unwrap());
    assert!(after > before + 50 * added.len(), "the new text should be drawn ({before} -> {after})");
    let text = squash(&svc.page_text(doc, 0).unwrap());
    for (t, word) in &added {
        assert!(text.contains(&squash(t)), "copying the page should give {t:?}, got {text:?}");
        assert!(!svc.search(doc, word, false).unwrap().is_empty(), "searching for {word:?} should find it");
    }
    let path = scratch("saved.pdf");
    svc.save(doc, &path, SaveMode::Full).unwrap();
    let again = svc.open_bytes(std::fs::read(&path).unwrap(), None).unwrap().id;
    let text = squash(&svc.page_text(again, 0).unwrap());
    for (t, word) in &added {
        assert!(text.contains(&squash(t)), "the saved file should hold {t:?}, got {text:?}");
        assert!(!svc.search(again, word, false).unwrap().is_empty());
    }
    let saved = dark_pixels(&svc.render_blocking(again, 0, 1.0).unwrap());
    assert!(saved.abs_diff(after) < after / 20 + 20, "the saved page should look the same ({after} vs {saved})");
}

#[test]
fn indian_scripts_are_shaped_and_searchable() {
    check_samples(&[
        ("नमस्ते दुनिया, क्षत्रिय हिन्दी", "क्षत्रिय"),
        ("മലയാളം ഭാഷ", "മലയാളം"),
        ("தமிழ் மொழி", "தமிழ்"),
        ("বাংলা ভাষা", "বাংলা"),
    ]);
}

#[test]
fn other_scripts_and_installed_latin_fonts_work_too() {
    check_samples(&[("Ωmega ünïcode łódź", "łódź"), ("Здравствуй мир", "мир"), ("日本語のテキスト", "日本語")]);
}

#[test]
fn conjuncts_and_reordered_vowels_are_shaped() {
    let Some(font) = font_for("क्षि", false) else { return };
    let t = typeset(&font.source(), "क्षि", 20.0).unwrap();
    let line = &t.lines[0];
    // The vowel sign ि is drawn before the conjunct it follows in the text,
    // and the three letters of क्ष join into one glyph: one cluster in all.
    assert_eq!(line.clusters.len(), 1, "{line:?}");
    assert_eq!(line.clusters[0].text, "क्षि");
    assert!(line.glyphs.len() <= 3, "{line:?}");
    assert!(t.width() > 5.0);
}

#[test]
fn fonts_are_listed_by_script_and_missing_letters_named() {
    let fonts = writing::installed_fonts();
    assert!(!fonts.is_empty(), "this computer should have some fonts");
    if let Some(f) = font_for("abc", false) {
        assert!(f.writes(1));
        assert_eq!(writing::missing_letters(&f.source(), "abc").unwrap(), "");
        let none = fonts.iter().find(|f| f.writings == 1);
        if let Some(latin_only) = none {
            assert!(!writing::missing_letters(&latin_only.source(), "नम").unwrap().is_empty());
            let e = typeset(&latin_only.source(), "नम", 12.0).unwrap_err();
            assert!(e.to_string().contains("has no"), "{e}");
        }
    }
}

#[test]
fn spaces_between_words_survive() {
    let Some(font) = font_for("नमस्ते दुनिया", false) else { return };
    let svc = service();
    let doc = svc.open_bytes(build(&letter_pages(1), false), None).unwrap().id;
    svc.edit(doc, add(&font.source(), "नमस्ते दुनिया हिन्दी", 200.0)).unwrap();
    let text = svc.page_text(doc, 0).unwrap();
    assert!(text.contains("नमस्ते दुनिया हिन्दी"), "{text:?}");
}

/// The sample letters of the first script `f` writes.
fn sample_of(f: &writing::InstalledFont) -> String {
    writing::WRITINGS.iter().enumerate().find(|(i, _)| f.writings & (1 << i) != 0).map(|(_, w)| w.sample.to_string()).unwrap_or_default()
}

#[test]
fn letters_with_no_fixed_meaning_get_no_font() {
    for odd in ["\u{E000}", "\u{F8FF}", "\u{FDD0}", "\u{FFFE}", "\u{10FFFD}", "abc\u{E001}"] {
        assert!(font_for(odd, false).is_none(), "{odd:?}");
        assert!(writing::no_fixed_meaning(odd.chars().last().unwrap()));
    }
    assert!(!writing::no_fixed_meaning('क') && !writing::no_fixed_meaning('\u{FFFD}'));
    // Placeholder fonts such as Apple's LastResort are never listed.
    assert!(!writing::installed_fonts().iter().any(|f| f.name.to_lowercase().replace(' ', "").contains("lastresort")));
}

/// OpenType fonts with CFF outlines are embedded whole, as OpenType.
#[test]
fn cff_fonts_are_embedded_too() {
    let fonts = writing::installed_fonts();
    let Some(f) = fonts
        .iter()
        .filter(|f| f.path.extension().is_some_and(|x| x.eq_ignore_ascii_case("otf")) && !f.italic && f.writings != 0)
        .find(|f| !f.restricted && writing::missing_letters(&f.source(), &sample_of(f)).is_ok_and(|m| m.is_empty()))
    else {
        eprintln!("skipping: no OpenType CFF font installed");
        return;
    };
    let sample = sample_of(f);
    eprintln!("{sample:?} in {}", f.name);
    let svc = service();
    let doc = svc.open_bytes(build(&letter_pages(1), false), None).unwrap().id;
    svc.edit(doc, add(&f.source(), &sample, 200.0)).unwrap();
    let path = scratch("cff.pdf");
    svc.save(doc, &path, SaveMode::Full).unwrap();
    let again = svc.open_bytes(std::fs::read(&path).unwrap(), None).unwrap().id;
    assert!(squash(&svc.page_text(again, 0).unwrap()).contains(&squash(&sample)));
    assert!(dark_pixels(&svc.render_blocking(again, 0, 1.0).unwrap()) > 20);
}

#[test]
fn stamps_can_have_words_in_other_scripts() {
    use pe_render::PageRect;
    use pe_render::draw::{RubberStamp, STAMP_RED};
    let words = "स्वीकृत";
    if font_for(words, true).is_none() {
        eprintln!("skipping: no installed font writes Devanagari");
        return;
    }
    let svc = service();
    let doc = svc.open_bytes(build(&letter_pages(1), false), None).unwrap().id;
    let stamp = RubberStamp::words(words, "मनोज · 16 Dec 2026", STAMP_RED);
    assert_eq!(stamp.problem(), None);
    let h = 60.0;
    let rect = PageRect { x: 150.0, y: 400.0, w: h * stamp.aspect(), h };
    svc.edit(doc, EditOp::AddStamp { page: 0, rect, stamp }).unwrap();
    let hits = svc.search(doc, words, false).unwrap();
    assert_eq!(hits.len(), 1, "the stamp's words can be found");
    // Every piece of the match, joined letters too, is found where it shows.
    for found in &hits[0].rects {
        assert!(found.x > rect.x && found.x + found.w < rect.x + rect.w && found.y > rect.y && found.y + found.h < rect.y + rect.h, "inside the frame: {found:?} in {rect:?}");
    }
    assert_eq!(svc.search(doc, "16 Dec 2026", false).unwrap().len(), 1, "and the second line");
}
