//! What PDF/A asks of a file beyond an ordinary PDF: an sRGB output intent
//! and XMP metadata that names the PDF/A part and repeats the Info entries.

use std::fmt::Write as _;

/// A small sRGB ICC profile (version 2.1, D50), built here so the file
/// needs no outside profile.
pub fn srgb_icc() -> Vec<u8> {
    fn s15(v: f64) -> [u8; 4] {
        ((v * 65536.0).round() as i32).to_be_bytes()
    }
    fn xyz(x: f64, y: f64, z: f64) -> Vec<u8> {
        let mut t = b"XYZ \0\0\0\0".to_vec();
        for v in [x, y, z] {
            t.extend(s15(v));
        }
        t
    }
    fn desc(s: &str) -> Vec<u8> {
        let mut t = b"desc\0\0\0\0".to_vec();
        t.extend((s.len() as u32 + 1).to_be_bytes());
        t.extend(s.as_bytes());
        t.push(0);
        // No Unicode or Macintosh script versions of the name.
        t.extend([0u8; 4 + 4 + 2 + 1 + 67]);
        t
    }
    fn text(s: &str) -> Vec<u8> {
        let mut t = b"text\0\0\0\0".to_vec();
        t.extend(s.as_bytes());
        t.push(0);
        t
    }
    // The sRGB tone curve as a 1024-point table.
    let mut curve = b"curv\0\0\0\0".to_vec();
    let n = 1024u32;
    curve.extend(n.to_be_bytes());
    for i in 0..n {
        let c = i as f64 / (n - 1) as f64;
        let l = if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        curve.extend(((l * 65535.0).round() as u16).to_be_bytes());
    }
    let tags: Vec<(&[u8; 4], Vec<u8>)> = vec![
        (b"desc", desc("sRGB IEC61966-2.1")),
        (b"cprt", text("No copyright, use freely")),
        (b"wtpt", xyz(0.9642, 1.0, 0.8249)),
        (b"rXYZ", xyz(0.436066, 0.222488, 0.013916)),
        (b"gXYZ", xyz(0.385147, 0.716873, 0.097076)),
        (b"bXYZ", xyz(0.143066, 0.060608, 0.714096)),
        (b"rTRC", curve.clone()),
        (b"gTRC", curve.clone()),
        (b"bTRC", curve),
    ];
    let table_len = 4 + 12 * tags.len();
    let mut data = Vec::new();
    let mut entries = Vec::new();
    let mut at = 128 + table_len;
    let mut curve_at: Option<(usize, usize)> = None;
    for (sig, body) in &tags {
        // The three curves are the same: store one and point at it thrice.
        if body.starts_with(b"curv") {
            if let Some((o, l)) = curve_at {
                entries.push((**sig, o, l));
                continue;
            }
            curve_at = Some((at, body.len()));
        }
        entries.push((**sig, at, body.len()));
        data.extend(body);
        at += body.len();
        while !at.is_multiple_of(4) {
            data.push(0);
            at += 1;
        }
    }
    let size = 128 + table_len + data.len();
    let mut p = Vec::with_capacity(size);
    p.extend((size as u32).to_be_bytes());
    p.extend([0u8; 4]); // no preferred colour engine
    p.extend([2, 0x10, 0, 0]); // version 2.1
    p.extend(b"mntrRGB XYZ ");
    p.extend([0x07, 0xEA, 0, 12, 0, 17, 0, 0, 0, 0, 0, 0]); // 2026-12-17
    p.extend(b"acsp");
    p.extend([0u8; 4 + 4 + 4 + 4 + 8 + 4]); // platform, flags, maker, model, attributes, intent
    for v in [0.9642, 1.0, 0.8249] {
        p.extend(s15(v));
    }
    p.extend([0u8; 4 + 16 + 28]); // creator, profile id, reserved
    debug_assert_eq!(p.len(), 128);
    p.extend((entries.len() as u32).to_be_bytes());
    for (sig, o, l) in entries {
        p.extend(sig);
        p.extend((o as u32).to_be_bytes());
        p.extend((l as u32).to_be_bytes());
    }
    p.extend(data);
    p
}

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            // XML 1.0 can't hold most control characters.
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => o.push(' '),
            c => o.push(c),
        }
    }
    o
}

/// What goes in the XMP packet.
pub struct Xmp<'a> {
    pub part: u8,
    pub title: Option<&'a str>,
    pub author: Option<&'a str>,
    pub subject: Option<&'a str>,
    pub keywords: Option<&'a str>,
    pub producer: Option<&'a str>,
    /// As in the Info dictionary: D:YYYYMMDDHHmmSSZ.
    pub date: Option<&'a str>,
}

/// `D:20261216000000Z` as `2026-12-16T00:00:00Z`.
fn xmp_date(d: &str) -> Option<String> {
    let s = d.strip_prefix("D:")?;
    let g = |a: usize, b: usize| s.get(a..b);
    Some(format!("{}-{}-{}T{}:{}:{}Z", g(0, 4)?, g(4, 6)?, g(6, 8)?, g(8, 10)?, g(10, 12)?, g(12, 14)?))
}

/// The XMP packet for a PDF/A file, repeating the Info entries as PDF/A asks.
pub fn xmp(x: &Xmp) -> String {
    let mut s = String::from("<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n");
    s.push_str("<rdf:Description rdf:about=\"\" xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\">\n");
    let _ = writeln!(s, "<pdfaid:part>{}</pdfaid:part>\n<pdfaid:conformance>B</pdfaid:conformance>", x.part);
    s.push_str("</rdf:Description>\n");
    if x.title.is_some() || x.author.is_some() || x.subject.is_some() {
        s.push_str("<rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n<dc:format>application/pdf</dc:format>\n");
        if let Some(t) = x.title {
            let _ = writeln!(s, "<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:title>", esc(t));
        }
        if let Some(a) = x.author {
            let _ = writeln!(s, "<dc:creator><rdf:Seq><rdf:li>{}</rdf:li></rdf:Seq></dc:creator>", esc(a));
        }
        if let Some(d) = x.subject {
            let _ = writeln!(s, "<dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:description>", esc(d));
        }
        s.push_str("</rdf:Description>\n");
    }
    if x.producer.is_some() || x.keywords.is_some() {
        s.push_str("<rdf:Description rdf:about=\"\" xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\">\n");
        if let Some(p) = x.producer {
            let _ = writeln!(s, "<pdf:Producer>{}</pdf:Producer>", esc(p));
        }
        if let Some(k) = x.keywords {
            let _ = writeln!(s, "<pdf:Keywords>{}</pdf:Keywords>", esc(k));
        }
        s.push_str("</rdf:Description>\n");
    }
    let date = x.date.and_then(xmp_date);
    if x.producer.is_some() || date.is_some() {
        s.push_str("<rdf:Description rdf:about=\"\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\">\n");
        if let Some(p) = x.producer {
            let _ = writeln!(s, "<xmp:CreatorTool>{}</xmp:CreatorTool>", esc(p));
        }
        if let Some(d) = &date {
            let _ = writeln!(s, "<xmp:CreateDate>{d}</xmp:CreateDate>\n<xmp:ModifyDate>{d}</xmp:ModifyDate>\n<xmp:MetadataDate>{d}</xmp:MetadataDate>");
        }
        s.push_str("</rdf:Description>\n");
    }
    s.push_str("</rdf:RDF>\n</x:xmpmeta>\n<?xpacket end=\"r\"?>");
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icc_profile_is_well_formed() {
        let p = srgb_icc();
        assert_eq!(u32::from_be_bytes(p[0..4].try_into().unwrap()) as usize, p.len());
        assert_eq!(&p[36..40], b"acsp");
        let n = u32::from_be_bytes(p[128..132].try_into().unwrap()) as usize;
        assert_eq!(n, 9);
        for i in 0..n {
            let e = &p[132 + 12 * i..144 + 12 * i];
            let (o, l) = (u32::from_be_bytes(e[4..8].try_into().unwrap()) as usize, u32::from_be_bytes(e[8..12].try_into().unwrap()) as usize);
            assert!(o % 4 == 0 && o + l <= p.len(), "tag {i}");
        }
    }

    #[test]
    fn xmp_repeats_info_and_escapes() {
        let s = xmp(&Xmp { part: 3, title: Some("A & <B>"), author: None, subject: None, keywords: None, producer: Some("Pagefern"), date: Some("D:20261216000000Z") });
        assert!(s.contains("<pdfaid:part>3</pdfaid:part>"));
        assert!(s.contains("A &amp; &lt;B&gt;"));
        assert!(s.contains("<xmp:CreateDate>2026-12-16T00:00:00Z</xmp:CreateDate>"));
        assert!(!s.contains("dc:creator"));
    }
}
