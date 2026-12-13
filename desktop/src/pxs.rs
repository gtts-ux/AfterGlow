//! Pixel Expansion System. Each pass inserts one sample between neighboring
//! texels in both axes. Original LCD samples stay at even coordinates.
use eframe::egui::{Color32, ColorImage};

/// Expand only the displayed image. A second pass also interpolates the
/// pixels introduced by the first, so every fourth sample is still original.
pub(crate) fn expand(source: &ColorImage, factor: usize) -> ColorImage {
    expand_with::<false>(source, factor)
}

/// Retain more contrast on straight edges, punctuation and tiny gaps in text.
pub(crate) fn expand_crisp(source: &ColorImage, factor: usize) -> ColorImage {
    expand_with::<true>(source, factor)
}

/// Keep strong edges solid: an inserted sample blends two similar colors but
/// otherwise copies one of its neighbors, so no in-between ring appears.
pub(crate) fn expand_clean(source: &ColorImage, factor: usize) -> ColorImage {
    match factor {
        2 => double_clean(source),
        4 => double_clean(&double_clean(source)),
        _ => source.clone(),
    }
}

/// The Settings choices, in button order.
pub(crate) fn expand_style(source: &ColorImage, factor: usize, style: usize) -> ColorImage {
    match style {
        1 => expand_crisp(source, factor),
        2 => expand_clean(source, factor),
        _ => expand(source, factor),
    }
}

/// Each source dot becomes a 2 × 2 cell. A quarter of the cell changes color
/// only when the pixels around it show a diagonal edge cutting that corner,
/// on all four sides alike, so round shapes stay even. Lone dots, thin lines
/// and checkered shading have no such edge and stay whole. Soft shading is
/// blended toward the next dot, as in the other styles.
fn double_clean(source: &ColorImage) -> ColorImage {
    let [width, height] = source.size;
    let mut result = ColorImage::new([2 * width, 2 * height], Color32::TRANSPARENT);
    let same = |a, b| contrast(a, b) <= SIMILAR;
    let blends = |a, b| contrast(a, b) < EDGE;
    for y in 0..height {
        for x in 0..width {
            let (right, below) = ((x + 1).min(width - 1), (y + 1).min(height - 1));
            let dot = source[(x, y)];
            let north = source[(x, y.saturating_sub(1))];
            let west = source[(x.saturating_sub(1), y)];
            let (east, south) = (source[(right, y)], source[(x, below)]);
            let southeast = source[(right, below)];
            // Two sides meeting at a corner agree, stand out from the dot and
            // do not carry on around it.
            let cuts = |a, b, beyond_a, beyond_b| {
                same(a, b) && !blends(a, dot) && !same(a, beyond_a) && !same(b, beyond_b)
            };
            // In a corner of the picture, nothing lies beyond the two far
            // sides to show whether a diagonal line starts there.
            let (first, last) = ((x == 0, y == 0), (x + 1 == width, y + 1 == height));

            let corner = if !(last.0 && last.1) && cuts(north, west, east, south) {
                west
            } else {
                dot
            };
            let top = if blends(dot, east) {
                halfway(dot, east)
            } else if !(first.0 && last.1) && cuts(north, east, west, south) {
                east
            } else {
                dot
            };
            let left = if blends(dot, south) {
                halfway(dot, south)
            } else if !(last.0 && first.1) && cuts(west, south, north, east) {
                south
            } else {
                dot
            };
            let middle = if !(first.0 && first.1) && cuts(south, east, west, north) {
                east
            } else {
                match (
                    blends(dot, east),
                    blends(dot, south),
                    blends(dot, southeast),
                ) {
                    (true, true, true) => halfway(halfway(dot, southeast), halfway(east, south)),
                    (true, false, _) => halfway(dot, east),
                    (false, true, _) => halfway(dot, south),
                    _ => dot,
                }
            };
            result[(2 * x, 2 * y)] = corner;
            result[(2 * x + 1, 2 * y)] = top;
            result[(2 * x, 2 * y + 1)] = left;
            result[(2 * x + 1, 2 * y + 1)] = middle;
        }
    }
    result
}

fn expand_with<const CRISP: bool>(source: &ColorImage, factor: usize) -> ColorImage {
    let mut result = match factor {
        2 => double::<CRISP>(source),
        4 => double::<CRISP>(&double::<CRISP>(source)),
        _ => return source.clone(),
    };
    if CRISP {
        // Only native artwork can establish a one-pixel feature. An inserted
        // sample from the first pass must never turn into a dot on pass two.
        keep_dots(source, &mut result, factor);
    }
    result
}

// Sum of component differences. Allow for the LCD effect's 6% scanline
// shading (at most 15 per RGB channel) when looking for matching colors.
const SIMILAR: u16 = 45;
const EDGE: u16 = 144;

fn keep_dots(source: &ColorImage, output: &mut ColorImage, factor: usize) {
    let [width, height] = source.size;
    if width < 3 || height < 3 {
        return;
    }
    for y in 0..height {
        'candidate: for x in 0..width {
            let center = source[(x, y)];
            let background = source[(if x > 0 { x - 1 } else { x + 1 }, y)];
            if center == background || contrast(center, background) < EDGE {
                continue;
            }
            // A dot or a tiny hole must be surrounded by one background.
            for j in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                for i in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                    if (i, j) != (x, y) && contrast(source[(i, j)], background) > SIMILAR {
                        continue 'candidate;
                    }
                }
            }

            // Give the dot its native footprint and clear the interpolation
            // halo between it and the preceding row and column of samples.
            let x0 = (x * factor).saturating_sub(factor - 1);
            let y0 = (y * factor).saturating_sub(factor - 1);
            for j in y0..(y + 1) * factor {
                for i in x0..(x + 1) * factor {
                    output[(i, j)] = source[(i / factor, j / factor)];
                }
            }
        }
    }
}

#[inline]
fn same_pair(a: Color32, b: Color32, c: Color32, d: Color32) -> bool {
    contrast(a, c) <= SIMILAR && contrast(b, d) <= SIMILAR
}

#[inline]
fn sharp(a: Color32, b: Color32) -> Color32 {
    // The sample at a is the start of its cell. A 3:1 blend keeps that
    // side of the edge distinct, even between alternating one-dot stems.
    halfway(a, halfway(a, b))
}

fn double<const CRISP: bool>(source: &ColorImage) -> ColorImage {
    let [width, height] = source.size;
    let mut result = ColorImage::new([2 * width, 2 * height], Color32::TRANSPARENT);
    if width == 0 || height == 0 {
        return result;
    }

    for (y, pair) in result.pixels.chunks_exact_mut(4 * width).enumerate() {
        let (top, bottom) = pair.split_at_mut(2 * width);
        let row = |i: usize| &source.pixels[i * width..(i + 1) * width];
        let upper = row(y);
        // Clamp the right and bottom edges instead of blending across a row
        // or adding a dark rim around a full-screen image.
        let lower = row((y + 1).min(height - 1));
        let top = top.as_chunks_mut::<2>().0;
        let bottom = bottom.as_chunks_mut::<2>().0;
        for (x, (top, bottom)) in top.iter_mut().zip(bottom).enumerate() {
            let right = (x + 1).min(width - 1);
            let (nw, ne) = (upper[x], upper[right]);
            let (sw, se) = (lower[x], lower[right]);
            // Only bias an axis when its transition repeats along a parallel
            // row or column. Sloped contours retain the usual diagonal rule.
            let vertical = CRISP && nw != ne && contrast(nw, ne) >= EDGE;
            let horizontal = CRISP && nw != sw && contrast(nw, sw) >= EDGE;
            let down_edge = vertical && y + 1 < height && same_pair(nw, ne, sw, se);
            let right_edge = horizontal && x + 1 < width && same_pair(nw, sw, ne, se);
            let up_edge = vertical
                && !down_edge
                && y > 0
                && same_pair(nw, ne, row(y - 1)[x], row(y - 1)[right]);
            let left_edge =
                horizontal && !right_edge && x > 0 && same_pair(nw, sw, upper[x - 1], lower[x - 1]);
            top[0] = nw;
            top[1] = if down_edge || up_edge {
                sharp(nw, ne)
            } else {
                halfway(nw, ne)
            };
            bottom[0] = if right_edge || left_edge {
                sharp(nw, sw)
            } else {
                halfway(nw, sw)
            };
            bottom[1] = if nw == ne && sw == se {
                bottom[0]
            } else if nw == sw && ne == se {
                top[1]
            } else if down_edge {
                halfway(top[1], sharp(sw, se))
            } else if right_edge {
                halfway(bottom[0], sharp(ne, se))
            } else {
                // Interpolate along the smoother diagonal to follow contours.
                // Follow a contour when it has at least a third less contrast.
                // With no clear direction both diagonals get equal weight.
                let mut down = contrast(nw, se);
                let mut up = contrast(ne, sw);
                if down == 0 && up == 0 {
                    (down, up) = surrounding_contrast(source, x, y, nw, ne);
                }
                if down * 3 < up * 2 {
                    halfway(nw, se)
                } else if up * 3 < down * 2 {
                    halfway(ne, sw)
                } else {
                    halfway(halfway(nw, se), halfway(ne, sw))
                }
            };
        }
    }
    result
}

/// An isolated two-color checker can be a one-pixel stroke in either
/// direction. Compare the parallel diagonals immediately beside it. In this
/// case NW equals SE, and NE equals SW.
fn surrounding_contrast(
    source: &ColorImage,
    x: usize,
    y: usize,
    nw: Color32,
    ne: Color32,
) -> (u16, u16) {
    let left = x.saturating_sub(1);
    let above = y.saturating_sub(1);
    let right = (x + 2).min(source.width() - 1);
    let below = (y + 2).min(source.height() - 1);

    let down = contrast(ne, source[(x, above)])
        + contrast(ne, source[(right, y + 1)])
        + contrast(ne, source[(left, y)])
        + contrast(ne, source[(x + 1, below)]);
    let up = contrast(nw, source[(x + 1, above)])
        + contrast(nw, source[(right, y)])
        + contrast(nw, source[(left, y + 1)])
        + contrast(nw, source[(x, below)]);
    (down, up)
}

#[inline]
fn contrast(a: Color32, b: Color32) -> u16 {
    u16::from(a.r().abs_diff(b.r()))
        + u16::from(a.g().abs_diff(b.g()))
        + u16::from(a.b().abs_diff(b.b()))
        + u16::from(a.a().abs_diff(b.a()))
}

#[inline]
fn halfway(a: Color32, b: Color32) -> Color32 {
    // Average each premultiplied channel independently, rounding halves up.
    // Each byte computes (a | b) - floor((a ^ b) / 2). Clear the low bit
    // of each channel before shifting to avoid mixing adjacent channels.
    let a = u32::from_ne_bytes(a.to_array());
    let b = u32::from_ne_bytes(b.to_array());
    let channels = (a | b) - (((a ^ b) & 0xfefe_fefe) >> 1);
    let [r, g, b, a] = channels.to_ne_bytes();
    Color32::from_rgba_premultiplied(r, g, b, a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_blend_matches_each_channel_for_all_byte_pairs() {
        for a in 0..=u8::MAX {
            for b in 0..=u8::MAX {
                let left =
                    Color32::from_rgba_premultiplied(a, !a, a.rotate_left(1), a.reverse_bits());
                let right = Color32::from_rgba_premultiplied(b, b, !b, b.reverse_bits());
                let expected = std::array::from_fn(|i| {
                    (u16::from(left[i]) + u16::from(right[i])).div_ceil(2) as u8
                });
                assert_eq!(halfway(left, right).to_array(), expected);
            }
        }
    }

    #[test]
    fn original_pixels_survive_both_scales() {
        let source = ColorImage::from_gray_iter([16, 16], 0..=255);
        let original = source.clone();
        let twice = expand(&source, 2);
        let four = expand(&source, 4);
        assert_eq!(twice.size, [32, 32]);
        assert_eq!(four.size, [64, 64]);
        for y in 0..16 {
            for x in 0..16 {
                assert_eq!(source[(x, y)], twice[(2 * x, 2 * y)]);
                assert_eq!(source[(x, y)], four[(4 * x, 4 * y)]);
            }
        }
        assert!(four == expand(&twice, 2));
        assert!(original == source);
        assert!(original == expand(&source, 1));
    }

    #[test]
    fn intermediate_colors_and_clamped_edges() {
        let source = ColorImage {
            size: [2, 1],
            pixels: vec![Color32::RED, Color32::BLUE],
        };
        let expanded = expand(&source, 4);
        for row in expanded.pixels.as_chunks::<8>().0 {
            assert_eq!(row[0], Color32::RED);
            assert_eq!(row[1], Color32::from_rgb(192, 0, 64));
            assert_eq!(row[2], Color32::from_rgb(128, 0, 128));
            assert_eq!(row[3], Color32::from_rgb(64, 0, 192));
            assert_eq!(row[4..], [Color32::BLUE; 4]);
        }
        let vertical = ColorImage::from_gray([1, 2], &[0, 255]);
        let result = expand(&vertical, 2);
        assert_eq!(
            result.pixels,
            ColorImage::from_gray([2, 4], &[0, 0, 128, 128, 255, 255, 255, 255]).pixels
        );
        let flat = ColorImage::new([1, 1], Color32::GREEN);
        assert_eq!(expand(&flat, 4).pixels, [Color32::GREEN; 16]);
    }

    #[test]
    fn follows_both_diagonal_strokes() {
        for descending in [true, false] {
            let mut source = ColorImage::new([6, 6], Color32::BLACK);
            for y in 0..6 {
                source[(if descending { y } else { 5 - y }, y)] = Color32::WHITE;
            }
            let image = expand(&source, 2);
            for y in 0..5 {
                let x = if descending { y } else { 4 - y };
                assert_eq!(image[(2 * x + 1, 2 * y + 1)], Color32::WHITE);
            }
            assert_eq!(image[(4, 5)], Color32::from_gray(128));
        }
    }

    #[test]
    fn balanced_checkers_blend_and_edges_do_not_wrap() {
        let source = ColorImage::from_gray([2, 2], &[0, 255, 255, 0]);
        let image = expand(&source, 2);
        assert_eq!(image[(1, 1)], Color32::from_gray(128));
        assert_eq!(image[(3, 0)], Color32::WHITE);
        assert_eq!(image[(3, 1)], Color32::from_gray(128));
        assert_eq!(image[(3, 3)], Color32::BLACK);
    }

    #[test]
    fn crisp_stems_and_gaps_retain_contrast_along_both_axes() {
        let stripes = [0, 255, 0, 255];
        let row = ColorImage::from_gray([4, 4], &stripes.repeat(4));
        let column = ColorImage::from_gray(
            [4, 4],
            &[
                0, 0, 0, 0, 255, 255, 255, 255, 0, 0, 0, 0, 255, 255, 255, 255,
            ],
        );
        let smooth = expand(&row, 2);
        let vertical = expand_crisp(&row, 2);
        let horizontal = expand_crisp(&column, 2);
        assert_eq!(smooth[(1, 0)], Color32::from_gray(128));
        for (x, value) in [0, 64, 255, 192, 0, 64, 255, 255].into_iter().enumerate() {
            for y in 0..8 {
                assert_eq!(vertical[(x, y)], Color32::from_gray(value));
                assert_eq!(horizontal[(y, x)], vertical[(x, y)]);
            }
        }
        let four = expand_crisp(&row, 4);
        for x in 0..16 {
            assert_eq!(four[(x, 4)].r() >= 128, stripes[x / 4] == 255);
        }
    }

    #[test]
    fn crisp_keeps_isolated_dots_and_holes_without_a_halo() {
        for (dot, bg) in [
            (Color32::WHITE, Color32::BLACK),
            (Color32::BLACK, Color32::WHITE),
        ] {
            let mut source = ColorImage::new([5, 5], bg);
            source[(2, 2)] = dot;
            for factor in [2, 4] {
                let expanded = expand_crisp(&source, factor);
                for y in 0..expanded.height() {
                    for x in 0..expanded.width() {
                        assert_eq!(expanded[(x, y)], source[(x / factor, y / factor)]);
                    }
                }
            }
        }
    }

    #[test]
    fn crisp_keeps_flat_colors_native_samples_and_diagonal_connections() {
        let color = Color32::from_rgb(240, 129, 25);
        let mut source = ColorImage::new([6, 6], color);
        for factor in [2, 4] {
            assert!(expand_crisp(&source, factor)
                .pixels
                .iter()
                .all(|&p| p == color));
        }
        for y in 0..6 {
            source[(y, y)] = Color32::BLACK;
        }
        let original = source.clone();
        assert!(expand_crisp(&source, 1) == source);
        assert!(expand_crisp(&source, 2) == expand(&source, 2));
        for factor in [2, 4] {
            let expanded = expand_crisp(&source, factor);
            for y in 0..6 {
                for x in 0..6 {
                    assert_eq!(expanded[(x * factor, y * factor)], source[(x, y)]);
                }
            }
            for i in 0..=5 * factor {
                assert_eq!(expanded[(i, i)], Color32::BLACK);
            }
        }
        assert!(original == source);
    }

    /// A 7 × 7 black picture with white dots at `at`.
    fn drawing(at: &[(usize, usize)]) -> ColorImage {
        let mut source = ColorImage::new([7, 7], Color32::BLACK);
        for &p in at {
            source[p] = Color32::WHITE;
        }
        source
    }

    #[test]
    fn clean_invents_no_colors_at_strong_edges() {
        let source = drawing(&[(1, 1), (2, 2), (3, 3), (4, 3), (5, 3), (3, 4), (6, 0)]);
        for factor in [2, 4] {
            let expanded = expand_clean(&source, factor);
            assert!(expanded
                .pixels
                .iter()
                .all(|&p| p == Color32::BLACK || p == Color32::WHITE));
        }
        assert!(expand_clean(&source, 1) == source);
    }

    #[test]
    fn clean_keeps_dots_and_lines_whole_and_diagonals_connected() {
        let dot = expand_clean(&drawing(&[(3, 3)]), 2);
        let lit = dot.pixels.iter().filter(|&&p| p == Color32::WHITE).count();
        assert_eq!(lit, 4);
        let line = expand_clean(&drawing(&[0, 1, 2, 3, 4, 5, 6].map(|y| (3, y))), 2);
        for y in 0..14 {
            assert_eq!(line[(6, y)], Color32::WHITE);
            assert_eq!(line[(7, y)], Color32::WHITE);
            assert_eq!(line[(5, y)], Color32::BLACK);
        }
        for descending in [true, false] {
            let at = [0, 1, 2, 3, 4, 5, 6].map(|y| (if descending { y } else { 6 - y }, y));
            let image = expand_clean(&drawing(&at), 2);
            for y in 0..6 {
                let x = if descending { y } else { 5 - y };
                assert_eq!(image[(2 * x + 1, 2 * y + 1)], Color32::WHITE);
            }
        }
    }

    #[test]
    fn clean_rounds_every_side_alike() {
        let flip = |image: &ColorImage, across: bool| {
            let [w, h] = image.size;
            let mut out = image.clone();
            for y in 0..h {
                for x in 0..w {
                    out[(x, y)] = if across {
                        image[(w - 1 - x, y)]
                    } else {
                        image[(x, h - 1 - y)]
                    };
                }
            }
            out
        };
        // A round blob, a staircase, a dot in one corner and a line into another.
        let source = drawing(&[
            (2, 1),
            (3, 1),
            (1, 2),
            (2, 2),
            (3, 2),
            (4, 2),
            (2, 3),
            (3, 3),
            (0, 6),
            (4, 4),
            (5, 5),
            (6, 6),
        ]);
        for factor in [2, 4] {
            let expanded = expand_clean(&source, factor);
            for across in [true, false] {
                assert!(expand_clean(&flip(&source, across), factor) == flip(&expanded, across));
            }
        }
    }

    #[test]
    fn clean_still_blends_soft_shading() {
        let soft = ColorImage::from_gray([2, 1], &[100, 140]);
        let expanded = expand_clean(&soft, 2);
        assert_eq!(expanded[(1, 0)], Color32::from_gray(120));
        assert_eq!(expanded[(1, 1)], Color32::from_gray(120));
    }
}
