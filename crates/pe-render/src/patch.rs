//! Filling an area with repeats of one or more small patches of clean
//! background, for covering. The engine and the app's preview both use
//! this, so what the preview shows is what lands on the page.
//!
//! The area is laid out as a grid of tiles a little smaller than the
//! smallest patch. Each tile takes one of the patches and a piece of it at
//! a shifted spot (both picked at random but always the same way for the
//! same grid, so the repeats don't form an obvious pattern), and every
//! other tile is mirrored, so neighbouring tiles meet edge to nearly
//! matching edge. Tiles overlap by a seam that fades from one to the next,
//! so no line shows where they meet.

/// One patch: width and height in pixels, and 4 bytes a pixel (any channel
/// order; the fourth channel is carried along like the others).
#[derive(Clone, Copy)]
pub struct Patch<'a> {
    pub width: usize,
    pub height: usize,
    pub pixels: &'a [u8],
}

/// How wide the fading seam between tiles is, in points, for a cover whose
/// edge is softened by `soft` points.
pub fn seam_width(soft: f32) -> f32 {
    (soft * 2.0).max(3.0)
}

/// Fills a `width` × `height` picture with tiles of `patches`, overlapping
/// by `seam` pixels. When the area fits inside the smallest patch, the
/// result is the first patch's pixels, unchanged (its middle, if larger).
pub fn tile(patches: &[Patch], width: usize, height: usize, seam: usize) -> Vec<u8> {
    let mut out = vec![255u8; width * height * 4];
    let patches: Vec<&Patch> = patches.iter().filter(|p| p.width > 0 && p.height > 0 && p.pixels.len() >= p.width * p.height * 4).collect();
    if patches.is_empty() || width == 0 || height == 0 {
        return out;
    }
    let mw = patches.iter().map(|p| p.width).min().unwrap_or(1);
    let mh = patches.iter().map(|p| p.height).min().unwrap_or(1);
    // Where the area needs repeats, a tile is three quarters of the
    // smallest patch, which leaves room to take it from different spots.
    let shrink = |m: usize, len: usize| if len <= m || m < 8 { m } else { m * 3 / 4 };
    let (tw, th) = (shrink(mw, width), shrink(mh, height));
    // A seam may take at most a third of a tile, so a tile always has a
    // middle that is all its own.
    let ox = seam.min(tw / 3);
    let oy = seam.min(th / 3);
    let (sx, sy) = (tw - ox, th - oy);
    let cols = if width <= tw { 1 } else { (width - ox).div_ceil(sx) };
    let rows = if height <= th { 1 } else { (height - oy).div_ceil(sy) };

    // How much a tile counts at a point `d` pixels in from its edge, along
    // one axis: full in the middle, fading across a seam shared with a
    // neighbour, full again at an edge with no neighbour.
    let fade = |d: usize, len: usize, seam: usize, first: bool, last: bool| -> f32 {
        if seam == 0 {
            return 1.0;
        }
        let ramp = |k: usize| {
            let t = (k as f32 + 0.5) / seam as f32;
            let t = t.clamp(0.0, 1.0);
            // Smoothstep: no kink where the fade starts or ends.
            (t * t * (3.0 - 2.0 * t)).max(1e-4)
        };
        let mut w = 1.0f32;
        if !first && d < seam {
            w = w.min(ramp(d));
        }
        if !last && d + seam >= len {
            w = w.min(ramp(len - 1 - d));
        }
        w
    };

    let mut sum = vec![0f32; width * height * 4];
    let mut weight = vec![0f32; width * height];
    for j in 0..rows {
        for i in 0..cols {
            let patch = patches[pick(i, j, 0, patches.len())];
            // The tile's piece of the patch: its middle when the area takes
            // one tile that way, otherwise a spot picked for this tile.
            let spot = |len: usize, t: usize, n: usize, salt: u64| {
                if n == 1 { (len - t) / 2 } else { pick(i, j, salt, len - t + 1) }
            };
            let (px0, py0) = (spot(patch.width, tw, cols, 1), spot(patch.height, th, rows, 2));
            let (x0, y0) = (i * sx, j * sy);
            for ty in 0..th {
                let y = y0 + ty;
                if y >= height {
                    break;
                }
                let wy = fade(ty, th, oy, j == 0, j + 1 == rows);
                let py = py0 + if j % 2 == 1 { th - 1 - ty } else { ty };
                for tx in 0..tw {
                    let x = x0 + tx;
                    if x >= width {
                        break;
                    }
                    let w = wy * fade(tx, tw, ox, i == 0, i + 1 == cols);
                    let px = px0 + if i % 2 == 1 { tw - 1 - tx } else { tx };
                    let src = &patch.pixels[(py * patch.width + px) * 4..][..4];
                    let at = y * width + x;
                    for c in 0..4 {
                        sum[at * 4 + c] += src[c] as f32 * w;
                    }
                    weight[at] += w;
                }
            }
        }
    }
    for at in 0..width * height {
        let w = weight[at];
        if w > 0.0 {
            for c in 0..4 {
                out[at * 4 + c] = (sum[at * 4 + c] / w).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// A number below `n` for tile (i, j): a fixed scramble of its position
/// (and `salt`, for separate choices), so the same grid always looks the
/// same.
fn pick(i: usize, j: usize, salt: u64, n: usize) -> usize {
    if n <= 1 {
        return 0;
    }
    let mut h = (i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (j as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ salt.wrapping_mul(0x1656_67B1_9E37_79F9);
    h ^= h >> 31;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 29;
    (h % n as u64) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(w: usize, h: usize) -> Vec<u8> {
        (0..w * h).flat_map(|i| [(i % w * 10) as u8, (i / w * 10) as u8, 7, 255]).collect()
    }

    #[test]
    fn an_area_inside_the_patch_is_the_patch() {
        let px = gradient(8, 6);
        let out = tile(&[Patch { width: 8, height: 6, pixels: &px }], 8, 6, 3);
        assert_eq!(out, px);
        let out = tile(&[Patch { width: 8, height: 6, pixels: &px }], 4, 2, 3);
        assert_eq!(&out[..4], &px[..4], "a smaller area takes the patch's top-left corner");
    }

    #[test]
    fn repeats_meet_without_a_jump() {
        // A patch that is dark on the left and light on the right: plain
        // repeats would jump from light to dark at every seam.
        let (w, h) = (12, 4);
        let px: Vec<u8> = (0..w * h).flat_map(|i| {
            let v = (i % w * 20) as u8;
            [v, v, v, 255]
        }).collect();
        let out = tile(&[Patch { width: w, height: h, pixels: &px }], 50, 4, 3);
        let row: Vec<i32> = (0..50).map(|x| out[x * 4] as i32).collect();
        let worst = row.windows(2).map(|p| (p[1] - p[0]).abs()).max().unwrap();
        assert!(worst <= 60, "neighbouring pixels differ by at most three steps of the patch, never light to dark: {row:?}");
        assert!(out.chunks(4).all(|p| p[3] == 255));
    }

    #[test]
    fn several_patches_all_get_used() {
        let a = vec![10u8; 6 * 6 * 4];
        let b = vec![200u8; 6 * 6 * 4];
        let out = tile(&[Patch { width: 6, height: 6, pixels: &a }, Patch { width: 6, height: 6, pixels: &b }], 60, 60, 0);
        assert!(out.chunks(4).any(|p| p[0] == 10) && out.chunks(4).any(|p| p[0] == 200));
        assert_eq!(out, tile(&[Patch { width: 6, height: 6, pixels: &a }, Patch { width: 6, height: 6, pixels: &b }], 60, 60, 0));
    }
}
