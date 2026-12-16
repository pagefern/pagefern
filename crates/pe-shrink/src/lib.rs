//! Makes scanned PDFs smaller.
//!
//! A scanned PDF is mostly pictures, often stored at a higher resolution
//! than the page needs or without lossy compression. [`shrink`] finds where
//! each picture is drawn on its pages, resamples it to the resolution it is
//! shown at (the preset's dots per inch), and stores it again:
//!
//! - photos and colour or grey scans as JPEG, turning colour pictures with no
//!   real colour into greyscale;
//! - one-bit (black and white) pictures, and in black-and-white mode whole
//!   page scans, as CCITT Group 4, the compact fax encoding every PDF reader
//!   understands.
//!
//! A picture is only replaced when the new copy is clearly smaller. Text,
//! vector drawing, fonts and forms are kept as they are; uncompressed
//! streams are compressed and unused objects dropped. The file is written in
//! full, so any digital signature in it no longer holds.

mod ops;
mod place;
mod raster;

use lopdf::{Document, Object};

/// What went wrong.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the file is encrypted; save a copy without a password first")]
    Encrypted,
    #[error("could not read the PDF: {0}")]
    Pdf(String),
}

impl From<lopdf::Error> for Error {
    fn from(e: lopdf::Error) -> Self {
        Error::Pdf(e.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// How colour is treated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Colour {
    /// Colour stays where there is colour; pictures that are grey anyway are
    /// stored as grey.
    #[default]
    Auto,
    /// Every picture keeps its colours.
    Keep,
    /// Every picture becomes greyscale.
    Grey,
    /// Page scans become pure black and white (best for typed or printed
    /// text); smaller pictures become greyscale.
    BlackWhite,
}

/// How hard to compress.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Preset {
    /// 300 dpi, JPEG quality 85: hard to tell from the original.
    HighQuality,
    /// 200 dpi, JPEG quality 72: sharp on screen and in print.
    #[default]
    Balanced,
    /// 150 dpi, JPEG quality 60: smallest, still easy to read.
    Small,
}

/// The settings for [`shrink`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// The resolution pictures are resampled to, in dots per inch of the
    /// size they are shown at. Pictures already at or below it keep theirs.
    pub dpi: f32,
    /// JPEG quality, 1 to 100.
    pub quality: u8,
    pub colour: Colour,
}

impl Options {
    pub fn preset(preset: Preset, colour: Colour) -> Options {
        let (dpi, quality) = match preset {
            Preset::HighQuality => (300.0, 85),
            Preset::Balanced => (200.0, 72),
            Preset::Small => (150.0, 60),
        };
        Options { dpi, quality, colour }
    }

    /// The resolution of black-and-white scans: higher than for grey, as
    /// one-bit pictures need it for clean letter edges and stay small.
    pub(crate) fn bilevel_dpi(&self) -> f32 {
        if self.dpi <= 160.0 { 200.0 } else { 300.0f32.max(self.dpi) }
    }
}

impl Default for Options {
    fn default() -> Self {
        Options::preset(Preset::default(), Colour::default())
    }
}

/// What [`shrink`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// File size before, in bytes.
    pub before: usize,
    /// File size after, in bytes. The same as `before` when the file
    /// couldn't be made smaller (the original bytes are returned then).
    pub after: usize,
    /// Pictures drawn on the pages.
    pub pictures: usize,
    /// Pictures stored again, smaller.
    pub changed: usize,
}

impl Report {
    /// How much smaller the file got, from 0 to 100.
    pub fn saved_percent(&self) -> f32 {
        if self.before == 0 || self.after >= self.before {
            0.0
        } else {
            (self.before - self.after) as f32 * 100.0 / self.before as f32
        }
    }
}

/// Makes `pdf` smaller. `progress` is called with (pictures done, pictures
/// in all) as the work goes on.
pub fn shrink(pdf: &[u8], opts: &Options, progress: &mut dyn FnMut(usize, usize)) -> Result<(Vec<u8>, Report)> {
    let mut doc = Document::load_mem(pdf)?;
    if doc.is_encrypted() || doc.trailer.get(b"Encrypt").is_ok() {
        return Err(Error::Encrypted);
    }
    let pages = doc.get_pages().len();
    let found = place::find(&doc);
    let mut ids: Vec<_> = found.uses.keys().copied().filter(|id| !found.unsafe_ids.contains(id)).collect();
    ids.sort();
    let total = ids.len();
    let mut report = Report { before: pdf.len(), after: pdf.len(), pictures: found.uses.len(), changed: 0 };
    for (i, id) in ids.iter().enumerate() {
        progress(i, total);
        let Ok(Object::Stream(stream)) = doc.get_object(*id) else { continue };
        if let Some(new) = raster::recompress(&doc, stream, &found.uses[id], opts) {
            doc.objects.insert(*id, Object::Stream(new));
            report.changed += 1;
        }
    }
    progress(total, total);
    // Embedded page thumbnails are left over from old software; readers
    // draw their own.
    for page in doc.get_pages().into_values() {
        if let Ok(Object::Dictionary(d)) = doc.get_object_mut(page) {
            d.remove(b"Thumb");
        }
    }
    doc.prune_objects();
    doc.compress();
    let mut out = Vec::with_capacity(pdf.len() / 2);
    doc.save_to(&mut out).map_err(|e| Error::Pdf(e.to_string()))?;
    // The copy must read back with every page.
    if Document::load_mem(&out).map(|d| d.get_pages().len()).ok() != Some(pages) {
        return Err(Error::Pdf("the smaller copy didn't read back with all its pages, so it was not kept".into()));
    }
    if out.len() >= pdf.len() {
        report.changed = 0;
        return Ok((pdf.to_vec(), report));
    }
    report.after = out.len();
    Ok((out, report))
}

/// Megabytes or kilobytes, for people.
pub fn human_size(bytes: usize) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{} KB", bytes.div_ceil(1024))
    }
}
