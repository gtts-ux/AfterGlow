//! Draw the three-bar app mark at native resolution for each target density.
//! Colors are unpremultiplied sRGB, matching the egui and PNG interfaces.
type Color = [f32; 3];
const ORIGINAL: [u8; 3] = [192, 245, 138];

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

/// Shared color stops for the header, window and Dock. Keep the original
/// hand-tuned lime palette exactly as it appears on the packaged app.
pub fn bars(accent: [u8; 3]) -> [[u8; 3]; 3] {
    if accent == ORIGINAL {
        return [ORIGINAL, [140, 207, 138], [92, 167, 131]];
    }
    let shade =
        |amount| mix(accent.map(f32::from), [15., 46., 68.], amount).map(|v| v.round() as u8);
    [accent, shade(0.20), shade(0.41)]
}

#[allow(
    dead_code,
    reason = "The standalone iconset builder always uses the original colors."
)]
pub fn rgba(size: u32) -> Vec<u8> {
    colored(size as usize, ORIGINAL)
}

pub fn colored(size: usize, accent: [u8; 3]) -> Vec<u8> {
    let gradient = bars(accent).map(|color| color.map(f32::from));
    let scale = 128.0 / size as f32;
    let coverage = |distance: f32| (0.5 - distance / scale).clamp(0., 1.);
    let mut pixels = Vec::with_capacity(size * size * 4);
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
            for (i, bar) in gradient.into_iter().enumerate() {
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

/// winit has no macOS window icon. Update just this running application's
/// Dock image on the UI thread, leaving the signed .app bundle untouched.
#[cfg(target_os = "macos")]
#[allow(
    dead_code,
    reason = "The same module builds the standalone iconset without a Dock."
)]
pub fn set_dock_icon(icon: &eframe::egui::IconData) -> bool {
    use eframe::icon_data::IconDataExt;
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    let Some(main_thread) = MainThreadMarker::new() else {
        return false;
    };
    let Ok(bytes) = icon.to_png_bytes() else {
        return false;
    };
    let data = NSData::with_bytes(&bytes);
    let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) else {
        return false;
    };
    let app = NSApplication::sharedApplication(main_thread);
    // SAFETY: AppKit requires a non-nil NSImage. The initializer succeeded,
    // the retained image lives through this call, and we are on the main thread.
    unsafe { app.setApplicationIconImage(Some(&image)) };
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn accents_recolor_each_bar_and_keep_the_same_silhouette() {
        let default = rgba(128);
        assert_eq!(default, colored(128, ORIGINAL));
        for accent in [[131, 209, 255], [255, 173, 112], [255, 148, 183]] {
            let pixels = colored(128, accent);
            assert!(pixels
                .iter()
                .skip(3)
                .step_by(4)
                .eq(default.iter().skip(3).step_by(4)));
            let colors = bars(accent);
            assert_eq!(colors[0], accent);
            for (i, y) in [42, 64, 86].into_iter().enumerate() {
                let center = (y * 128 + 64) * 4;
                assert_eq!(pixels[center..center + 3], colors[i]);
                assert_ne!(pixels[center..center + 3], default[center..center + 3]);
            }
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn rejects_dock_updates_outside_the_main_thread() {
        let result = std::thread::spawn(|| {
            set_dock_icon(&eframe::egui::IconData {
                rgba: rgba(16),
                width: 16,
                height: 16,
            })
        });
        assert!(!result.join().unwrap());
    }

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
