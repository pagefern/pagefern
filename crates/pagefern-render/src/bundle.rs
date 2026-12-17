//! A template bundle: `template.json` and the files it uses (pictures,
//! fonts, a letterhead, sample inputs), from a folder or a `.pft` zip.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The largest file read from a bundle, and the largest bundle.
pub const MAX_FILE: u64 = 64 << 20;
pub const MAX_BUNDLE: u64 = 256 << 20;

pub struct Bundle {
    /// The name the server knows it by: the file or folder name without
    /// `.pft`.
    pub name: String,
    pub template: serde_json::Value,
    /// Every other file, by its path inside the bundle ("assets/logo.png").
    pub files: BTreeMap<String, Arc<Vec<u8>>>,
}

/// A path inside a bundle, or None when it would leave it.
pub fn clean(path: &str) -> Option<String> {
    let p = path.replace('\\', "/");
    if p.starts_with('/') || p.contains(':') {
        return None;
    }
    let mut out = Vec::new();
    for part in p.split('/') {
        match part {
            "" | "." => {}
            ".." => return None,
            s => out.push(s),
        }
    }
    if out.is_empty() { None } else { Some(out.join("/")) }
}

impl Bundle {
    /// Reads a `.pft` file, a folder holding `template.json`, or a bare
    /// `template.json` (its folder is the bundle).
    pub fn load(path: &Path) -> Result<Bundle, String> {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if path.is_dir() {
            return Bundle::from_dir(path, name);
        }
        if name.ends_with(".json") {
            let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
            let dir_name = std::fs::canonicalize(dir).ok().and_then(|d| d.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_else(|| "template".into());
            let mut b = Bundle::from_dir(dir, dir_name)?;
            if name != "template.json" {
                b.template = read_json(path)?;
            }
            return Ok(b);
        }
        let f = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
        if f.metadata().map(|m| m.len()).unwrap_or(0) > MAX_BUNDLE {
            return Err(format!("{}: larger than {} MB", path.display(), MAX_BUNDLE >> 20));
        }
        Bundle::from_zip(f, name.trim_end_matches(".pft").to_owned()).map_err(|e| format!("{}: {e}", path.display()))
    }

    fn from_dir(dir: &Path, name: String) -> Result<Bundle, String> {
        let template = read_json(&dir.join("template.json"))?;
        let mut files = BTreeMap::new();
        let mut total = 0u64;
        for (rel, full) in walk(dir)? {
            if rel == "template.json" || rel.ends_with(".pft") {
                continue;
            }
            let len = std::fs::metadata(&full).map(|m| m.len()).unwrap_or(0);
            if len > MAX_FILE {
                continue;
            }
            total += len;
            if total > MAX_BUNDLE {
                return Err(format!("{}: more than {} MB of files", dir.display(), MAX_BUNDLE >> 20));
            }
            let bytes = std::fs::read(&full).map_err(|e| format!("{}: {e}", full.display()))?;
            files.insert(rel, Arc::new(bytes));
        }
        Ok(Bundle { name, template, files })
    }

    /// Reads a zip. Entries that would leave the bundle are refused.
    pub fn from_zip<R: Read + std::io::Seek>(r: R, name: String) -> Result<Bundle, String> {
        let mut z = zip::ZipArchive::new(r).map_err(|e| format!("not a template bundle (.pft zip): {e}"))?;
        let mut template = None;
        let mut files = BTreeMap::new();
        let mut total = 0u64;
        for i in 0..z.len() {
            let mut e = z.by_index(i).map_err(|e| e.to_string())?;
            if e.is_dir() {
                continue;
            }
            let Some(path) = clean(e.name()) else {
                return Err(format!("the entry {} would leave the bundle", e.name()));
            };
            if e.size() > MAX_FILE {
                return Err(format!("{path} is larger than {} MB", MAX_FILE >> 20));
            }
            let mut bytes = Vec::new();
            e.by_ref().take(MAX_FILE + 1).read_to_end(&mut bytes).map_err(|e| format!("{path}: {e}"))?;
            if bytes.len() as u64 > MAX_FILE {
                return Err(format!("{path} is larger than {} MB", MAX_FILE >> 20));
            }
            total += bytes.len() as u64;
            if total > MAX_BUNDLE {
                return Err(format!("the bundle unpacks to more than {} MB", MAX_BUNDLE >> 20));
            }
            if path == "template.json" {
                template = Some(serde_json::from_slice(&bytes).map_err(|e| format!("template.json: {e}"))?);
            } else {
                files.insert(path, Arc::new(bytes));
            }
        }
        let template = template.ok_or("the bundle has no template.json")?;
        Ok(Bundle { name, template, files })
    }

    pub fn file(&self, path: &str) -> Option<&Arc<Vec<u8>>> {
        self.files.get(&clean(path)?)
    }

    /// The bundle as a `.pft` zip: entries in name order with a fixed
    /// date, so the same folder always packs to the same bytes.
    pub fn to_zip(&self) -> Result<Vec<u8>, String> {
        let mut w = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).last_modified_time(zip::DateTime::default()).unix_permissions(0o644);
        let mut entries: Vec<(&str, Vec<u8>)> = vec![("template.json", serde_json::to_vec_pretty(&self.template).map_err(|e| e.to_string())?)];
        for (k, v) in &self.files {
            entries.push((k, v.to_vec()));
        }
        for (k, v) in entries {
            w.start_file(k, opts).map_err(|e| e.to_string())?;
            w.write_all(&v).map_err(|e| e.to_string())?;
        }
        Ok(w.finish().map_err(|e| e.to_string())?.into_inner())
    }
}

fn read_json(p: &Path) -> Result<serde_json::Value, String> {
    let s = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
    serde_json::from_slice(&s).map_err(|e| format!("{}: {e}", p.display()))
}

/// Files under `dir` (not following links out of it), as (path in the
/// bundle, full path), in name order. Hidden files are skipped.
fn walk(dir: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let mut out = Vec::new();
    let mut stack = vec![(String::new(), dir.to_owned())];
    while let Some((rel, d)) = stack.pop() {
        let rd = std::fs::read_dir(&d).map_err(|e| format!("{}: {e}", d.display()))?;
        for e in rd.flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            if n.starts_with('.') {
                continue;
            }
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let r = if rel.is_empty() { n } else { format!("{rel}/{n}") };
            if ft.is_dir() {
                if out.len() + stack.len() < 10_000 {
                    stack.push((r, e.path()));
                }
            } else if ft.is_file() {
                out.push((r, e.path()));
            }
        }
    }
    out.sort();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_inside() {
        assert_eq!(clean("assets/logo.png").as_deref(), Some("assets/logo.png"));
        assert_eq!(clean("./assets//logo.png").as_deref(), Some("assets/logo.png"));
        assert_eq!(clean("assets\\logo.png").as_deref(), Some("assets/logo.png"));
        for bad in ["../x", "a/../../x", "/etc/passwd", "C:/x", "", "https://x/y"] {
            assert_eq!(clean(bad), None, "{bad}");
        }
    }
}
