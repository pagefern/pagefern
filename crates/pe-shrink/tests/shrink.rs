//! End-to-end checks on small built PDFs that look like scans.

use lopdf::{dictionary, Document, Object, ObjectId, Stream};
use pe_shrink::{shrink, Colour, Error, Options, Preset};

/// A tiny repeatable noise source, so the pictures don't compress too well
/// (real scans don't).
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> u8 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (self.0 >> 56) as u8
    }
}

/// A grey page with lines of "text": dark blobs on paper, plus noise.
fn text_scan(w: u32, h: u32, seed: u64) -> Vec<u8> {
    let mut noise = Noise(seed);
    let mut px = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let line = (y / 40) % 2 == 1 && (y % 40) > 8 && (y % 40) < 30;
            let letter = (x / 14) % 5 != 0 && ((x * 7 + y * 3) / 9) % 3 != 0;
            let ink = line && letter && x > 60 && x < w - 60;
            let base: i32 = if ink { 30 } else { 235 };
            let v = base + (noise.next() as i32 % 24) - 12;
            px.push(v.clamp(0, 255) as u8);
        }
    }
    px
}

/// A colourful gradient picture with noise.
fn photo(w: u32, h: u32) -> Vec<u8> {
    let mut noise = Noise(7);
    let mut px = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let n = noise.next() as i32 % 16 - 8;
            px.push((x * 255 / w) as i32 + n);
            px.push((y * 255 / h) as i32 + n);
            px.push(((x + y) * 255 / (w + h)) as i32 + n);
        }
    }
    px.into_iter().map(|v| v.clamp(0, 255) as u8).collect()
}

fn rgb_from_grey(grey: &[u8]) -> Vec<u8> {
    grey.iter().flat_map(|&v| [v, v, v]).collect()
}

fn flate_image(doc: &mut Document, w: u32, h: u32, cs: &str, bpc: i64, raw: Vec<u8>) -> ObjectId {
    let dict = dictionary! {
        "Type" => "XObject",
        "Subtype" => "Image",
        "Width" => w as i64,
        "Height" => h as i64,
        "ColorSpace" => cs,
        "BitsPerComponent" => bpc,
    };
    let mut s = Stream::new(dict, raw);
    s.compress().unwrap();
    assert!(s.dict.get(b"Filter").is_ok(), "the test picture should be stored compressed");
    doc.add_object(s)
}

/// Pages of 300 × 400 points; each entry is (pictures by name, content).
fn build(pages: Vec<(Vec<(&str, ObjectId)>, String)>, doc: &mut Document) -> Vec<u8> {
    let pages_id = doc.new_object_id();
    let mut kids = Vec::new();
    for (pictures, content) in pages {
        let mut xobjects = lopdf::Dictionary::new();
        for (name, id) in pictures {
            xobjects.set(name, Object::Reference(id));
        }
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.into_bytes()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 300.into(), 400.into()],
            "Resources" => dictionary! { "XObject" => xobjects },
            "Contents" => content_id,
        });
        kids.push(Object::Reference(page));
    }
    let count = kids.len() as i64;
    doc.objects.insert(pages_id, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }));
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    let mut out = Vec::new();
    doc.save_to(&mut out).unwrap();
    out
}

/// The pictures of a saved file, by their name on the page, in page order.
fn pictures(pdf: &[u8]) -> Vec<(String, lopdf::Dictionary, Vec<u8>)> {
    let doc = Document::load_mem(pdf).unwrap();
    let mut out = Vec::new();
    for page in doc.get_pages().into_values() {
        let page = doc.get_dictionary(page).unwrap();
        let res = page.get(b"Resources").unwrap().as_dict().unwrap();
        let xo = doc.dereference(res.get(b"XObject").unwrap()).unwrap().1.as_dict().unwrap();
        for (name, o) in xo.iter() {
            let s = doc.get_object(o.as_reference().unwrap()).unwrap().as_stream().unwrap();
            out.push((String::from_utf8_lossy(name).into_owned(), s.dict.clone(), s.content.clone()));
        }
    }
    out
}

fn name(d: &lopdf::Dictionary, key: &[u8]) -> String {
    String::from_utf8_lossy(d.get(key).unwrap().as_name().unwrap()).into_owned()
}

fn int(d: &lopdf::Dictionary, key: &[u8]) -> i64 {
    d.get(key).unwrap().as_i64().unwrap()
}

/// Peak signal-to-noise ratio of two grey pictures of the same size.
fn psnr(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let mse = a.iter().zip(b).map(|(&x, &y)| (x as f64 - y as f64).powi(2)).sum::<f64>() / a.len() as f64;
    10.0 * (255.0f64 * 255.0 / mse.max(1e-9)).log10()
}

/// A one-bit page of irregular "letters", packed 8 pixels to a byte with 1
/// for white, as a black-and-white scanner stores it.
fn typed_page(w: u32, h: u32) -> Vec<u8> {
    let mut noise = Noise(5);
    let mut ink = vec![false; (w * h) as usize];
    let mut y = 40;
    while y + 40 < h {
        let mut x = 50;
        while x + 30 < w - 50 {
            let lw = 5 + noise.next() as u32 % 10;
            let top = y + noise.next() as u32 % 8;
            let bottom = y + 22 + noise.next() as u32 % 6;
            let stroke = 2 + noise.next() as u32 % 2;
            for yy in top..bottom {
                // Scanned edges wobble by a pixel from row to row.
                let wobble = (noise.next() % 3) as u32;
                for xx in x + wobble..x + lw + wobble / 2 {
                    // Letter outlines: strokes on the edges and a bar.
                    let edge = xx < x + wobble + stroke || xx + stroke >= x + lw || yy < top + stroke || (yy as i64 - (top + bottom) as i64 / 2).abs() < stroke as i64 / 2 + 1;
                    if edge {
                        ink[(yy * w + xx) as usize] = true;
                    }
                }
            }
            x += lw + 2 + noise.next() as u32 % 3;
            if noise.next() < 40 {
                x += 12;
            }
        }
        y += 38 + noise.next() as u32 % 4;
    }
    let row = w.div_ceil(8) as usize;
    let mut bits = vec![0u8; row * h as usize];
    for yy in 0..h as usize {
        for xx in 0..w as usize {
            if !ink[yy * w as usize + xx] {
                bits[yy * row + xx / 8] |= 0x80 >> (xx % 8);
            }
        }
    }
    bits
}

/// A full-page 400 dpi greyish colour scan, a colour photo shown at about
/// 290 dpi, and a one-bit page.
fn scan_like() -> (Vec<u8>, Vec<u8>) {
    let mut doc = Document::with_version("1.5");
    let (pw, ph) = (300 * 400 / 72, 400 * 400 / 72);
    let page = text_scan(pw, ph, 1);
    let scan = flate_image(&mut doc, pw, ph, "DeviceRGB", 8, rgb_from_grey(&page));
    let photo_id = flate_image(&mut doc, 600, 400, "DeviceRGB", 8, photo(600, 400));
    let (bw, bh) = (300 * 300 / 72, 400 * 300 / 72);
    let bits = typed_page(bw, bh);
    let onebit = flate_image(&mut doc, bw, bh, "DeviceGray", 1, bits);
    let pdf = build(
        vec![
            (vec![("Scan", scan)], "q 300 0 0 400 0 0 cm /Scan Do Q".into()),
            (vec![("Photo", photo_id)], "q 150 0 0 100 75 150 cm /Photo Do Q".into()),
            (vec![("Bits", onebit)], "q 300 0 0 400 0 0 cm /Bits Do Q".into()),
        ],
        &mut doc,
    );
    (pdf, page)
}

#[test]
fn balanced_shrinks_scans_and_keeps_them_readable() {
    let (pdf, page) = scan_like();
    let mut calls = 0;
    let (out, report) = shrink(&pdf, &Options::default(), &mut |_, _| calls += 1).unwrap();
    assert!(calls >= 2);
    assert_eq!(report.before, pdf.len());
    assert_eq!(report.after, out.len());
    assert_eq!(report.pictures, 3);
    assert_eq!(report.changed, 3, "{report:?}");
    assert!(report.saved_percent() > 50.0, "{report:?}");

    let pics = pictures(&out);
    let (_, scan, data) = &pics[0];
    // A grey scan shown over 300 points at 200 dpi.
    assert_eq!(name(scan, b"Filter"), "DCTDecode");
    assert_eq!(name(scan, b"ColorSpace"), "DeviceGray");
    assert_eq!(int(scan, b"Width"), (300.0f32 * 200.0 / 72.0).round() as i64);
    let decoded = image::load_from_memory(data).unwrap().to_luma8();
    let src = image::GrayImage::from_raw(300 * 400 / 72, 400 * 400 / 72, page).unwrap();
    let small = image::imageops::resize(&src, decoded.width(), decoded.height(), image::imageops::FilterType::Triangle);
    let q = psnr(decoded.as_raw(), small.as_raw());
    assert!(q > 24.0, "psnr {q}");

    let (_, photo, _) = &pics[1];
    assert_eq!(name(photo, b"Filter"), "DCTDecode");
    assert_eq!(name(photo, b"ColorSpace"), "DeviceRGB");
    assert_eq!(int(photo, b"Width"), (150.0f32 * 200.0 / 72.0).round() as i64);

    // One-bit pictures are stored losslessly as Group 4, same size.
    let (_, bits, _) = &pics[2];
    assert_eq!(name(bits, b"Filter"), "CCITTFaxDecode");
    assert_eq!(int(bits, b"Width"), 300 * 300 / 72);
    assert_eq!(int(bits, b"BitsPerComponent"), 1);
}

#[test]
fn black_and_white_turns_page_scans_into_group4() {
    let (pdf, _) = scan_like();
    let opts = Options::preset(Preset::Balanced, Colour::BlackWhite);
    let (out, report) = shrink(&pdf, &opts, &mut |_, _| {}).unwrap();
    let pics = pictures(&out);
    let (_, scan, _) = &pics[0];
    assert_eq!(name(scan, b"Filter"), "CCITTFaxDecode");
    assert_eq!(int(scan, b"Width"), (300.0f32 * 300.0 / 72.0).round() as i64);
    // The photo covers a small part of its page, so it stays a picture.
    let (_, photo, _) = &pics[1];
    assert_eq!(name(photo, b"Filter"), "DCTDecode");
    assert!(report.saved_percent() > 80.0, "{report:?}");
}

#[test]
fn keep_colour_keeps_greyish_pictures_in_colour() {
    let (pdf, _) = scan_like();
    let opts = Options::preset(Preset::Small, Colour::Keep);
    let (out, _) = shrink(&pdf, &opts, &mut |_, _| {}).unwrap();
    let pics = pictures(&out);
    assert_eq!(name(&pics[0].1, b"ColorSpace"), "DeviceRGB");
    assert_eq!(int(&pics[0].1, b"Width"), (300.0f32 * 150.0 / 72.0).round() as i64);
}

#[test]
fn files_that_cannot_get_smaller_come_back_unchanged() {
    let mut doc = Document::with_version("1.5");
    let pdf = build(vec![(vec![], "BT /F1 12 Tf 72 700 Td (Hello) Tj ET".into())], &mut doc);
    let (out, report) = shrink(&pdf, &Options::default(), &mut |_, _| {}).unwrap();
    if out != pdf {
        assert!(out.len() < pdf.len());
    } else {
        assert_eq!(report.changed, 0);
        assert_eq!(report.after, report.before);
    }
    // Already shrunk: a second pass gains nothing on the pictures.
    let (pdf, _) = scan_like();
    let (once, _) = shrink(&pdf, &Options::default(), &mut |_, _| {}).unwrap();
    let (_, again) = shrink(&once, &Options::default(), &mut |_, _| {}).unwrap();
    assert_eq!(again.changed, 0, "{again:?}");
}

#[test]
fn pictures_on_unreadable_pages_are_left_alone() {
    let mut doc = Document::with_version("1.5");
    let (w, h) = (300 * 400 / 72, 400 * 400 / 72);
    let id = flate_image(&mut doc, w, h, "DeviceGray", 8, text_scan(w, h, 3));
    let pdf = build(vec![(vec![("Scan", id)], "q 300 0 0 400 0 0 cm /Scan Do Q (unclosed".into())], &mut doc);
    let before = pictures(&pdf);
    let (out, report) = shrink(&pdf, &Options::default(), &mut |_, _| {}).unwrap();
    assert_eq!(report.changed, 0, "{report:?}");
    assert_eq!(pictures(&out)[0].2, before[0].2);
}

#[test]
fn encrypted_files_are_refused() {
    let (pdf, _) = scan_like();
    let mut doc = Document::load_mem(&pdf).unwrap();
    let enc = doc.add_object(dictionary! { "Filter" => "Standard", "V" => 1, "R" => 2, "O" => Object::string_literal(vec![0u8; 32]), "U" => Object::string_literal(vec![0u8; 32]), "P" => -4 });
    doc.trailer.set("Encrypt", enc);
    doc.trailer.set("ID", vec![Object::string_literal(vec![1u8; 16]), Object::string_literal(vec![1u8; 16])]);
    let mut locked = Vec::new();
    doc.save_to(&mut locked).unwrap();
    match shrink(&locked, &Options::default(), &mut |_, _| {}) {
        Err(Error::Encrypted) => {}
        other => panic!("expected a refusal, got {:?}", other.map(|(_, r)| r)),
    }
}

