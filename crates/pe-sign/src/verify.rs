//! Checking the signatures already in a file.

use crate::cmsio;
use crate::date::pdf_date_to_unix;
use crate::{Error, Result};
use lopdf::{Dictionary, Document, Object};

/// The state of one signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// The signed bytes are unchanged and the signature matches the
    /// certificate in it.
    Intact,
    /// The bytes covered by the signature were changed after signing.
    Altered,
    /// The signature doesn't match its certificate, or it can't be read.
    Broken(String),
    /// The signature uses something this app can't check yet.
    Unsupported(String),
}

/// One signature in a file, as checked.
#[derive(Clone, Debug)]
pub struct SignatureInfo {
    /// The form field's full name.
    pub field: String,
    /// Who signed: the certificate's common name, or the name in the
    /// signature.
    pub signer: String,
    /// Who issued the signer's certificate.
    pub issuer: String,
    /// The certificate was issued by itself: nobody else vouches for the
    /// name in it.
    pub self_signed: bool,
    /// When it was signed (the signer's own clock), seconds since 1970.
    pub time: Option<i64>,
    pub reason: Option<String>,
    pub location: Option<String>,
    /// The kind of signature (its `/SubFilter`), e.g. `ETSI.CAdES.detached`.
    pub kind: String,
    pub status: Status,
    /// The signature covers the whole file as it is now. When false, the
    /// file was changed (or signed again) after this signature.
    pub covers_whole_file: bool,
    /// The certificate was valid at the signing time, when both are known.
    pub cert_valid_then: Option<bool>,
    /// The page (0-based) the signature shows on, if it shows.
    pub page: Option<usize>,
}

/// A PDF text string as text (UTF-16 with a byte order mark, or
/// PDFDocEncoding read as Latin-1).
fn text(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xfe, 0xff]) {
        let units: Vec<u16> = bytes[2..].as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
        String::from_utf16_lossy(&units)
    } else if bytes.starts_with(&[0xef, 0xbb, 0xbf]) {
        String::from_utf8_lossy(&bytes[3..]).into_owned()
    } else {
        bytes.iter().map(|b| *b as char).collect()
    }
}

fn get_text(doc: &Document, d: &Dictionary, key: &[u8]) -> Option<String> {
    let o = d.get(key).ok()?;
    let (_, o) = doc.dereference(o).ok()?;
    let s = text(o.as_str().ok()?);
    let s = s.trim().to_owned();
    (!s.is_empty()).then_some(s)
}

/// Every signature field with a value: (full name, field dictionary,
/// signature dictionary).
fn signature_fields(doc: &Document) -> Vec<(String, Dictionary, Dictionary)> {
    let mut out = Vec::new();
    let Ok(catalog) = doc.catalog() else { return out };
    let Some(Ok((_, form))) = catalog.get(b"AcroForm").ok().map(|o| doc.dereference(o)) else { return out };
    let Ok(form) = form.as_dict() else { return out };
    let Some(Ok((_, fields))) = form.get(b"Fields").ok().map(|o| doc.dereference(o)) else { return out };
    let Ok(fields) = fields.as_array() else { return out };
    let mut stack: Vec<(Object, String, Option<Vec<u8>>, usize)> = fields.iter().rev().map(|f| (f.clone(), String::new(), None, 0)).collect();
    let mut seen = std::collections::HashSet::new();
    while let Some((obj, parent_name, parent_ft, depth)) = stack.pop() {
        if depth > 32 {
            continue;
        }
        if let Object::Reference(id) = obj
            && !seen.insert(id)
        {
            continue;
        }
        let Ok((_, o)) = doc.dereference(&obj) else { continue };
        let Ok(d) = o.as_dict() else { continue };
        let part = d.get(b"T").ok().and_then(|t| t.as_str().ok()).map(text);
        let name = match (&part, parent_name.is_empty()) {
            (Some(p), true) => p.clone(),
            (Some(p), false) => format!("{parent_name}.{p}"),
            (None, _) => parent_name.clone(),
        };
        let ft = d.get(b"FT").ok().and_then(|f| f.as_name().ok()).map(|f| f.to_vec()).or(parent_ft);
        if ft.as_deref() == Some(b"Sig")
            && let Some(Ok((_, v))) = d.get(b"V").ok().map(|v| doc.dereference(v))
            && let Ok(v) = v.as_dict()
        {
            out.push((name.clone(), d.clone(), v.clone()));
        }
        if let Some(Ok((_, kids))) = d.get(b"Kids").ok().map(|k| doc.dereference(k))
            && let Ok(kids) = kids.as_array()
        {
            for k in kids.iter().rev() {
                stack.push((k.clone(), name.clone(), ft.clone(), depth + 1));
            }
        }
    }
    out
}

/// Checks every signature in `pdf`, in the order of the form's fields.
pub fn verify(pdf: &[u8]) -> Result<Vec<SignatureInfo>> {
    let doc = Document::load_mem(pdf).map_err(|e| Error::Pdf(e.to_string()))?;
    let pages = doc.get_pages();
    let mut out = Vec::new();
    for (field, widget, sig) in signature_fields(&doc) {
        let kind = sig.get(b"SubFilter").ok().and_then(|s| s.as_name().ok()).map(|s| String::from_utf8_lossy(s).into_owned()).unwrap_or_default();
        let page = widget
            .get(b"P")
            .ok()
            .and_then(|p| p.as_reference().ok())
            .and_then(|p| pages.iter().find(|(_, id)| **id == p).map(|(n, _)| *n as usize - 1))
            .filter(|_| {
                widget.get(b"Rect").ok().and_then(|r| r.as_array().ok()).is_some_and(|r| {
                    let v: Vec<f32> = r.iter().filter_map(|o| o.as_float().ok()).collect();
                    v.len() == 4 && (v[2] - v[0]).abs() > 0.5 && (v[3] - v[1]).abs() > 0.5
                })
            });
        let mut info = SignatureInfo {
            field,
            signer: get_text(&doc, &sig, b"Name").unwrap_or_default(),
            issuer: String::new(),
            self_signed: false,
            time: get_text(&doc, &sig, b"M").and_then(|m| pdf_date_to_unix(&m)),
            reason: get_text(&doc, &sig, b"Reason"),
            location: get_text(&doc, &sig, b"Location"),
            kind: kind.clone(),
            status: Status::Intact,
            covers_whole_file: false,
            cert_valid_then: None,
            page,
        };
        let ranges: Vec<i64> = sig
            .get(b"ByteRange")
            .ok()
            .and_then(|r| doc.dereference(r).ok())
            .and_then(|(_, r)| r.as_array().ok().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|o| o.as_i64().ok())
            .collect();
        let contents = sig.get(b"Contents").ok().and_then(|c| c.as_str().ok()).map(|c| c.to_vec()).unwrap_or_default();
        if !ranges.len().is_multiple_of(2) || ranges.is_empty() || contents.is_empty() {
            info.status = Status::Broken("the signature has no byte range or contents".into());
            out.push(info);
            continue;
        }
        let mut parts: Vec<&[u8]> = Vec::new();
        let mut bad = false;
        for pair in ranges.chunks(2) {
            let (start, len) = (pair[0], pair[1]);
            if start < 0 || len < 0 || (start + len) as usize > pdf.len() {
                bad = true;
                break;
            }
            parts.push(&pdf[start as usize..(start + len) as usize]);
        }
        if bad {
            info.status = Status::Altered;
            out.push(info);
            continue;
        }
        let end = ranges.chunks(2).map(|p| p[0] + p[1]).max().unwrap_or(0) as usize;
        // The file may end with blank lines after %%EOF.
        info.covers_whole_file = pdf[end.min(pdf.len())..].iter().all(|b| b.is_ascii_whitespace() || *b == 0);
        // The gap must be exactly the contents string.
        if ranges.len() == 4 {
            let (a, b) = (ranges[1] as usize, ranges[2] as usize);
            if ranges[0] != 0 || a >= b || pdf.get(a) != Some(&b'<') || pdf.get(b - 1) != Some(&b'>') {
                info.status = Status::Broken("the signed byte range does not match the signature".into());
                out.push(info);
                continue;
            }
        }
        if !matches!(kind.as_str(), "adbe.pkcs7.detached" | "ETSI.CAdES.detached") {
            info.status = Status::Unsupported(format!("{kind} signatures"));
            out.push(info);
            continue;
        }
        match cmsio::check(&contents, &parts) {
            Err(e) => info.status = Status::Broken(e.to_string()),
            Ok(c) => {
                if let Some(cert) = &c.cert {
                    info.signer = crate::identity::common_name(&cert.tbs_certificate.subject);
                    info.issuer = crate::identity::common_name(&cert.tbs_certificate.issuer);
                    info.self_signed = cmsio::self_signed(cert);
                    let t = c.signing_time.or(info.time);
                    if let Some(t) = t {
                        let v = &cert.tbs_certificate.validity;
                        let (nb, na) = (v.not_before.to_unix_duration().as_secs() as i64, v.not_after.to_unix_duration().as_secs() as i64);
                        info.cert_valid_then = Some(t >= nb && t <= na);
                    }
                }
                if info.time.is_none() {
                    info.time = c.signing_time;
                }
                info.status = if !c.digest_ok {
                    Status::Altered
                } else if let Some(why) = c.unsupported {
                    Status::Unsupported(why)
                } else if !c.signature_ok {
                    Status::Broken("the signature does not match its certificate".into())
                } else {
                    Status::Intact
                };
            }
        }
        out.push(info);
    }
    Ok(out)
}
