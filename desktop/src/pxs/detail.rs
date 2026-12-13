//! A single reconstruction from the native samples. Keep the texture at
//! each cell's center and smooth a contour only where it continues.
use super::{contrast, wide, Color32, ColorImage, EDGE, SIMILAR};

pub(super) fn expand(source: &ColorImage, shades: Option<&[u8]>, factor: usize) -> ColorImage {
    match factor {
        2 => render::<2>(source, shades),
        4 => render::<4>(source, shades),
        _ => source.clone(),
    }
}

// Each scalar weight is a fraction of 128. Four unsigned 16-bit lanes
// hold all four channel sums (including rounding) without a carry.
#[inline]
fn finish(sum: u64) -> Color32 {
    let v = ((sum + 0x0040_0040_0040_0040) >> 7) & 0x00ff_00ff_00ff_00ff;
    let [r, g, b, a] = ((v | v >> 24) as u32).to_le_bytes();
    Color32::from_rgba_premultiplied(r, g, b, a)
}

// Gradually stop mixing as a color transition turns into an edge.
#[inline]
fn weight(distance: u16) -> u64 {
    u64::from((EDGE.saturating_sub(distance).div_ceil(10)).min(8))
}

fn render<const N: usize>(source: &ColorImage, shades: Option<&[u8]>) -> ColorImage {
    let [w, h] = source.size;
    let pixels = &source.pixels;
    let mut image = ColorImage::new([w * N, h * N], Color32::TRANSPARENT);
    if w == 0 || h == 0 {
        return image;
    }
    let distance = |i: usize, j: usize| match shades {
        Some(ids) => {
            if ids[i] == ids[j] {
                0
            } else {
                EDGE
            }
        }
        None => contrast(pixels[i], pixels[j]),
    };
    let band = |first: usize, out: &mut [Color32], _: Option<&mut [u8]>| {
        for (dy, rows) in out.chunks_exact_mut(w * N * N).enumerate() {
            let y = first + dy;
            let up = y.saturating_sub(1) * w;
            let down = (y + 1).min(h - 1) * w;
            for x in 0..w {
                let left = x.saturating_sub(1);
                let right = (x + 1).min(w - 1);
                let e = y * w + x;
                let horizontal = [y * w + left, y * w + right];
                let vertical = [up + x, down + x];
                let wx = horizontal.map(|n| weight(distance(e, n)));
                let wy = vertical.map(|n| weight(distance(e, n)));
                let center = wide(pixels[e]);
                // Low contrast checkerboards simulate intermediate colors.
                // Blend only when all eight neighbors confirm that pattern.
                if shades.is_none()
                    && pixels[horizontal[0]] != pixels[e]
                    && pixels[horizontal[0]] == pixels[horizontal[1]]
                    && pixels[horizontal[0]] == pixels[vertical[0]]
                    && pixels[horizontal[0]] == pixels[vertical[1]]
                    && distance(e, horizontal[0]) < EDGE
                    && [up + left, up + right, down + left, down + right]
                        .iter()
                        .all(|&z| pixels[z] == pixels[e])
                {
                    let mid = super::halfway(pixels[e], pixels[horizontal[0]]);
                    for row in rows.chunks_exact_mut(w * N) {
                        row[x * N..(x + 1) * N].fill(mid);
                    }
                    continue;
                }
                for j in 0..2 {
                    let v = vertical[j];
                    let outer_y = j * (N - 1);
                    for i in 0..2 {
                        let u = horizontal[i];
                        let outer_x = x * N + i * (N - 1);
                        let corner = [up, down][j] + [left, right][i];
                        let (a, b) = (wx[i], wy[j]);
                        let (cx, cy) = (wide(pixels[u]), wide(pixels[v]));
                        // Two matching sides can form the outside of a slope.
                        // Look across both diagonals for evidence the inside
                        // color continues. A dot or square corner has none.
                        let mut coverage = [0; 3];
                        if a == 0 && b == 0 {
                            // Use a wider tolerance for photographic shading
                            // along a high contrast outline, capped to avoid
                            // connecting unrelated colors at a junction.
                            let tolerance =
                                (distance(e, u).min(distance(e, v)) / 3).clamp(SIMILAR, 96);
                            if distance(u, v) <= tolerance && distance(e, corner) > tolerance {
                                let across_x = [up, down][j] + [right, left][i];
                                let across_y = [down, up][j] + [left, right][i];
                                let follows_x = distance(e, across_x) <= tolerance;
                                let follows_y = distance(e, across_y) <= tolerance;
                                // Amount from each outside pixel at the tip,
                                // then along the vertical and horizontal sides.
                                coverage = match (follows_x, follows_y) {
                                    (true, true) => [60, 30, 30],
                                    (false, false) => [0; 3],
                                    (true, false)
                                        if distance(e, horizontal[1 - i]) <= tolerance =>
                                    {
                                        [52, 40, 8]
                                    }
                                    (false, true) if distance(e, vertical[1 - j]) <= tolerance => {
                                        [52, 8, 40]
                                    }
                                    _ => [0; 3],
                                };
                            }
                        }
                        let [tip, along_y, along_x] = coverage;
                        let diagonal =
                            |amount| finish(center * (128 - 2 * amount) + (cx + cy) * amount);
                        let sample = |s, t, d| {
                            finish(
                                center * (128 - s - t - d)
                                    + cx * s
                                    + cy * t
                                    + wide(pixels[corner]) * d,
                            )
                        };
                        // Do not leak diagonal colors through a hard side.
                        let c = a.min(b).min(weight(distance(e, corner)));
                        let at = outer_y * w * N + outer_x;
                        if N == 2 {
                            rows[at] = if tip != 0 {
                                diagonal((tip + along_x + along_y) / 4)
                            } else {
                                sample(2 * a, 2 * b, c)
                            };
                        } else {
                            let inside_y = (j + 1) * w * N;
                            let inside_x = x * N + i + 1;
                            // The central 2 × 2 pixels retain the native color.
                            // The outer ring interpolates toward the two sides,
                            // with more weight on the nearer side of each pair.
                            rows[inside_y + inside_x] = pixels[e];
                            if tip != 0 {
                                rows[at] = diagonal(tip);
                                rows[inside_y + outer_x] = diagonal(along_y);
                                rows[outer_y * w * N + inside_x] = diagonal(along_x);
                            } else {
                                rows[at] = sample(3 * a, 3 * b, 2 * c);
                                rows[inside_y + outer_x] = sample(5 * a, b, 0);
                                rows[outer_y * w * N + inside_x] = sample(a, 5 * b, 0);
                            }
                        }
                    }
                }
            }
        }
    };
    super::render_bands(&mut image, None, N, band);
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawing(w: usize, h: usize, ink: impl Fn(usize, usize) -> bool) -> ColorImage {
        let mut source = ColorImage::new([w, h], Color32::WHITE);
        for y in 0..h {
            for x in 0..w {
                if ink(x, y) {
                    source[(x, y)] = Color32::BLACK;
                }
            }
        }
        source
    }

    #[test]
    fn dots_stems_and_square_corners_keep_their_footprint() {
        let text = drawing(13, 9, |x, y| {
            x == 1 || x == 3 || (x == 5 && y == 4) || (x >= 7 && y >= 3)
        });
        for n in [2, 4] {
            let out = expand(&text, None, n);
            for y in 0..out.height() {
                for x in 0..out.width() {
                    assert_eq!(out[(x, y)], text[(x / n, y / n)], "{n}x at {x},{y}");
                }
            }
        }
    }

    #[test]
    fn diagonal_coverage_is_symmetric_and_retains_the_stroke() {
        let ramp = drawing(11, 11, |x, y| x + y >= 10);
        let edge = expand(&ramp, None, 4);
        let p = 5 * 4;
        assert!(edge[(p, p)].r() > edge[(p + 1, p)].r());
        assert!(edge[(p + 1, p)].r() > 0);
        assert_eq!(edge[(p + 1, p + 1)], Color32::BLACK);
        for n in [2, 4] {
            let source = drawing(15, 9, |x, y| x + 2 * y >= 14);
            let rotated = drawing(9, 15, |x, y| y + 2 * (8 - x) >= 14);
            let a = expand(&source, None, n);
            let b = expand(&rotated, None, n);
            assert!(a.pixels.iter().any(|c| c.r() > 0 && c.r() < 255));
            for y in 0..a.height() {
                for x in 0..a.width() {
                    assert_eq!(a[(x, y)], b[(a.height() - 1 - y, x)]);
                }
            }
        }
    }

    #[test]
    fn only_low_contrast_color_dither_is_averaged() {
        let src = drawing(7, 7, |x, y| (x + y) % 2 == 0);
        let mut soft = src.clone();
        let ids: Vec<_> = src
            .pixels
            .iter()
            .map(|p| u8::from(*p == Color32::WHITE))
            .collect();
        for (c, &id) in soft.pixels.iter_mut().zip(&ids) {
            *c = Color32::from_gray(110 + 10 * id);
        }
        for n in [2, 4] {
            let full = expand(&src, None, n);
            let blended = expand(&soft, None, n);
            let mono = expand(&soft, Some(&ids), n);
            for y in n..6 * n {
                for x in n..6 * n {
                    assert_eq!(full[(x, y)], src[(x / n, y / n)]);
                    assert_eq!(blended[(x, y)], Color32::from_gray(115));
                    assert_eq!(mono[(x, y)], soft[(x / n, y / n)]);
                }
            }
        }
    }

    #[test]
    fn texture_retains_its_native_center_across_thread_boundaries() {
        let mut src = ColorImage::new([83, 67], Color32::BLACK);
        for (i, c) in src.pixels.iter_mut().enumerate() {
            let [r, g, b, _] = (i as u32).wrapping_mul(2654435761).to_le_bytes();
            *c = Color32::from_rgb(r, g, b);
        }
        let out = expand(&src, None, 4);
        for y in 0..67 {
            for x in 0..83 {
                for j in 1..=2 {
                    for i in 1..=2 {
                        assert_eq!(out[(4 * x + i, 4 * y + j)], src[(x, y)]);
                    }
                }
            }
        }
        for y in [16, 17, 33, 34, 50, 51] {
            let row = ColorImage {
                size: [83, 3],
                pixels: src.pixels[(y - 1) * 83..(y + 2) * 83].to_vec(),
            };
            let local = expand(&row, None, 4);
            let stride = 4 * 83;
            assert_eq!(
                out.pixels[4 * y * stride..4 * (y + 1) * stride],
                local.pixels[4 * stride..8 * stride]
            );
        }
    }

    #[test]
    fn tiny_frames_and_disabled_pxs_are_safe() {
        for dims in [[0, 0], [1, 1], [1, 7], [9, 1]] {
            let src = ColorImage::new(dims, Color32::from_rgb(245, 135, 81));
            for factor in [1, 2, 4] {
                let out = expand(&src, None, factor);
                assert_eq!(out.size, dims.map(|size| size * factor));
                assert!(out
                    .pixels
                    .iter()
                    .all(|c| *c == Color32::from_rgb(245, 135, 81)));
            }
        }
    }
}
