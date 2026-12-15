//! A tiny PDF writer for fixtures: lets tests and the CLI make known-good
//! documents without shipping binary files. Not used by the app itself.

/// One page of a generated document.
pub struct TestPage {
    pub width: f32,
    pub height: f32,
    pub text: String,
}

/// Builds a valid PDF 1.7 file. Every page gets a black filled square in the
/// top-left corner (useful for pixel checks), a light grey border, and
/// `text` in 24 pt Helvetica below the square. An optional outline entry is
/// added per page ("Chapter N"). The text line of every page is a link to
/// the next page (the last page links to the first, with no target y), and
/// page 1 has a web link to https://example.com/ near its bottom edge.
pub fn build(pages: &[TestPage], with_outline: bool) -> Vec<u8> {
    let n = pages.len();
    // Object numbering:
    // 1 catalog, 2 pages, 3 font, 4 outlines root,
    // then per page i: page = 5 + 3i, contents = 6 + 3i, outline item = 7 + 3i.
    let page_obj = |i: usize| 5 + 3 * i;
    let content_obj = |i: usize| 6 + 3 * i;
    let outline_obj = |i: usize| 7 + 3 * i;
    let info_obj = 4 + 3 * n + 1;
    // After Info: one GoTo link annotation per page, then one URI link.
    let link_obj = |i: usize| info_obj + 1 + i;
    let uri_obj = info_obj + 1 + n;
    let total = if n > 0 { uri_obj } else { info_obj };

    let mut objects: Vec<Vec<u8>> = vec![Vec::new(); total + 1];
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", page_obj(i))).collect();
    let catalog = if with_outline && n > 0 {
        "<< /Type /Catalog /Pages 2 0 R /Outlines 4 0 R /PageMode /UseOutlines >>".to_string()
    } else {
        "<< /Type /Catalog /Pages 2 0 R >>".to_string()
    };
    objects[1] = catalog.into_bytes();
    objects[2] = format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), n).into_bytes();
    objects[3] = b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec();
    objects[4] = if n > 0 {
        format!(
            "<< /Type /Outlines /First {} 0 R /Last {} 0 R /Count {} >>",
            outline_obj(0),
            outline_obj(n - 1),
            n
        )
        .into_bytes()
    } else {
        b"<< /Type /Outlines /Count 0 >>".to_vec()
    };

    for (i, p) in pages.iter().enumerate() {
        let annots = if i == 0 {
            format!("[{} 0 R {} 0 R]", link_obj(i), uri_obj)
        } else {
            format!("[{} 0 R]", link_obj(i))
        };
        objects[page_obj(i)] = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {h}] /Resources << /Font << /F1 3 0 R >> >> /Contents {c} 0 R /Annots {annots} >>",
            w = p.width,
            h = p.height,
            c = content_obj(i)
        )
        .into_bytes();
        let ty = p.height - 36.0 - 72.0 - 40.0;
        let rect = format!("[36 {} 300 {}]", ty - 8.0, ty + 24.0);
        let next = (i + 1) % n;
        let dest = if next == 0 {
            format!("[{} 0 R /Fit]", page_obj(0))
        } else {
            format!("[{} 0 R /XYZ 0 {} 0]", page_obj(next), pages[next].height - 100.0)
        };
        objects[link_obj(i)] = format!(
            "<< /Type /Annot /Subtype /Link /Rect {rect} /Border [0 0 0] /Dest {dest} >>"
        )
        .into_bytes();
        let escaped = p
            .text
            .replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)");
        let stream = format!(
            "0.85 g 4 4 {bw} {bh} re S\n0 g 36 {sy} 72 72 re f\nBT /F1 24 Tf 36 {ty} Td ({t}) Tj ET\n",
            bw = p.width - 8.0,
            bh = p.height - 8.0,
            sy = p.height - 36.0 - 72.0,
            ty = p.height - 36.0 - 72.0 - 40.0,
            t = escaped
        );
        let mut c = format!("<< /Length {} >>\nstream\n", stream.len()).into_bytes();
        c.extend_from_slice(stream.as_bytes());
        c.extend_from_slice(b"endstream");
        objects[content_obj(i)] = c;

        let mut item = format!(
            "<< /Title (Chapter {}) /Parent 4 0 R /Dest [{} 0 R /XYZ 0 {} 0]",
            i + 1,
            page_obj(i),
            p.height
        );
        if i > 0 {
            item.push_str(&format!(" /Prev {} 0 R", outline_obj(i - 1)));
        }
        if i + 1 < n {
            item.push_str(&format!(" /Next {} 0 R", outline_obj(i + 1)));
        }
        item.push_str(" >>");
        objects[outline_obj(i)] = item.into_bytes();
    }

    objects[info_obj] = b"<< /Title (Generated sample) /Producer (pe-render testpdf) >>".to_vec();
    if n > 0 {
        objects[uri_obj] = b"<< /Type /Annot /Subtype /Link /Rect [36 36 300 72] /Border [0 0 0] /A << /S /URI /URI (https://example.com/) >> >>".to_vec();
    }

    let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = vec![0usize; total + 1];
    for (num, body) in objects.iter().enumerate().skip(1) {
        offsets[num] = out.len();
        out.extend_from_slice(format!("{num} 0 obj\n").as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", total + 1).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for off in offsets.iter().skip(1) {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R /Info {} 0 R >>\nstartxref\n{}\n%%EOF\n",
            total + 1,
            info_obj,
            xref
        )
        .as_bytes(),
    );
    out
}

/// `n` US Letter pages saying "Page 1", "Page 2", ...
pub fn letter_pages(n: usize) -> Vec<TestPage> {
    (0..n)
        .map(|i| TestPage {
            width: 612.0,
            height: 792.0,
            text: format!("Page {}", i + 1),
        })
        .collect()
}

/// Writes numbered object bodies (index = object number, 0 unused) as a PDF.
fn write_objects(objects: &[Vec<u8>], root: usize, info: Option<usize>) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = vec![0usize; objects.len()];
    for (num, body) in objects.iter().enumerate().skip(1) {
        offsets[num] = out.len();
        out.extend_from_slice(format!("{num} 0 obj\n").as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", objects.len()).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for off in offsets.iter().skip(1) {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    let info = info.map(|i| format!(" /Info {i} 0 R")).unwrap_or_default();
    out.extend_from_slice(
        format!("trailer\n<< /Size {} /Root {root} 0 R{info} >>\nstartxref\n{xref}\n%%EOF\n", objects.len()).as_bytes(),
    );
    out
}

fn stream_bytes(dict: &str, data: &[u8]) -> Vec<u8> {
    let mut s = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
    s.extend_from_slice(data);
    s.extend_from_slice(b"\nendstream");
    s
}

fn stream(dict: &str, data: &str) -> Vec<u8> {
    let mut s = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
    s.extend_from_slice(data.as_bytes());
    s.extend_from_slice(b"\nendstream");
    s
}

/// The widgets of [`build_form`], in page annotation order.
pub const FORM_FIELDS: [&str; 8] = ["full_name", "notes", "agree", "size", "size", "country", "colour", "ref"];

/// A one-page US Letter form with every common field kind, in this
/// annotation order (see [`FORM_FIELDS`]):
/// 0 text `full_name` = "Ada Lovelace"; 1 multi-line text `notes`, empty;
/// 2 check box `agree`, off; 3 and 4 radio buttons `size` (S, M), none on;
/// 5 combo box `country` (India, Norway, Japan) = India; 6 list box `colour`
/// (Red, Green, Blue), none chosen; 7 read-only text `ref` = "R-17".
pub fn build_form() -> Vec<u8> {
    let mut o: Vec<Vec<u8>> = vec![Vec::new(); 23];
    let widget = |extra: &str, rect: &str| -> Vec<u8> {
        let mk = if extra.contains("/Parent") { "/CA (l) " } else if extra.contains("/AS") { "/CA (4) " } else { "" };
        format!("<< /Type /Annot /Subtype /Widget /F 4 /P 5 0 R /Rect [{rect}] /MK << {mk}/BC [0 0 0] /BG [1 1 1] >> {extra} >>").into_bytes()
    };
    o[1] = b"<< /Type /Catalog /Pages 2 0 R /AcroForm 4 0 R >>".to_vec();
    o[2] = b"<< /Type /Pages /Kids [5 0 R] /Count 1 >>".to_vec();
    o[3] = b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec();
    o[4] = b"<< /Fields [10 0 R 11 0 R 12 0 R 13 0 R 16 0 R 17 0 R 18 0 R] /NeedAppearances true /DA (/Helv 0 Tf 0 g) /DR << /Font << /Helv 3 0 R /ZaDb << /Type /Font /Subtype /Type1 /BaseFont /ZapfDingbats >> >> >> >>".to_vec();
    o[5] = b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /Helv 3 0 R >> >> /Contents 6 0 R /Annots [10 0 R 11 0 R 12 0 R 14 0 R 15 0 R 16 0 R 17 0 R 18 0 R] >>".to_vec();
    let labels = [(684, "Name"), (640, "Notes"), (542, "I agree"), (502, "Size  S         M"), (456, "Country"), (410, "Colour"), (326, "Reference")];
    let mut text = String::from("BT /Helv 12 Tf\n");
    for (y, t) in labels {
        text.push_str(&format!("1 0 0 1 60 {y} Tm ({t}) Tj\n"));
    }
    text.push_str("ET");
    o[6] = stream("", &text);
    o[7] = b"<< /Title (Form sample) /Producer (pe-render testpdf) >>".to_vec();
    let da = "/DA (/Helv 12 Tf 0 g)";
    o[10] = widget(&format!("/FT /Tx /T (full_name) {da} /V (Ada Lovelace)"), "150 676 450 700");
    o[11] = widget(&format!("/FT /Tx /Ff 4096 /T (notes) {da}"), "150 580 450 660");
    o[12] = widget("/FT /Btn /T (agree) /V /Off /AS /Off /DA (/ZaDb 0 Tf 0 g) /AP << /N << /Yes 20 0 R /Off 21 0 R >> /D << /Yes 20 0 R /Off 21 0 R >> >>", "150 538 168 556");
    o[13] = b"<< /FT /Btn /Ff 49152 /T (size) /Kids [14 0 R 15 0 R] /V /Off >>".to_vec();
    o[14] = widget("/Parent 13 0 R /AS /Off /AP << /N << /S 22 0 R /Off 21 0 R >> >>", "150 498 168 516");
    o[15] = widget("/Parent 13 0 R /AS /Off /AP << /N << /M 22 0 R /Off 21 0 R >> >>", "222 498 240 516");
    o[16] = widget(&format!("/FT /Ch /Ff 131072 /T (country) {da} /Opt [(India) (Norway) (Japan)] /V (India)"), "150 450 300 474");
    o[17] = widget(&format!("/FT /Ch /T (colour) {da} /Opt [(Red) (Green) (Blue)]"), "150 360 300 430");
    o[18] = widget(&format!("/FT /Tx /Ff 1 /T (ref) {da} /V (R-17)"), "150 320 300 344");
    let form = "/Type /XObject /Subtype /Form /BBox [0 0 18 18]";
    o[20] = stream(form, "0 g 4 4 10 10 re f 0 G 0.5 0.5 17 17 re S");
    o[21] = stream(form, "0 G 0.5 0.5 17 17 re S");
    o[22] = stream(form, "0 g 5 5 8 8 re f 0 G 0.5 0.5 17 17 re S");
    write_objects(&o, 1, Some(7))
}

/// The lines of the paragraph in [`build_paragraph`].
pub const PARAGRAPH_LINES: [&str; 4] = [
    "The quick brown fox jumps over the lazy dog while the",
    "farmer watches from the porch and the hens keep on",
    "scratching at the dry ground near the old red barn on",
    "the hill.",
];

/// One page with an 18-point heading, a four-line paragraph in 12-point
/// Helvetica (14.4 points apart, from x = 72), and a footer line.
pub fn build_paragraph() -> Vec<u8> {
    let mut o: Vec<Vec<u8>> = vec![Vec::new(); 7];
    o[1] = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
    o[2] = b"<< /Type /Pages /Kids [4 0 R] /Count 1 >>".to_vec();
    o[3] = b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec();
    o[4] = b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents 5 0 R >>".to_vec();
    let mut c = String::from("BT /F1 18 Tf 1 0 0 1 72 720 Tm (A short heading) Tj ET\n");
    for (k, line) in PARAGRAPH_LINES.iter().enumerate() {
        c.push_str(&format!("BT /F1 12 Tf 1 0 0 1 72 {:.1} Tm ({line}) Tj ET\n", 690.0 - 14.4 * k as f32));
    }
    c.push_str("BT /F1 10 Tf 1 0 0 1 72 100 Tm (Page footer) Tj ET");
    o[5] = stream("", &c);
    o[6] = b"<< /Title (Paragraph sample) >>".to_vec();
    write_objects(&o, 1, Some(6))
}

/// The invisible text over the picture in [`build_scan`], line by line,
/// with each line's baseline in PDF space (from x = 72, 14-point Helvetica).
pub const SCAN_LINES: [(&str, f32); 2] = [("Account number 4417 1234 5678 9113", 700.0), ("Signed by Ada Lovelace", 670.0)];

/// Pixels per point of the picture in [`build_scan`].
pub const SCAN_DPI_SCALE: f32 = 0.5;

/// A one-page "scan": a US Letter page that is a single greyscale picture
/// (half a pixel per point, stored uncompressed) showing a dark bar where
/// each line of [`SCAN_LINES`] is written, with that text laid over it as
/// invisible, selectable text, as OCR software does.
pub fn build_scan() -> Vec<u8> {
    let (w, h) = ((612.0 * SCAN_DPI_SCALE) as usize, (792.0 * SCAN_DPI_SCALE) as usize);
    let mut pixels = vec![235u8; w * h];
    for (line, baseline) in SCAN_LINES {
        // Helvetica averages about half the size per letter.
        let (x0, x1) = (72.0, 72.0 + line.len() as f32 * 14.0 * 0.52);
        let (top, bottom) = (792.0 - baseline - 11.0, 792.0 - baseline + 2.0);
        for y in (top * SCAN_DPI_SCALE) as usize..(bottom * SCAN_DPI_SCALE) as usize {
            for x in (x0 * SCAN_DPI_SCALE) as usize..(x1 * SCAN_DPI_SCALE) as usize {
                pixels[y * w + x] = 30;
            }
        }
    }
    let mut o: Vec<Vec<u8>> = vec![Vec::new(); 7];
    o[1] = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
    o[2] = b"<< /Type /Pages /Kids [4 0 R] /Count 1 >>".to_vec();
    o[3] = b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec();
    o[4] = b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> /XObject << /Im1 6 0 R >> >> /Contents 5 0 R >>".to_vec();
    let mut c = String::from("q 612 0 0 792 0 0 cm /Im1 Do Q\n");
    for (line, baseline) in SCAN_LINES {
        c.push_str(&format!("BT 3 Tr /F1 14 Tf 1 0 0 1 72 {baseline:.1} Tm ({line}) Tj ET\n"));
    }
    o[5] = stream("", &c);
    o[6] = stream_bytes(&format!("/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceGray /BitsPerComponent 8"), &pixels);
    write_objects(&o, 1, None)
}

/// Pixels per point of the picture in [`build_noisy_scan`] (300 dpi).
pub const NOISY_SCAN_SCALE: f32 = 300.0 / 72.0;

/// A small "scan" with grain: a 288 × 216 point page that is one 300 dpi
/// greyscale picture of random noise with dark bars, so any blurring or
/// shifting of its pixels shows.
pub fn build_noisy_scan() -> Vec<u8> {
    let (w, h) = ((288.0 * NOISY_SCAN_SCALE).round() as usize, (216.0 * NOISY_SCAN_SCALE).round() as usize);
    let mut seed: u32 = 12345;
    let mut pixels = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let grain = 190 + (seed >> 26) as u8; // 190..253
            let bar = (y / 25) % 3 == 1 && (x / 17) % 2 == 0;
            pixels[y * w + x] = if bar { grain / 5 } else { grain };
        }
    }
    let mut o: Vec<Vec<u8>> = vec![Vec::new(); 6];
    o[1] = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
    o[2] = b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec();
    o[3] = b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 288 216] /Resources << /XObject << /Im1 5 0 R >> >> /Contents 4 0 R >>".to_vec();
    o[4] = stream("", "q 288 0 0 216 0 0 cm /Im1 Do Q\n");
    o[5] = stream_bytes(&format!("/Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceGray /BitsPerComponent 8"), &pixels);
    write_objects(&o, 1, None)
}
