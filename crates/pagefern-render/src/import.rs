//! Makes a template from an existing PDF: its pages become the background
//! (a letterhead page for each page) and its form fields become data
//! fields, placed where the fields were, with a sample input holding the
//! values the form had.
//!
//! Text, choice and comb fields become text boxes, multi-line fields wrap,
//! check boxes and radio buttons become marks shown when the data says so,
//! and signature fields become signature blocks of the same name. A PDF
//! without fields still gives a template with its pages as the background.

use crate::bundle::Bundle;
use lopdf::{Dictionary, Document, Object, ObjectId};
use serde_json::{Map, Value as J, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

/// The most pages a template can be made from.
pub const MAX_PAGES: usize = 200;

/// A template made from a PDF.
pub struct Imported {
    /// template.json, input.json and the background PDF.
    pub bundle: Bundle,
    pub pages: usize,
    /// Fields that became data fields.
    pub fields: usize,
    /// What could not be carried over, for the person to check.
    pub notes: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Text,
    Choice,
    Check,
    Radio,
    Sig,
    Button,
}

struct Widget {
    page: usize,
    rect: [f64; 4],
    /// The export name of a check box or radio button when it is on.
    on: Option<String>,
}

struct Field {
    name: String,
    kind: Kind,
    flags: i64,
    value: Option<String>,
    da: Option<String>,
    quad: i64,
    max_len: Option<i64>,
    tip: Option<String>,
    options: Vec<String>,
    widgets: Vec<Widget>,
}

/// What a field inherits from its parents.
#[derive(Clone, Default)]
struct Inherit {
    name: String,
    ft: Option<Vec<u8>>,
    ff: Option<i64>,
    v: Option<Object>,
    da: Option<String>,
    q: Option<i64>,
    max_len: Option<i64>,
}

const FF_MULTILINE: i64 = 1 << 12;
const FF_RADIO: i64 = 1 << 15;
const FF_PUSHBUTTON: i64 = 1 << 16;
const FF_COMB: i64 = 1 << 24;

/// Makes a template from the PDF `data`; `file_name` names it.
pub fn from_pdf(data: &[u8], file_name: &str) -> Result<Imported, String> {
    let doc = Document::load_mem(data).map_err(|e| format!("not a PDF that can be read ({e})"))?;
    if doc.is_encrypted() {
        return Err("the PDF is password-protected; remove the password first".into());
    }
    let pages = doc.get_pages();
    if pages.is_empty() {
        return Err("the PDF has no pages".into());
    }
    if pages.len() > MAX_PAGES {
        return Err(format!("the PDF has {} pages; a template can be made from at most {MAX_PAGES}", pages.len()));
    }
    let mut notes = Vec::new();
    let page_ids: Vec<ObjectId> = pages.values().copied().collect();
    let boxes: Vec<[f64; 4]> = page_ids.iter().map(|&id| media_box(&doc, id)).collect();
    let (pw, ph) = (boxes[0][2] - boxes[0][0], boxes[0][3] - boxes[0][1]);
    if boxes.iter().any(|b| ((b[2] - b[0]) - pw).abs() > 0.5 || ((b[3] - b[1]) - ph).abs() > 0.5) {
        notes.push("the pages are not all the same size; every page of the template is the size of the first, and the others are stretched to fit".into());
    }
    let rotated: Vec<usize> = page_ids.iter().enumerate().filter(|(_, id)| inherited(&doc, **id, b"Rotate").and_then(|o| o.as_i64().ok()).unwrap_or(0) % 360 != 0).map(|(i, _)| i + 1).collect();
    if !rotated.is_empty() {
        notes.push(format!("{} turned for viewing; the template shows {} upright as stored", plural(rotated.len(), "page is", "pages are"), if rotated.len() == 1 { "it" } else { "them" }));
    }

    // Which page each annotation is on.
    let mut annot_page: HashMap<ObjectId, usize> = HashMap::new();
    for (i, &pid) in page_ids.iter().enumerate() {
        if let Ok(p) = doc.get_dictionary(pid)
            && let Ok(a) = p.get(b"Annots").and_then(|a| deref(&doc, a).as_array().cloned())
        {
            for o in a {
                if let Ok(r) = o.as_reference() {
                    annot_page.entry(r).or_insert(i);
                }
            }
        }
    }
    let page_of_id: HashMap<ObjectId, usize> = page_ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();

    let mut fields = Vec::new();
    if let Some(form) = doc.catalog().ok().and_then(|c| c.get(b"AcroForm").ok()).and_then(|f| deref(&doc, f).as_dict().ok().cloned()) {
        if form.has(b"XFA") {
            notes.push("the PDF also has an XFA form; only its ordinary form fields were read".into());
        }
        let top = Inherit { da: form.get(b"DA").ok().and_then(|d| text(&doc, d)), ..Default::default() };
        if let Ok(list) = form.get(b"Fields").and_then(|f| deref(&doc, f).as_array().cloned()) {
            let mut seen = HashSet::new();
            for f in list {
                walk(&doc, &f, &top, 0, &mut seen, &annot_page, &page_of_id, &mut fields);
            }
        }
    }
    let lost = fields.iter().filter(|f| f.widgets.is_empty()).count();
    if lost > 0 {
        notes.push(format!("{} not on any page and left out", plural(lost, "field is", "fields are")));
    }
    fields.retain(|f| !f.widgets.is_empty());
    let buttons = fields.iter().filter(|f| f.kind == Kind::Button).count();
    if buttons > 0 {
        notes.push(format!("{} left out: a template has nothing to press", plural(buttons, "push button is", "push buttons are")));
    }
    fields.retain(|f| f.kind != Kind::Button);
    if fields.is_empty() {
        notes.push("the PDF has no form fields, so the template is its pages alone: add text where the data goes in the designer".into());
    }

    // Data paths from the field names: "supplier.name" is supplier.name.
    let paths = data_paths(&fields);

    let mut input = Map::new();
    let mut schema = Map::new();
    let mut fixed = Vec::new();
    let mut comb = false;
    for (f, path) in fields.iter().zip(&paths) {
        let expr = path.join(".");
        let label = f.name.clone();
        match f.kind {
            Kind::Sig => {}
            Kind::Check => {
                let on = f.widgets.iter().find_map(|w| w.on.clone());
                let checked = f.value.as_deref().is_some_and(|v| v != "Off" && Some(v) == on.as_deref());
                put(&mut input, path, J::Bool(checked || f.value.is_none()));
                put_schema(&mut schema, path, prop(json!({ "type": "boolean" }), f));
            }
            Kind::Radio => {
                let states: Vec<String> = dedup(f.widgets.iter().filter_map(|w| w.on.clone()).collect());
                let v = f.value.clone().filter(|v| v != "Off").or_else(|| states.first().cloned()).unwrap_or_default();
                put(&mut input, path, J::String(v));
                let mut s = json!({ "type": "string" });
                if !states.is_empty() {
                    s["enum"] = json!(states);
                }
                put_schema(&mut schema, path, prop(s, f));
            }
            Kind::Text | Kind::Choice => {
                let v = f.value.clone().filter(|v| !v.is_empty()).unwrap_or_else(|| sample_text(f));
                put(&mut input, path, J::String(v));
                let mut s = json!({ "type": "string" });
                if let Some(m) = f.max_len.filter(|m| *m > 0) {
                    s["maxLength"] = json!(m);
                }
                if f.kind == Kind::Choice && !f.options.is_empty() && f.flags & (1 << 18) == 0 {
                    s["enum"] = json!(f.options);
                }
                put_schema(&mut schema, path, prop(s, f));
            }
            Kind::Button => unreachable!(),
        }
        for w in &f.widgets {
            let b = boxes[w.page];
            let (sx, sy) = (pw / (b[2] - b[0]).max(1.0), ph / (b[3] - b[1]).max(1.0));
            let x = (w.rect[0] - b[0]) * sx;
            let y = (b[3] - w.rect[3]) * sy;
            let (bw, bh) = ((w.rect[2] - w.rect[0]) * sx, (w.rect[3] - w.rect[1]) * sy);
            if bw < 1.0 || bh < 1.0 {
                continue;
            }
            let mut fx = json!({ "at": { "x": r2(x), "y": r2(y), "w": r2(bw), "h": r2(bh) } });
            if pages.len() > 1 {
                fx["on"] = json!(w.page + 1);
            }
            let block = match f.kind {
                Kind::Sig => json!({ "type": "signature", "label": label, "name": f.name, "width": "100%", "height": r2(bh) }),
                Kind::Check => {
                    let size = (bw.min(bh) * 0.8).clamp(4.0, 24.0);
                    json!({ "type": "text", "label": label, "when": format!("{expr} == true"), "text": "X",
                        "style": { "font": "Sans", "weight": "bold", "size": r2(size), "align": "center", "line_height": 1 },
                        "padding": [r2(((bh - size) / 2.0).max(0.0)), 0, 0, 0] })
                }
                Kind::Radio => {
                    let on = w.on.clone().unwrap_or_default();
                    let size = (bw.min(bh) * 0.7).clamp(4.0, 24.0);
                    json!({ "type": "text", "label": format!("{label} = {on}"), "when": format!("{expr} == {}", quote(&on)), "text": "●",
                        "style": { "font": "Mono", "size": r2(size), "align": "center", "line_height": 1 },
                        "padding": [r2(((bh - size) / 2.0).max(0.0)), 0, 0, 0] })
                }
                Kind::Text | Kind::Choice => {
                    let da = parse_da(f.da.as_deref().unwrap_or(""));
                    let multi = f.kind == Kind::Text && f.flags & FF_MULTILINE != 0;
                    let combed = f.kind == Kind::Text && f.flags & FF_COMB != 0 && f.max_len.is_some_and(|m| m > 0) && f.flags & FF_MULTILINE == 0;
                    let size = match da.size {
                        Some(s) if s > 0.0 => s,
                        _ if multi => 10.0,
                        _ => (bh * 0.6).clamp(6.0, 12.0),
                    };
                    let mut style = Map::new();
                    style.insert("font".into(), json!(if combed { "Mono" } else { da.font }));
                    if da.bold && !combed {
                        style.insert("weight".into(), json!("bold"));
                    }
                    style.insert("size".into(), json!(r2(size)));
                    if let Some(c) = &da.color
                        && c != "#000000"
                    {
                        style.insert("color".into(), json!(c));
                    }
                    let mut b = json!({ "type": "text", "label": label, "text": format!("{{{{ {expr} }}}}") });
                    if combed {
                        // One letter in each cell: Mono letters are 0.6em wide.
                        comb = true;
                        let cell = bw / f.max_len.unwrap_or(1) as f64;
                        let gap = (cell - size * 0.6).max(0.0);
                        style.insert("letter_spacing".into(), json!(r2(gap)));
                        style.insert("line_height".into(), json!(1.15));
                        b["overflow"] = json!("clip");
                        b["padding"] = json!([r2(((bh - size * 1.15) / 2.0).max(0.0)), 0, 0, r2(gap / 2.0)]);
                        // The spacing after the last letter needs room too.
                        fx["at"]["w"] = r2(bw + gap);
                    } else if multi {
                        style.insert("line_height".into(), json!(1.2));
                        b["padding"] = json!(2);
                        fx["overflow"] = json!("shrink");
                    } else {
                        match f.quad {
                            1 => _ = style.insert("align".into(), json!("center")),
                            2 => _ = style.insert("align".into(), json!("right")),
                            _ => {}
                        }
                        style.insert("line_height".into(), json!(1.15));
                        b["overflow"] = json!("shrink");
                        b["min_size"] = json!(r2((size * 0.5).max(4.0)));
                        b["padding"] = json!([r2(((bh - size * 1.15) / 2.0).max(0.0)), 2, 0, 2]);
                    }
                    b["style"] = J::Object(style);
                    b
                }
                Kind::Button => unreachable!(),
            };
            fx["blocks"] = json!([block]);
            fixed.push(fx);
        }
    }
    if comb {
        notes.push("boxes split into one cell a letter (like a GSTIN) use the Mono font so each letter lands in its cell; check them in the designer".into());
    }

    // The background: the PDF without its form, so the boxes are empty.
    let stem = std::path::Path::new(file_name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let slug = slug(&stem);
    let asset = format!("assets/{slug}.pdf");
    let background = if pages.len() == 1 {
        json!({ "pdf": asset, "page": 1 })
    } else {
        J::Array((1..=pages.len()).map(|p| json!({ "pdf": asset, "page": p, "on": p })).collect())
    };
    let title = doc.trailer.get(b"Info").ok().map(|i| deref(&doc, i)).and_then(|i| i.as_dict().ok().and_then(|d| d.get(b"Title").ok()).and_then(|t| text(&doc, t))).map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
    let name = title.unwrap_or_else(|| if stem.is_empty() { "Template from a PDF".into() } else { stem.clone() });
    let n_fields = fields.len();
    let description = format!(
        "Made from {}: {} the background, and {}.",
        if file_name.is_empty() { "a PDF" } else { file_name },
        if pages.len() == 1 { "its page is".to_owned() } else { format!("its {} pages are", pages.len()) },
        match n_fields {
            0 => "it had no form fields to fill".to_owned(),
            1 => "its form field is filled from the data".to_owned(),
            n => format!("its {n} form fields are filled from the data"),
        },
    );
    // One page each: a page break on an empty page is skipped, so each
    // page holds a spacer.
    let mut body = Vec::new();
    for p in 0..pages.len() {
        if p > 0 {
            body.push(json!({ "type": "page_break" }));
        }
        body.push(json!({ "type": "spacer", "height": 1 }));
    }
    let template = json!({
        "format": "pagefern-template/1",
        "name": name,
        "description": description,
        "data": {
            "samples": { "sample": "input.json" },
            "schema": { "type": "object", "properties": J::Object(schema) }
        },
        "page": {
            "size": [r2(pw), r2(ph)],
            // With fields, nothing flows; without, the margins are where
            // new text goes.
            "margin": if n_fields == 0 { 36 } else { 0 },
            "background": background,
            "fixed": fixed
        },
        "body": body
    });
    let mut files = BTreeMap::new();
    files.insert("input.json".to_owned(), Arc::new(pretty(&J::Object(input))));
    files.insert(asset, Arc::new(blank_form(doc)?));
    Ok(Imported { bundle: Bundle { name: slug, template, files }, pages: pages.len(), fields: n_fields, notes })
}

/// The JSON as a file: two-space indents and a final newline.
pub fn pretty(v: &J) -> Vec<u8> {
    let mut b = serde_json::to_vec_pretty(v).unwrap_or_default();
    b.push(b'\n');
    b
}

#[allow(clippy::too_many_arguments)]
fn walk(doc: &Document, o: &Object, up: &Inherit, depth: usize, seen: &mut HashSet<ObjectId>, annot_page: &HashMap<ObjectId, usize>, page_of_id: &HashMap<ObjectId, usize>, out: &mut Vec<Field>) {
    if depth > 32 {
        return;
    }
    let id = o.as_reference().ok();
    if let Some(id) = id
        && !seen.insert(id)
    {
        return;
    }
    let Ok(d) = deref(doc, o).as_dict().cloned() else { return };
    let mut me = up.clone();
    if let Some(t) = d.get(b"T").ok().and_then(|t| text(doc, t)) {
        me.name = if up.name.is_empty() { t } else { format!("{}.{t}", up.name) };
    }
    if let Ok(ft) = d.get(b"FT").and_then(|f| deref(doc, f).as_name().map(<[u8]>::to_vec)) {
        me.ft = Some(ft);
    }
    if let Ok(ff) = d.get(b"Ff").and_then(|f| deref(doc, f).as_i64()) {
        me.ff = Some(ff);
    }
    if let Ok(v) = d.get(b"V") {
        me.v = Some(deref(doc, v));
    }
    if let Some(da) = d.get(b"DA").ok().and_then(|x| text(doc, x)) {
        me.da = Some(da);
    }
    if let Ok(q) = d.get(b"Q").and_then(|q| deref(doc, q).as_i64()) {
        me.q = Some(q);
    }
    if let Ok(m) = d.get(b"MaxLen").and_then(|m| deref(doc, m).as_i64()) {
        me.max_len = Some(m);
    }
    let kids: Vec<Object> = d.get(b"Kids").ok().and_then(|k| deref(doc, k).as_array().ok().cloned()).unwrap_or_default();
    let is_field = |k: &Object| deref(doc, k).as_dict().is_ok_and(|kd| kd.has(b"T"));
    // Kids with names are fields of their own; the rest are this field's
    // widgets.
    let mut widgets = Vec::new();
    if kids.is_empty() {
        if d.has(b"Rect") {
            widgets.push((id, d.clone()));
        }
    } else {
        for k in &kids {
            if is_field(k) {
                walk(doc, k, &me, depth + 1, seen, annot_page, page_of_id, out);
            } else if let Ok(kd) = deref(doc, k).as_dict() {
                widgets.push((k.as_reference().ok(), kd.clone()));
            }
        }
        if widgets.is_empty() {
            return;
        }
    }
    let flags = me.ff.unwrap_or(0);
    let kind = match me.ft.as_deref() {
        Some(b"Tx") => Kind::Text,
        Some(b"Ch") => Kind::Choice,
        Some(b"Sig") => Kind::Sig,
        Some(b"Btn") if flags & FF_PUSHBUTTON != 0 => Kind::Button,
        Some(b"Btn") if flags & FF_RADIO != 0 => Kind::Radio,
        Some(b"Btn") => Kind::Check,
        _ => return,
    };
    let value = me.v.as_ref().and_then(|v| match v {
        Object::Name(n) => Some(String::from_utf8_lossy(n).into_owned()),
        Object::Array(a) => a.first().and_then(|x| text(doc, x)),
        other => text(doc, other),
    });
    let options = d
        .get(b"Opt")
        .ok()
        .and_then(|o| deref(doc, o).as_array().ok().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|o| match deref(doc, o) {
            Object::Array(pair) => pair.get(1).and_then(|x| text(doc, x)),
            other => text(doc, &other),
        })
        .collect();
    let mut ws = Vec::new();
    for (wid, wd) in widgets {
        let page = wid.and_then(|w| annot_page.get(&w).copied()).or_else(|| wd.get(b"P").ok().and_then(|p| p.as_reference().ok()).and_then(|p| page_of_id.get(&p).copied()));
        let Some(page) = page else { continue };
        let Some(rect) = wd.get(b"Rect").ok().and_then(|r| numbers(doc, r)) else { continue };
        let rect = [rect[0].min(rect[2]), rect[1].min(rect[3]), rect[0].max(rect[2]), rect[1].max(rect[3])];
        let on = wd
            .get(b"AP")
            .ok()
            .and_then(|ap| deref(doc, ap).as_dict().ok().and_then(|ap| ap.get(b"N").ok().map(|n| deref(doc, n))))
            .and_then(|n| n.as_dict().ok().and_then(|n| n.iter().map(|(k, _)| String::from_utf8_lossy(k).into_owned()).find(|k| k != "Off")));
        ws.push(Widget { page, rect, on });
    }
    out.push(Field {
        name: me.name.clone(),
        kind,
        flags,
        value,
        da: me.da.clone(),
        quad: me.q.unwrap_or(0),
        max_len: me.max_len,
        tip: d.get(b"TU").ok().and_then(|t| text(doc, t)).filter(|t| !t.trim().is_empty()),
        options,
        widgets: ws,
    });
}

/// Data paths from field names, so "supplier.name" fills
/// `{"supplier": {"name": ...}}`. A name that clashes with another
/// becomes one flat key.
fn data_paths(fields: &[Field]) -> Vec<Vec<String>> {
    let mut paths: Vec<Vec<String>> = fields.iter().map(|f| f.name.split('.').map(segment).filter(|s| !s.is_empty()).collect::<Vec<_>>()).map(|p| if p.is_empty() { vec!["field".to_owned()] } else { p }).collect();
    // A shared first part on every field (like "topmostSubform") says nothing.
    while paths.len() > 1 && paths.iter().all(|p| p.len() > 1 && p[0] == paths[0][0]) {
        for p in &mut paths {
            p.remove(0);
        }
    }
    let mut leaves: HashSet<Vec<String>> = HashSet::new();
    let mut taken: HashSet<Vec<String>> = HashSet::new();
    let mut out = Vec::new();
    for (f, p) in fields.iter().zip(paths) {
        if f.kind == Kind::Sig {
            out.push(p);
            continue;
        }
        // A clash: a leaf that is also a group, or the same name twice.
        let clash = taken.contains(&p) || (1..p.len()).any(|n| leaves.contains(&p[..n])) || leaves.iter().any(|l| l.len() > p.len() && l[..p.len()] == p[..]);
        let p = if clash {
            let base = p.join("_");
            let mut k = base.clone();
            let mut n = 2;
            while taken.contains(&vec![k.clone()]) || leaves.iter().any(|l| l[0] == k) {
                k = format!("{base}_{n}");
                n += 1;
            }
            vec![k]
        } else {
            p
        };
        for n in 1..=p.len() {
            taken.insert(p[..n].to_vec());
        }
        leaves.insert(p.clone());
        out.push(p);
    }
    out
}

/// A part of a field name as a data name: letters, digits and _.
fn segment(s: &str) -> String {
    let mut s = s.trim().to_owned();
    // "f1_01[0]" is the first f1_01.
    while s.ends_with(']')
        && let Some(i) = s.rfind('[')
    {
        s.truncate(i);
    }
    let mut out = String::new();
    for c in s.chars() {
        if c.is_alphanumeric() || c == '_' {
            out.push(c);
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let out = out.trim_matches('_').to_owned();
    if out.is_empty() {
        return out;
    }
    if out.starts_with(|c: char| c.is_ascii_digit()) || ["true", "false", "null", "and", "or", "not"].contains(&out.as_str()) {
        return format!("f_{out}");
    }
    out
}

fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-').to_owned();
    if out.is_empty() { "form".into() } else { out }
}

/// Sets `path` in a nested data object.
fn put(root: &mut Map<String, J>, path: &[String], v: J) {
    let (last, groups) = path.split_last().expect("paths are never empty");
    let mut cur = root;
    for g in groups {
        cur = cur.entry(g.clone()).or_insert_with(|| json!({})).as_object_mut().expect("groups are objects");
    }
    cur.insert(last.clone(), v);
}

/// Sets `path` in a JSON Schema's properties, making the groups objects.
fn put_schema(root: &mut Map<String, J>, path: &[String], s: J) {
    let (last, groups) = path.split_last().expect("paths are never empty");
    let mut cur = root;
    for g in groups {
        let e = cur.entry(g.clone()).or_insert_with(|| json!({ "type": "object", "properties": {} }));
        cur = e.get_mut("properties").and_then(J::as_object_mut).expect("groups are objects");
    }
    cur.insert(last.clone(), s);
}

fn prop(mut s: J, f: &Field) -> J {
    if let Some(t) = &f.tip {
        s["description"] = json!(t);
    }
    s["x-pdf-field"] = json!(f.name);
    s
}

fn sample_text(f: &Field) -> String {
    if f.kind == Kind::Choice
        && let Some(o) = f.options.first()
    {
        return o.clone();
    }
    let t = f.tip.clone().unwrap_or_else(|| f.name.rsplit('.').next().unwrap_or(&f.name).replace('_', " "));
    match f.max_len {
        // A box with a cell a letter: letters only, as many as it holds.
        Some(m) if m > 0 && f.flags & FF_COMB != 0 => t.chars().filter(|c| !c.is_whitespace()).take(m as usize).collect::<String>().to_uppercase(),
        Some(m) if m > 0 => t.chars().take(m as usize).collect(),
        _ => t,
    }
}

fn dedup(v: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    v.into_iter().filter(|s| seen.insert(s.clone())).collect()
}

fn quote(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 { format!("1 {one}") } else { format!("{n} {many}") }
}

/// Rounded to hundredths of a point.
fn r2(v: f64) -> J {
    let r = (v * 100.0).round() / 100.0;
    if r.fract() == 0.0 && r.abs() < 1e9 { json!(r as i64) } else { json!(r) }
}

/// The font, size and colour from a field's default appearance
/// ("/Helv 10 Tf 0 0 0 rg").
struct Da {
    font: &'static str,
    bold: bool,
    size: Option<f64>,
    color: Option<String>,
}

fn parse_da(s: &str) -> Da {
    let t: Vec<&str> = s.split_whitespace().collect();
    let mut da = Da { font: "Sans", bold: false, size: None, color: None };
    let num = |i: usize| t.get(i).and_then(|v| v.parse::<f64>().ok());
    for (i, w) in t.iter().enumerate() {
        match *w {
            "Tf" if i >= 2 => {
                da.size = num(i - 1);
                let f = t[i - 2].trim_start_matches('/').to_ascii_lowercase();
                da.font = if f.starts_with("ti") || f.contains("times") || (f.contains("serif") && !f.contains("sans")) {
                    "Serif"
                } else if f.starts_with("co") || f.contains("mono") {
                    "Mono"
                } else {
                    "Sans"
                };
                da.bold = f.contains("bold") || f.ends_with("bo");
            }
            "g" if i >= 1 => da.color = num(i - 1).map(|g| hex(g, g, g)),
            "rg" if i >= 3 => {
                if let (Some(r), Some(g), Some(b)) = (num(i - 3), num(i - 2), num(i - 1)) {
                    da.color = Some(hex(r, g, b));
                }
            }
            "k" if i >= 4 => {
                if let (Some(c), Some(m), Some(y), Some(k)) = (num(i - 4), num(i - 3), num(i - 2), num(i - 1)) {
                    da.color = Some(hex((1.0 - c) * (1.0 - k), (1.0 - m) * (1.0 - k), (1.0 - y) * (1.0 - k)));
                }
            }
            _ => {}
        }
    }
    da
}

fn hex(r: f64, g: f64, b: f64) -> String {
    let c = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", c(r), c(g), c(b))
}

fn deref(doc: &Document, o: &Object) -> Object {
    let mut o = o.clone();
    for _ in 0..8 {
        match o {
            Object::Reference(r) => o = doc.get_object(r).cloned().unwrap_or(Object::Null),
            other => return other,
        }
    }
    Object::Null
}

/// A PDF text string: UTF-16 with a byte order mark, UTF-8 with one, or
/// PDFDocEncoding (read as Latin-1, which it matches for letters).
fn text(doc: &Document, o: &Object) -> Option<String> {
    match deref(doc, o) {
        Object::String(b, _) => Some(if let Some(u) = b.strip_prefix(&[0xFE, 0xFF]) {
            String::from_utf16_lossy(&u.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect::<Vec<_>>())
        } else if let Some(u) = b.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
            String::from_utf8_lossy(u).into_owned()
        } else {
            b.iter().map(|&c| c as char).collect()
        }),
        Object::Name(n) => Some(String::from_utf8_lossy(&n).into_owned()),
        _ => None,
    }
}

fn numbers(doc: &Document, o: &Object) -> Option<[f64; 4]> {
    let a = deref(doc, o).as_array().ok()?.clone();
    let v: Vec<f64> = a.iter().filter_map(|x| deref(doc, x).as_float().ok().map(f64::from)).collect();
    <[f64; 4]>::try_from(v.as_slice()).ok().filter(|v| v.iter().all(|x| x.is_finite()))
}

fn inherited(doc: &Document, page: ObjectId, key: &[u8]) -> Option<Object> {
    let mut cur = Some(page);
    for _ in 0..32 {
        let d = doc.get_dictionary(cur?).ok()?;
        if let Ok(v) = d.get(key) {
            return Some(deref(doc, v));
        }
        cur = d.get(b"Parent").ok().and_then(|p| p.as_reference().ok());
    }
    None
}

/// The page's media box, as the letterhead uses it.
fn media_box(doc: &Document, page: ObjectId) -> [f64; 4] {
    let b = inherited(doc, page, b"MediaBox").and_then(|m| numbers(doc, &m)).unwrap_or([0.0, 0.0, 612.0, 792.0]);
    let b = [b[0].min(b[2]), b[1].min(b[3]), b[0].max(b[2]), b[1].max(b[3])];
    if b[2] - b[0] < 1.0 || b[3] - b[1] < 1.0 { [0.0, 0.0, 612.0, 792.0] } else { b }
}

/// The PDF without its form: no fields, no widgets (so the values the form
/// held are not kept), and nothing left over.
fn blank_form(mut doc: Document) -> Result<Vec<u8>, String> {
    if let Ok(root) = doc.trailer.get(b"Root").and_then(Object::as_reference)
        && let Ok(c) = doc.get_dictionary_mut(root)
    {
        c.remove(b"AcroForm");
    }
    for pid in doc.get_pages().into_values().collect::<Vec<_>>() {
        let annots = doc.get_dictionary(pid).ok().and_then(|p| p.get(b"Annots").ok().cloned());
        let Some(annots) = annots else { continue };
        let list = deref(&doc, &annots).as_array().cloned().unwrap_or_default();
        let keep: Vec<Object> = list.into_iter().filter(|a| !deref(&doc, a).as_dict().is_ok_and(is_widget)).collect();
        if let Ok(p) = doc.get_dictionary_mut(pid) {
            if keep.is_empty() {
                p.remove(b"Annots");
            } else {
                p.set("Annots", keep);
            }
        }
    }
    doc.prune_objects();
    let mut out = Vec::new();
    doc.save_to(&mut out).map_err(|e| format!("the background PDF could not be written ({e})"))?;
    Ok(out)
}

fn is_widget(d: &Dictionary) -> bool {
    d.get(b"Subtype").and_then(Object::as_name).is_ok_and(|n| n == b"Widget")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_become_data_paths() {
        assert_eq!(segment("f1_01[0]"), "f1_01");
        assert_eq!(segment("Phone (home)"), "Phone_home");
        assert_eq!(segment("2nd line"), "f_2nd_line");
        assert_eq!(segment("not"), "f_not");
        assert_eq!(slug("Supplier Form (v2)"), "supplier-form-v2");
    }

    #[test]
    fn reads_default_appearance() {
        let d = parse_da("/TiBo 11 Tf 1 0 0 rg");
        assert_eq!((d.font, d.bold, d.size, d.color.as_deref()), ("Serif", true, Some(11.0), Some("#ff0000")));
        let d = parse_da("/Helv 0 Tf 0 g");
        assert_eq!((d.font, d.bold, d.size, d.color.as_deref()), ("Sans", false, Some(0.0), Some("#000000")));
    }
}
