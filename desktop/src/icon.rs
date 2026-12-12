//! Draw the three-bar app mark at native resolution for each target density.
//! Colors are unpremultiplied sRGB, matching the egui and PNG interfaces.
type Color = [f32; 3];

fn mix(from: Color, to: Color, t: f32) -> Color {
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * t.clamp(0.0, 1.0))
}

// Distances use a 128-unit canvas with an inset for the Dock.
fn rounded(x: f32, y: f32, width: f32, height: f32, radius: f32) -> f32 {
    let a = x.abs() - width * 0.5 + radius;
    let b = y.abs() - height * 0.5 + radius;
    let (u, v) = (a.max(0.), b.max(0.));
    (u * u + v * v).sqrt() + a.max(b).min(0.) - radius
}

pub fn rgba(size: u32) -> Vec<u8> {
    let scale = 128.0 / size as f32;
    let coverage = |distance: f32| (0.5 - distance / scale).clamp(0., 1.);
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    for row in 0..size {
        let y = (row as f32 + 0.5) * scale - 64.;
        for col in 0..size {
            let x = (col as f32 + 0.5) * scale - 64.;
            let edge = rounded(x, y, 106., 106., 24.);
            let alpha = coverage(edge);
            let tint = (y + 53.0) / 106.0;
            let surface = mix([39., 53., 49.], [13., 19., 24.], tint);
            let mut color = mix(
                surface,
                [94., 118., 103.],
                coverage(-edge - 0.9) * (1.0 - tint),
            );
            for (i, bar) in [[192., 245., 138.], [140., 207., 138.], [92., 167., 131.]]
                .into_iter()
                .enumerate()
            {
                let t = i as f32 - 1.;
                let d = rounded(x + 9. * t, y - 22. * t, 61., 16., 4.5);
                color = mix(color, bar, coverage(d));
            }
            pixels.extend(color.map(|c| c.round() as u8));
            pixels.push((alpha * 255.).round() as u8);
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transparent_corners_and_opaque_center() {
        for size in [16, 32, 128] {
            let data = rgba(size);
            assert_eq!(data.len(), (size * size * 4) as usize);
            assert_eq!(data[3], 0);
            let mid = ((size / 2) * (size + 1) * 4) as usize;
            assert_eq!(&data[mid..mid + 4], &[140, 207, 138, 255]);
        }
    }
}
