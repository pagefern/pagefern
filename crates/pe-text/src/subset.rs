//! Cutting a font down to the glyphs a document uses, for embedding.

use std::collections::BTreeSet;

/// Six capital letters naming a subset of a font, as PDF asks.
pub fn subset_tag(used: &BTreeSet<u16>) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for g in used {
        h = (h ^ *g as u64).wrapping_mul(0x100_0000_01b3);
    }
    (0..6).map(|i| (b'A' + ((h >> (i * 5)) % 26) as u8) as char).collect()
}

fn be16(d: &[u8], at: usize) -> Option<u16> {
    d.get(at..at + 2).map(|b| u16::from_be_bytes([b[0], b[1]]))
}

fn be32(d: &[u8], at: usize) -> Option<u32> {
    d.get(at..at + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}

/// The tables of face `index` of a font file (or collection).
fn tables(data: &[u8], index: u32) -> Option<Vec<([u8; 4], &[u8])>> {
    let start = if data.get(0..4) == Some(b"ttcf") { be32(data, 12 + 4 * index as usize)? as usize } else { 0 };
    let n = be16(data, start + 4)? as usize;
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let r = start + 12 + i * 16;
        let tag: [u8; 4] = data.get(r..r + 4)?.try_into().ok()?;
        let off = be32(data, r + 8)? as usize;
        let len = be32(data, r + 12)? as usize;
        out.push((tag, data.get(off..off.checked_add(len)?)?));
    }
    Some(out)
}

/// Whether the OS/2 embedding flags `fs_type` forbid putting the font's
/// outlines into a document: restricted licence, or bitmaps only.
fn no_embedding(fs_type: u16) -> bool {
    fs_type & 0x000F == 0x0002 || fs_type & 0x0200 != 0
}

/// The font program to embed for face `index` of `data`, and whether it
/// has CFF outlines (embedded as OpenType) rather than TrueType ones. A
/// TrueType font keeps only the glyphs in `used` (and the parts they are
/// built from); glyph numbers stay the same.
/// Errors name the font with `label`.
pub fn embeddable(data: &[u8], index: u32, used: &BTreeSet<u16>, label: &str) -> Result<(Vec<u8>, bool), String> {
    let tabs = tables(data, index).ok_or_else(|| String::from("could not read that font"))?;
    let get = |t: &[u8; 4]| tabs.iter().find(|(tag, _)| tag == t).map(|(_, d)| *d);
    if get(b"OS/2").and_then(|os2| be16(os2, 8)).is_some_and(no_embedding) {
        return Err(format!("the maker of the font {label} does not allow it to be put into documents; choose another font"));
    }
    if get(b"CFF ").is_some() {
        let keep: [&[u8; 4]; 9] = [b"CFF ", b"OS/2", b"cmap", b"head", b"hhea", b"hmtx", b"maxp", b"name", b"post"];
        let picked: Vec<([u8; 4], Vec<u8>)> = keep.iter().filter_map(|t| get(t).map(|d| (**t, d.to_vec()))).collect();
        return Ok((sfnt(picked, b"OTTO"), true));
    }
    let (Some(glyf), Some(loca), Some(head)) = (get(b"glyf"), get(b"loca"), get(b"head")) else {
        return Err(format!("the font {label} can't be put into a PDF (it has no outlines PDF can carry); choose another font"));
    };
    let long = be16(head, 50) == Some(1);
    let count = get(b"maxp").and_then(|m| be16(m, 4)).unwrap_or(0) as usize;
    let offset = |g: usize| -> Option<usize> { if long { be32(loca, g * 4).map(|v| v as usize) } else { be16(loca, g * 2).map(|v| v as usize * 2) } };
    let glyph = |g: usize| -> &[u8] {
        match (offset(g), offset(g + 1)) {
            (Some(a), Some(b)) if a < b => glyf.get(a..b).unwrap_or(&[]),
            _ => &[],
        }
    };
    // The glyphs used, glyph 0 and every part of a composite glyph; every
    // glyph when the font's maker asks for it not to be cut down.
    let whole = get(b"OS/2").and_then(|os2| be16(os2, 8)).is_some_and(|fs| fs & 0x0100 != 0);
    let mut keep: BTreeSet<u16> = if whole { (0..count.min(u16::MAX as usize) as u16).collect() } else { used.clone() };
    keep.insert(0);
    let mut todo: Vec<u16> = keep.iter().copied().collect();
    while let Some(g) = todo.pop() {
        let d = glyph(g as usize);
        if d.len() < 10 || (d[0] as i8) >= 0 {
            continue;
        }
        let mut at = 10;
        while let (Some(flags), Some(part)) = (be16(d, at), be16(d, at + 2)) {
            if keep.insert(part) {
                todo.push(part);
            }
            at += 4 + if flags & 1 != 0 { 4 } else { 2 };
            at += if flags & 0x08 != 0 {
                2
            } else if flags & 0x40 != 0 {
                4
            } else if flags & 0x80 != 0 {
                8
            } else {
                0
            };
            if flags & 0x20 == 0 {
                break;
            }
        }
    }
    let mut new_glyf = Vec::new();
    let mut new_loca = Vec::with_capacity((count + 1) * 4);
    for g in 0..count {
        new_loca.extend((new_glyf.len() as u32).to_be_bytes());
        if keep.contains(&(g as u16)) {
            new_glyf.extend_from_slice(glyph(g));
            while new_glyf.len() % 4 != 0 {
                new_glyf.push(0);
            }
        }
    }
    new_loca.extend((new_glyf.len() as u32).to_be_bytes());
    let mut new_head = head.to_vec();
    if new_head.len() >= 54 {
        new_head[8..12].copy_from_slice(&[0; 4]);
        new_head[50..52].copy_from_slice(&1u16.to_be_bytes());
    }
    let mut picked: Vec<([u8; 4], Vec<u8>)> = vec![(*b"glyf", new_glyf), (*b"head", new_head), (*b"loca", new_loca)];
    for t in [b"OS/2", b"cmap", b"cvt ", b"fpgm", b"hhea", b"hmtx", b"maxp", b"name", b"prep"] {
        if let Some(d) = get(t) {
            picked.push((*t, d.to_vec()));
        }
    }
    // The glyph names in `post` can be most of a subset's size and a PDF
    // never uses them (text is copied through the ToUnicode map), so keep
    // the table's header only, as a version 3 table with no names.
    if let Some(post) = get(b"post").filter(|p| p.len() >= 32) {
        let mut p = post[..32].to_vec();
        p[0..4].copy_from_slice(&0x0003_0000u32.to_be_bytes());
        picked.push((*b"post", p));
    }
    Ok((sfnt(picked, &[0, 1, 0, 0]), false))
}

/// A font file made of `tables`.
fn sfnt(mut tables: Vec<([u8; 4], Vec<u8>)>, version: &[u8; 4]) -> Vec<u8> {
    tables.sort_by_key(|(t, _)| *t);
    let n = tables.len() as u16;
    let pow = 1u16 << (15 - n.max(1).leading_zeros());
    let mut out = Vec::new();
    out.extend_from_slice(version);
    out.extend(n.to_be_bytes());
    out.extend((pow * 16).to_be_bytes());
    out.extend((pow.trailing_zeros() as u16).to_be_bytes());
    out.extend((n * 16 - pow * 16).to_be_bytes());
    let mut offset = 12 + 16 * tables.len();
    for (tag, d) in &tables {
        out.extend_from_slice(tag);
        out.extend(checksum(d).to_be_bytes());
        out.extend((offset as u32).to_be_bytes());
        out.extend((d.len() as u32).to_be_bytes());
        offset += d.len().div_ceil(4) * 4;
    }
    let mut head_at = None;
    for (tag, d) in &tables {
        if tag == b"head" {
            head_at = Some(out.len());
        }
        out.extend_from_slice(d);
        while out.len() % 4 != 0 {
            out.push(0);
        }
    }
    if let Some(h) = head_at.filter(|h| out.len() >= h + 12) {
        let adj = 0xB1B0_AFBAu32.wrapping_sub(checksum(&out));
        out[h + 8..h + 12].copy_from_slice(&adj.to_be_bytes());
    }
    out
}

fn checksum(d: &[u8]) -> u32 {
    d.chunks(4).fold(0u32, |s, c| {
        let mut b = [0u8; 4];
        b[..c.len()].copy_from_slice(c);
        s.wrapping_add(u32::from_be_bytes(b))
    })
}

// ----------------------------------------------------------------------------
// Putting it on a page.
