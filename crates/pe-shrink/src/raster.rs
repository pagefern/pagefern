//! Reading a picture's pixels, resampling them and storing them again.

use crate::place::Use;
use crate::{Colour, Options};
use image::imageops::FilterType;
use image::{GrayImage, ImageBuffer, RgbImage};
use lopdf::{Dictionary, Document, Object, Stream};

/// Pictures smaller than this are left alone: little to gain.
const MIN_BYTES: usize = 16 * 1024;
/// A new copy must be at most this share of the old one to be used.
const MUST_SAVE: f64 = 0.9;

/// A picture's pixels, eight bits a sample, with its Decode array applied.
pub(crate) struct Raster {
    pub w: u32,
    pub h: u32,
    /// 1 (grey) or 3 (RGB).
    pub n: u8,
    pub data: Vec<u8>,
    /// The picture was one bit a pixel.
    pub bilevel: bool,
}

/// The number of colour components of a colour space we can store again,
/// and whether it is a device space (as opposed to a calibrated or ICC one,
/// which is kept as it is when the components don't change).
fn components(doc: &Document, cs: &Object) -> Option<u8> {
    let (_, cs) = doc.dereference(cs).ok()?;
    match cs {
        Object::Name(n) => match n.as_slice() {
            b"DeviceGray" | b"G" => Some(1),
            b"DeviceRGB" | b"RGB" => Some(3),
            _ => None,
        },
        Object::Array(a) => {
            let kind = a.first()?.as_name().ok()?;
            match kind {
                b"CalGray" => Some(1),
                b"CalRGB" => Some(3),
                b"ICCBased" => {
                    let (_, s) = doc.dereference(a.get(1)?).ok()?;
                    let n = s.as_stream().ok()?.dict.get(b"N").ok()?.as_i64().ok()?;
                    matches!(n, 1 | 3).then_some(n as u8)
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn int(doc: &Document, d: &Dictionary, key: &[u8]) -> Option<i64> {
    let (_, o) = doc.dereference(d.get(key).ok()?).ok()?;
    o.as_i64().ok()
}

/// Reads the pixels of a picture stream, or `None` for a kind that is
/// better left as it is.
pub(crate) fn read(doc: &Document, s: &Stream) -> Option<Raster> {
    let d = &s.dict;
    if d.get(b"ImageMask").and_then(Object::as_bool).unwrap_or(false) {
        return None;
    }
    if matches!(d.get(b"Mask"), Ok(Object::Array(_))) {
        // Colour-key masking needs the exact colours, which JPEG changes.
        return None;
    }
    if int(doc, d, b"SMaskInData").unwrap_or(0) != 0 {
        return None;
    }
    let w = u32::try_from(int(doc, d, b"Width")?).ok().filter(|w| (1..=60000).contains(w))?;
    let h = u32::try_from(int(doc, d, b"Height")?).ok().filter(|h| (1..=60000).contains(h))?;
    let bpc = int(doc, d, b"BitsPerComponent").unwrap_or(8);
    let n = components(doc, d.get(b"ColorSpace").ok()?)?;
    let invert = match d.get(b"Decode").ok().and_then(|o| doc.dereference(o).ok()).map(|(_, o)| o) {
        None => false,
        Some(o) => {
            let a: Vec<f32> = o.as_array().ok()?.iter().map(|o| o.as_float().ok()).collect::<Option<_>>()?;
            let normal: Vec<f32> = (0..n).flat_map(|_| [0.0, 1.0]).collect();
            if a == normal {
                false
            } else if n == 1 && a == [1.0, 0.0] {
                true
            } else {
                return None;
            }
        }
    };
    let filters: Vec<&[u8]> = s.filters().unwrap_or_default();
    let pixels = (w as usize) * (h as usize);
    let (mut data, bilevel) = if filters.last() == Some(&b"DCTDecode".as_slice()) {
        if filters.len() != 1 || bpc != 8 {
            return None;
        }
        let img = image::load_from_memory_with_format(&s.content, image::ImageFormat::Jpeg).ok()?;
        if img.width() != w || img.height() != h {
            return None;
        }
        let data = if n == 1 { img.to_luma8().into_raw() } else { img.to_rgb8().into_raw() };
        (data, false)
    } else if filters.iter().all(|f| matches!(*f, b"FlateDecode" | b"Fl" | b"LZWDecode" | b"LZW" | b"ASCII85Decode" | b"A85")) {
        let raw = if filters.is_empty() { s.content.clone() } else { s.decompressed_content().ok()? };
        match bpc {
            8 => {
                let len = pixels * n as usize;
                if raw.len() < len {
                    return None;
                }
                (raw[..len].to_vec(), false)
            }
            16 => {
                let len = pixels * n as usize * 2;
                if raw.len() < len {
                    return None;
                }
                (raw[..len].iter().step_by(2).copied().collect(), false)
            }
            1 if n == 1 => {
                let row = (w as usize).div_ceil(8);
                if raw.len() < row * h as usize {
                    return None;
                }
                let mut out = Vec::with_capacity(pixels);
                for y in 0..h as usize {
                    let line = &raw[y * row..(y + 1) * row];
                    for x in 0..w as usize {
                        out.push(if line[x / 8] & (0x80 >> (x % 8)) != 0 { 255 } else { 0 });
                    }
                }
                (out, true)
            }
            _ => return None,
        }
    } else {
        // CCITT, JBIG2 and JPEG 2000 are already compact.
        return None;
    };
    if invert {
        for v in &mut data {
            *v = 255 - *v;
        }
    }
    Some(Raster { w, h, n, data, bilevel })
}

/// Whether a colour picture has no real colour: nearly every pixel has
/// its three channels within a small range of each other.
pub(crate) fn greyish(r: &Raster) -> bool {
    if r.n != 3 {
        return true;
    }
    let pixels = r.data.len() / 3;
    let step = (pixels / 400_000).max(1);
    let mut coloured = 0usize;
    let mut seen = 0usize;
    for p in r.data.as_chunks::<3>().0.iter().step_by(step) {
        let hi = p[0].max(p[1]).max(p[2]);
        let lo = p[0].min(p[1]).min(p[2]);
        if hi - lo > 28 {
            coloured += 1;
        }
        seen += 1;
    }
    coloured * 1000 <= seen * 3
}

fn to_grey(r: &Raster) -> Vec<u8> {
    if r.n == 1 {
        return r.data.clone();
    }
    r.data
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| ((p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114 + 500) / 1000) as u8)
        .collect()
}

/// The new size for a picture shown at `u` and stored at `dpi`, or the
/// old size when it isn't larger than needed.
fn target_size(r: &Raster, u: &Use, dpi: f32) -> (u32, u32) {
    let need_w = u.w_pt / 72.0 * dpi;
    let need_h = u.h_pt / 72.0 * dpi;
    let scale = (need_w / r.w as f32).max(need_h / r.h as f32);
    if !scale.is_finite() || scale >= 0.9 {
        return (r.w, r.h);
    }
    (((r.w as f32 * scale).round() as u32).max(1), ((r.h as f32 * scale).round() as u32).max(1))
}

fn resize_grey(data: Vec<u8>, w: u32, h: u32, nw: u32, nh: u32) -> Vec<u8> {
    if (nw, nh) == (w, h) {
        return data;
    }
    let img: GrayImage = ImageBuffer::from_raw(w, h, data).expect("sized");
    image::imageops::resize(&img, nw, nh, FilterType::CatmullRom).into_raw()
}

fn resize_rgb(data: Vec<u8>, w: u32, h: u32, nw: u32, nh: u32) -> Vec<u8> {
    if (nw, nh) == (w, h) {
        return data;
    }
    let img: RgbImage = ImageBuffer::from_raw(w, h, data).expect("sized");
    image::imageops::resize(&img, nw, nh, FilterType::CatmullRom).into_raw()
}

fn jpeg(data: &[u8], w: u32, h: u32, n: u8, quality: u8) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let kind = if n == 1 { image::ExtendedColorType::L8 } else { image::ExtendedColorType::Rgb8 };
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.clamp(1, 100)).encode(data, w, h, kind).ok()?;
    Some(out)
}

/// The threshold that best splits a picture into ink and paper (Otsu's
/// method).
pub(crate) fn otsu(grey: &[u8]) -> u8 {
    let mut hist = [0u64; 256];
    for &v in grey {
        hist[v as usize] += 1;
    }
    let total = grey.len() as f64;
    let sum: f64 = hist.iter().enumerate().map(|(i, &c)| i as f64 * c as f64).sum();
    let (mut sum_b, mut w_b, mut best, mut best_t) = (0.0, 0.0, -1.0, 128u8);
    for (t, &c) in hist.iter().enumerate() {
        w_b += c as f64;
        if w_b == 0.0 {
            continue;
        }
        let w_f = total - w_b;
        if w_f == 0.0 {
            break;
        }
        sum_b += t as f64 * c as f64;
        let m_b = sum_b / w_b;
        let m_f = (sum - sum_b) / w_f;
        let between = w_b * w_f * (m_b - m_f) * (m_b - m_f);
        if between > best {
            best = between;
            best_t = t as u8;
        }
    }
    best_t
}

/// CCITT Group 4 for a one-bit picture; `ink[i]` is true for black.
pub(crate) fn g4(ink: &[bool], w: u32, h: u32) -> Option<Vec<u8>> {
    let w16 = u16::try_from(w).ok()?;
    let mut enc = fax::encoder::Encoder::new(fax::VecWriter::new());
    for y in 0..h as usize {
        let line = &ink[y * w as usize..(y + 1) * w as usize];
        enc.encode_line(line.iter().map(|&b| if b { fax::Color::Black } else { fax::Color::White }), w16).ok()?;
    }
    Some(enc.finish().ok()?.finish())
}

/// What a picture becomes.
enum Kind {
    Grey,
    Colour,
    BlackWhite,
}

/// Stores a picture again, smaller, or returns `None` to keep it.
pub(crate) fn recompress(doc: &Document, s: &Stream, u: &Use, o: &Options) -> Option<Stream> {
    if s.content.len() < MIN_BYTES || u.w_pt <= 0.0 || u.h_pt <= 0.0 {
        return None;
    }
    let r = read(doc, s)?;
    let kind = if r.bilevel {
        Kind::BlackWhite
    } else {
        match o.colour {
            Colour::BlackWhite if u.page_share >= 0.3 => Kind::BlackWhite,
            Colour::Grey => Kind::Grey,
            Colour::Keep if r.n == 3 => Kind::Colour,
            Colour::Keep => Kind::Grey,
            Colour::Auto | Colour::BlackWhite => {
                if greyish(&r) {
                    Kind::Grey
                } else {
                    Kind::Colour
                }
            }
        }
    };
    let mut d = s.dict.clone();
    for key in [b"Filter".as_slice(), b"DecodeParms", b"Decode", b"Length", b"DL"] {
        d.remove(key);
    }
    let content = match kind {
        Kind::BlackWhite => {
            // A picture that was one bit already keeps its size; a grey or
            // colour scan is sampled at the black-and-white resolution.
            let (nw, nh) = if r.bilevel { (r.w, r.h) } else { target_size(&r, u, o.bilevel_dpi()) };
            let grey = resize_grey(to_grey(&r), r.w, r.h, nw, nh);
            let t = if r.bilevel { 127 } else { otsu(&grey) };
            let ink: Vec<bool> = grey.iter().map(|&v| v <= t).collect();
            let data = g4(&ink, nw, nh)?;
            d.set("Width", nw as i64);
            d.set("Height", nh as i64);
            d.set("BitsPerComponent", 1);
            d.set("ColorSpace", Object::Name(b"DeviceGray".to_vec()));
            d.set("Filter", Object::Name(b"CCITTFaxDecode".to_vec()));
            let mut parms = Dictionary::new();
            parms.set("K", -1);
            parms.set("Columns", nw as i64);
            parms.set("Rows", nh as i64);
            d.set("DecodeParms", parms);
            data
        }
        Kind::Grey | Kind::Colour => {
            let (nw, nh) = target_size(&r, u, o.dpi);
            let colour = matches!(kind, Kind::Colour) && r.n == 3;
            let (n, data) = if colour { (3, resize_rgb(r.data.clone(), r.w, r.h, nw, nh)) } else { (1, resize_grey(to_grey(&r), r.w, r.h, nw, nh)) };
            let data = jpeg(&data, nw, nh, n, o.quality)?;
            d.set("Width", nw as i64);
            d.set("Height", nh as i64);
            d.set("BitsPerComponent", 8);
            if n != r.n {
                d.set("ColorSpace", Object::Name(b"DeviceGray".to_vec()));
            }
            d.set("Filter", Object::Name(b"DCTDecode".to_vec()));
            data
        }
    };
    if content.len() as f64 > s.content.len() as f64 * MUST_SAVE {
        return None;
    }
    Some(Stream::new(d, content).with_compression(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn otsu_splits_ink_from_paper() {
        let mut v = vec![20u8; 300];
        v.extend(std::iter::repeat_n(235u8, 700));
        let t = otsu(&v);
        assert!((20..235).contains(&t), "{t}");
    }

    #[test]
    fn group4_decodes_back() {
        let (w, h) = (37u32, 9u32);
        let ink: Vec<bool> = (0..w * h).map(|i| (i % w) % 5 == 0 || (i / w) == 4).collect();
        let data = g4(&ink, w, h).unwrap();
        let mut back = Vec::new();
        fax::decoder::decode_g4(data.into_iter(), w as u16, Some(h as u16), |t| {
            back.extend(fax::decoder::pels(t, w as u16).map(|c| c == fax::Color::Black));
        })
        .unwrap();
        assert_eq!(back, ink);
    }
}
