//! Where each picture is drawn: the page content is walked with its
//! transformation matrices, into form XObjects too.

use crate::ops::{self, Op};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::{HashMap, HashSet};

/// The largest size a picture is drawn at.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Use {
    /// Width of the picture's own x axis on the page, in points.
    pub w_pt: f32,
    /// Height, in points.
    pub h_pt: f32,
    /// The largest share of a page it covers, 0 to 1.
    pub page_share: f32,
}

#[derive(Default)]
pub(crate) struct Found {
    pub uses: HashMap<ObjectId, Use>,
    /// Pictures on pages whose content couldn't be read: their sizes there
    /// are unknown, so they are left alone.
    pub unsafe_ids: HashSet<ObjectId>,
}

type Matrix = [f32; 6];

const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// `m` applied first, then `n`.
fn mul(m: &Matrix, n: &Matrix) -> Matrix {
    [
        m[0] * n[0] + m[1] * n[2],
        m[0] * n[1] + m[1] * n[3],
        m[2] * n[0] + m[3] * n[2],
        m[2] * n[1] + m[3] * n[3],
        m[4] * n[0] + m[5] * n[2] + n[4],
        m[4] * n[1] + m[5] * n[3] + n[5],
    ]
}

fn number(doc: &Document, o: &Object) -> Option<f32> {
    let (_, o) = doc.dereference(o).ok()?;
    o.as_float().ok()
}

fn matrix(doc: &Document, o: Option<&Object>) -> Option<Matrix> {
    let (_, o) = doc.dereference(o?).ok()?;
    let a = o.as_array().ok()?;
    if a.len() != 6 {
        return None;
    }
    let mut m = [0.0; 6];
    for (v, o) in m.iter_mut().zip(a) {
        *v = number(doc, o)?;
    }
    Some(m)
}

fn dict<'a>(doc: &'a Document, o: &'a Object) -> Option<&'a Dictionary> {
    doc.dereference(o).ok()?.1.as_dict().ok()
}

/// A page attribute, looked up through the page tree if the page doesn't
/// have it.
fn inherited<'a>(doc: &'a Document, page: &'a Dictionary, key: &[u8]) -> Option<&'a Object> {
    let mut node = page;
    for _ in 0..32 {
        if let Ok(v) = node.get(key) {
            return Some(v);
        }
        node = dict(doc, node.get(b"Parent").ok()?)?;
    }
    None
}

fn page_area(doc: &Document, page: &Dictionary) -> f32 {
    let area = inherited(doc, page, b"MediaBox")
        .and_then(|o| doc.dereference(o).ok())
        .and_then(|(_, o)| o.as_array().ok())
        .and_then(|a| {
            let v: Option<Vec<f32>> = a.iter().map(|o| number(doc, o)).collect();
            v.filter(|v| v.len() == 4)
        })
        .map(|v| ((v[2] - v[0]) * (v[3] - v[1])).abs());
    area.filter(|a| *a > 1.0).unwrap_or(612.0 * 792.0)
}

fn stream_bytes(s: &lopdf::Stream) -> Option<Vec<u8>> {
    if s.dict.get(b"Filter").is_err() { Some(s.content.clone()) } else { s.decompressed_content().ok() }
}

struct Walker<'a> {
    doc: &'a Document,
    found: &'a mut Found,
    page_area: f32,
    /// Forms being walked, so a form that draws itself is not followed.
    stack: Vec<ObjectId>,
}

impl Walker<'_> {
    /// Walks one content stream. Returns false when it couldn't be read.
    fn walk(&mut self, content: &[u8], resources: Option<&Dictionary>, start: Matrix) -> bool {
        let Some(content) = ops::read(content) else { return false };
        let xobjects = resources.and_then(|r| r.get(b"XObject").ok()).and_then(|o| dict(self.doc, o));
        let mut ctm = start;
        let mut saved = Vec::new();
        let mut ok = true;
        for op in &content {
            match op {
                Op::Save => saved.push(ctm),
                Op::Restore => ctm = saved.pop().unwrap_or(start),
                Op::Transform(m) => ctm = mul(m, &ctm),
                Op::Draw(name) => {
                    let Some(Ok(Object::Reference(id))) = xobjects.map(|x| x.get(name)) else { continue };
                    let id = *id;
                    let Ok(Object::Stream(s)) = self.doc.get_object(id) else { continue };
                    match s.dict.get(b"Subtype").and_then(Object::as_name) {
                        Ok(b"Image") => {
                            let w = ctm[0].hypot(ctm[1]);
                            let h = ctm[2].hypot(ctm[3]);
                            let share = ((ctm[0] * ctm[3] - ctm[1] * ctm[2]).abs() / self.page_area).min(1.0);
                            let u = self.found.uses.entry(id).or_default();
                            u.w_pt = u.w_pt.max(w);
                            u.h_pt = u.h_pt.max(h);
                            u.page_share = u.page_share.max(share);
                        }
                        Ok(b"Form") if !self.stack.contains(&id) && self.stack.len() < 12 => {
                            let m = matrix(self.doc, s.dict.get(b"Matrix").ok()).unwrap_or(IDENTITY);
                            let form_res = s.dict.get(b"Resources").ok().and_then(|o| dict(self.doc, o)).or(resources);
                            let Some(bytes) = stream_bytes(s) else {
                                self.distrust(form_res);
                                continue;
                            };
                            self.stack.push(id);
                            if !self.walk(&bytes, form_res, mul(&m, &ctm)) {
                                self.distrust(form_res);
                                ok = false;
                            }
                            self.stack.pop();
                        }
                        _ => {}
                    }
                }
            }
        }
        ok
    }

    /// Marks every picture in `resources` (and in forms it lists) as one
    /// whose size is unknown.
    fn distrust(&mut self, resources: Option<&Dictionary>) {
        let mut seen = HashSet::new();
        let mut todo: Vec<&Dictionary> = resources.into_iter().collect();
        while let Some(res) = todo.pop() {
            let Some(xobjects) = res.get(b"XObject").ok().and_then(|o| dict(self.doc, o)) else { continue };
            for (_, o) in xobjects.iter() {
                let Ok(id) = o.as_reference() else { continue };
                if !seen.insert(id) {
                    continue;
                }
                let Ok(Object::Stream(s)) = self.doc.get_object(id) else { continue };
                match s.dict.get(b"Subtype").and_then(Object::as_name) {
                    Ok(b"Image") => {
                        self.found.unsafe_ids.insert(id);
                    }
                    Ok(b"Form") => {
                        if let Some(r) = s.dict.get(b"Resources").ok().and_then(|o| dict(self.doc, o)) {
                            todo.push(r);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

/// Finds every picture drawn on the pages and the largest size it is
/// drawn at.
pub(crate) fn find(doc: &Document) -> Found {
    let mut found = Found::default();
    for page_id in doc.get_pages().into_values() {
        let Ok(page) = doc.get_dictionary(page_id) else { continue };
        let resources = inherited(doc, page, b"Resources").and_then(|o| dict(doc, o));
        let area = page_area(doc, page);
        let mut w = Walker { doc, found: &mut found, page_area: area, stack: Vec::new() };
        let ok = match doc.get_page_content(page_id) {
            Ok(content) => w.walk(&content, resources, IDENTITY),
            Err(_) => false,
        };
        if !ok {
            w.distrust(resources);
        }
        // Pictures drawn by tiling patterns or by annotation appearances
        // aren't followed, so their sizes there are unknown.
        if let Some(patterns) = resources.and_then(|r| r.get(b"Pattern").ok()).and_then(|o| dict(doc, o)) {
            for (_, p) in patterns.iter() {
                if let Ok((_, Object::Stream(s))) = doc.dereference(p) {
                    w.distrust(s.dict.get(b"Resources").ok().and_then(|o| dict(doc, o)));
                }
            }
        }
        let annots = page.get(b"Annots").ok().and_then(|o| doc.dereference(o).ok()).and_then(|(_, o)| o.as_array().ok());
        for annot in annots.into_iter().flatten() {
            let Some(ap) = dict(doc, annot).and_then(|a| a.get(b"AP").ok()).and_then(|o| dict(doc, o)) else { continue };
            for (_, look) in ap.iter() {
                let mut streams = Vec::new();
                match doc.dereference(look) {
                    Ok((_, Object::Stream(s))) => streams.push(s),
                    Ok((_, Object::Dictionary(states))) => {
                        for (_, o) in states.iter() {
                            if let Ok((_, Object::Stream(s))) = doc.dereference(o) {
                                streams.push(s);
                            }
                        }
                    }
                    _ => {}
                }
                for s in streams {
                    w.distrust(s.dict.get(b"Resources").ok().and_then(|o| dict(doc, o)));
                }
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matrices_compose_in_pdf_order() {
        // Scale by 2, then move by (10, 20).
        let m = mul(&[2.0, 0.0, 0.0, 2.0, 0.0, 0.0], &[1.0, 0.0, 0.0, 1.0, 10.0, 20.0]);
        assert_eq!(m, [2.0, 0.0, 0.0, 2.0, 10.0, 20.0]);
        // Move, then scale: the move is scaled too.
        let m = mul(&[1.0, 0.0, 0.0, 1.0, 10.0, 20.0], &[2.0, 0.0, 0.0, 2.0, 0.0, 0.0]);
        assert_eq!(m, [2.0, 0.0, 0.0, 2.0, 20.0, 40.0]);
    }
}
