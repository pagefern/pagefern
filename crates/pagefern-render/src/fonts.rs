//! Fonts for a render: the built-in Sans, Serif, Mono and Indian-script
//! families, the fonts the bundle packs, and (only with --system-fonts)
//! installed fonts for families the template names but doesn't pack.

use crate::bundle::Bundle;
use pe_template::{Diag, Template};
use pe_text::FontBook;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

/// The font book for `t`. Problems with packed fonts are errors; a
/// family nobody provides is a warning (Sans is used instead).
pub fn book(t: &Template, bundle: &Bundle, system: Option<&SystemFonts>) -> Result<(FontBook, Vec<Diag>), Vec<Diag>> {
    let mut book = FontBook::new();
    let mut errors = Vec::new();
    for (family, f) in &t.fonts {
        for (path, bold, italic) in [(Some(&f.regular), false, false), (f.bold.as_ref(), true, false), (f.italic.as_ref(), false, true), (f.bold_italic.as_ref(), true, true)] {
            let Some(path) = path else { continue };
            let at = format!("fonts.{family}");
            match bundle.file(path) {
                Some(bytes) => {
                    if let Err(e) = book.add(family, bold, italic, bytes.to_vec()) {
                        errors.push(Diag::new("E-ASSET", at, format!("{path} is not a usable font: {e}")));
                    }
                }
                None => errors.push(Diag::new("E-ASSET", at, format!("{path} is not in the bundle"))),
            }
        }
    }
    if !errors.is_empty() {
        return Err(errors);
    }
    let mut warnings = Vec::new();
    for family in used_families(&bundle.template) {
        if book.has_family(&family) {
            continue;
        }
        if let Some(sys) = system
            && let Some(faces) = sys.family(&family) {
                for (path, index, bold, italic) in faces {
                    if let Ok(bytes) = std::fs::read(path)
                        && *index == 0 {
                            let _ = book.add(&family, *bold, *italic, bytes);
                        }
                }
                if book.has_family(&family) {
                    continue;
                }
            }
        let hint = if system.is_some() { "it is not installed either" } else { "pack it with the template, or use --system-fonts" };
        warnings.push(Diag::new("W-TPL", "fonts", format!("the font {family} is not in the bundle ({hint}); Sans is used instead")));
    }
    book.set_fallbacks(t.fallback_fonts.clone());
    Ok((book, warnings))
}

/// Every font family the template names, in styles, blocks or fallbacks.
pub fn used_families(j: &serde_json::Value) -> BTreeSet<String> {
    fn walk(v: &serde_json::Value, out: &mut BTreeSet<String>) {
        match v {
            serde_json::Value::Object(m) => {
                for (k, v) in m {
                    match (k.as_str(), v) {
                        ("font", serde_json::Value::String(s)) => {
                            out.insert(s.clone());
                        }
                        ("fallback_fonts", serde_json::Value::Array(a)) => {
                            out.extend(a.iter().filter_map(|x| x.as_str()).map(str::to_owned));
                        }
                        _ => walk(v, out),
                    }
                }
            }
            serde_json::Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = BTreeSet::new();
    walk(j, &mut out);
    out
}

/// Installed fonts by family (lower case): (file, face index, bold, italic).
#[derive(Default)]
pub struct SystemFonts {
    families: BTreeMap<String, Vec<(PathBuf, u32, bool, bool)>>,
    names: BTreeMap<String, String>,
}

impl SystemFonts {
    /// Reads the usual font folders of this system.
    pub fn scan() -> SystemFonts {
        let mut dirs: Vec<PathBuf> = Vec::new();
        let home = std::env::var_os("HOME").map(PathBuf::from);
        if cfg!(windows) {
            if let Some(w) = std::env::var_os("WINDIR") {
                dirs.push(PathBuf::from(w).join("Fonts"));
            }
            if let Some(l) = std::env::var_os("LOCALAPPDATA") {
                dirs.push(PathBuf::from(l).join("Microsoft/Windows/Fonts"));
            }
        } else if cfg!(target_os = "macos") {
            dirs.extend(["/System/Library/Fonts", "/Library/Fonts"].map(PathBuf::from));
            if let Some(h) = &home {
                dirs.push(h.join("Library/Fonts"));
            }
        } else {
            dirs.extend(["/usr/share/fonts", "/usr/local/share/fonts"].map(PathBuf::from));
            if let Some(h) = &home {
                dirs.push(h.join(".fonts"));
                dirs.push(h.join(".local/share/fonts"));
            }
        }
        let mut s = SystemFonts::default();
        let mut stack = dirs;
        let mut seen = 0;
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for e in rd.flatten() {
                seen += 1;
                if seen > 50_000 {
                    return s;
                }
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
                if !matches!(ext.as_str(), "ttf" | "otf") {
                    continue;
                }
                let Ok(bytes) = std::fs::read(&p) else { continue };
                let Ok(face) = ttf_parser::Face::parse(&bytes, 0) else { continue };
                let Some(family) = family_name(&face) else { continue };
                s.names.entry(family.to_lowercase()).or_insert_with(|| family.clone());
                s.families.entry(family.to_lowercase()).or_default().push((p, 0, face.is_bold(), face.is_italic()));
            }
        }
        for v in s.families.values_mut() {
            v.sort();
        }
        s
    }

    pub fn family(&self, name: &str) -> Option<&[(PathBuf, u32, bool, bool)]> {
        self.families.get(&name.to_lowercase()).map(|v| v.as_slice())
    }

    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.names.values().map(|s| s.as_str())
    }
}

fn family_name(face: &ttf_parser::Face) -> Option<String> {
    let names = face.names();
    for id in [ttf_parser::name_id::TYPOGRAPHIC_FAMILY, ttf_parser::name_id::FAMILY] {
        for n in names {
            if n.name_id == id && n.is_unicode()
                && let Some(s) = n.to_string() {
                    return Some(s);
                }
        }
    }
    None
}

/// Lines for `pagefern-render fonts`: each family and its faces.
pub fn describe(book: &FontBook) -> Vec<String> {
    let mut fams: BTreeMap<String, BTreeSet<&'static str>> = BTreeMap::new();
    for id in 0..book.len() {
        let f = book.font(id);
        let face = match (f.bold, f.italic) {
            (false, false) => "regular",
            (true, false) => "bold",
            (false, true) => "italic",
            (true, true) => "bold italic",
        };
        fams.entry(f.family.clone()).or_default().insert(face);
    }
    fams.into_iter().map(|(k, v)| format!("{k}: {}", v.into_iter().collect::<Vec<_>>().join(", "))).collect()
}
