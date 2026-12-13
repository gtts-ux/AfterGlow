//! Host-only display pipeline. The three systems share the same postprocessing
//! and upload path. Gameplay, timing and snapshots only see the native frame.
use super::*;
use pxs::Clarity;

pub(crate) enum FramePixels<'a> {
    Shades(&'a [u8], [Color32; 4]),
    Color(&'a [u16]),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct DisplayOptions {
    pub factor: usize,
    pub style: usize,
    pub grid: bool,
    pub lcd: bool,
    pub clarity: Clarity,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct FrameKey {
    frame: u64,
    prediction: Option<timeline::Prediction>,
    size: [usize; 2],
    palette: Option<usize>,
    enabled: bool,
    display: DisplayOptions,
}

#[derive(Default)]
pub(crate) struct Video {
    texture: Option<TextureHandle>,
    last: Option<FrameKey>,
    /// Native colors before persistence, interpolation and the optional grid.
    previous: Vec<Color32>,
    settling: bool,
}

impl Video {
    pub fn invalidate(&mut self) {
        self.last = None;
        self.previous.clear();
        self.settling = false;
    }

    pub fn size(&self) -> Option<[usize; 2]> {
        self.texture.as_ref().map(TextureHandle::size)
    }

    fn upload(&mut self, ctx: &Context, key: FrameKey, pixels: FramePixels<'_>) -> TextureId {
        if self.last != Some(key) {
            let unchanged_options = self.last.is_some_and(|last| {
                FrameKey {
                    frame: key.frame,
                    ..last
                } == key
            });
            self.last = Some(key);
            let mut image = ColorImage::new(key.size, Color32::BLACK);
            let mut shades = None;
            match pixels {
                FramePixels::Shades(indices, palette) => {
                    shades = Some(indices);
                    for (dst, &index) in image.pixels.iter_mut().zip(indices) {
                        *dst = palette[index as usize];
                    }
                }
                FramePixels::Color(samples) => {
                    for (dst, &sample) in image.pixels.iter_mut().zip(samples) {
                        *dst = player::rgb555(sample);
                    }
                }
            }
            let changed = self.previous != image.pixels;
            if changed || !unchanged_options || self.settling {
                let blend = key.display.lcd && unchanged_options && changed;
                self.settling = blend;
                if !key.display.lcd {
                    self.previous.clone_from(&image.pixels);
                } else {
                    self.previous.resize(image.pixels.len(), Color32::BLACK);
                    for (i, (dst, old)) in
                        image.pixels.iter_mut().zip(&mut self.previous).enumerate()
                    {
                        let current = *dst;
                        if blend {
                            let mix = |a: u8, b: u8| ((u16::from(a) * 4 + u16::from(b)) / 5) as u8;
                            *dst = Color32::from_rgb(
                                mix(current.r(), old.r()),
                                mix(current.g(), old.g()),
                                mix(current.b(), old.b()),
                            );
                        }
                        *old = current;
                        if !(i / key.size[0]).is_multiple_of(2) {
                            // Dim the scanline without blending in the UI behind it.
                            *dst = dst.gamma_multiply(0.94);
                            dst[3] = 255;
                        }
                    }
                }
                let output = process(image, shades, key.display);
                if let Some(texture) = &mut self.texture {
                    if texture.size() == output.size {
                        // Replace the contents without redefining GPU storage on each LCD update.
                        texture.set_partial([0, 0], output, TextureOptions::NEAREST)
                    } else {
                        texture.set(output, TextureOptions::NEAREST)
                    }
                } else {
                    self.texture =
                        Some(ctx.load_texture("Game display", output, TextureOptions::NEAREST))
                }
            }
        }
        self.texture
            .as_ref()
            .expect("first frame always uploads")
            .id()
    }
}

/// Apply the grid at the original dot spacing. The texture stays at most
/// four times the original width and height, even with both effects active.
fn process(native: ColorImage, shades: Option<&[u8]>, options: DisplayOptions) -> ColorImage {
    let [width, height] = native.size;
    let factor = options.factor;
    let expanded = if factor == 1 {
        native
    } else {
        let mut expanded = pxs::expand_style(&native, shades, factor, options.style);
        // The four shades of the original Game Boy are far enough apart.
        if shades.is_none() {
            match options.clarity {
                Clarity::Off => {}
                Clarity::On => pxs::clarity(&native, &mut expanded, factor),
                Clarity::Adaptive => pxs::adaptive_clarity(&native, &mut expanded, factor),
            }
        }
        expanded
    };
    if !options.grid {
        return expanded;
    }
    let mut image = if factor == 4 {
        expanded
    } else {
        let mut result = ColorImage::new([width * 4, height * 4], Color32::BLACK);
        let repeats = 4 / factor;
        for (y, row) in result.pixels.chunks_exact_mut(width * 4).enumerate() {
            let start = y / repeats * expanded.width();
            for (dst, src) in row.chunks_exact_mut(repeats).zip(&expanded.pixels[start..]) {
                dst.fill(*src);
            }
        }
        result
    };
    for (y, row) in image.pixels.chunks_exact_mut(width * 4).enumerate() {
        let dim = |c: &mut Color32| {
            let lower = |v: u8| (u16::from(v) * 4 / 5) as u8;
            *c = Color32::from_rgb(lower(c.r()), lower(c.g()), lower(c.b()));
        };
        if y % 4 == 3 {
            row.iter_mut().for_each(dim)
        } else {
            row.iter_mut().skip(3).step_by(4).for_each(dim)
        }
    }
    image
}

/// Align samples with the original pixels when a small window displays
/// exactly one or two physical pixels per LCD dot. Otherwise nearest-neighbor
/// downsampling of 2× and 4× could display only the interpolated samples.
pub(crate) fn sample_rect(native: Vec2, physical_scale: f32, factor: usize) -> Rect {
    let full = rect(0., 0., 1., 1.);
    let scale = physical_scale.round();
    if (physical_scale - scale).abs() < 0.0001
        && (scale == 1. || scale == 2.)
        && scale < factor as f32
    {
        let shift = 0.5 / factor as f32 - 0.5 / scale;
        full.translate(vec2(shift / native.x, shift / native.y))
    } else {
        full
    }
}

impl App {
    pub(crate) fn game_texture(&mut self, ctx: &Context, scale: f32) -> TextureId {
        let display = DisplayOptions {
            factor: self.cfg.pxs,
            style: if self.cfg.pxs > 1 {
                self.cfg.pxs_style
            } else {
                0
            },
            grid: self.cfg.grid && scale >= 2.,
            lcd: self.cfg.lcd,
            clarity: if self.cfg.pxs > 1 {
                self.cfg.clarity_mode()
            } else {
                Clarity::Off
            },
        };
        let ahead = self
            .timeline
            .ahead
            .as_ref()
            .filter(|a| self.prediction_is_current(a));
        let early = ahead.map(|a| &a.picture);
        let (size, frame, enabled, palette, pixels) = if let Some(gba) = &self.gba {
            (
                [afterglow_gba::WIDTH, afterglow_gba::HEIGHT],
                gba.bus.frames,
                true,
                None,
                FramePixels::Color(early.map_or(&gba.bus.ppu.frame, |e| &e.colors)),
            )
        } else {
            let p = &self.machine.bus.ppu;
            let (palette, pixels) = match &p.color {
                Some(c) => (
                    None,
                    FramePixels::Color(early.map_or(&c.frame, |e| &e.colors)),
                ),
                None => (
                    Some(self.cfg.palette),
                    FramePixels::Shades(
                        early.map_or(&p.frame, |e| &e.shades),
                        PALETTES[self.cfg.palette].1.map(rgb),
                    ),
                ),
            };
            (
                [160, 144],
                p.frames,
                early.map_or(!p.lcd_blanked(), |e| !e.blanked),
                palette,
                pixels,
            )
        };
        self.video.upload(
            ctx,
            FrameKey {
                frame,
                prediction: ahead.map(|a| a.prediction),
                size,
                enabled,
                palette,
                display,
            },
            pixels,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn small_screens_keep_source_pixels_at_integer_scales() {
        let native = vec2(160., 144.);
        for (physical, factor) in [(1, 2), (1, 4), (2, 4), (4, 4)] {
            let uv = sample_rect(native, physical as f32, factor);
            for (dim, offset) in [(160, uv.left()), (144, uv.top())] {
                for i in 0..dim {
                    let center = (i as f32 + 0.5 / physical as f32) / dim as f32;
                    let index = ((center + offset) * (dim * factor) as f32).floor() as usize;
                    assert_eq!(index, i * factor);
                }
            }
        }
        assert_eq!(sample_rect(native, 3.75, 4), rect(0., 0., 1., 1.));
    }

    #[test]
    fn both_frame_sizes_and_grid_spacing() {
        for [w, h] in [[160, 144], [240, 160]] {
            let native = ColorImage::new([w, h], Color32::WHITE);
            for factor in [1, 2, 4] {
                let mut opts = DisplayOptions {
                    factor,
                    style: 0,
                    grid: false,
                    lcd: false,
                    clarity: Clarity::Off,
                };
                let output = process(native.clone(), None, opts);
                assert_eq!(output.size, [w * factor, h * factor]);
                if factor == 1 {
                    assert!(native == output)
                }
                opts.grid = true;
                let output = process(native.clone(), None, opts);
                assert_eq!(output.size, [w * 4, h * 4]);
                assert_eq!(output[(0, 0)], Color32::WHITE);
                assert_eq!(output[(3, 1)], Color32::from_gray(204));
                assert_eq!(output[(2, 3)], Color32::from_gray(204));
                assert_eq!(output[(4, 4)], Color32::WHITE);
            }
        }
    }

    #[test]
    fn adaptive_clarity_only_affects_expanded_color_frames() {
        let mut image = ColorImage::new([8, 8], Color32::from_gray(100));
        image[(4, 4)] = Color32::from_gray(132);
        let mut opts = DisplayOptions {
            factor: 4,
            style: 2,
            grid: false,
            lcd: false,
            clarity: Clarity::Off,
        };
        let off = process(image.clone(), None, opts);
        let shades = [0; 64];
        let mono = process(image.clone(), Some(&shades), opts);
        opts.clarity = Clarity::Adaptive;
        assert!(off != process(image.clone(), None, opts));
        assert!(mono == process(image.clone(), Some(&shades), opts));
        opts.factor = 1;
        assert!(image == process(image.clone(), None, opts));
    }

    #[test]
    fn predicted_and_real_pixels_do_not_share_a_cache_entry() {
        let ctx = Context::default();
        let mut renderer = Video::default();
        let mut key = FrameKey {
            frame: 42,
            size: [1, 1],
            enabled: true,
            palette: None,
            prediction: None,
            display: DisplayOptions {
                factor: 1,
                style: 0,
                grid: false,
                lcd: true,
                clarity: Clarity::Off,
            },
        };
        for (count, buttons, pixel) in
            [(0, 0, 0), (1, 0, 31), (1, 1, 992), (2, 1, 31744), (0, 0, 0)]
        {
            key.prediction = (count > 0).then_some(timeline::Prediction { count, buttons });
            renderer.upload(&ctx, key, FramePixels::Color(&[pixel]));
            assert_eq!(renderer.previous, [player::rgb555(pixel)]);
            assert!(
                !renderer.settling,
                "do not blend a stale prediction into the real image"
            );
        }
    }

    #[test]
    fn changing_pxs_refreshes_a_paused_frame_without_touching_source() {
        let ctx = Context::default();
        for size in [[160, 144], [240, 160]] {
            let mut renderer = Video::default();
            let native = vec![0x1f; size[0] * size[1]];
            for (factor, style) in [
                (1, 0),
                (4, 0),
                (4, 1),
                (2, 2),
                (2, pxs::DETAIL),
                (4, pxs::DETAIL),
                (1, 0),
            ] {
                let display = DisplayOptions {
                    factor,
                    style,
                    grid: false,
                    lcd: false,
                    clarity: Clarity::Off,
                };
                let key = FrameKey {
                    frame: 11,
                    prediction: None,
                    size,
                    enabled: true,
                    palette: None,
                    display,
                };
                renderer.upload(&ctx, key, FramePixels::Color(&native));
                assert_eq!(renderer.size(), Some(size.map(|v| v * factor)));
            }
            assert!(native.iter().all(|v| *v == 0x1f));
        }
    }
}
