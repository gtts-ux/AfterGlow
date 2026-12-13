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

/// Keep strong edges solid and draw slopes: each inserted sample copies a
/// neighbor where the MMPX rules find an edge, and only soft shading blends.
/// `shades` holds the palette index of every dot on a four-shade screen, so
/// close palette colors still count as different.
pub(crate) fn expand_clean(
    source: &ColorImage,
    shades: Option<&[u8]>,
    factor: usize,
) -> ColorImage {
    match factor {
        2 => double_clean(source, shades, STRAIGHT).0,
        4 => {
            let (twice, shades) = double_clean(source, shades, STRAIGHT);
            // Every run is twice as long in the once doubled picture.
            double_clean(&twice, shades.as_deref(), 2 * STRAIGHT).0
        }
        _ => source.clone(),
    }
}

/// The Settings choices, in button order.
pub(crate) fn expand_style(
    source: &ColorImage,
    shades: Option<&[u8]>,
    factor: usize,
    style: usize,
) -> ColorImage {
    match style {
        1 => expand_crisp(source, factor),
        2 => expand_clean(source, shades, factor),
        _ => expand(source, factor),
    }
}

/// An edge running straight for this many dots belongs to a box, wall or
/// letter and keeps its square corner. Shorter runs are slopes and curves.
const STRAIGHT: isize = 3;

/// One MMPX magnification pass (McGuire and Gagiu, 2021). The rules follow
/// their MIT reference code; see THIRD_PARTY.txt. Each dot becomes a 2 × 2
/// cell whose quarters are the dot itself or one of its four neighbors.
/// Returns the palette indices of the result when `shades` is given.
fn double_clean(
    source: &ColorImage,
    shades: Option<&[u8]>,
    straight: isize,
) -> (ColorImage, Option<Vec<u8>>) {
    let [width, height] = source.size;
    let mut result = ColorImage::new([2 * width, 2 * height], Color32::TRANSPARENT);
    let mut result_shades = shades.map(|_| vec![0; 4 * width * height]);
    if width == 0 || height == 0 {
        return (result, result_shades);
    }
    let pixels = &source.pixels[..];
    let brightness = |c: Color32| u16::from(c.r()) + u16::from(c.g()) + u16::from(c.b());
    // A shade keeps one brightness even where the screen effects dim it.
    let mut shade_luma = [0; 256];
    if let Some(shades) = shades {
        assert_eq!(shades.len(), pixels.len());
        for (&shade, &color) in shades.iter().zip(pixels) {
            let luma = &mut shade_luma[usize::from(shade)];
            *luma = brightness(color).max(*luma);
        }
    }
    let luma = |i: usize| match shades {
        Some(shades) => shade_luma[usize::from(shades[i])],
        None => brightness(pixels[i]),
    };
    let same = |a: usize, b: usize| match shades {
        Some(shades) => shades[a] == shades[b],
        None => contrast(pixels[a], pixels[b]) <= SIMILAR,
    };
    // An edge needs a different shade, or without them a clear step.
    let edge = |a: usize, b: usize| match shades {
        Some(shades) => shades[a] != shades[b],
        None => contrast(pixels[a], pixels[b]) >= EDGE,
    };
    // Reads past the picture repeat its edge.
    let at = |x: isize, y: isize| {
        y.clamp(0, height as isize - 1) as usize * width + x.clamp(0, width as isize - 1) as usize
    };

    // Fill the output rows of the source rows starting at `first`.
    let band = |first: usize, out: &mut [Color32], mut out_shades: Option<&mut [u8]>| {
        let rows = out.len() / (4 * width);
        for y in first as isize..(first + rows) as isize {
            for x in 0..width as isize {
                let e = at(x, y);
                let (a, b, c) = (at(x - 1, y - 1), at(x, y - 1), at(x + 1, y - 1));
                let (d, f) = (at(x - 1, y), at(x + 1, y));
                let (g, h, i) = (at(x - 1, y + 1), at(x, y + 1), at(x + 1, y + 1));
                // Top left, top right, bottom left, bottom right.
                let mut quarters = [e; 4];
                // Every rule copies one of the four side neighbors. Without an
                // edge toward any of them, the cell cannot change shape.
                if [b, d, f, h].iter().any(|&n| edge(e, n)) {
                    let (p, s) = (at(x, y - 2), at(x, y + 2));
                    let (q, r) = (at(x - 2, y), at(x + 2, y));
                    let ne = |a, b| !same(a, b);
                    let all = |a, others: &[usize]| others.iter().all(|&b| same(a, b));
                    let any = |a, others: &[usize]| others.iter().any(|&b| same(a, b));
                    let none = |a, others: &[usize]| !any(a, others);
                    let [mut j, mut k, mut l, mut m] = quarters;
                    let (bl, dl, el, fl, hl) = (luma(b), luma(d), luma(e), luma(f), luma(h));

                    // 1:1 slopes and rounded corners, keeping right angles sharp.
                    if same(d, b)
                        && ne(d, h)
                        && ne(d, f)
                        && (el >= dl || same(e, a))
                        && any(e, &[a, c, g])
                        && (el < dl || ne(a, d) || ne(e, p) || ne(e, q))
                    {
                        j = d;
                    }
                    if same(b, f)
                        && ne(b, d)
                        && ne(b, h)
                        && (el >= bl || same(e, c))
                        && any(e, &[a, c, i])
                        && (el < bl || ne(c, b) || ne(e, p) || ne(e, r))
                    {
                        k = b;
                    }
                    if same(h, d)
                        && ne(h, f)
                        && ne(h, b)
                        && (el >= hl || same(e, g))
                        && any(e, &[a, g, i])
                        && (el < hl || ne(g, h) || ne(e, s) || ne(e, q))
                    {
                        l = h;
                    }
                    if same(f, h)
                        && ne(f, b)
                        && ne(f, d)
                        && (el >= fl || same(e, i))
                        && any(e, &[c, g, i])
                        && (el < fl || ne(i, h) || ne(e, r) || ne(e, s))
                    {
                        m = f;
                    }

                    // Reconnect lines that cross.
                    if ne(e, f) && all(e, &[c, i, d, q]) && all(f, &[b, h]) && ne(f, at(x + 3, y)) {
                        k = f;
                        m = f;
                    }
                    if ne(e, d) && all(e, &[a, g, f, r]) && all(d, &[b, h]) && ne(d, at(x - 3, y)) {
                        j = d;
                        l = d;
                    }
                    if ne(e, h) && all(e, &[g, i, b, p]) && all(h, &[d, f]) && ne(h, at(x, y + 3)) {
                        l = h;
                        m = h;
                    }
                    if ne(e, b) && all(e, &[a, c, h, s]) && all(b, &[d, f]) && ne(b, at(x, y - 3)) {
                        j = b;
                        k = b;
                    }
                    // Point the tips of bright triangles.
                    if bl < el && all(e, &[g, h, i, s]) && none(e, &[a, d, c, f]) {
                        j = b;
                        k = b;
                    }
                    if hl < el && all(e, &[a, b, c, p]) && none(e, &[d, g, i, f]) {
                        l = h;
                        m = h;
                    }
                    if fl < el && all(e, &[a, d, g, q]) && none(e, &[b, c, i, h]) {
                        k = f;
                        m = f;
                    }
                    if dl < el && all(e, &[c, f, i, r]) && none(e, &[b, a, g, h]) {
                        j = d;
                        l = d;
                    }

                    // 2:1 and 1:2 slopes, extending the choices made above.
                    if ne(h, b) {
                        if ne(h, a) && ne(h, e) && ne(h, c) {
                            if all(h, &[g, f, r]) && none(h, &[d, at(x + 2, y - 1)]) {
                                l = m;
                            }
                            if all(h, &[i, d, q]) && none(h, &[f, at(x - 2, y - 1)]) {
                                m = l;
                            }
                        }
                        if ne(b, i) && ne(b, g) && ne(b, e) {
                            if all(b, &[a, f, r]) && none(b, &[d, at(x + 2, y + 1)]) {
                                j = k;
                            }
                            if all(b, &[c, d, q]) && none(b, &[f, at(x - 2, y + 1)]) {
                                k = j;
                            }
                        }
                    }
                    if ne(f, d) {
                        if ne(d, i) && ne(d, e) && ne(d, c) {
                            if all(d, &[a, h, s]) && none(d, &[b, at(x + 1, y + 2)]) {
                                j = l;
                            }
                            if all(d, &[g, b, p]) && none(d, &[h, at(x + 1, y - 2)]) {
                                l = j;
                            }
                        }
                        if ne(f, e) && ne(f, a) && ne(f, g) {
                            if all(f, &[c, h, s]) && none(f, &[b, at(x - 1, y + 2)]) {
                                k = m;
                            }
                            if all(f, &[i, b, p]) && none(f, &[h, at(x - 1, y - 2)]) {
                                m = k;
                            }
                        }
                    }
                    quarters = [j, k, l, m];

                    // Round what MMPX left square where the edges are short.
                    // Each corner looks along its own two directions.
                    for (quarter, (dx, dy)) in
                        [(-1, -1), (1, -1), (-1, 1), (1, 1)].into_iter().enumerate()
                    {
                        if quarters[quarter] != e {
                            continue;
                        }
                        let (side, up) = (at(x + dx, y), at(x, y + dy));
                        // Both sides meeting here agree, stand out from the dot
                        // and do not carry on around it.
                        if !same(side, up)
                            || !edge(e, side)
                            || !edge(e, up)
                            || same(side, at(x - dx, y))
                            || same(up, at(x, y - dy))
                        {
                            continue;
                        }
                        // Dots along one edge of the shape, walking away from
                        // the corner as far as the picture goes.
                        let run = |step: (isize, isize), out: (isize, isize)| {
                            (0..straight)
                                .take_while(|&n| {
                                    let (i, j) = (x + n * step.0, y + n * step.1);
                                    (0..width as isize).contains(&i)
                                        && (0..height as isize).contains(&j)
                                        && same(e, at(i, j))
                                        && !same(e, at(i + out.0, j + out.1))
                                })
                                .count() as isize
                        };
                        let along = run((-dx, 0), (0, dy));
                        let down = run((0, -dy), (dx, 0));
                        if along >= straight || down >= straight {
                            continue;
                        }
                        // A step twice as long one way belongs to a 2:1 slope
                        // when the step before or after it is as long. MMPX
                        // has drawn those evenly. Lone uneven steps round.
                        // `run_from` checks for such a step: `n` dots from
                        // `start`, each bare on its `out` side.
                        let run_from = |start: (isize, isize),
                                        step: (isize, isize),
                                        out: (isize, isize),
                                        n| {
                            (0..n).all(|k: isize| {
                                let i = x + start.0 + k * step.0;
                                let j = y + start.1 + k * step.1;
                                same(e, at(i, j)) && !same(e, at(i + out.0, j + out.1))
                            })
                        };
                        let regular = if along == 2 * down {
                            let (n, step, out) = (along, (-dx, 0), (0, dy));
                            run_from((dx * n, -dy), step, out, n)
                                || run_from((-dx * n, dy), step, out, n)
                        } else if down == 2 * along {
                            let (n, step, out) = (down, (0, -dy), (dx, 0));
                            run_from((-dx, dy * n), step, out, n)
                                || run_from((dx, -dy * n), step, out, n)
                        } else {
                            false
                        };
                        // An uneven corner is part of a slope only when the
                        // shape carries on diagonally; a lone bar stays square.
                        let carries_on = same(e, at(x - dx * along, y + dy))
                            || same(e, at(x + dx, y - dy * down));
                        if !regular && (along == down || carries_on) {
                            quarters[quarter] = side;
                        }
                    }

                    // In a corner of the picture, the repeated edge says nothing
                    // about what lies beyond, so the dot stays whole toward inside.
                    let (left, top) = (x == 0, y == 0);
                    let (right, bottom) = (x == width as isize - 1, y == height as isize - 1);
                    for (quarter, opposite) in
                        [right && bottom, left && bottom, right && top, left && top]
                            .into_iter()
                            .enumerate()
                    {
                        // Quarter 0 faces inward from the bottom right corner, and so on.
                        if opposite {
                            quarters[quarter] = e;
                        }
                    }
                }

                // Fill the cell. A quarter that stays with its dot leans a quarter
                // of the way toward soft neighbors on its own two sides.
                let color = pixels[e];
                let mut values = [color; 4];
                // Shaded screens have no soft steps, and flat areas nothing to blend.
                if shades.is_none() && [a, b, c, d, f, g, h, i].iter().any(|&n| pixels[n] != color)
                {
                    let soft = |n: usize| contrast(color, pixels[n]) < EDGE;
                    let near = |n: usize, yes: bool| if yes { pixels[n] } else { color };
                    let [sb, sd, sf, sh] = [b, d, f, h].map(soft);
                    let (vb, vd) = (near(b, sb), near(d, sd));
                    let (vf, vh) = (near(f, sf), near(h, sh));
                    let corner = |n, two_sides: bool| near(n, two_sides && soft(n));
                    values = [
                        lean(color, vb, vd, corner(a, sb && sd)),
                        lean(color, vb, vf, corner(c, sb && sf)),
                        lean(color, vh, vd, corner(g, sh && sd)),
                        lean(color, vh, vf, corner(i, sh && sf)),
                    ];
                }
                let cell = 4 * (e - e % width - first * width) + 2 * (e % width);
                for (quarter, mut from) in quarters.into_iter().enumerate() {
                    let at_out = cell + quarter % 2 + quarter / 2 * 2 * width;
                    out[at_out] = if from != e && edge(e, from) {
                        pixels[from]
                    } else {
                        from = e;
                        values[quarter]
                    };
                    if let (Some(result), Some(shades)) = (&mut out_shades, shades) {
                        result[at_out] = shades[from];
                    }
                }
            }
        }
    };

    // Large frames are split into bands of rows, one per thread.
    let threads = if width * height < 4096 {
        1
    } else {
        std::thread::available_parallelism().map_or(1, |n| n.get().min(4))
    };
    let rows = height.div_ceil(threads);
    let mut shade_bands = result_shades
        .as_mut()
        .map(|s| s.chunks_mut(rows * 4 * width));
    std::thread::scope(|scope| {
        let mut bands = result.pixels.chunks_mut(rows * 4 * width).enumerate();
        // The last band runs here, so small frames spawn nothing.
        let own = bands.next_back();
        for (n, out) in bands {
            let shades = shade_bands.as_mut().and_then(Iterator::next);
            let band = &band;
            scope.spawn(move || band(n * rows, out, shades));
        }
        if let Some((n, out)) = own {
            band(n * rows, out, shade_bands.as_mut().and_then(Iterator::next));
        }
    });
    (result, result_shades)
}

/// The sample a quarter of a dot away from `dot` toward two of its sides:
/// 9, 3, 3 and 1 sixteenths of each channel, rounding halves up.
#[inline]
fn lean(dot: Color32, side: Color32, other: Color32, diagonal: Color32) -> Color32 {
    // Give each channel 16 bits so all four can be weighted at once.
    const BYTES: u64 = 0x00ff_00ff_00ff_00ff;
    let wide = |c: Color32| {
        let c = u64::from(u32::from_le_bytes(c.to_array()));
        (c | c << 24) & BYTES
    };
    let sum = 9 * wide(dot) + 3 * (wide(side) + wide(other)) + wide(diagonal);
    let mean = ((sum + 0x0008_0008_0008_0008) >> 4) & BYTES;
    let [r, g, b, a] = ((mean | mean >> 24) as u32).to_le_bytes();
    Color32::from_rgba_premultiplied(r, g, b, a)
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
    fn packed_lean_matches_each_channel() {
        let color = |i: u32| {
            let [r, g, b, a] = i.wrapping_mul(2_654_435_761).to_le_bytes();
            Color32::from_rgba_premultiplied(r, g, b, a)
        };
        let extremes = [Color32::TRANSPARENT, Color32::WHITE];
        let samples: Vec<_> = extremes.into_iter().chain((1..40).map(color)).collect();
        for (n, &dot) in samples.iter().enumerate() {
            for &side in &samples {
                let other = samples[(n * 7 + 3) % samples.len()];
                for &diagonal in &samples {
                    let expected: [u8; 4] = std::array::from_fn(|i| {
                        let sum = 9 * u16::from(dot[i])
                            + 3 * (u16::from(side[i]) + u16::from(other[i]))
                            + u16::from(diagonal[i]);
                        ((sum + 8) / 16) as u8
                    });
                    assert_eq!(lean(dot, side, other, diagonal).to_array(), expected);
                }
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

    /// The shade of each dot in a black and white drawing.
    fn ids(source: &ColorImage) -> Vec<u8> {
        source
            .pixels
            .iter()
            .map(|&p| u8::from(p == Color32::WHITE))
            .collect()
    }

    /// Clean both as a color screen and as a shaded one; they must agree.
    fn clean(source: &ColorImage, factor: usize) -> ColorImage {
        let color = expand_clean(source, None, factor);
        assert!(color == expand_clean(source, Some(&ids(source)), factor));
        color
    }

    #[test]
    fn clean_invents_no_colors_at_strong_edges() {
        let source = drawing(&[(1, 1), (2, 2), (3, 3), (4, 3), (5, 3), (3, 4), (6, 0)]);
        for factor in [2, 4] {
            let expanded = expand_clean(&source, None, factor);
            assert!(expanded
                .pixels
                .iter()
                .all(|&p| p == Color32::BLACK || p == Color32::WHITE));
        }
        assert!(clean(&source, 1) == source);
    }

    #[test]
    fn clean_keeps_dots_and_lines_whole_and_diagonals_connected() {
        let dot = clean(&drawing(&[(3, 3)]), 2);
        let lit = dot.pixels.iter().filter(|&&p| p == Color32::WHITE).count();
        assert_eq!(lit, 4);
        let line = clean(&drawing(&[0, 1, 2, 3, 4, 5, 6].map(|y| (3, y))), 2);
        for y in 0..14 {
            assert_eq!(line[(6, y)], Color32::WHITE);
            assert_eq!(line[(7, y)], Color32::WHITE);
            assert_eq!(line[(5, y)], Color32::BLACK);
        }
        for descending in [true, false] {
            let at = [0, 1, 2, 3, 4, 5, 6].map(|y| (if descending { y } else { 6 - y }, y));
            let image = clean(&drawing(&at), 2);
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
        let transpose = |image: &ColorImage| {
            let mut out = image.clone();
            for y in 0..image.height() {
                for x in 0..image.width() {
                    out[(y, x)] = image[(x, y)];
                }
            }
            out
        };
        for factor in [2, 4] {
            let expanded = clean(&source, factor);
            for across in [true, false] {
                assert!(clean(&flip(&source, across), factor) == flip(&expanded, across));
            }
            assert!(clean(&transpose(&source), factor) == transpose(&expanded));
        }
    }

    /// Writes comparison sheets for manual inspection and times Clean 4× on
    /// a GBA-sized frame. Run with
    /// `PXS_RENDER=<dir> cargo test --release -p afterglow render_clean -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn render_clean_comparison() {
        use crate::style::{rgb, PALETTES};
        let dir = std::path::PathBuf::from(std::env::var("PXS_RENDER").expect("PXS_RENDER"));
        std::fs::create_dir_all(&dir).unwrap();
        let nearest = |image: &ColorImage, by: usize| {
            let [w, h] = image.size;
            let mut out = ColorImage::new([w * by, h * by], Color32::BLACK);
            for y in 0..h * by {
                for x in 0..w * by {
                    out[(x, y)] = image[(x / by, y / by)];
                }
            }
            out
        };
        let save = |name: &str, parts: &[ColorImage]| {
            let width = parts.iter().map(|p| p.width() + 8).sum::<usize>();
            let height = parts.iter().map(ColorImage::height).max().unwrap();
            let mut sheet = ColorImage::new([width, height], Color32::from_gray(255));
            let mut left = 0;
            for part in parts {
                for y in 0..part.height() {
                    for x in 0..part.width() {
                        sheet[(left + x, y)] = part[(x, y)];
                    }
                }
                left += part.width() + 8;
            }
            let file = std::fs::File::create(dir.join(format!("{name}.png"))).unwrap();
            let mut enc = png::Encoder::new(file, width as u32, height as u32);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let bytes: Vec<u8> = sheet.pixels.iter().flat_map(|p| p.to_array()).collect();
            enc.write_header()
                .unwrap()
                .write_image_data(&bytes)
                .unwrap();
        };

        let mut machine = afterglow_core::Machine::new(crate::storage::STARFALL.to_vec()).unwrap();
        machine.run_until(afterglow_core::FRAME * 120);
        let shades = machine.bus.ppu.frame.clone();
        for (name, palette) in [PALETTES[0], PALETTES[1], PALETTES[4]] {
            let palette = palette.map(rgb);
            let mut frame = ColorImage::new([160, 144], Color32::BLACK);
            for (dst, &i) in frame.pixels.iter_mut().zip(&shades) {
                *dst = palette[i as usize];
            }
            let two = expand_clean(&frame, Some(&shades), 2);
            let four = expand_clean(&frame, Some(&shades), 4);
            save(
                &format!("starfall-{name}"),
                &[nearest(&frame, 4), nearest(&two, 2), four],
            );
        }
        let (dog, ids) = crate::settings::dog();
        save(
            "dog",
            &[
                nearest(&dog, 16),
                nearest(&expand_clean(&dog, Some(&ids), 2), 8),
                nearest(&expand_clean(&dog, Some(&ids), 4), 4),
            ],
        );

        // A GBA-sized frame with both pixel art and soft shading.
        let mut gba = ColorImage::new([240, 160], Color32::BLACK);
        for y in 0..160 {
            for x in 0..240 {
                gba[(x, y)] = if x < 160 && y < 144 {
                    rgb([0xe1f6b3, 0x98c87a, 0x437466, 0x122f33][shades[y * 160 + x] as usize])
                } else {
                    Color32::from_rgb((x * 3) as u8, (y * 5 / 4) as u8, 90)
                };
            }
        }
        let start = std::time::Instant::now();
        for _ in 0..20 {
            std::hint::black_box(expand_clean(&gba, None, 4));
        }
        println!(
            "Clean 4x GBA frame: {:.2} ms",
            start.elapsed().as_secs_f64() * 50.
        );
    }

    #[test]
    fn clean_centers_soft_shading() {
        let soft = ColorImage::from_gray([2, 1], &[100, 140]);
        let expanded = expand_clean(&soft, None, 2);
        let row = [100, 110, 130, 140].map(Color32::from_gray);
        assert_eq!(expanded.pixels, [row, row].concat());
        // A shaded screen has no soft steps to blend.
        let expanded = expand_clean(&soft, Some(&[0, 1]), 2);
        let row = [100, 100, 140, 140].map(Color32::from_gray);
        assert_eq!(expanded.pixels, [row, row].concat());
    }

    /// A picture of shades `0..4` in the colors of `palette`.
    fn shaded(width: usize, shades: &[u8], palette: [u32; 4]) -> ColorImage {
        ColorImage {
            size: [width, shades.len() / width],
            pixels: shades
                .iter()
                .map(|&s| crate::style::rgb(palette[usize::from(s)]))
                .collect(),
        }
    }

    /// Every one of the four shades, scattered without a repeating pattern.
    fn noise() -> Vec<u8> {
        (0..16 * 12_u32)
            .map(|i| ((i.wrapping_mul(2_654_435_761) >> 13) % 4) as u8)
            .collect()
    }

    #[test]
    fn clean_tells_close_palette_shades_apart() {
        // The DMG palette's two light shades, then its two dark ones.
        let palette = [0x9bbc0f, 0x8bac0f, 0x306230, 0x0f380f];
        for (dot, background) in [(0, 1), (1, 0), (2, 3), (3, 2)] {
            let mut shades = vec![background; 36];
            for i in 0..6 {
                shades[i * 7] = dot;
            }
            let source = shaded(6, &shades, palette);
            let expanded = expand_clean(&source, Some(&shades), 2);
            // The diagonal is joined, in solid palette colors only.
            assert_eq!(expanded[(5, 5)], source[(0, 0)]);
            assert!(expanded.pixels.iter().all(|p| source.pixels.contains(p)));
        }
        let shades = noise();
        let source = shaded(16, &shades, palette);
        for factor in [2, 4] {
            let expanded = expand_clean(&source, Some(&shades), factor);
            assert!(expanded.pixels.iter().all(|p| source.pixels.contains(p)));
        }
    }

    #[test]
    fn clean_shapes_ignore_dimmed_scanlines() {
        let palette = [0xe1f6b3, 0x98c87a, 0x437466, 0x122f33];
        let shades = noise();
        let plain = shaded(16, &shades, palette);
        let mut dimmed = plain.clone();
        for (i, p) in dimmed.pixels.iter_mut().enumerate() {
            if (i / 16) % 2 == 1 {
                *p = p.gamma_multiply(0.94);
                p[3] = 255;
            }
        }
        let (_, expected) = double_clean(&plain, Some(&shades), STRAIGHT);
        let (_, found) = double_clean(&dimmed, Some(&shades), STRAIGHT);
        assert_eq!(found, expected);
    }

    #[test]
    fn clean_draws_two_to_one_slopes_evenly() {
        // A dark hill that rises one dot for every two across.
        for (hill, sky) in [
            (Color32::BLACK, Color32::WHITE),
            (Color32::WHITE, Color32::BLACK),
        ] {
            let mut source = ColorImage::new([16, 12], sky);
            for x in 0..16 {
                for y in 10 - x / 2..12 {
                    source[(x, y)] = hill;
                }
            }
            let expanded = clean(&source, 2);
            let top = |x| (0..24).find(|&y| expanded[(x, y)] == hill).unwrap();
            // Away from the picture edges, a step every two samples, not four.
            let tops: Vec<usize> = (8..24).map(top).collect();
            assert!(
                tops.windows(3).all(|t| t[0] - t[2] == 1),
                "uneven slope {tops:?}"
            );
        }
    }

    #[test]
    fn clean_bands_join_without_seams() {
        // Large enough to be split across threads. The same rows alone are
        // small enough to run as one band.
        let shades: Vec<u8> = (0..16 * 400_u32)
            .map(|i| ((i.wrapping_mul(2_654_435_761) >> 13) % 4) as u8)
            .collect();
        let palette = [0xe1f6b3, 0x98c87a, 0x437466, 0x122f33];
        for colored in [true, false] {
            let whole = shaded(16, &shades, palette);
            let keys = (!colored).then_some(&shades[..]);
            let (image, _) = double_clean(&whole, keys, STRAIGHT);
            for first in (0..400 - 40).step_by(30) {
                let range = first * 16..(first + 40) * 16;
                let part = shaded(16, &shades[range.clone()], palette);
                let (expected, _) = double_clean(&part, keys.map(|k| &k[range.clone()]), STRAIGHT);
                // Rules look up to three rows away.
                for y in 6..74 {
                    for x in 0..32 {
                        assert_eq!(image[(x, 2 * first + y)], expected[(x, y)], "{x},{y}");
                    }
                }
            }
        }
    }

    #[test]
    fn clean_keeps_straight_shapes_square() {
        // A box, and a short bar two dots long, keep their corners.
        let boxed: Vec<_> = (1..5).flat_map(|y| (1..6).map(move |x| (x, y))).collect();
        for at in [&boxed[..], &[(3, 2), (3, 3)]] {
            let source = drawing(at);
            for factor in [2, 4] {
                let expanded = clean(&source, factor);
                for y in 0..expanded.height() {
                    for x in 0..expanded.width() {
                        assert_eq!(expanded[(x, y)], source[(x / factor, y / factor)]);
                    }
                }
            }
        }
    }

    #[test]
    fn clean_rounds_small_blobs_and_uneven_slopes() {
        let blob = clean(&drawing(&[(2, 2), (3, 2), (2, 3), (3, 3)]), 2);
        for corner in [(4, 4), (7, 4), (4, 7), (7, 7)] {
            assert_eq!(blob[corner], Color32::BLACK, "{corner:?}");
        }
        // Steps of two and one dots in turn: not a slope MMPX draws by itself.
        let tops = [8, 8, 7, 6, 6, 5, 4, 4, 3];
        let mut hill = ColorImage::new([9, 10], Color32::BLACK);
        for (x, top) in tops.into_iter().enumerate() {
            for y in top..10 {
                hill[(x, y)] = Color32::WHITE;
            }
        }
        let keys = ids(&hill);
        let (rounded, _) = double_clean(&hill, Some(&keys), STRAIGHT);
        let (square, _) = double_clean(&hill, Some(&keys), 1);
        assert!(rounded != square);
    }

    #[test]
    fn clean_reconnects_a_crossing_line() {
        // A dot pointing left out of a stroke: its right half joins the stroke.
        let source = drawing(&[(3, 2), (4, 3), (3, 4)]);
        let expanded = clean(&source, 2);
        for (at, color) in [
            ((6, 6), Color32::BLACK),
            ((7, 6), Color32::WHITE),
            ((6, 7), Color32::BLACK),
            ((7, 7), Color32::WHITE),
        ] {
            assert_eq!(expanded[at], color, "{at:?}");
        }
    }
}
