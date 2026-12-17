//! Where pictures and letterhead PDFs come from, and what is allowed:
//!
//! - a path in the bundle (`assets/logo.png`): always, never outside it;
//! - a path in a folder given with `--assets-dir`: only inside it, and
//!   not through a link that leads out of it;
//! - a `data:` URI: always, up to the size limit;
//! - an `https://` URL: only for hosts given with `--allow-net`, never a
//!   local or private address, 5 s, 10 MB; kept for the life of the
//!   process.

use crate::bundle::{Bundle, clean};
use crate::net::Net;
use pe_layout::{Assets, ImageData, decode_image};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// The largest picture or PDF file read (and the largest data: URI).
pub const MAX_ASSET: usize = 10 << 20;

/// What a renderer may read, shared by every render of one process.
#[derive(Default)]
pub struct Policy {
    pub assets_dirs: Vec<PathBuf>,
    pub net: Option<Net>,
}

impl Policy {
    pub fn new(assets_dirs: Vec<PathBuf>, allow_net: Vec<String>) -> Result<Policy, String> {
        let mut dirs = Vec::new();
        for d in assets_dirs {
            dirs.push(std::fs::canonicalize(&d).map_err(|e| format!("--assets-dir {}: {e}", d.display()))?);
        }
        let net = if allow_net.is_empty() { None } else { Some(Net::new(allow_net)) };
        Ok(Policy { assets_dirs: dirs, net })
    }
}

/// Bytes kept between renders: decoded pictures and fetched files, by
/// source.
#[derive(Default)]
pub struct Cache {
    images: Mutex<HashMap<String, Arc<ImageData>>>,
    files: Mutex<HashMap<String, Arc<Vec<u8>>>>,
    bytes: Mutex<usize>,
}

/// Stop keeping new things once the cache holds this much.
const CACHE_LIMIT: usize = 512 << 20;

impl Cache {
    fn keep(&self, n: usize) -> bool {
        let mut b = self.bytes.lock().unwrap();
        if *b + n > CACHE_LIMIT {
            return false;
        }
        *b += n;
        true
    }
}

/// The assets of one bundle under one policy.
pub struct Loader<'a> {
    pub bundle: &'a Bundle,
    pub policy: &'a Policy,
    pub cache: &'a Cache,
}

impl Loader<'_> {
    /// The bytes `src` names, or why they can't be had.
    pub fn bytes(&self, src: &str) -> Result<Arc<Vec<u8>>, String> {
        let src = src.trim();
        if let Some(rest) = src.strip_prefix("data:") {
            return data_uri(rest).map(Arc::new);
        }
        if let Some(scheme) = src.split_once("://").map(|(s, _)| s.to_ascii_lowercase()) {
            if scheme != "https" && scheme != "http" {
                return Err(format!("uses {scheme}://, which is not allowed"));
            }
            let Some(net) = &self.policy.net else {
                return Err("is a web address, and no host is allowed (use --allow-net)".into());
            };
            if let Some(b) = self.cache.files.lock().unwrap().get(src) {
                return Ok(b.clone());
            }
            let b = Arc::new(net.fetch(src, MAX_ASSET)?);
            if self.cache.keep(b.len()) {
                self.cache.files.lock().unwrap().insert(src.to_owned(), b.clone());
            }
            return Ok(b);
        }
        let Some(path) = clean(src) else {
            return Err("is outside the template bundle".into());
        };
        if let Some(b) = self.bundle.files.get(&path) {
            return Ok(b.clone());
        }
        for dir in &self.policy.assets_dirs {
            let full = dir.join(&path);
            let Ok(real) = std::fs::canonicalize(&full) else { continue };
            if !real.starts_with(dir) {
                return Err("leads out of the assets folder".into());
            }
            let len = std::fs::metadata(&real).map(|m| m.len()).unwrap_or(0);
            if len > MAX_ASSET as u64 {
                return Err(format!("is larger than {} MB", MAX_ASSET >> 20));
            }
            return std::fs::read(&real).map(Arc::new).map_err(|e| e.to_string());
        }
        Err("was not found in the bundle".into())
    }
}

impl Assets for Loader<'_> {
    fn image(&self, src: &str) -> Result<Arc<ImageData>, String> {
        // Bundle pictures are cached by bundle and path, others by source.
        let key = if src.starts_with("data:") { None } else { Some(format!("{}\u{0}{src}", self.bundle.name)) };
        if let Some(k) = &key
            && let Some(i) = self.cache.images.lock().unwrap().get(k) {
                return Ok(i.clone());
            }
        let bytes = self.bytes(src)?;
        if bytes.len() > MAX_ASSET {
            return Err(format!("is larger than {} MB", MAX_ASSET >> 20));
        }
        let img = Arc::new(decode_image(&bytes)?);
        if let Some(k) = key
            && self.cache.keep(bytes.len()) {
                self.cache.images.lock().unwrap().insert(k, img.clone());
            }
        Ok(img)
    }

    fn pdf(&self, src: &str) -> Result<Arc<Vec<u8>>, String> {
        let b = self.bytes(src)?;
        if !b.starts_with(b"%PDF") {
            return Err("is not a PDF".into());
        }
        Ok(b)
    }
}

/// The bytes of a data: URI (after "data:").
fn data_uri(rest: &str) -> Result<Vec<u8>, String> {
    let (head, body) = rest.split_once(',').ok_or("is a data: URI without a comma")?;
    if body.len() > MAX_ASSET * 4 / 3 + 4 {
        return Err(format!("is a data: URI larger than {} MB", MAX_ASSET >> 20));
    }
    if head.split(';').any(|p| p.eq_ignore_ascii_case("base64")) {
        base64(body).ok_or_else(|| "is a data: URI that isn't valid base64".into())
    } else {
        Ok(percent_decode(body))
    }
}

pub fn base64(s: &str) -> Option<Vec<u8>> {
    fn val(c: u8) -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        } as u32)
    }
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0);
    for &c in s.as_bytes() {
        if c == b'=' {
            break;
        }
        if c.is_ascii_whitespace() {
            continue;
        }
        acc = (acc << 6) | val(c)?;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

fn percent_decode(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) = u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("x"), 16) {
                out.push(v);
                i += 3;
                continue;
            }
        out.push(b[i]);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bundle() -> Bundle {
        let mut files = std::collections::BTreeMap::new();
        files.insert("assets/a.txt".to_string(), Arc::new(b"hello".to_vec()));
        Bundle { name: "t".into(), template: serde_json::json!({}), files }
    }

    #[test]
    fn sources() {
        let b = bundle();
        let p = Policy::default();
        let c = Cache::default();
        let l = Loader { bundle: &b, policy: &p, cache: &c };
        assert_eq!(&**l.bytes("assets/a.txt").unwrap(), b"hello");
        assert_eq!(&**l.bytes("./assets/a.txt").unwrap(), b"hello");
        assert_eq!(&**l.bytes("data:text/plain;base64,aGVsbG8=").unwrap(), b"hello");
        assert_eq!(&**l.bytes("data:,a%20b").unwrap(), b"a b");
        assert!(l.bytes("../assets/a.txt").unwrap_err().contains("outside"));
        assert!(l.bytes("/etc/passwd").unwrap_err().contains("outside"));
        assert!(l.bytes("https://example.com/x.png").unwrap_err().contains("--allow-net"));
        assert!(l.bytes("file:///etc/passwd").unwrap_err().contains("not allowed"));
        assert!(l.bytes("assets/none.png").unwrap_err().contains("not found"));
    }

    #[test]
    fn base64_decodes() {
        assert_eq!(base64("aGVsbG8gd29ybGQ=").unwrap(), b"hello world");
        assert_eq!(base64("YQ").unwrap(), b"a");
        assert!(base64("a*b").is_none());
    }
}
