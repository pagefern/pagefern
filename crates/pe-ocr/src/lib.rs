//! Reads the words in a picture of a page, offline, and turns them into an
//! invisible text layer ([`pe_render::EditOp::AddHiddenText`]) so a scanned
//! page can be searched, selected and copied.
//!
//! The reader is PaddleOCR's PP-OCRv4 mobile pair (a DBNet model that finds
//! lines of text and an SVTR/CTC model that reads them, Latin letters,
//! digits, punctuation and Chinese), run by the pure-Rust `tract` engine
//! through `pure-onnx-ocr`. The models are built into the program, so
//! nothing is downloaded and nothing leaves the computer. See
//! `models/README.md` for where they come from.

use pe_render::{EditOp, HiddenLine, RgbaImage};
use pure_onnx_ocr::crop::{crop_quad, min_area_quad_from_points};
use pure_onnx_ocr::{
    DetInferenceSession, DetPolygonUnclipper, DetPostProcessor, DetPreProcessor, OcrEngineConfig, RecDictionary, RecInferenceSession,
    RecPreProcessor,
};

const DET_MODEL: &[u8] = include_bytes!("../models/det.onnx");
const REC_MODEL: &[u8] = include_bytes!("../models/rec.onnx");
const KEYS: &str = include_str!("../models/keys.txt");

/// Resolution pages are read at. The models read 200 dpi scans well; more
/// costs time and helps little.
pub const DPI: f32 = 200.0;
/// The longest side of the picture read, in pixels, whatever the page size.
pub const MAX_SIDE: f32 = 3000.0;
/// Lines read with less confidence than this are left out: they are mostly
/// specks, stamps and pictures taken for words.
pub const MIN_CONFIDENCE: f32 = 0.5;
/// A run of blank columns at least this share of a line's height, between
/// two letters, is a gap between words. The reader sometimes runs words
/// together; the picture shows where they part.
const WORD_GAP: f32 = 0.24;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not start the text reader: {0}")]
    Start(String),
    #[error("could not read the page: {0}")]
    Read(String),
}

/// One line of text found in a picture: its words, its corners in pixels
/// (top-left, top-right, bottom-right, bottom-left, as the line runs) and
/// how sure the reader is (0 to 1).
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub text: String,
    pub quad: [(f32, f32); 4],
    pub confidence: f32,
    /// The words of the line, with where each starts and ends as shares of
    /// the line's length (0 at its start, 1 at its end).
    pub words: Vec<Word>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Word {
    pub text: String,
    pub from: f32,
    pub to: f32,
}

/// The text reader. Starting one takes a fraction of a second; keep it for
/// all the pages of a document. It can be moved to another thread.
pub struct Reader {
    det_pre: DetPreProcessor,
    det: DetInferenceSession,
    det_post: DetPostProcessor,
    unclip: DetPolygonUnclipper,
    rec_pre: RecPreProcessor,
    rec: RecInferenceSession,
    dict: RecDictionary,
}

impl Reader {
    pub fn new() -> Result<Self, Error> {
        let start = |e: &dyn std::fmt::Display| Error::Start(e.to_string());
        let cfg = OcrEngineConfig::default();
        let threads = pure_onnx_ocr::default_inference_threads();
        let mut det = DetInferenceSession::from_bytes(DET_MODEL).map_err(|e| start(&e))?;
        det.set_inference_threads(threads);
        let mut rec = RecInferenceSession::from_bytes_with_input_height(REC_MODEL, cfg.rec_preprocessor.target_height).map_err(|e| start(&e))?;
        rec.set_inference_threads(threads);
        let dict = RecDictionary::from_text(KEYS).map_err(|e| start(&e))?.with_space_char();
        Ok(Reader {
            det_pre: DetPreProcessor::new(cfg.det_preprocessor),
            det,
            det_post: DetPostProcessor::new(cfg.det_postprocessor),
            unclip: DetPolygonUnclipper::new(cfg.det_unclipper),
            rec_pre: RecPreProcessor::new(cfg.rec_preprocessor),
            rec,
            dict,
        })
    }

    /// The lines of text in `img`, top to bottom.
    pub fn read(&self, img: &image::DynamicImage) -> Result<Vec<Line>, Error> {
        let read = |e: &dyn std::fmt::Display| Error::Read(e.to_string());
        // Find the lines (PaddleOCR's DBNet steps, as pure-onnx-ocr runs them).
        let pre = self.det_pre.process(img).map_err(|e| read(&e))?;
        let found = self.det.run(&pre).map_err(|e| read(&e))?;
        let boxes = self.det_post.db_boxes(&found.probability_map, &self.unclip).map_err(|e| read(&e))?;
        let (sx, sy) = pre.inverse_scale();
        let (w, h) = (img.width() as f64, img.height() as f64);
        let rgb = img.to_rgb8();
        let mut lines = Vec::new();
        for b in boxes {
            let pts: Vec<(f64, f64)> = b.quad.iter().map(|&(x, y)| ((x * sx).round().clamp(0.0, w), (y * sy).round().clamp(0.0, h))).collect();
            let Some(quad) = min_area_quad_from_points(&pts) else { continue };
            let Some(crop) = crop_quad(&rgb, &quad) else { continue };
            // Then read each one.
            let Some((words, confidence)) = self.read_line(&crop)? else { continue };
            let text = words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ");
            let quad = quad.map(|(x, y)| (x as f32, y as f32));
            lines.push(Line { text, quad, confidence, words });
        }
        lines.sort_by(|a, b| {
            let (ay, by) = (a.quad[0].1.min(a.quad[1].1), b.quad[0].1.min(b.quad[1].1));
            ay.total_cmp(&by).then(a.quad[0].0.total_cmp(&b.quad[0].0))
        });
        Ok(lines)
    }

    /// Reads one line cut out of the page: its words and how sure the
    /// reader is, or `None` when it holds nothing readable.
    fn read_line(&self, crop: &image::RgbImage) -> Result<Option<(Vec<Word>, f32)>, Error> {
        let read = |e: &dyn std::fmt::Display| Error::Read(e.to_string());
        let batch = self.rec_pre.process_images(std::slice::from_ref(crop)).map_err(|e| read(&e))?;
        let out = self.rec.run(&batch).map_err(|e| read(&e))?;
        let shape = out.logits.shape();
        let (steps, classes) = (shape[1], shape[2]);
        let valid = out.valid_timesteps.first().copied().unwrap_or(steps).min(steps);
        if steps == 0 || valid == 0 || batch.valid_widths.first().is_none_or(|&v| v == 0) {
            return Ok(None);
        }
        // Where a time step falls in the crop, in its pixels.
        let step_px = batch.max_width as f32 / steps as f32 * crop.width() as f32 / batch.valid_widths[0] as f32;
        // Greedy CTC decoding that also keeps where each letter was seen.
        let mut letters: Vec<Letter> = Vec::new();
        let mut prev = 0usize;
        for t in 0..valid {
            let row: Vec<f32> = (0..classes).map(|c| out.logits[[0, t, c]]).collect();
            let (best, prob) = best_class(&row);
            if best != 0 && best != prev {
                if let Some(token) = self.dict.token(best) {
                    letters.push(Letter { text: token.to_string(), first: t, last: t, prob });
                }
            } else if best != 0
                && best == prev
                && let Some(l) = letters.last_mut()
            {
                l.last = t;
                l.prob = l.prob.max(prob);
            }
            prev = best;
        }
        let confidence = if letters.is_empty() { 0.0 } else { letters.iter().map(|l| l.prob).sum::<f32>() / letters.len() as f32 };
        let ink = ink_columns(crop);
        let at = |t: usize| (((t as f32 + 0.5) * step_px) as usize).min(ink.len().saturating_sub(1));
        // Split into words: where the reader put a space, or where the
        // picture shows a clear gap between two letters.
        let min_gap = (crop.height() as f32 * WORD_GAP).max(2.0) as usize;
        let mut cuts: Vec<usize> = Vec::new(); // a column between two words
        let mut groups: Vec<Vec<&Letter>> = vec![Vec::new()];
        let mut space_pending = false;
        for l in &letters {
            if l.text.trim().is_empty() {
                space_pending = true;
                continue;
            }
            let group = groups.last_mut().expect("there is always a group");
            if let Some(p) = group.last() {
                let (a, b) = (at(p.last), at(l.first));
                let gap = blank_run(&ink, a, b);
                if space_pending || gap.is_some_and(|(_, len)| len >= min_gap) {
                    cuts.push(gap.map_or((a + b) / 2, |(start, len)| start + len / 2));
                    groups.push(Vec::new());
                }
            }
            space_pending = false;
            groups.last_mut().expect("there is always a group").push(l);
        }
        let width = crop.width().max(1) as usize;
        let words: Vec<Word> = groups
            .iter()
            .enumerate()
            .filter(|(_, g)| !g.is_empty())
            .map(|(i, g)| {
                let left = if i == 0 { 0 } else { cuts[i - 1] };
                let right = cuts.get(i).copied().unwrap_or(width);
                // The word reaches from its first inked column to its last.
                let from = (left..right.min(ink.len())).find(|&x| ink[x]).unwrap_or(left);
                let to = (left..right.min(ink.len())).rev().find(|&x| ink[x]).map_or(right, |x| x + 1);
                Word { text: g.iter().map(|l| l.text.as_str()).collect(), from: from as f32 / width as f32, to: to as f32 / width as f32 }
            })
            .filter(|w| !w.text.trim().is_empty() && w.to > w.from)
            .collect();
        Ok((!words.is_empty()).then_some((words, confidence)))
    }

    /// The lines of text in a page rendered by `pe-render`.
    pub fn read_rendered(&self, img: &RgbaImage) -> Result<Vec<Line>, Error> {
        let buf = image::RgbaImage::from_raw(img.width, img.height, img.pixels.clone())
            .ok_or_else(|| Error::Read("the picture's size doesn't match its pixels".into()))?;
        self.read(&image::DynamicImage::ImageRgba8(buf))
    }
}

/// One letter the reader saw, with the first and last time steps it showed.
struct Letter {
    text: String,
    first: usize,
    last: usize,
    prob: f32,
}

/// The likeliest class in one time step and how likely it is. The model may
/// give scores or probabilities; scores are turned into probabilities.
fn best_class(row: &[f32]) -> (usize, f32) {
    let (mut best, mut top) = (0, f32::NEG_INFINITY);
    for (i, &v) in row.iter().enumerate() {
        if v > top {
            (best, top) = (i, v);
        }
    }
    let sum: f32 = row.iter().sum();
    let is_prob = row.iter().all(|v| (0.0..=1.0).contains(v)) && (sum - 1.0).abs() < 0.05;
    if is_prob {
        return (best, top);
    }
    let denom: f32 = row.iter().map(|v| (v - top).exp()).sum();
    (best, 1.0 / denom.max(1.0))
}

/// Which columns of a line's picture hold ink: any pixel darker than half
/// way between the paper and the darkest marks.
fn ink_columns(img: &image::RgbImage) -> Vec<bool> {
    let (w, h) = (img.width() as usize, img.height() as usize);
    let luma: Vec<u8> = img.pixels().map(|p| ((p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114) / 1000) as u8).collect();
    if luma.is_empty() {
        return vec![false; w];
    }
    let mut sorted = luma.clone();
    sorted.sort_unstable();
    let dark = sorted[sorted.len() / 50] as u32;
    let paper = sorted[sorted.len() * 9 / 10] as u32;
    if paper <= dark + 40 {
        // Too little contrast to tell ink from paper: no gaps to find.
        return vec![true; w];
    }
    let cut = ((dark + paper) / 2) as u8;
    (0..w).map(|x| (0..h).any(|y| luma[y * w + x] < cut)).collect()
}

/// The longest run of blank columns strictly between columns `a` and `b`,
/// as (first column, length).
fn blank_run(ink: &[bool], a: usize, b: usize) -> Option<(usize, usize)> {
    let (mut best, mut run_start) = (None::<(usize, usize)>, None::<usize>);
    for (x, &inked) in ink.iter().enumerate().take(b).skip(a + 1) {
        if !inked {
            let s = *run_start.get_or_insert(x);
            let len = x + 1 - s;
            if best.is_none_or(|(_, l)| len > l) {
                best = Some((s, len));
            }
        } else {
            run_start = None;
        }
    }
    best
}

/// Pixels per point to render a page of `width` × `height` points at, for
/// reading: [`DPI`], or less for a page so big that its longest side would
/// pass [`MAX_SIDE`].
pub fn scale_for(width: f32, height: f32) -> f32 {
    let want = DPI / 72.0;
    let longest = width.max(height).max(1.0);
    want.min(MAX_SIDE / longest)
}

/// Whether a page already has text of its own (more than a few letters),
/// so there is nothing to read.
pub fn has_text(page_text: &str) -> bool {
    page_text.chars().filter(|c| c.is_alphanumeric()).count() >= 3
}

/// `lines` read from a page rendered at `scale` pixels per point, as boxes
/// on the page for [`EditOp::AddHiddenText`]. Lines read with less than
/// [`MIN_CONFIDENCE`] are left out.
pub fn hidden_lines(lines: &[Line], scale: f32) -> Vec<HiddenLine> {
    let dist = |a: (f32, f32), b: (f32, f32)| ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt();
    let mut out = Vec::new();
    for l in lines.iter().filter(|l| l.confidence >= MIN_CONFIDENCE) {
        let [tl, tr, br, bl] = l.quad;
        let width = (dist(tl, tr) + dist(bl, br)) / 2.0;
        let height = (dist(tl, bl) + dist(tr, br)) / 2.0;
        if width < 1.0 || height < 1.0 {
            continue;
        }
        let angle = ((tr.1 - tl.1) + (br.1 - bl.1)).atan2((tr.0 - tl.0) + (br.0 - bl.0));
        let whole = [Word { text: l.text.clone(), from: 0.0, to: 1.0 }];
        let words = if l.words.is_empty() { &whole[..] } else { &l.words[..] };
        for w in words {
            // Each word as its own box, where it sits along the line.
            let start = (tl.0 + (tr.0 - tl.0) * w.from, tl.1 + (tr.1 - tl.1) * w.from);
            let len = width * (w.to - w.from);
            if len < 0.5 {
                continue;
            }
            out.push(HiddenLine { text: w.text.clone(), x: start.0 / scale, y: start.1 / scale, width: len / scale, height: height / scale, angle });
        }
    }
    out
}

/// The edit that adds what was read on `page`, or `None` when nothing was.
pub fn text_layer(page: usize, lines: &[Line], scale: f32) -> Option<EditOp> {
    let lines = hidden_lines(lines, scale);
    (!lines.is_empty()).then_some(EditOp::AddHiddenText { page, lines })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, quad: [(f32, f32); 4], confidence: f32) -> Line {
        Line { text: text.into(), quad, confidence, words: Vec::new() }
    }

    #[test]
    fn boxes_become_points_on_the_page() {
        let l = line("Hello world", [(200.0, 100.0), (600.0, 100.0), (600.0, 150.0), (200.0, 150.0)], 0.99);
        let h = hidden_lines(&[l], 2.0);
        assert_eq!(h.len(), 1);
        let h = &h[0];
        assert_eq!((h.x, h.y, h.width, h.height), (100.0, 50.0, 200.0, 25.0));
        assert!(h.angle.abs() < 1e-6);
    }

    #[test]
    fn slanted_lines_keep_their_slant() {
        // Ten pixels down over a hundred across: about 5.7 degrees clockwise.
        let l = line("tilted", [(0.0, 0.0), (100.0, 10.0), (97.0, 40.0), (-3.0, 30.0)], 0.9);
        let h = &hidden_lines(&[l], 1.0)[0];
        assert!((h.angle - (10.0f32).atan2(100.0)).abs() < 1e-4);
    }

    #[test]
    fn unsure_and_empty_reads_are_dropped() {
        let q = [(0.0, 0.0), (50.0, 0.0), (50.0, 10.0), (0.0, 10.0)];
        assert!(text_layer(0, &[line("smudge", q, 0.2)], 1.0).is_none());
        assert!(text_layer(3, &[line("word", q, 0.8)], 1.0).is_some_and(|op| matches!(op, EditOp::AddHiddenText { page: 3, .. })));
    }

    #[test]
    fn pages_with_text_are_skipped() {
        assert!(!has_text("  \n 1 "));
        assert!(has_text("Invoice 42"));
    }

    #[test]
    fn big_pages_are_read_smaller() {
        assert!((scale_for(612.0, 792.0) - 200.0 / 72.0).abs() < 1e-6);
        assert!((scale_for(2384.0, 3370.0) * 3370.0 - MAX_SIDE).abs() < 0.5);
    }

    #[test]
    fn words_get_their_own_boxes() {
        let mut l = line("Hello world", [(0.0, 0.0), (400.0, 0.0), (400.0, 40.0), (0.0, 40.0)], 0.99);
        l.words = vec![Word { text: "Hello".into(), from: 0.0, to: 0.4 }, Word { text: "world".into(), from: 0.5, to: 1.0 }];
        let h = hidden_lines(&[l], 2.0);
        assert_eq!(h.iter().map(|h| (h.text.as_str(), h.x, h.width)).collect::<Vec<_>>(), vec![("Hello", 0.0, 80.0), ("world", 100.0, 100.0)]);
    }

    #[test]
    fn gaps_between_letters_are_found_in_the_picture() {
        let ink = [true, true, false, false, false, true, false, true];
        assert_eq!(blank_run(&ink, 0, 7), Some((2, 3)));
        assert_eq!(blank_run(&ink, 4, 6), None);
        let mut img = image::RgbImage::from_pixel(6, 3, image::Rgb([250, 250, 250]));
        img.put_pixel(1, 1, image::Rgb([10, 10, 10]));
        img.put_pixel(4, 0, image::Rgb([30, 30, 30]));
        assert_eq!(ink_columns(&img), vec![false, true, false, false, true, false]);
    }

    #[test]
    fn scores_become_probabilities() {
        assert_eq!(best_class(&[0.1, 0.7, 0.2]), (1, 0.7));
        let (i, p) = best_class(&[0.0, 5.0, 0.0]);
        assert_eq!(i, 1);
        assert!(p > 0.98 && p < 1.0);
    }

    #[test]
    fn the_built_in_models_load() {
        // Reading real pages is tested in tests/read.rs.
        assert!(Reader::new().is_ok());
    }
}
