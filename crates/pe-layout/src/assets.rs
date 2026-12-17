//! Pictures and letterhead PDFs: where they come from is the caller's
//! business (bundle, folders, data: URIs, allowed hosts); this module
//! decodes pictures and keeps their size.

use std::sync::Arc;

/// Picture pixels, ready to store in a PDF.
#[derive(Clone, PartialEq)]
pub enum Pixels {
    /// A JPEG file stored as it is; `gray` for one channel.
    Jpeg { data: Vec<u8>, gray: bool },
    /// 8-bit RGB (or gray) samples, row by row, and an optional alpha channel.
    Raw { samples: Vec<u8>, gray: bool, alpha: Option<Vec<u8>> },
}

impl std::fmt::Debug for Pixels {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Pixels::Jpeg { data, .. } => write!(f, "Jpeg({} bytes)", data.len()),
            Pixels::Raw { samples, alpha, .. } => write!(f, "Raw({} bytes, alpha {})", samples.len(), alpha.is_some()),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ImageData {
    pub width: u32,
    pub height: u32,
    pub pixels: Pixels,
}

/// Largest picture accepted, in pixels.
pub const MAX_PIXELS: u64 = 40_000_000;

/// Reads a PNG or JPEG file.
pub fn decode_image(bytes: &[u8]) -> Result<ImageData, String> {
    use image::ImageDecoder;
    let format = image::guess_format(bytes).map_err(|_| "is not a PNG or JPEG picture".to_owned())?;
    let cursor = std::io::Cursor::new(bytes);
    let (w, h, color) = match format {
        image::ImageFormat::Png => {
            let d = image::codecs::png::PngDecoder::new(cursor).map_err(|e| format!("could not read the PNG picture ({e})"))?;
            let (w, h) = d.dimensions();
            (w, h, d.color_type())
        }
        image::ImageFormat::Jpeg => {
            let d = image::codecs::jpeg::JpegDecoder::new(cursor).map_err(|e| format!("could not read the JPEG picture ({e})"))?;
            let (w, h) = d.dimensions();
            (w, h, d.color_type())
        }
        _ => return Err("is not a PNG or JPEG picture".into()),
    };
    if w as u64 * h as u64 > MAX_PIXELS {
        return Err(format!("is {w} × {h} pixels, more than the 40 megapixels allowed"));
    }
    if w == 0 || h == 0 {
        return Err("is empty".into());
    }
    if format == image::ImageFormat::Jpeg && matches!(color, image::ColorType::L8 | image::ColorType::Rgb8) {
        return Ok(ImageData { width: w, height: h, pixels: Pixels::Jpeg { data: bytes.to_vec(), gray: color == image::ColorType::L8 } });
    }
    let img = image::load_from_memory_with_format(bytes, format).map_err(|e| format!("could not read the picture ({e})"))?;
    let has_alpha = color.has_alpha();
    let gray = !color.has_color();
    let (samples, alpha) = if gray {
        let la = img.to_luma_alpha8();
        let s: Vec<u8> = la.pixels().map(|p| p.0[0]).collect();
        let a: Vec<u8> = la.pixels().map(|p| p.0[1]).collect();
        (s, a)
    } else {
        let rgba = img.to_rgba8();
        let mut s = Vec::with_capacity((w * h * 3) as usize);
        let mut a = Vec::with_capacity((w * h) as usize);
        for p in rgba.pixels() {
            s.extend_from_slice(&p.0[..3]);
            a.push(p.0[3]);
        }
        (s, a)
    };
    let alpha = if has_alpha && alpha.iter().any(|&v| v != 255) { Some(alpha) } else { None };
    Ok(ImageData { width: w, height: h, pixels: Pixels::Raw { samples, gray, alpha } })
}

/// Where pictures and letterhead PDFs come from.
pub trait Assets {
    /// The picture named by `src` (a bundle path, a data: URI, a URL...).
    /// The error says why it can't be had, for the message.
    fn image(&self, src: &str) -> Result<Arc<ImageData>, String>;
    /// The bytes of a PDF named by `src`.
    fn pdf(&self, src: &str) -> Result<Arc<Vec<u8>>, String>;
}

/// No pictures at all.
pub struct NoAssets;

impl Assets for NoAssets {
    fn image(&self, _: &str) -> Result<Arc<ImageData>, String> {
        Err("no pictures are available here".into())
    }
    fn pdf(&self, _: &str) -> Result<Arc<Vec<u8>>, String> {
        Err("no files are available here".into())
    }
}
