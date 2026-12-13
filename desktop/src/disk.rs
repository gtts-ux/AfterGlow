//! The moulded plastic of a game disk, shaded pixel by pixel. Modelled on the
//! small square disk cards of older consoles: a glossy shell, a metal hub, a
//! head slot under a window, and a recess for the paper label.
//!
//! Positions are in disk widths: x from 0 to 1, y from 0 to `TALL`.
use eframe::egui::{Color32, ColorImage};

/// Height of a disk for a width of one.
pub(crate) const TALL: f32 = 1.08;
/// Where the label sits on the front: left, top, right, bottom.
pub(crate) const LABEL: [f32; 4] = [0.07, 0.40, 0.93, 0.93];
/// The metal plate screwed to the back.
pub(crate) const PLATE: [f32; 4] = [0.065, 0.06, 0.935, 0.955];
/// Pixels across a generated disk.
const SIZE: usize = 800;

type Rgb = [f32; 3];

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * t)
}

fn scale(a: Rgb, by: f32) -> Rgb {
    a.map(|v| v * by)
}

/// Signed distance to a rounded box given by its edges; negative inside.
fn boxed(x: f32, y: f32, [l, t, r, b]: [f32; 4], round: f32) -> f32 {
    let qx = (x - (l + r) / 2.0).abs() - (r - l) / 2.0 + round;
    let qy = (y - (t + b) / 2.0).abs() - (b - t) / 2.0 + round;
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - round
}

fn circle(x: f32, y: f32, cx: f32, cy: f32, r: f32) -> f32 {
    (x - cx).hypot(y - cy) - r
}

/// How much of a pixel lies inside a shape.
fn cover(distance: f32) -> f32 {
    (0.5 - distance * SIZE as f32).clamp(0.0, 1.0)
}

/// Light on a sloped edge, from the upper left: above zero is lit, below is
/// shaded. `bevel` is the width of the slope inside the outline.
fn slope(shape: impl Fn(f32, f32) -> f32, x: f32, y: f32, bevel: f32) -> f32 {
    let d = shape(x, y);
    if d > 0.0 || d < -bevel {
        return 0.0;
    }
    let e = 0.5 / SIZE as f32;
    let nx = shape(x + e, y) - shape(x - e, y);
    let ny = shape(x, y + e) - shape(x, y - e);
    let length = nx.hypot(ny).max(1e-9);
    let steep = 1.0 + d / bevel;
    (-0.55 * nx - 0.83 * ny) / length * steep
}

fn light(color: Rgb, amount: f32) -> Rgb {
    if amount > 0.0 {
        mix(color, [255.0; 3], amount)
    } else {
        scale(color, 1.0 + amount)
    }
}

/// Fixed grain, so the plastic does not look like flat paint.
fn grain(x: usize, y: usize) -> f32 {
    let n = (x as u32)
        .wrapping_mul(374_761_393)
        .wrapping_add((y as u32).wrapping_mul(668_265_263));
    let n = (n ^ (n >> 13)).wrapping_mul(1_274_126_177);
    (n >> 24) as f32 / 255.0 - 0.5
}

/// Brushed metal, brighter in bands.
fn metal(x: f32, y: f32) -> Rgb {
    let band = ((x * 9.0 + y * 3.0).sin() + (x * 23.0 - y * 7.0).sin() * 0.4) * 22.0;
    [186.0 + band, 191.0 + band, 197.0 + band]
}

fn outline(x: f32, y: f32) -> f32 {
    let body = boxed(x, y, [0.0, 0.0, 1.0, TALL], 0.055);
    // The cut corner and the notches that hold a disk in its drive.
    let corner = (x - 0.89) * 0.707 - y * 0.707;
    let left = boxed(x, y, [-0.1, 0.20, 0.022, 0.28], 0.012);
    let right = boxed(x, y, [0.978, 0.20, 1.1, 0.28], 0.012);
    body.max(corner).max(-left).max(-right)
}

/// Dark brushed metal held down by four screws.
fn plate(under: Rgb, x: f32, y: f32, px: usize, py: usize) -> Rgb {
    let shape = |x, y| boxed(x, y, PLATE, 0.032);
    let brush = grain(0, py) * 9.0 + grain(px / 7, py) * 7.0;
    let fade = 1.0 - y / TALL;
    let mut steel = [26.0, 29.0, 35.0].map(|v| v + 22.0 * fade + brush);
    let sheen = (-((x + y * 0.62 - 0.62) / 0.2).powi(2)).exp();
    steel = mix(steel, [150.0, 160.0, 175.0], sheen * 0.12);
    steel = light(steel, slope(shape, x, y, 0.014) * 0.5);
    let [l, t, r, b] = PLATE;
    const IN: f32 = 0.032;
    for (cx, cy) in [
        (l + IN, t + IN),
        (r - IN, t + IN),
        (l + IN, b - IN),
        (r - IN, b - IN),
    ] {
        let seat = |x, y| circle(x, y, cx, cy, 0.022);
        steel = mix(steel, [12.0, 13.0, 16.0], cover(seat(x, y)));
        let head = |x, y| circle(x, y, cx, cy, 0.017);
        let mut screw = light([150.0, 155.0, 163.0], slope(head, x, y, 0.009) * 0.8);
        // A crosshead turned a little off square.
        let (u, v) = (
            (x - cx) * 0.94 + (y - cy) * 0.34,
            (y - cy) * 0.94 - (x - cx) * 0.34,
        );
        let cross = boxed(u, v, [-0.011, -0.0024, 0.011, 0.0024], 0.001).min(boxed(
            u,
            v,
            [-0.0024, -0.011, 0.0024, 0.011],
            0.001,
        ));
        screw = mix(screw, [40.0, 42.0, 48.0], cover(cross));
        steel = mix(steel, screw, cover(head(x, y)));
    }
    mix(under, steel, cover(shape(x, y)))
}

/// One face of a disk in the given plastic.
pub(crate) fn shell(color: [u8; 3], back: bool) -> ColorImage {
    let plastic: Rgb = color.map(f32::from);
    let (w, h) = (SIZE, (SIZE as f32 * TALL) as usize);
    let mut image = ColorImage::new([w, h], Color32::TRANSPARENT);
    let slot = [0.415, 0.045, 0.585, 0.345];
    let label = if back { PLATE } else { LABEL };
    for py in 0..h {
        for px in 0..w {
            let x = (px as f32 + 0.5) / SIZE as f32;
            let y = (py as f32 + 0.5) / SIZE as f32;
            let body = cover(outline(x, y));
            if body == 0.0 {
                continue;
            }
            // Moulded colour: lighter toward the top, with a soft sheen.
            let mut c = scale(plastic, 1.10 - 0.22 * y / TALL);
            let sheen = (-((x + y * 0.62 - 0.55) / 0.16).powi(2)).exp();
            c = mix(c, [255.0; 3], sheen * 0.13);
            c = light(c, slope(outline, x, y, 0.028) * 0.55);

            // The label sits in a shallow tray.
            let tray = |x, y| {
                let [l, t, r, b] = label;
                boxed(x, y, [l - 0.014, t - 0.014, r + 0.014, b + 0.014], 0.028)
            };
            c = mix(c, scale(c, 0.9), cover(tray(x, y)));
            c = light(c, -slope(tray, x, y, 0.014) * 0.5);

            if !back {
                // Recessed window with a metal plate and the slot for the head.
                let window = |x, y| boxed(x, y, slot, 0.022);
                c = mix(c, scale(plastic, 0.55), cover(window(x, y)));
                c = light(c, -slope(window, x, y, 0.022) * 0.7);
                let plate = |x, y| boxed(x, y, [0.438, 0.066, 0.562, 0.325], 0.012);
                let mut steel = light(metal(x, y), slope(plate, x, y, 0.01) * 0.6);
                let gap = |x, y| boxed(x, y, [0.478, 0.082, 0.522, 0.225], 0.02);
                steel = mix(steel, [24.0, 25.0, 28.0], cover(gap(x, y)));
                c = mix(c, steel, cover(plate(x, y)));

                // Small raised marks beside the window.
                for (cx, cy) in [(0.32, 0.09), (0.68, 0.09)] {
                    let dot = |x, y| circle(x, y, cx, cy, 0.022);
                    c = light(c, slope(dot, x, y, 0.016) * 0.6);
                }
                for cx in [0.17, 0.83] {
                    for i in 0..4 {
                        let top = 0.165 + i as f32 * 0.035;
                        let rib =
                            |x, y| boxed(x, y, [cx - 0.075, top, cx + 0.075, top + 0.016], 0.008);
                        c = light(c, slope(rib, x, y, 0.008) * 0.55);
                    }
                }
            }

            if back {
                c = plate(c, x, y, px, py);
            } else {
                // The hub: a metal ring around the drive spindle.
                let (hx, hy, r) = (0.5, 0.268, 0.082);
                let seat = |x, y| circle(x, y, hx, hy, r * 1.22);
                c = mix(c, scale(plastic, 0.62), cover(seat(x, y)));
                c = light(c, -slope(seat, x, y, r * 0.22) * 0.7);
                let ring = |x, y| circle(x, y, hx, hy, r);
                let turn = (y - hy).atan2(x - hx);
                let shine = (turn * 2.0 + 0.9).cos() * 34.0;
                let mut steel = [196.0 + shine, 200.0 + shine, 205.0 + shine];
                steel = light(steel, slope(ring, x, y, r * 0.2) * 0.7);
                let inner = |x, y| circle(x, y, hx, hy, r * 0.55);
                steel = light(steel, -slope(inner, x, y, r * 0.12) * 0.6);
                let hole = circle(x, y, hx, hy, r * 0.24);
                steel = mix(steel, [28.0, 29.0, 33.0], cover(hole));
                let pin = circle(x, y, hx + r * 0.62, hy, r * 0.11);
                steel = mix(steel, [52.0, 54.0, 60.0], cover(pin));
                c = mix(c, steel, cover(ring(x, y)));
            }

            let speckle = grain(px, py) * 5.0;
            let c = c.map(|v| (v + speckle).clamp(0.0, 255.0) as u8);
            image.pixels[py * w + px] =
                Color32::from_rgba_unmultiplied(c[0], c[1], c[2], (body * 255.0) as u8);
        }
    }
    image
}

/// A soft shadow that falls behind a disk. The picture covers the disk grown
/// by `SPREAD` widths on every side.
pub(crate) const SPREAD: f32 = 0.09;
pub(crate) fn shadow() -> ColorImage {
    let n = 160;
    let full = 1.0 + SPREAD * 2.0;
    let rows = (n as f32 * (TALL + SPREAD * 2.0) / full) as usize;
    let mut image = ColorImage::new([n, rows], Color32::TRANSPARENT);
    for py in 0..rows {
        for px in 0..n {
            let x = (px as f32 + 0.5) / n as f32 * full - SPREAD;
            let y = (py as f32 + 0.5) / n as f32 * full - SPREAD;
            let d = boxed(x, y, [0.0, 0.0, 1.0, TALL], 0.055);
            let t = (1.0 - (d + SPREAD * 0.35) / (SPREAD * 1.35)).clamp(0.0, 1.0);
            image.pixels[py * n + px] = Color32::from_black_alpha((t * t * 165.0) as u8);
        }
    }
    image
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disk_has_clear_corners_a_solid_body_and_two_different_faces() {
        let front = shell([224, 170, 40], false);
        let back = shell([224, 170, 40], true);
        assert_eq!(front.size, [800, 864]);
        assert_eq!(front[(0, 0)].a(), 0, "rounded corner");
        assert_eq!(front[(799, 2)].a(), 0, "cut corner");
        assert_eq!(front[(400, 700)].a(), 255);
        assert!(front != back);
    }
}
