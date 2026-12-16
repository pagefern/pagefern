//! A last pass over a saved file that takes out what a reader can't see on
//! the pages: the document's details, attached files, scripts, and what a
//! redaction left behind (form fields whose boxes were removed, page
//! thumbnails and programs' private copies of the pages). Objects nothing
//! uses any more are then left out of the file.

use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::HashSet;

use crate::{RenderError, Result};

/// What to take out.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Scrub {
    pub details: bool,
    pub attachments: bool,
    pub scripts: bool,
    /// After a redaction: fields with no box left on any page, page
    /// thumbnails and private page data.
    pub leftovers: bool,
}

impl Scrub {
    pub fn any(&self) -> bool {
        self.details || self.attachments || self.scripts || self.leftovers
    }

    pub fn or(self, o: Scrub) -> Scrub {
        Scrub {
            details: self.details || o.details,
            attachments: self.attachments || o.attachments,
            scripts: self.scripts || o.scripts,
            leftovers: self.leftovers || o.leftovers,
        }
    }
}

/// Action types that run code, start other programs or fetch data.
const RISKY_ACTIONS: [&[u8]; 4] = [b"JavaScript", b"Launch", b"ImportData", b"Rendition"];

fn fail(e: impl std::fmt::Display) -> RenderError {
    RenderError::Pdfium(format!("could not clean the saved file: {e}"))
}

/// Returns `pdf` with what `s` asks for taken out.
pub(crate) fn clean(pdf: &[u8], s: Scrub) -> Result<Vec<u8>> {
    let mut doc = Document::load_mem(pdf).map_err(fail)?;
    if doc.is_encrypted() || doc.trailer.get(b"Encrypt").is_ok() {
        return Err(RenderError::Pdfium("a password-protected PDF can't be cleaned".into()));
    }
    let pages: Vec<ObjectId> = doc.get_pages().values().copied().collect();
    let catalog = doc.trailer.get(b"Root").and_then(Object::as_reference).map_err(fail)?;

    if s.details {
        doc.trailer.remove(b"Info");
        if let Ok(c) = doc.get_dictionary_mut(catalog) {
            c.remove(b"Metadata");
        }
    }
    if s.details || s.leftovers {
        if let Ok(c) = doc.get_dictionary_mut(catalog) {
            c.remove(b"PieceInfo");
        }
        for &p in &pages {
            if let Ok(d) = doc.get_dictionary_mut(p) {
                d.remove(b"PieceInfo");
                if s.details {
                    d.remove(b"Metadata");
                }
                if s.leftovers {
                    d.remove(b"Thumb");
                }
            }
        }
    }
    if s.attachments {
        with_names(&mut doc, catalog, |n| {
            n.remove(b"EmbeddedFiles");
        });
        if let Ok(c) = doc.get_dictionary_mut(catalog) {
            c.remove(b"AF");
        }
        drop_annots(&mut doc, &pages, |d| d.get(b"Subtype").and_then(Object::as_name).is_ok_and(|n| n == b"FileAttachment"));
    }
    if s.scripts {
        with_names(&mut doc, catalog, |n| {
            n.remove(b"JavaScript");
        });
        strip_scripts(&mut doc);
        let form = doc.get_dictionary(catalog).ok().and_then(|c| c.get(b"AcroForm").ok()).cloned();
        match form {
            Some(Object::Reference(id)) => {
                if let Ok(f) = doc.get_dictionary_mut(id) {
                    f.remove(b"XFA");
                }
            }
            Some(Object::Dictionary(_)) => {
                if let Ok(Object::Dictionary(f)) = doc.get_dictionary_mut(catalog).and_then(|c| c.get_mut(b"AcroForm")) {
                    f.remove(b"XFA");
                }
            }
            _ => {}
        }
        if let Ok(c) = doc.get_dictionary_mut(catalog) {
            c.remove(b"NeedsRendering");
        }
    }
    if s.leftovers {
        drop_orphan_fields(&mut doc, catalog, &pages);
    }
    doc.prune_objects();
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(fail)?;
    let back = Document::load_mem(&out).map_err(fail)?;
    if back.get_pages().len() != pages.len() {
        return Err(fail("pages went missing"));
    }
    Ok(out)
}

/// Runs `f` on the catalog's name dictionary, if there is one.
fn with_names(doc: &mut Document, catalog: ObjectId, f: impl FnOnce(&mut Dictionary)) {
    let names = doc.get_dictionary(catalog).ok().and_then(|c| c.get(b"Names").ok()).cloned();
    match names {
        Some(Object::Reference(id)) => {
            if let Ok(d) = doc.get_dictionary_mut(id) {
                f(d);
            }
        }
        Some(Object::Dictionary(_)) => {
            if let Ok(Object::Dictionary(d)) = doc.get_dictionary_mut(catalog).and_then(|c| c.get_mut(b"Names")) {
                f(d);
            }
        }
        _ => {}
    }
}

/// Takes annotations for which `drop` is true off every page.
fn drop_annots(doc: &mut Document, pages: &[ObjectId], drop: impl Fn(&Dictionary) -> bool) {
    for &p in pages {
        let Some(annots) = doc.get_dictionary(p).ok().and_then(|d| d.get(b"Annots").ok()).cloned() else { continue };
        let (list, holder) = match annots {
            Object::Array(a) => (a, None),
            Object::Reference(id) => match doc.get_object(id).and_then(Object::as_array) {
                Ok(a) => (a.clone(), Some(id)),
                Err(_) => continue,
            },
            _ => continue,
        };
        let keep: Vec<Object> = list
            .into_iter()
            .filter(|a| {
                let d = match a {
                    Object::Reference(id) => doc.get_dictionary(*id).ok(),
                    Object::Dictionary(d) => Some(d),
                    _ => None,
                };
                !d.is_some_and(&drop)
            })
            .collect();
        match holder {
            Some(id) => {
                if let Ok(o) = doc.get_object_mut(id) {
                    *o = Object::Array(keep);
                }
            }
            None => {
                if let Ok(d) = doc.get_dictionary_mut(p) {
                    d.set("Annots", Object::Array(keep));
                }
            }
        }
    }
}

fn is_risky_action(d: &Dictionary) -> bool {
    d.get(b"S").and_then(Object::as_name).is_ok_and(|n| RISKY_ACTIONS.contains(&n))
}

/// Removes actions that run by themselves (`AA`), and every action that
/// runs code or starts a program, wherever it is attached.
fn strip_scripts(doc: &mut Document) {
    let risky: HashSet<ObjectId> = doc
        .objects
        .iter()
        .filter(|(_, o)| match o {
            Object::Dictionary(d) => is_risky_action(d),
            _ => false,
        })
        .map(|(id, _)| *id)
        .collect();
    fn walk(o: &mut Object, risky: &HashSet<ObjectId>, depth: u32) {
        if depth > 64 {
            return;
        }
        let d = match o {
            Object::Dictionary(d) => d,
            Object::Stream(s) => &mut s.dict,
            Object::Array(a) => {
                for x in a {
                    walk(x, risky, depth + 1);
                }
                return;
            }
            _ => return,
        };
        d.remove(b"AA");
        for key in [&b"A"[..], b"OpenAction", b"Next"] {
            let bad = match d.get(key) {
                Ok(Object::Reference(id)) => risky.contains(id),
                Ok(Object::Dictionary(a)) => is_risky_action(a),
                Ok(Object::Array(a)) => key == b"Next" && a.iter().any(|x| matches!(x, Object::Reference(id) if risky.contains(id))),
                _ => false,
            };
            if bad {
                d.remove(key);
            }
        }
        for (_, v) in d.iter_mut() {
            walk(v, risky, depth + 1);
        }
    }
    for o in doc.objects.values_mut() {
        walk(o, &risky, 0);
    }
    for id in risky {
        doc.objects.remove(&id);
    }
}

/// Takes out of the form every field none of whose boxes is on a page any
/// more (a redaction removes the boxes), so its value goes too.
fn drop_orphan_fields(doc: &mut Document, catalog: ObjectId, pages: &[ObjectId]) {
    let mut placed: HashSet<ObjectId> = HashSet::new();
    for &p in pages {
        let annots = match doc.get_dictionary(p).ok().and_then(|d| d.get(b"Annots").ok()) {
            Some(Object::Array(a)) => a.clone(),
            Some(Object::Reference(id)) => doc.get_object(*id).and_then(Object::as_array).cloned().unwrap_or_default(),
            _ => continue,
        };
        placed.extend(annots.iter().filter_map(|a| a.as_reference().ok()));
    }
    let form_id = match doc.get_dictionary(catalog).ok().and_then(|c| c.get(b"AcroForm").ok()) {
        Some(Object::Reference(id)) => Some(*id),
        Some(_) => None,
        None => return,
    };
    let fields: Vec<Object> = match form_id {
        Some(id) => doc.get_dictionary(id).ok().and_then(|f| f.get(b"Fields").ok()).and_then(|f| f.as_array().ok()).cloned(),
        None => doc
            .get_dictionary(catalog)
            .ok()
            .and_then(|c| c.get(b"AcroForm").ok())
            .and_then(|f| f.as_dict().ok())
            .and_then(|f| f.get(b"Fields").ok())
            .and_then(|f| f.as_array().ok())
            .cloned(),
    }
    .unwrap_or_default();
    let keep: Vec<Object> = fields.into_iter().filter(|f| f.as_reference().is_ok_and(|id| keep_field(doc, id, &placed, 0))).collect();
    match form_id {
        Some(id) => {
            if let Ok(f) = doc.get_dictionary_mut(id) {
                f.set("Fields", Object::Array(keep));
            }
        }
        None => {
            if let Ok(Object::Dictionary(f)) = doc.get_dictionary_mut(catalog).and_then(|c| c.get_mut(b"AcroForm")) {
                f.set("Fields", Object::Array(keep));
            }
        }
    }
}

/// Whether field `id` still has a box on a page, itself or through its
/// kids; trims kids that don't.
fn keep_field(doc: &mut Document, id: ObjectId, placed: &HashSet<ObjectId>, depth: u32) -> bool {
    if depth > 32 {
        return true;
    }
    let kids = match doc.get_dictionary(id).ok().and_then(|d| d.get(b"Kids").ok()) {
        Some(Object::Array(k)) => k.clone(),
        _ => return placed.contains(&id),
    };
    let kept: Vec<Object> = kids.into_iter().filter(|k| k.as_reference().is_ok_and(|kid| keep_field(doc, kid, placed, depth + 1))).collect();
    let any = !kept.is_empty() || placed.contains(&id);
    if let Ok(d) = doc.get_dictionary_mut(id) {
        d.set("Kids", Object::Array(kept));
    }
    any
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{Stream, dictionary};

    /// A one-page file with details, an attachment, scripts, a thumbnail
    /// and two fields, one of whose boxes is on the page.
    fn sample() -> Vec<u8> {
        let mut doc = Document::with_version("1.7");
        let pages_id = doc.new_object_id();
        let js = doc.add_object(dictionary! { "S" => "JavaScript", "JS" => Object::string_literal("app.alert('hi')") });
        let file = doc.add_object(Stream::new(dictionary! { "Type" => "EmbeddedFile" }, b"secret attachment".to_vec()));
        let spec = doc.add_object(dictionary! { "Type" => "Filespec", "F" => Object::string_literal("a.txt"), "EF" => dictionary! { "F" => file } });
        let thumb = doc.add_object(Stream::new(dictionary! { "Width" => 1, "Height" => 1 }, b"thumbnail pixels".to_vec()));
        let shown = doc.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => Object::string_literal("kept"),
            "V" => Object::string_literal("visible value"), "Rect" => vec![0.into(), 0.into(), 10.into(), 10.into()],
        });
        let gone = doc.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => Object::string_literal("gone"),
            "V" => Object::string_literal("removed value"), "Rect" => vec![0.into(), 0.into(), 10.into(), 10.into()],
        });
        let attach = doc.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "FileAttachment", "FS" => spec, "Rect" => vec![0.into(), 0.into(), 10.into(), 10.into()],
        });
        let link = doc.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Link", "A" => js, "Rect" => vec![0.into(), 0.into(), 10.into(), 10.into()] });
        let content = doc.add_object(Stream::new(Dictionary::new(), b"0 0 m 10 10 l S".to_vec()));
        let page = doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages_id, "MediaBox" => vec![0.into(), 0.into(), 100.into(), 100.into()],
            "Contents" => content, "Thumb" => thumb, "Annots" => vec![shown.into(), attach.into(), link.into()],
            "AA" => dictionary! { "O" => js },
        });
        doc.objects.insert(pages_id, Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 }));
        let meta = doc.add_object(Stream::new(dictionary! { "Type" => "Metadata", "Subtype" => "XML" }, b"<x>hidden author</x>".to_vec()));
        let catalog = doc.add_object(dictionary! {
            "Type" => "Catalog", "Pages" => pages_id, "Metadata" => meta, "OpenAction" => js,
            "Names" => dictionary! {
                "EmbeddedFiles" => dictionary! { "Names" => vec![Object::string_literal("a.txt"), spec.into()] },
                "JavaScript" => dictionary! { "Names" => vec![Object::string_literal("x"), js.into()] },
            },
            "AcroForm" => dictionary! { "Fields" => vec![shown.into(), gone.into()] },
        });
        let info = doc.add_object(dictionary! { "Author" => Object::string_literal("hidden author"), "Title" => Object::string_literal("Plans") });
        doc.trailer.set("Root", catalog);
        doc.trailer.set("Info", info);
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();
        out
    }

    fn has(file: &[u8], word: &str) -> bool {
        file.windows(word.len()).any(|w| w == word.as_bytes())
    }

    #[test]
    fn nothing_asked_changes_nothing_that_matters() {
        let out = clean(&sample(), Scrub::default()).unwrap();
        for w in ["hidden author", "secret attachment", "app.alert", "thumbnail pixels", "removed value"] {
            assert!(has(&out, w), "{w} should still be there");
        }
    }

    #[test]
    fn details_attachments_and_scripts_come_out() {
        let out = clean(&sample(), Scrub { details: true, attachments: true, scripts: true, leftovers: false }).unwrap();
        for w in ["hidden author", "Plans", "secret attachment", "FileAttachment", "app.alert", "JavaScript", "/AA"] {
            assert!(!has(&out, w), "{w} should be gone");
        }
        assert!(has(&out, "visible value"));
        assert!(has(&out, "/Link"), "the link stays, without its script");
        assert_eq!(Document::load_mem(&out).unwrap().get_pages().len(), 1);
    }

    #[test]
    fn a_redaction_leaves_no_removed_field_values_or_thumbnails() {
        let out = clean(&sample(), Scrub { leftovers: true, ..Scrub::default() }).unwrap();
        assert!(!has(&out, "removed value"), "a field with no box left goes with its value");
        assert!(!has(&out, "thumbnail pixels"));
        assert!(has(&out, "visible value"));
    }
}
