//! Adding a signature to a PDF as an incremental update: the original bytes
//! stay as they are, and new versions of the few objects that change
//! (the page's annotations, the form, the catalog) are appended after them
//! with a new cross-reference section.

use crate::appearance;
use crate::date::{format_pdf_date, format_readable, now_unix};
use crate::identity::{Identity, digest};
use crate::{Error, Result, cmsio};
use lopdf::{Dictionary, Document, Object, ObjectId, StringFormat};
use std::collections::BTreeMap;
use std::io::Write;

/// A corner of the page for a visible signature box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Corner {
    #[default]
    BottomRight,
    BottomLeft,
    TopRight,
    TopLeft,
}

/// Where the signature shows.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Placement {
    /// Nowhere: the signature is in the file but not drawn on a page.
    #[default]
    Invisible,
    /// A 200 × 56 point box in a corner of a page (0-based), 36 points in
    /// from its edges.
    Corner { page: usize, corner: Corner },
    /// A box on a page (0-based), in PDF points: left, bottom, right, top.
    Rect { page: usize, rect: [f32; 4] },
    /// An empty signature field already in the file, by its name.
    Field { name: String },
}

/// What goes into a signature besides the key.
#[derive(Clone, Debug, Default)]
pub struct SignOptions {
    pub reason: Option<String>,
    pub location: Option<String>,
    pub contact: Option<String>,
    pub placement: Placement,
    /// The signing time, seconds since 1970; now when `None`.
    pub time: Option<i64>,
    /// For a field already in the file: keep the field's own appearance
    /// rather than draw the signer's name, date and reason in it. PDF/A
    /// needs this, since the drawn text uses a font that isn't embedded.
    pub keep_appearance: bool,
}

/// The `/Contents` hex string is reserved at this many bytes more than the
/// certificates and signature need.
const CONTENTS_SLACK: usize = 6144;

/// Writes one object in PDF syntax.
fn write_object(out: &mut Vec<u8>, obj: &Object) {
    match obj {
        Object::Null => out.extend(b"null"),
        Object::Boolean(b) => out.extend(if *b { &b"true"[..] } else { &b"false"[..] }),
        Object::Integer(i) => out.extend(i.to_string().into_bytes()),
        Object::Real(r) => {
            let s = format!("{r:.4}");
            let s = s.trim_end_matches('0').trim_end_matches('.');
            out.extend(if s.is_empty() || s == "-" { "0" } else { s }.as_bytes());
        }
        Object::Name(n) => write_name(out, n),
        Object::String(s, StringFormat::Literal) => out.extend(appearance::literal(s)),
        Object::String(s, StringFormat::Hexadecimal) => {
            out.push(b'<');
            for b in s {
                out.extend(format!("{b:02X}").into_bytes());
            }
            out.push(b'>');
        }
        Object::Array(a) => {
            out.push(b'[');
            for (i, o) in a.iter().enumerate() {
                if i > 0 {
                    out.push(b' ');
                }
                write_object(out, o);
            }
            out.push(b']');
        }
        Object::Dictionary(d) => write_dict(out, d),
        Object::Stream(s) => {
            let mut dict = s.dict.clone();
            dict.set("Length", Object::Integer(s.content.len() as i64));
            write_dict(out, &dict);
            out.extend(b"\nstream\n");
            out.extend(&s.content);
            out.extend(b"\nendstream");
        }
        Object::Reference((n, g)) => out.extend(format!("{n} {g} R").into_bytes()),
    }
}

fn write_name(out: &mut Vec<u8>, n: &[u8]) {
    out.push(b'/');
    for &b in n {
        let regular = b.is_ascii_graphic() && !b"()<>[]{}/%#".contains(&b);
        if regular {
            out.push(b);
        } else {
            out.extend(format!("#{b:02X}").into_bytes());
        }
    }
}

fn write_dict(out: &mut Vec<u8>, d: &Dictionary) {
    out.extend(b"<<");
    for (k, v) in d.iter() {
        write_name(out, k);
        out.push(b' ');
        write_object(out, v);
    }
    out.extend(b">>");
}

/// A PDF text string: literal ASCII, or UTF-16 with a byte order mark.
fn text_string(s: &str) -> Object {
    if s.chars().all(|c| (' '..='~').contains(&c)) {
        Object::String(s.as_bytes().to_vec(), StringFormat::Literal)
    } else {
        let mut b = vec![0xfe, 0xff];
        for u in s.encode_utf16() {
            b.extend(u.to_be_bytes());
        }
        Object::String(b, StringFormat::Hexadecimal)
    }
}

/// The offset in the last `startxref` of `pdf`.
fn last_startxref(pdf: &[u8]) -> Result<usize> {
    let key = b"startxref";
    let at = pdf.windows(key.len()).rposition(|w| w == key).ok_or_else(|| Error::Pdf("no startxref".into()))?;
    let digits: String = pdf[at + key.len()..].iter().map(|b| *b as char).skip_while(|c| c.is_ascii_whitespace()).take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().map_err(|_| Error::Pdf("bad startxref".into()))
}

/// The box of a page (0-based) in points, following inherited values.
fn page_box(doc: &Document, page: ObjectId) -> [f32; 4] {
    let mut id = Some(page);
    let mut depth = 0;
    while let Some(cur) = id {
        let Ok(dict) = doc.get_dictionary(cur) else { break };
        for key in [&b"CropBox"[..], b"MediaBox"] {
            if let Ok(arr) = dict.get(key).and_then(|o| doc.dereference(o)).and_then(|(_, o)| o.as_array()) {
                let v: Vec<f32> = arr.iter().filter_map(|o| match o {
                    Object::Integer(i) => Some(*i as f32),
                    Object::Real(r) => Some(*r),
                    _ => None,
                }).collect();
                if v.len() == 4 {
                    return [v[0].min(v[2]), v[1].min(v[3]), v[0].max(v[2]), v[1].max(v[3])];
                }
            }
        }
        id = dict.get(b"Parent").and_then(|o| o.as_reference()).ok();
        depth += 1;
        if depth > 32 {
            break;
        }
    }
    [0.0, 0.0, 612.0, 792.0]
}

/// A PDF text string as text (UTF-16 with its byte order mark, or one
/// byte a letter).
fn pdf_text(b: &[u8]) -> String {
    match b.strip_prefix(&[0xFE, 0xFF]) {
        Some(u) => String::from_utf16_lossy(&u.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect::<Vec<_>>()),
        None => b.iter().map(|&c| c as char).collect(),
    }
}

/// The empty signature field called `name`: its object, its dictionary,
/// its page and its box (left, bottom, right, top).
fn find_field(doc: &Document, root: &Dictionary, name: &str) -> Result<(ObjectId, Dictionary, ObjectId, [f32; 4])> {
    let fields = root
        .get(b"AcroForm")
        .and_then(|o| doc.dereference(o))
        .and_then(|(_, o)| o.as_dict())
        .and_then(|f| f.get(b"Fields"))
        .and_then(|o| doc.dereference(o))
        .and_then(|(_, o)| o.as_array())
        .cloned()
        .unwrap_or_default();
    for f in &fields {
        let Ok(fid) = f.as_reference() else { continue };
        let Ok(d) = doc.get_dictionary(fid) else { continue };
        if d.get(b"T").and_then(|t| t.as_str()).map(pdf_text).ok().as_deref() != Some(name) {
            continue;
        }
        if d.get(b"FT").and_then(|o| o.as_name()).ok() != Some(&b"Sig"[..]) {
            return Err(Error::Pdf(format!("the field '{name}' is not a signature field")));
        }
        if d.has(b"V") {
            return Err(Error::Pdf(format!("the signature field '{name}' is already signed")));
        }
        if d.has(b"Kids") {
            return Err(Error::Pdf(format!("the signature field '{name}' shows on more than one page, which can't be signed yet")));
        }
        let page = match d.get(b"P").and_then(|o| o.as_reference()) {
            Ok(p) => p,
            Err(_) => *doc
                .get_pages()
                .values()
                .find(|p| {
                    doc.get_dictionary(**p)
                        .and_then(|pd| pd.get(b"Annots"))
                        .and_then(|o| doc.dereference(o))
                        .and_then(|(_, o)| o.as_array())
                        .is_ok_and(|a| a.iter().any(|o| o.as_reference().ok() == Some(fid)))
                })
                .ok_or_else(|| Error::Pdf(format!("the signature field '{name}' is on no page")))?,
        };
        let r: Vec<f32> = d.get(b"Rect").and_then(|o| o.as_array()).map(|a| a.iter().filter_map(|o| o.as_float().ok()).collect()).unwrap_or_default();
        let rect = if r.len() == 4 { [r[0].min(r[2]), r[1].min(r[3]), r[0].max(r[2]), r[1].max(r[3])] } else { [0.0; 4] };
        return Ok((fid, d.clone(), page, rect));
    }
    Err(Error::Pdf(format!("the file has no signature field called '{name}'")))
}

/// Names of the fields at the top of the form, to pick a new one.
fn field_names(doc: &Document, fields: &[Object]) -> Vec<Vec<u8>> {
    fields
        .iter()
        .filter_map(|f| doc.dereference(f).ok())
        .filter_map(|(_, o)| o.as_dict().ok())
        .filter_map(|d| d.get(b"T").ok().and_then(|t| t.as_str().ok()).map(|t| t.to_vec()))
        .collect()
}

/// Signs `pdf` with `id`, returning the signed file: `pdf` with an
/// incremental update appended.
pub fn sign(pdf: &[u8], id: &Identity, opts: &SignOptions) -> Result<Vec<u8>> {
    let doc = Document::load_mem(pdf)?;
    if doc.trailer.get(b"Encrypt").is_ok() || doc.is_encrypted() {
        return Err(Error::Encrypted);
    }
    let prev = last_startxref(pdf)?;
    let classic_xref = pdf.get(prev..).map(|t| t.iter().skip_while(|b| b.is_ascii_whitespace()).take(4).copied().collect::<Vec<u8>>() == b"xref").unwrap_or(true);
    let size = doc.trailer.get(b"Size").and_then(|o| o.as_i64()).unwrap_or(0).max(doc.max_id as i64 + 1) as u32;
    let root_id = doc.trailer.get(b"Root").and_then(|o| o.as_reference()).map_err(|_| Error::Pdf("no document catalog".into()))?;
    let pages = doc.get_pages();
    let target = match &opts.placement {
        Placement::Field { name } => Some(find_field(&doc, doc.get_dictionary(root_id)?, name)?),
        _ => None,
    };
    let page_id = match (&target, &opts.placement) {
        (Some(t), _) => t.2,
        (None, Placement::Corner { page, .. } | Placement::Rect { page, .. }) => *pages.get(&(*page as u32 + 1)).ok_or_else(|| Error::Pdf(format!("no page {}", page + 1)))?,
        (None, _) => *pages.get(&1).ok_or_else(|| Error::Pdf("no page 1".into()))?,
    };

    let mut next = size;
    let mut alloc = || {
        let id = (next, 0u16);
        next += 1;
        id
    };
    // The objects of the update: (id, bytes of the object's body).
    let mut objects: BTreeMap<ObjectId, Vec<u8>> = BTreeMap::new();
    let put = |objects: &mut BTreeMap<ObjectId, Vec<u8>>, id: ObjectId, obj: &Object| {
        let mut b = Vec::new();
        write_object(&mut b, obj);
        objects.insert(id, b);
    };

    let time = opts.time.unwrap_or_else(now_unix);
    let sig_id = alloc();
    let field_id = match &target {
        Some(t) => t.0,
        None => alloc(),
    };

    // The widget's rectangle and appearance.
    let rect = match opts.placement {
        Placement::Invisible => None,
        Placement::Field { .. } => target.as_ref().map(|t| t.3).filter(|r| r[2] - r[0] >= 1.0 && r[3] - r[1] >= 1.0),
        Placement::Rect { rect, .. } => Some(rect),
        Placement::Corner { corner, .. } => {
            let [x0, y0, x1, y1] = page_box(&doc, page_id);
            let (w, h, m) = (200.0f32.min((x1 - x0) * 0.6), 56.0f32.min((y1 - y0) * 0.2), 36.0f32);
            let left = matches!(corner, Corner::BottomLeft | Corner::TopLeft);
            let bottom = matches!(corner, Corner::BottomLeft | Corner::BottomRight);
            let x = if left { x0 + m } else { x1 - m - w };
            let y = if bottom { y0 + m } else { y1 - m - h };
            Some([x, y, x + w, y + h])
        }
    };
    let mut field = target.as_ref().map(|t| t.1.clone()).unwrap_or_default();
    let keep = opts.keep_appearance && target.is_some();
    if !keep {
        field.remove(b"AP");
    }
    field.set("Type", Object::Name(b"Annot".to_vec()));
    field.set("Subtype", Object::Name(b"Widget".to_vec()));
    field.set("FT", Object::Name(b"Sig".to_vec()));
    field.set("F", Object::Integer(132));
    field.set("P", Object::Reference(page_id));
    field.set("V", Object::Reference(sig_id));
    match rect {
        _ if keep => {}
        None => field.set("Rect", Object::Array(vec![0.into(), 0.into(), 0.into(), 0.into()])),
        Some(r) => {
            let (w, h) = ((r[2] - r[0]).abs().max(1.0), (r[3] - r[1]).abs().max(1.0));
            field.set("Rect", Object::Array(r.iter().map(|v| Object::Real(*v)).collect()));
            let mut lines = vec![format!("Digitally signed by {}", id.name), format!("Date: {}", format_readable(time))];
            if let Some(r) = opts.reason.as_deref().filter(|r| !r.trim().is_empty()) {
                lines.push(format!("Reason: {r}"));
            }
            if let Some(l) = opts.location.as_deref().filter(|l| !l.trim().is_empty()) {
                lines.push(format!("Location: {l}"));
            }
            let font = |base: &str| {
                let mut f = Dictionary::new();
                f.set("Type", Object::Name(b"Font".to_vec()));
                f.set("Subtype", Object::Name(b"Type1".to_vec()));
                f.set("BaseFont", Object::Name(base.as_bytes().to_vec()));
                f.set("Encoding", Object::Name(b"WinAnsiEncoding".to_vec()));
                Object::Dictionary(f)
            };
            let mut fonts = Dictionary::new();
            fonts.set("F1", font("Helvetica"));
            fonts.set("F2", font("Helvetica-Bold"));
            let mut res = Dictionary::new();
            res.set("Font", Object::Dictionary(fonts));
            let mut ap = Dictionary::new();
            ap.set("Type", Object::Name(b"XObject".to_vec()));
            ap.set("Subtype", Object::Name(b"Form".to_vec()));
            ap.set("BBox", Object::Array(vec![0.into(), 0.into(), Object::Real(w), Object::Real(h)]));
            ap.set("Resources", Object::Dictionary(res));
            let ap_id = alloc();
            put(&mut objects, ap_id, &Object::Stream(lopdf::Stream::new(ap, appearance::content(w, h, &lines))));
            let mut apd = Dictionary::new();
            apd.set("N", Object::Reference(ap_id));
            field.set("AP", Object::Dictionary(apd));
        }
    }

    // The form: add the field, and mark the file as signed.
    let catalog = doc.get_dictionary(root_id)?.clone();
    let form_ref = catalog.get(b"AcroForm").ok().and_then(|o| o.as_reference().ok());
    let mut form = match catalog.get(b"AcroForm").ok().map(|o| doc.dereference(o)) {
        Some(Ok((_, Object::Dictionary(d)))) => d.clone(),
        _ => Dictionary::new(),
    };
    let fields_ref = form.get(b"Fields").ok().and_then(|o| o.as_reference().ok());
    let mut fields: Vec<Object> = match form.get(b"Fields").ok().map(|o| doc.dereference(o)) {
        Some(Ok((_, Object::Array(a)))) => a.clone(),
        _ => Vec::new(),
    };
    if target.is_none() {
        let taken = field_names(&doc, &fields);
        let name = (1..).map(|n| format!("Signature{n}")).find(|n| !taken.iter().any(|t| t == n.as_bytes())).expect("a free name");
        field.set("T", Object::String(name.into_bytes(), StringFormat::Literal));
        fields.push(Object::Reference(field_id));
        match fields_ref {
            Some(r) => put(&mut objects, r, &Object::Array(fields)),
            None => form.set("Fields", Object::Array(fields)),
        }
    }
    put(&mut objects, field_id, &Object::Dictionary(field));
    form.set("SigFlags", Object::Integer(3));
    match form_ref {
        Some(r) => put(&mut objects, r, &Object::Dictionary(form)),
        None => {
            let mut cat = catalog.clone();
            cat.set("AcroForm", Object::Dictionary(form));
            put(&mut objects, root_id, &Object::Dictionary(cat));
        }
    }

    // The page: add the widget to its annotations (a field that was in the
    // file is there already).
    let mut page = doc.get_dictionary(page_id)?.clone();
    match page.get(b"Annots").ok().cloned() {
        _ if target.is_some() => {}
        Some(Object::Reference(r)) => {
            let mut annots = doc.get_object(r).and_then(|o| o.as_array()).cloned().unwrap_or_default();
            annots.push(Object::Reference(field_id));
            put(&mut objects, r, &Object::Array(annots));
        }
        Some(Object::Array(mut annots)) => {
            annots.push(Object::Reference(field_id));
            page.set("Annots", Object::Array(annots));
            put(&mut objects, page_id, &Object::Dictionary(page));
        }
        _ => {
            page.set("Annots", Object::Array(vec![Object::Reference(field_id)]));
            put(&mut objects, page_id, &Object::Dictionary(page));
        }
    }

    // The signature dictionary, written by hand so the places of the byte
    // range and the contents are known.
    let mut chain_len = id.cert.len();
    for c in &id.chain {
        chain_len += c.len();
    }
    let reserve = chain_len + id.max_signature_len() + CONTENTS_SLACK;
    let mut sig = Vec::new();
    sig.extend(b"<</Type /Sig /Filter /Adobe.PPKLite /SubFilter /ETSI.CAdES.detached /ByteRange [");
    let range_at = sig.len();
    sig.extend([b' '; 44]);
    sig.extend(b"] /Contents <");
    let contents_at = sig.len() - 1;
    sig.extend(std::iter::repeat_n(b'0', reserve * 2));
    sig.extend(b">");
    let mut tail = Vec::new();
    tail.extend(b" /M ");
    write_object(&mut tail, &Object::String(format_pdf_date(time).into_bytes(), StringFormat::Literal));
    tail.extend(b" /Name ");
    write_object(&mut tail, &text_string(&id.name));
    for (key, value) in [("Reason", &opts.reason), ("Location", &opts.location), ("ContactInfo", &opts.contact)] {
        if let Some(v) = value.as_deref().filter(|v| !v.trim().is_empty()) {
            tail.extend(format!(" /{key} ").into_bytes());
            write_object(&mut tail, &text_string(v.trim()));
        }
    }
    let mut build_props = Dictionary::new();
    let mut app = Dictionary::new();
    app.set("Name", Object::Name(b"Pagefern".to_vec()));
    build_props.set("App", Object::Dictionary(app));
    tail.extend(b" /Prop_Build ");
    write_object(&mut tail, &Object::Dictionary(build_props));
    tail.extend(b">>");
    sig.extend(tail);

    // Assemble the update.
    let mut out = pdf.to_vec();
    if !out.ends_with(b"\n") {
        out.push(b'\n');
    }
    let mut offsets: BTreeMap<u32, (usize, u16)> = BTreeMap::new();
    let mut sig_start = 0;
    let mut all: Vec<(ObjectId, Vec<u8>)> = objects.into_iter().collect();
    all.push((sig_id, sig));
    all.sort_by_key(|(id, _)| *id);
    for ((n, g), body) in all {
        offsets.insert(n, (out.len(), g));
        writeln!(out, "{n} {g} obj").expect("vec");
        if (n, g) == sig_id {
            sig_start = out.len();
        }
        out.extend(body);
        out.extend(b"\nendobj\n");
    }

    let mut trailer = Dictionary::new();
    trailer.set("Root", Object::Reference(root_id));
    for key in [&b"Info"[..], b"ID"] {
        if let Ok(v) = doc.trailer.get(key) {
            trailer.set(key.to_vec(), v.clone());
        }
    }
    trailer.set("Prev", Object::Integer(prev as i64));
    if classic_xref {
        let xref_at = out.len();
        trailer.set("Size", Object::Integer(next as i64));
        out.extend(b"xref\n");
        for (start, run) in runs(&offsets) {
            writeln!(out, "{start} {}", run.len()).expect("vec");
            for (off, g) in run {
                write!(out, "{off:010} {g:05} n\r\n").expect("vec");
            }
        }
        out.extend(b"trailer\n");
        write_dict(&mut out, &trailer);
        write!(out, "\nstartxref\n{xref_at}\n%%EOF\n").expect("vec");
    } else {
        let xref_id = next;
        let xref_at = out.len();
        offsets.insert(xref_id, (xref_at, 0));
        trailer.set("Type", Object::Name(b"XRef".to_vec()));
        trailer.set("Size", Object::Integer(xref_id as i64 + 1));
        trailer.set("W", Object::Array(vec![1.into(), 4.into(), 2.into()]));
        let mut index = Vec::new();
        let mut data = Vec::new();
        for (start, run) in runs(&offsets) {
            index.push(Object::Integer(start as i64));
            index.push(Object::Integer(run.len() as i64));
            for (off, g) in run {
                data.push(1u8);
                data.extend((off as u32).to_be_bytes());
                data.extend(g.to_be_bytes());
            }
        }
        trailer.set("Index", Object::Array(index));
        writeln!(out, "{xref_id} 0 obj").expect("vec");
        write_object(&mut out, &Object::Stream(lopdf::Stream::new(trailer, data)));
        write!(out, "\nendobj\nstartxref\n{xref_at}\n%%EOF\n").expect("vec");
    }

    // Fill in the byte range, then sign the bytes around the contents.
    let lt = sig_start + contents_at;
    let gt = lt + 1 + reserve * 2 + 1;
    let ranges = [0, lt, gt, out.len() - gt];
    let text = format!("0 {} {} {}", ranges[1], ranges[2], ranges[3]);
    if text.len() > 44 {
        return Err(Error::Pdf("file too large to sign".into()));
    }
    let range_pos = sig_start + range_at;
    out[range_pos..range_pos + text.len()].copy_from_slice(text.as_bytes());
    let doc_digest = digest(&id.digest_oid(), &[&out[..lt], &out[gt..]]).expect("digest");
    let cms = cmsio::build(id, &doc_digest)?;
    if cms.len() > reserve {
        return Err(Error::Crypto(format!("the signature needs {} bytes, {} were kept for it", cms.len(), reserve)));
    }
    let hex: Vec<u8> = cms.iter().flat_map(|b| format!("{b:02X}").into_bytes()).collect();
    out[lt + 1..lt + 1 + hex.len()].copy_from_slice(&hex);
    Ok(out)
}

/// Runs of consecutive object numbers: (first number, [(offset, generation)]).
fn runs(offsets: &BTreeMap<u32, (usize, u16)>) -> Vec<(u32, Vec<(usize, u16)>)> {
    let mut out: Vec<(u32, Vec<(usize, u16)>)> = Vec::new();
    for (&n, &entry) in offsets {
        match out.last_mut() {
            Some((start, run)) if *start + run.len() as u32 == n => run.push(entry),
            _ => out.push((n, vec![entry])),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_group_numbers() {
        let mut m = BTreeMap::new();
        for (n, o) in [(3, 10), (4, 20), (9, 30)] {
            m.insert(n, (o, 0));
        }
        let r = runs(&m);
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].0, 3);
        assert_eq!(r[0].1.len(), 2);
        assert_eq!(r[1].0, 9);
    }

    #[test]
    fn names_and_reals() {
        let mut b = Vec::new();
        write_object(&mut b, &Object::Name(b"A B#".to_vec()));
        assert_eq!(b, b"/A#20B#23");
        let mut b = Vec::new();
        write_object(&mut b, &Object::Real(2.5));
        assert_eq!(b, b"2.5");
        let mut b = Vec::new();
        write_object(&mut b, &Object::Real(3.0));
        assert_eq!(b, b"3");
    }
}
