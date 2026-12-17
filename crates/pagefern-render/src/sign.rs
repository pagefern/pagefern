//! Signing rendered PDFs with a certificate.
//!
//! The certificate comes from the person running the renderer (a .p12 file
//! or PEM text), never from the template. A template only says where the
//! signature goes, with a `signature` block; a render without a
//! certificate leaves that field empty for the reader to sign.

use pe_layout::{Doc, Item};

/// A certificate and how to sign with it.
pub struct Signer {
    pub identity: pe_sign::Identity,
    /// The field to sign; the first signature field in the document when
    /// `None`, or an invisible signature when it has none.
    pub field: Option<String>,
    /// Used when the field doesn't say.
    pub reason: Option<String>,
    pub location: Option<String>,
    /// The signing time, seconds since 1970; now when `None`.
    pub time: Option<i64>,
}

impl std::fmt::Debug for Signer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Signer").field("signer", &self.identity.name).field("field", &self.field).finish_non_exhaustive()
    }
}

impl Signer {
    /// Opens a .p12 / .pfx file with its password, or a PEM file (key and
    /// certificates; the password is not used).
    pub fn open(data: &[u8], password: &str) -> Result<Signer, String> {
        let identity = match std::str::from_utf8(data) {
            Ok(text) if text.contains("-----BEGIN ") => pe_sign::Identity::from_pem(text),
            _ => pe_sign::Identity::from_pkcs12(data, password),
        }
        .map_err(|e| e.to_string())?;
        Ok(Signer { identity, field: None, reason: None, location: None, time: None })
    }

    /// Signs `pdf`, written from `doc`: into the chosen field, or the first
    /// one, or invisibly when the template has none.
    pub fn sign(&self, pdf: &[u8], doc: &Doc) -> Result<Vec<u8>, String> {
        let fields = fields(doc);
        let chosen = match &self.field {
            Some(name) => Some(fields.iter().find(|f| &f.0 == name).ok_or_else(|| {
                let have: Vec<&str> = fields.iter().map(|f| f.0.as_str()).collect();
                if have.is_empty() { format!("the template has no signature field called '{name}' (it has none)") } else { format!("the template has no signature field called '{name}'; it has {}", have.join(", ")) }
            })?),
            None => fields.first(),
        };
        let (placement, reason, location) = match chosen {
            Some((name, reason, location)) => (pe_sign::Placement::Field { name: name.clone() }, reason.clone(), location.clone()),
            None => (pe_sign::Placement::Invisible, None, None),
        };
        let opts = pe_sign::SignOptions {
            reason: reason.or_else(|| self.reason.clone()),
            location: location.or_else(|| self.location.clone()),
            contact: None,
            placement,
            time: self.time,
            keep_appearance: doc.meta.standard != pe_layout::PdfStandard::None,
        };
        pe_sign::sign(pdf, &self.identity, &opts).map_err(|e| format!("the PDF could not be signed: {e}"))
    }
}

/// The signature fields of a document in page order, with the names the
/// PDF gives them (a repeated name gets _2, _3...), and their reason and
/// place.
pub fn fields(doc: &Doc) -> Vec<(String, Option<String>, Option<String>)> {
    fn walk(items: &[Item], out: &mut Vec<(String, Option<String>, Option<String>)>) {
        for it in items {
            match it {
                Item::Signature { name, reason, location, .. } => {
                    let name = (1..).map(|n| if n == 1 { name.clone() } else { format!("{name}_{n}") }).find(|n| !out.iter().any(|f| &f.0 == n)).expect("a free name");
                    out.push((name, reason.clone(), location.clone()));
                }
                Item::Group { items, .. } => walk(items, out),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    for p in &doc.pages {
        walk(&p.items, &mut out);
    }
    out
}
