//! The template being designed, as JSON, and the edits the designer makes
//! to it: finding a block by its path, adding, removing, moving and
//! copying blocks, undo and redo, the block tree, blocks made from data,
//! and where blocks landed on the rendered pages.
//!
//! Block paths are the ones the engine uses in its messages and outlines:
//! `body[3]`, `page.headers[0].blocks[1].columns[0].blocks[2]`,
//! `body[5].cases.paid[0]`.

use serde_json::{Map, Value as J, json};
use std::collections::BTreeMap;

/// One step of a path: a key in an object or a place in a list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seg {
    Key(String),
    Index(usize),
}

/// Splits `body[3].columns[0].blocks[1]` into its steps.
pub fn parse_path(path: &str) -> Option<Vec<Seg>> {
    let mut out = Vec::new();
    if path.is_empty() {
        return Some(out);
    }
    for part in path.split('.') {
        let (key, mut rest) = match part.find('[') {
            Some(i) => (&part[..i], &part[i..]),
            None => (part, ""),
        };
        if !key.is_empty() {
            out.push(Seg::Key(key.to_owned()));
        } else if rest.is_empty() {
            return None;
        }
        while let Some(r) = rest.strip_prefix('[') {
            let end = r.find(']')?;
            out.push(Seg::Index(r[..end].parse().ok()?));
            rest = &r[end + 1..];
        }
        if !rest.is_empty() {
            return None;
        }
    }
    Some(out)
}

pub fn join_path(segs: &[Seg]) -> String {
    let mut s = String::new();
    for g in segs {
        match g {
            Seg::Key(k) => {
                if !s.is_empty() {
                    s.push('.');
                }
                s.push_str(k);
            }
            Seg::Index(i) => s.push_str(&format!("[{i}]")),
        }
    }
    s
}

pub fn get<'a>(root: &'a J, path: &str) -> Option<&'a J> {
    let mut v = root;
    for s in parse_path(path)? {
        v = match s {
            Seg::Key(k) => v.get(&k)?,
            Seg::Index(i) => v.get(i)?,
        };
    }
    Some(v)
}

pub fn get_mut<'a>(root: &'a mut J, path: &str) -> Option<&'a mut J> {
    let mut v = root;
    for s in parse_path(path)? {
        v = match s {
            Seg::Key(k) => v.get_mut(&k)?,
            Seg::Index(i) => v.get_mut(i)?,
        };
    }
    Some(v)
}

/// The list a block sits in and its place there: `body[3]` is (`body`, 3).
pub fn split_last(path: &str) -> Option<(String, usize)> {
    let mut segs = parse_path(path)?;
    match segs.pop()? {
        Seg::Index(i) => Some((join_path(&segs), i)),
        Seg::Key(_) => None,
    }
}

/// The path of the nearest block at or above `path` (a message's path may
/// point into a block, like `body[2].columns[1].cell`).
pub fn block_at(root: &J, path: &str) -> Option<String> {
    let mut segs = parse_path(path)?;
    loop {
        if let Some(Seg::Index(_)) = segs.last() {
            let p = join_path(&segs);
            if get(root, &p).and_then(|b| b.get("type")).is_some_and(J::is_string) {
                return Some(p);
            }
        }
        segs.pop()?;
    }
}

/// The lists of blocks inside a block, with names for the tree.
pub fn child_lists(block: &J, path: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut list = |label: String, key: &str| out.push((label, format!("{path}.{key}")));
    let t = block.get("type").and_then(J::as_str).unwrap_or("");
    match t {
        "row" | "table" => {
            if let Some(cols) = block.get("columns").and_then(J::as_array) {
                for (i, c) in cols.iter().enumerate() {
                    if t == "row" || c.get("blocks").is_some() {
                        list(format!("Column {}", i + 1), &format!("columns[{i}].blocks"));
                    }
                }
            }
        }
        "group" | "repeat" | "grid" => list(String::new(), "blocks"),
        "list" => {
            if block.get("blocks").is_some() {
                list(String::new(), "blocks");
            }
        }
        "if" => {
            list("Then".into(), "then");
            list("Else".into(), "else");
        }
        "switch" => {
            if let Some(c) = block.get("cases").and_then(J::as_object) {
                for k in c.keys() {
                    if k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
                        list(format!("When {k}"), &format!("cases.{k}"));
                    }
                }
            }
            list("Otherwise".into(), "default");
        }
        _ => {}
    }
    if matches!(t, "list" | "table" | "repeat") && block.get("empty").is_some() {
        list("When empty".into(), "empty");
    }
    out
}

/// The top-level lists of blocks: page headers, footers, fixed items and
/// the body.
pub fn sections(root: &J) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let page = root.get("page");
    for (key, name) in [("headers", "Header"), ("footers", "Footer"), ("fixed", "Fixed")] {
        if let Some(a) = page.and_then(|p| p.get(key)).and_then(J::as_array) {
            for (i, b) in a.iter().enumerate() {
                let on = b.get("on").map(on_label).unwrap_or_default();
                let on = if on.is_empty() { String::new() } else { format!(" ({on})") };
                out.push((format!("{name} {}{on}", i + 1), format!("page.{key}[{i}].blocks")));
            }
        }
    }
    out.push(("Body".into(), "body".into()));
    out
}

fn on_label(v: &J) -> String {
    match v {
        J::String(s) => match s.as_str() {
            "all" => String::new(),
            "first" => "first page".into(),
            "rest" => "later pages".into(),
            "last" => "last page".into(),
            other => other.into(),
        },
        J::Number(n) => format!("page {n}"),
        J::Array(a) => format!("pages {}", a.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(", ")),
        other => other.to_string(),
    }
}

/// What the tree shows for a block: its label, or its kind and a peek at
/// its content.
pub fn block_title(b: &J) -> String {
    if let Some(l) = b.get("label").and_then(J::as_str).filter(|l| !l.is_empty()) {
        return l.to_owned();
    }
    let t = b.get("type").and_then(J::as_str).unwrap_or("block");
    let peek = match t {
        "text" | "paragraph" => b.get("text").and_then(J::as_str).map(str::to_owned),
        "table" | "list" | "repeat" => b.get("each").and_then(J::as_str).map(|e| format!("each {e}")),
        "image" => b.get("src").and_then(J::as_str).map(str::to_owned),
        "if" => b.get("test").and_then(J::as_str).map(|e| format!("if {e}")),
        "switch" => b.get("value").and_then(J::as_str).map(|e| format!("by {e}")),
        "qr" | "barcode" => b.get("value").and_then(J::as_str).map(str::to_owned),
        "signature" => b.get("name").and_then(J::as_str).map(str::to_owned),
        _ => None,
    };
    let name = kind_name(t);
    match peek {
        Some(p) if !p.trim().is_empty() => {
            let p: String = p.split_whitespace().collect::<Vec<_>>().join(" ");
            let short: String = p.chars().take(40).collect();
            let more = if p.chars().count() > 40 { "…" } else { "" };
            format!("{name}: {short}{more}")
        }
        _ => name.to_owned(),
    }
}

/// Block kinds the designer can add, in menu order: (type, name, what it is).
pub const KINDS: &[(&str, &str, &str)] = &[
    ("text", "Text", "One line or a few: a name, a number, a heading"),
    ("paragraph", "Paragraph", "Running text that wraps and can break across pages"),
    ("table", "Table", "One row per item of a list, with a header that repeats on each page"),
    ("list", "List", "Bulleted or numbered items"),
    ("repeat", "Repeat", "Any blocks, once for each item of a list"),
    ("row", "Columns", "Blocks side by side"),
    ("group", "Group", "Blocks kept together, with a shared frame"),
    ("grid", "Grid", "Blocks in equal cells, a set number to a line"),
    ("image", "Picture", "A logo, photo or signature"),
    ("summary", "Totals", "Label and amount lines, aligned right"),
    ("if", "Show if", "Blocks shown only when a test is true"),
    ("qr", "QR code", "A QR code from text or a link"),
    ("barcode", "Barcode", "Code 128, Code 39, EAN-13, UPC-A or ITF-14"),
    ("signature", "Signature field", "A box signed with a certificate when rendered, or left for the reader to sign"),
    ("rule", "Line", "A horizontal line"),
    ("spacer", "Space", "Empty room of a set height"),
    ("page_break", "Page break", "Start a new page"),
];

pub fn kind_name(t: &str) -> &'static str {
    KINDS.iter().find(|k| k.0 == t).map(|k| k.1).unwrap_or(match t {
        "switch" => "Choice",
        _ => "Block",
    })
}

/// A new block of a kind, filled enough to render. `list` is the name of a
/// list in the sample data to start tables, lists and repeats from.
pub fn new_block(kind: &str, list: Option<&str>) -> J {
    let each = list.unwrap_or("items");
    match kind {
        "text" => json!({ "type": "text", "text": "Text" }),
        "paragraph" => json!({ "type": "paragraph", "text": "Write the paragraph here. Put data in with {{ }}, like {{ customer.name }}." }),
        "table" => json!({
            "type": "table", "each": each, "as": "item",
            "header": { "repeat": true, "style": { "weight": "bold" } },
            "grid": "rows",
            "columns": [
                { "header": "#", "cell": "{{ $number }}", "width": 24, "align": "right" },
                { "header": "Item", "cell": "{{ item }}" }
            ]
        }),
        "list" => json!({ "type": "list", "each": each, "as": "item", "text": "{{ item }}", "marker": "bullet" }),
        "repeat" => json!({ "type": "repeat", "each": each, "as": "item", "blocks": [ { "type": "text", "text": "{{ $number }}" } ] }),
        "row" => json!({ "type": "row", "gap": 12, "columns": [ { "blocks": [ { "type": "text", "text": "Left" } ] }, { "blocks": [ { "type": "text", "text": "Right" } ] } ] }),
        "group" => json!({ "type": "group", "padding": 8, "border": { "width": 0.6, "color": "#d0d7de" }, "blocks": [ { "type": "text", "text": "Grouped text" } ] }),
        "grid" => json!({ "type": "grid", "columns": 3, "gap": 8, "blocks": [ { "type": "text", "text": "Cell 1" }, { "type": "text", "text": "Cell 2" }, { "type": "text", "text": "Cell 3" } ] }),
        "image" => json!({ "type": "image", "src": "", "width": 120, "height": 60, "fit": "contain", "missing": "placeholder", "alt": "Picture" }),
        "summary" => json!({ "type": "summary", "lines": [ { "label": "Total", "value": "0" } ] }),
        "if" => json!({ "type": "if", "test": "true", "then": [ { "type": "text", "text": "Shown when the test is true" } ] }),
        "qr" => json!({ "type": "qr", "value": "https://example.com", "width": 72 }),
        "barcode" => json!({ "type": "barcode", "symbology": "code128", "value": "PF-0001", "height": 40 }),
        "signature" => json!({ "type": "signature", "name": "Signature", "width": 170, "height": 50, "border": { "width": 0.5, "color": "#d0d7de", "style": "dashed" } }),
        "rule" => json!({ "type": "rule", "margin": [4, 0] }),
        "spacer" => json!({ "type": "spacer", "height": 12 }),
        "page_break" => json!({ "type": "page_break" }),
        other => json!({ "type": other }),
    }
}

/// A new, empty template: an A4 page with a title.
pub fn blank_template() -> J {
    json!({
        "format": "pagefern-template/1",
        "name": "New template",
        "locale": "en-IN",
        "currency": "INR",
        "styles": {
            "base": { "font": "Sans", "size": 10, "color": "#1f2328", "line_height": 1.35 },
            "title": { "size": 18, "weight": "bold" }
        },
        "data": { "samples": { "sample": "input.json" } },
        "page": { "size": "A4", "margin": [36, 36, 36, 36] },
        "body": [
            { "type": "text", "text": "{{ title ?? 'Title' }}", "style": "title", "margin": [0, 0, 8, 0] }
        ]
    })
}

/// Undo and redo over whole snapshots of the template.
#[derive(Default)]
pub struct History {
    back: Vec<J>,
    forward: Vec<J>,
}

impl History {
    pub const LIMIT: usize = 200;

    /// Remembers `before` as the state to undo to.
    pub fn push(&mut self, before: J) {
        if self.back.last() == Some(&before) {
            return;
        }
        self.back.push(before);
        if self.back.len() > Self::LIMIT {
            self.back.remove(0);
        }
        self.forward.clear();
    }

    pub fn undo(&mut self, now: &mut J) -> bool {
        match self.back.pop() {
            Some(prev) => {
                self.forward.push(std::mem::replace(now, prev));
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self, now: &mut J) -> bool {
        match self.forward.pop() {
            Some(next) => {
                self.back.push(std::mem::replace(now, next));
                true
            }
            None => false,
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.back.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.forward.is_empty()
    }

    /// How many steps can be undone.
    #[cfg(test)]
    pub fn depth(&self) -> usize {
        self.back.len()
    }
}

/// An edit spread over several frames, such as typing in a field or dragging
/// a colour or a number: undone in one step once it ends.
#[derive(Default)]
pub struct Pending(Option<J>);

impl Pending {
    /// Remembers the template as it was before the edit's first change.
    pub fn begin(&mut self, tpl: &J) {
        if self.0.is_none() {
            self.0 = Some(tpl.clone());
        }
    }

    pub fn is_open(&self) -> bool {
        self.0.is_some()
    }

    /// Ends the edit now, as one step to undo.
    pub fn end(&mut self, tpl: &J, history: &mut History) {
        if let Some(b) = self.0.take()
            && b != *tpl
        {
            history.push(b);
        }
    }

    /// Called once a frame: the edit ends once no field has focus and no
    /// mouse button is held, so a whole drag is one step.
    pub fn frame(&mut self, tpl: &J, history: &mut History, focused: bool, pointer_down: bool) {
        if !focused && !pointer_down {
            self.end(tpl, history);
        }
    }
}

/// Puts `block` into the list at `list` (made if missing) at `index` (or
/// the end). Returns the new block's path.
pub fn insert(root: &mut J, list: &str, index: Option<usize>, block: J) -> Option<String> {
    let segs = parse_path(list)?;
    let mut v = &mut *root;
    for s in &segs {
        v = match s {
            Seg::Key(k) => {
                if !v.is_object() {
                    return None;
                }
                let m = v.as_object_mut()?;
                m.entry(k.clone()).or_insert_with(|| J::Array(Vec::new()))
            }
            Seg::Index(i) => v.get_mut(*i)?,
        };
    }
    let a = v.as_array_mut()?;
    let i = index.unwrap_or(a.len()).min(a.len());
    a.insert(i, block);
    Some(format!("{list}[{i}]"))
}

/// Takes the block at `path` out and returns it.
pub fn remove(root: &mut J, path: &str) -> Option<J> {
    let (list, i) = split_last(path)?;
    let a = get_mut(root, &list)?.as_array_mut()?;
    (i < a.len()).then(|| a.remove(i))
}

/// Moves a block up (`by` < 0) or down in its list. Returns its new path.
pub fn shift(root: &mut J, path: &str, by: isize) -> Option<String> {
    let (list, i) = split_last(path)?;
    let a = get_mut(root, &list)?.as_array_mut()?;
    let j = i as isize + by;
    if j < 0 || j as usize >= a.len() || i >= a.len() {
        return None;
    }
    a.swap(i, j as usize);
    Some(format!("{list}[{j}]"))
}

/// Puts a copy of the block right after it. Returns the copy's path.
pub fn duplicate(root: &mut J, path: &str) -> Option<String> {
    let b = get(root, path)?.clone();
    let (list, i) = split_last(path)?;
    insert(root, &list, Some(i + 1), b)
}

/// Moves the block at `from` into `list` at `index`, for drag and drop in
/// the tree. Returns the block's new path.
pub fn move_to(root: &mut J, from: &str, list: &str, index: usize) -> Option<String> {
    // A block can't go inside itself.
    if list == from || list.starts_with(&format!("{from}.")) || list.starts_with(&format!("{from}[")) {
        return None;
    }
    let (from_list, from_i) = split_last(from)?;
    let b = get(root, from)?.clone();
    let mut index = index;
    // Taking the block out first shifts the places after it in the same
    // list, and the paths of lists inside later blocks of that list.
    let target = rebase_after_remove(list, &from_list, from_i);
    if target == from_list && index > from_i {
        index -= 1;
    }
    remove(root, from)?;
    insert(root, &target, Some(index), b)
}

/// The path `p` once the item at `list[i]` is removed.
fn rebase_after_remove(p: &str, list: &str, i: usize) -> String {
    let prefix = format!("{list}[");
    if let Some(rest) = p.strip_prefix(&prefix)
        && let Some(end) = rest.find(']')
        && let Ok(k) = rest[..end].parse::<usize>()
        && k > i
    {
        return format!("{list}[{}]{}", k - 1, &rest[end + 1..]);
    }
    p.to_owned()
}

/// Where blocks added "inside" a block go: its first list of blocks.
pub fn inner_list(root: &J, path: &str) -> Option<String> {
    let b = get(root, path)?;
    child_lists(b, path).into_iter().next().map(|(_, l)| l)
}

/// What a block can be wrapped in: (kind, menu name).
pub const WRAPS: &[(&str, &str)] = &[("group", "A group"), ("row", "Columns (it on the left)"), ("grid", "A grid")];

/// Puts the block at `path` inside a new block of `kind` (group, row or
/// grid) in its place. Returns the new block's path, which is the old one.
pub fn wrap(root: &mut J, path: &str, kind: &str) -> Option<String> {
    let b = get(root, path)?.clone();
    let outer = match kind {
        "group" => json!({ "type": "group", "blocks": [b] }),
        "row" => json!({ "type": "row", "gap": 12, "columns": [ { "blocks": [b] }, { "blocks": [] } ] }),
        "grid" => json!({ "type": "grid", "columns": 2, "gap": 8, "blocks": [b] }),
        _ => return None,
    };
    *get_mut(root, path)? = outer;
    Some(path.to_owned())
}

/// Whether a block holds blocks that can stand on their own in its place:
/// a group, grid or columns.
pub fn can_unwrap(b: &J) -> bool {
    matches!(b.get("type").and_then(J::as_str), Some("group" | "grid" | "row"))
}

/// Replaces a group, grid or columns with the blocks inside it (columns
/// one after the other). Returns the path of the first of them, or of the
/// place it was when it held none.
pub fn unwrap(root: &mut J, path: &str) -> Option<String> {
    let b = get(root, path)?.clone();
    if !can_unwrap(&b) {
        return None;
    }
    let inner: Vec<J> = match b.get("type").and_then(J::as_str) {
        Some("row") => b.get("columns").and_then(J::as_array).into_iter().flatten().flat_map(|c| c.get("blocks").and_then(J::as_array).cloned().unwrap_or_default()).collect(),
        _ => b.get("blocks").and_then(J::as_array).cloned().unwrap_or_default(),
    };
    let (list, i) = split_last(path)?;
    let a = get_mut(root, &list)?.as_array_mut()?;
    if i >= a.len() {
        return None;
    }
    a.splice(i..=i, inner);
    Some(path.to_owned())
}

/// A block's own text style, apart from a named style: the object in
/// `style` (or the object after a name, in `["name", {...}]`).
pub fn style_parts(v: Option<&J>) -> (Option<String>, Map<String, J>) {
    match v {
        Some(J::String(n)) => (Some(n.clone()), Map::new()),
        Some(J::Object(o)) => (None, o.clone()),
        Some(J::Array(a)) => {
            let name = a.iter().find_map(|x| x.as_str().map(str::to_owned));
            let mut own = Map::new();
            for x in a {
                if let Some(o) = x.as_object() {
                    own.extend(o.clone());
                }
            }
            (name, own)
        }
        _ => (None, Map::new()),
    }
}

/// The `style` value for a named style and own settings: nothing, the
/// name, the object, or both as `["name", {...}]`.
pub fn style_value(name: Option<String>, own: Map<String, J>) -> Option<J> {
    match (name, own.is_empty()) {
        (None, true) => None,
        (Some(n), true) => Some(J::String(n)),
        (None, false) => Some(J::Object(own)),
        (Some(n), false) => Some(json!([n, own])),
    }
}

/// Sets `key` of the object at `path`; `None` removes it.
pub fn set_key(root: &mut J, path: &str, key: &str, value: Option<J>) -> bool {
    let Some(o) = get_mut(root, path).and_then(J::as_object_mut) else { return false };
    match value {
        Some(v) => {
            if o.get(key) == Some(&v) {
                return false;
            }
            o.insert(key.to_owned(), v);
        }
        None => {
            if o.remove(key).is_none() {
                return false;
            }
        }
    }
    true
}

/// Reads what someone typed for a length or number: `12` → 12, `10mm`,
/// `50%`, `1fr` stay text, empty is nothing.
pub fn parse_length(s: &str) -> Option<J> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    match s.parse::<f64>() {
        Ok(n) => serde_json::Number::from_f64(n).map(J::Number),
        Err(_) => Some(J::String(s.to_owned())),
    }
}

/// Reads margins or padding: `8` → 8, `4 8` → [4, 8], `1 2 3 4` → [1, 2, 3, 4].
pub fn parse_edges(s: &str) -> Option<J> {
    let parts: Vec<J> = s.split([' ', ',']).filter(|p| !p.trim().is_empty()).filter_map(parse_length).collect();
    match parts.len() {
        0 => None,
        1 => parts.into_iter().next(),
        2 | 4 => Some(J::Array(parts)),
        _ => None,
    }
}

/// Shows a length or edges value as text to edit.
pub fn show_value(v: Option<&J>) -> String {
    match v {
        None | Some(J::Null) => String::new(),
        Some(J::String(s)) => s.clone(),
        Some(J::Number(n)) => n.to_string(),
        Some(J::Array(a)) => a.iter().map(|x| show_value(Some(x))).collect::<Vec<_>>().join(" "),
        Some(other) => other.to_string(),
    }
}

/// A value in the sample data, for the data tree.
#[derive(Clone, Debug, PartialEq)]
pub struct DataNode {
    /// Its path in expressions: `customer.name`, `lines`.
    pub path: String,
    pub name: String,
    pub kind: DataKind,
    /// A short look at the value.
    pub peek: String,
    pub children: Vec<DataNode>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataKind {
    Value,
    Object,
    /// A list of objects (rows for a table).
    Rows,
    /// A list of plain values.
    Values,
}

/// The sample input as a tree of paths. A list shows the fields of its
/// items (from all items, so optional fields appear too) as `@.field`.
pub fn data_tree(sample: &J) -> Vec<DataNode> {
    fn node(name: &str, path: String, v: &J, depth: usize) -> DataNode {
        let (kind, peek, children) = match v {
            J::Object(m) => (DataKind::Object, format!("{} fields", m.len()), if depth > 6 { Vec::new() } else { fields(m, &path, depth) }),
            J::Array(a) => {
                let objs: Vec<&Map<String, J>> = a.iter().filter_map(J::as_object).collect();
                if !objs.is_empty() {
                    let mut merged = Map::new();
                    for o in &objs {
                        for (k, x) in o.iter() {
                            merged.entry(k.clone()).or_insert_with(|| x.clone());
                        }
                    }
                    let children = if depth > 6 { Vec::new() } else { fields(&merged, "@", depth) };
                    (DataKind::Rows, format!("{} items", a.len()), children)
                } else {
                    (DataKind::Values, format!("{} items", a.len()), Vec::new())
                }
            }
            J::String(s) => {
                let short: String = s.chars().take(30).collect();
                let more = if s.chars().count() > 30 { "…" } else { "" };
                (DataKind::Value, format!("\"{short}{more}\""), Vec::new())
            }
            other => (DataKind::Value, other.to_string(), Vec::new()),
        };
        DataNode { path, name: name.to_owned(), kind, peek, children }
    }
    fn fields(m: &Map<String, J>, base: &str, depth: usize) -> Vec<DataNode> {
        m.iter()
            .map(|(k, v)| {
                let path = if base.is_empty() { k.clone() } else if base == "@" { format!("@.{k}") } else { format!("{base}.{k}") };
                node(k, path, v, depth + 1)
            })
            .collect()
    }
    match sample {
        J::Object(m) => fields(m, "", 0),
        _ => Vec::new(),
    }
}

/// A block for a value dropped from the data tree: a text for a value, a
/// table for a list of objects, a list for a list of values. `item` is the
/// loop name to use when the path is a field of a list item (`@.qty`).
pub fn block_for(node: &DataNode, item: Option<&str>) -> J {
    let expr = match (node.path.strip_prefix("@."), item) {
        (Some(f), Some(it)) => format!("{it}.{f}"),
        _ => node.path.clone(),
    };
    match node.kind {
        DataKind::Value | DataKind::Object => json!({ "type": "text", "text": format!("{{{{ {expr} }}}}"), "label": label_of(&node.name) }),
        DataKind::Values => json!({ "type": "list", "each": expr, "as": "item", "text": "{{ item }}", "marker": "bullet", "label": label_of(&node.name) }),
        DataKind::Rows => {
            let it = singular(&node.name);
            let mut cols = vec![json!({ "header": "#", "cell": "{{ $number }}", "width": 24, "align": "right" })];
            for c in node.children.iter().filter(|c| c.kind == DataKind::Value).take(6) {
                let numeric = c.peek.parse::<f64>().is_ok() || c.peek.trim_matches('"').parse::<f64>().is_ok();
                let mut col = json!({ "header": label_of(&c.name), "cell": format!("{{{{ {it}.{} }}}}", c.name) });
                if numeric {
                    col["align"] = json!("right");
                }
                cols.push(col);
            }
            json!({
                "type": "table", "label": label_of(&node.name), "each": expr, "as": it,
                "header": { "repeat": true, "style": { "weight": "bold" } },
                "grid": "rows",
                "columns": cols
            })
        }
    }
}

/// A column for a field of the table's items, dropped onto a table.
pub fn column_for(node: &DataNode, item: &str) -> Option<J> {
    let f = node.path.strip_prefix("@.")?;
    Some(json!({ "header": label_of(&node.name), "cell": format!("{{{{ {item}.{f} }}}}") }))
}

/// `unit_price` → `Unit price`.
pub fn label_of(name: &str) -> String {
    let s = name.replace(['_', '-'], " ");
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().chain(c).collect(),
        None => String::new(),
    }
}

/// A loop name from a list's name: `lines` → `line`, `addresses` → `address`.
pub fn singular(name: &str) -> String {
    let n = name.to_ascii_lowercase();
    let s = if let Some(b) = n.strip_suffix("ies") {
        format!("{b}y")
    } else if n.ends_with("sses") || n.ends_with("xes") || n.ends_with("ches") || n.ends_with("shes") {
        n[..n.len() - 2].to_owned()
    } else if let Some(b) = n.strip_suffix('s').filter(|b| !b.ends_with('s') && !b.is_empty()) {
        b.to_owned()
    } else {
        format!("{n}_item")
    };
    let s: String = s.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    if s.starts_with(|c: char| c.is_ascii_digit()) { format!("_{s}") } else { s }
}

/// The loop names in scope at a block: the `as` of each table, list or
/// repeat it sits inside, innermost last. Used to bind dropped fields.
pub fn loops_around(root: &J, path: &str) -> Vec<(String, String)> {
    let Some(segs) = parse_path(path) else { return Vec::new() };
    let mut out = Vec::new();
    for n in 1..segs.len() {
        if !matches!(segs[n - 1], Seg::Index(_)) {
            continue;
        }
        let p = join_path(&segs[..n]);
        if let Some(b) = get(root, &p)
            && matches!(b.get("type").and_then(J::as_str), Some("table" | "list" | "repeat"))
        {
            let each = b.get("each").and_then(J::as_str).unwrap_or("").to_owned();
            let name = b.get("as").and_then(J::as_str).unwrap_or("item").to_owned();
            out.push((each, name));
        }
    }
    out
}

/// Where a block landed on a page, in points from the page's top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.x + self.w && y >= self.y && y <= self.y + self.h
    }

    fn area(&self) -> f32 {
        self.w.max(0.1) * self.h.max(0.1)
    }
}

/// The blocks on one page: path → the boxes it covers (a block broken by a
/// page edge or repeated per item has several).
pub type PageBoxes = BTreeMap<String, Vec<Rect>>;

/// Joins a page's outline pieces into boxes: pieces of the same block that
/// touch top to bottom become one box.
pub fn collect_boxes(items: &[pe_layout::Item]) -> PageBoxes {
    let mut raw: BTreeMap<String, Vec<Rect>> = BTreeMap::new();
    fn walk(items: &[pe_layout::Item], raw: &mut BTreeMap<String, Vec<Rect>>) {
        for i in items {
            match i {
                pe_layout::Item::Outline { path, x, y, w, h } => raw.entry(path.to_string()).or_default().push(Rect { x: *x, y: *y, w: *w, h: *h }),
                pe_layout::Item::Group { items, .. } => walk(items, raw),
                _ => {}
            }
        }
    }
    walk(items, &mut raw);
    let mut out = PageBoxes::new();
    for (path, mut rs) in raw {
        rs.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
        let mut merged: Vec<Rect> = Vec::new();
        for r in rs {
            if let Some(m) = merged.last_mut()
                && (m.x - r.x).abs() < 0.5
                && (m.w - r.w).abs() < 0.5
                && r.y <= m.y + m.h + 0.5
            {
                let bottom = (m.y + m.h).max(r.y + r.h);
                m.h = bottom - m.y;
                continue;
            }
            merged.push(r);
        }
        out.insert(path, merged);
    }
    out
}

/// The innermost block under a point: the smallest box that holds it.
pub fn hit(boxes: &PageBoxes, x: f32, y: f32) -> Option<&str> {
    boxes
        .iter()
        .flat_map(|(p, rs)| rs.iter().map(move |r| (p, r)))
        .filter(|(_, r)| r.contains(x, y))
        .min_by(|a, b| a.1.area().total_cmp(&b.1.area()).then(b.0.len().cmp(&a.0.len())))
        .map(|(p, _)| p.as_str())
}

#[cfg(test)]
mod tests {

    #[test]
    fn one_colour_drag_is_one_undo_step() {
        let mut tpl = json!({ "body": [{ "type": "text", "text": "Hi" }] });
        let start = tpl.clone();
        let mut h = History::default();
        let mut p = Pending::default();
        // Twenty frames of dragging the colour picker, button held.
        for i in 0..20 {
            p.begin(&tpl);
            set_key(&mut tpl, "body[0]", "background", Some(J::String(format!("#0000{i:02x}"))));
            p.frame(&tpl, &mut h, false, true);
        }
        assert!(p.is_open());
        assert_eq!(h.depth(), 0);
        // Let go: one step, which undoes the whole drag.
        p.frame(&tpl, &mut h, false, false);
        assert!(!p.is_open());
        assert_eq!(h.depth(), 1);
        assert!(h.undo(&mut tpl));
        assert_eq!(tpl, start);
        // Typing in a field stays open while it has focus.
        p.begin(&tpl);
        set_key(&mut tpl, "body[0]", "label", Some(J::String("A".into())));
        p.frame(&tpl, &mut h, true, false);
        assert!(p.is_open());
    }

    use super::*;

    #[test]
    fn paths_round_trip() {
        for p in ["body[3]", "page.headers[0].blocks[1].columns[0].blocks[2]", "body[5].cases.paid[0]", "body"] {
            assert_eq!(join_path(&parse_path(p).unwrap()), p);
        }
        assert!(parse_path("body[x]").is_none());
        assert!(parse_path("body[1").is_none());
        assert_eq!(split_last("body[2].then[0]"), Some(("body[2].then".into(), 0)));
    }

    #[test]
    fn edits() {
        let mut t = blank_template();
        let p = insert(&mut t, "body", None, new_block("table", Some("lines"))).unwrap();
        assert_eq!(p, "body[1]");
        assert_eq!(get(&t, "body[1].each"), Some(&json!("lines")));
        let row = insert(&mut t, "body", Some(0), new_block("row", None)).unwrap();
        assert_eq!(row, "body[0]");
        let inner = insert(&mut t, "body[0].columns[1].blocks", None, new_block("text", None)).unwrap();
        assert_eq!(inner, "body[0].columns[1].blocks[1]");
        assert_eq!(block_at(&t, "body[0].columns[1].blocks[1].text"), Some(inner.clone()));
        assert_eq!(shift(&mut t, "body[0]", 1).as_deref(), Some("body[1]"));
        assert!(shift(&mut t, "body[0]", -1).is_none());
        let copy = duplicate(&mut t, "body[2]").unwrap();
        assert_eq!(copy, "body[3]");
        assert_eq!(t["body"].as_array().unwrap().len(), 4);
        // Move the first title into the row's left column.
        let moved = move_to(&mut t, "body[0]", "body[1].columns[0].blocks", 0).unwrap();
        assert_eq!(moved, "body[0].columns[0].blocks[0]");
        assert_eq!(get(&t, &moved).and_then(|b| b.get("style")), Some(&json!("title")));
        assert!(move_to(&mut t, "body[0]", "body[0].columns[0].blocks", 0).is_none());
        assert!(remove(&mut t, "body[2]").is_some());
        assert!(set_key(&mut t, "body[0]", "width", Some(json!(200))));
        assert!(!set_key(&mut t, "body[0]", "width", Some(json!(200))));
        assert!(set_key(&mut t, "body[0]", "width", None));
    }

    #[test]
    fn history() {
        let mut h = History::default();
        let mut now = json!(1);
        h.push(now.clone());
        now = json!(2);
        assert!(h.undo(&mut now));
        assert_eq!(now, json!(1));
        assert!(h.redo(&mut now));
        assert_eq!(now, json!(2));
        assert!(!h.redo(&mut now));
    }

    #[test]
    fn data_blocks() {
        let sample = json!({
            "invoice": { "number": "INV-1", "date": "2026-12-16" },
            "lines": [ { "name": "Tea", "qty": 2, "rate": "120.00" }, { "name": "Rice", "qty": 1, "rate": "80.00", "note": "x" } ],
            "tags": ["a", "b"]
        });
        let tree = data_tree(&sample);
        let lines = tree.iter().find(|n| n.name == "lines").unwrap();
        assert_eq!(lines.kind, DataKind::Rows);
        assert!(lines.children.iter().any(|c| c.path == "@.note"));
        let table = block_for(lines, None);
        assert_eq!(table["as"], json!("line"));
        assert_eq!(table["columns"][1]["cell"], json!("{{ line.name }}"));
        assert_eq!(table["columns"][2]["align"], json!("right"));
        let num = &tree.iter().find(|n| n.name == "invoice").unwrap().children[0];
        assert_eq!(block_for(num, None)["text"], json!("{{ invoice.number }}"));
        let qty = lines.children.iter().find(|c| c.name == "qty").unwrap();
        assert_eq!(block_for(qty, Some("l"))["text"], json!("{{ l.qty }}"));
        assert_eq!(column_for(qty, "l").unwrap()["cell"], json!("{{ l.qty }}"));
        let tags = tree.iter().find(|n| n.name == "tags").unwrap();
        assert_eq!(block_for(tags, None)["type"], json!("list"));
        assert_eq!(singular("lines"), "line");
        assert_eq!(singular("entries"), "entry");
        assert_eq!(singular("boxes"), "box");
        assert_eq!(singular("data"), "data_item");
        assert_eq!(pagefern_render::engine::repeat_lists(&sample, 3)["lines"].as_array().unwrap().len(), 6);
    }

    #[test]
    fn values_as_text() {
        assert_eq!(parse_length("12"), Some(json!(12.0)));
        assert_eq!(parse_length("10mm"), Some(json!("10mm")));
        assert_eq!(parse_length(" "), None);
        assert_eq!(parse_edges("4 8"), Some(json!([4.0, 8.0])));
        assert_eq!(parse_edges("1 2 3"), None);
        assert_eq!(show_value(Some(&json!([4, 8]))), "4 8");
    }

    #[test]
    fn boxes_and_hits() {
        use pe_layout::Item;
        use std::sync::Arc;
        let o = |p: &str, y: f32, h: f32, x: f32, w: f32| Item::Outline { path: Arc::from(p), x, y, w, h };
        let items = vec![o("body[0]", 0.0, 10.0, 0.0, 100.0), o("body[0]", 10.0, 10.0, 0.0, 100.0), o("body[0].columns[0].blocks[0]", 2.0, 5.0, 0.0, 40.0), o("body[1]", 40.0, 10.0, 0.0, 100.0), o("body[1]", 60.0, 10.0, 0.0, 100.0)];
        let b = collect_boxes(&items);
        assert_eq!(b["body[0]"], vec![Rect { x: 0.0, y: 0.0, w: 100.0, h: 20.0 }]);
        assert_eq!(b["body[1]"].len(), 2);
        assert_eq!(hit(&b, 10.0, 4.0), Some("body[0].columns[0].blocks[0]"));
        assert_eq!(hit(&b, 60.0, 15.0), Some("body[0]"));
        assert_eq!(hit(&b, 60.0, 30.0), None);
    }

    #[test]
    fn tree_of_a_sample() {
        let t: J = serde_json::from_str(include_str!("../../../../templates/samples/10-invoice/template.json")).unwrap();
        let s = sections(&t);
        assert!(s.iter().any(|(_, p)| p == "body"));
        assert!(s.iter().any(|(n, _)| n.starts_with("Header 1")));
        let row = get(&t, "body[0]").unwrap();
        assert_eq!(child_lists(row, "body[0]").len(), 3);
        assert_eq!(block_title(row), "Seller and title");
        assert_eq!(loops_around(&t, "body[0]"), Vec::<(String, String)>::new());
    }

    #[test]
    fn wrap_and_unwrap() {
        let mut t = json!({ "body": [ { "type": "text", "text": "a" }, { "type": "text", "text": "b" } ] });
        assert_eq!(wrap(&mut t, "body[1]", "grid").as_deref(), Some("body[1]"));
        assert_eq!(t["body"][1]["type"], "grid");
        assert_eq!(t["body"][1]["blocks"][0]["text"], "b");
        assert_eq!(inner_list(&t, "body[1]").as_deref(), Some("body[1].blocks"));
        wrap(&mut t, "body[0]", "row");
        assert_eq!(t["body"][0]["columns"][0]["blocks"][0]["text"], "a");
        assert_eq!(unwrap(&mut t, "body[0]").as_deref(), Some("body[0]"));
        assert_eq!(unwrap(&mut t, "body[1]").as_deref(), Some("body[1]"));
        assert_eq!(t, json!({ "body": [ { "type": "text", "text": "a" }, { "type": "text", "text": "b" } ] }));
        assert!(unwrap(&mut t, "body[0]").is_none(), "a text holds no blocks");
        assert!(wrap(&mut t, "body[0]", "table").is_none());
    }

    #[test]
    fn styles_by_name_and_own() {
        assert_eq!(style_parts(None), (None, Map::new()));
        let (n, own) = style_parts(Some(&json!(["label", { "weight": "bold" }])));
        assert_eq!(n.as_deref(), Some("label"));
        assert_eq!(own.get("weight"), Some(&json!("bold")));
        assert_eq!(style_value(n.clone(), Map::new()), Some(json!("label")));
        assert_eq!(style_value(None, own.clone()), Some(json!({ "weight": "bold" })));
        assert_eq!(style_value(n, own), Some(json!(["label", { "weight": "bold" }])));
        assert_eq!(style_value(None, Map::new()), None);
    }
}