//! Pictures for the game disks. Cartridges carry no icon, so each picture is
//! the game's own title screen, captured by running it silently for a moment
//! and kept as a PNG next to the library.
use crate::{
    player::rgb555,
    storage,
    style::{rgb, PALETTES},
    timeline::{Console, Picture},
};
use afterglow_core::Machine;
use eframe::egui::{Color32, ColorImage, Context, TextureHandle, TextureOptions};
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::mpsc::{channel, Receiver, Sender},
};

/// Games captured at the same time.
const WORKERS: usize = 2;
/// The interest of a screen that is clearly more than text or a plain logo.
const PICTURE: f32 = 1.6;
/// Textures kept before starting over.
const KEPT: usize = 300;

/// A captured picture, and the colour at its edge to surround it with.
#[derive(Clone)]
pub(crate) struct Art {
    pub texture: TextureHandle,
    pub edge: Color32,
}

struct Done {
    crc: u32,
    image: Option<ColorImage>,
}

pub(crate) struct Gallery {
    /// None marks a game whose picture could not be made.
    textures: HashMap<u32, Option<Art>>,
    making: HashSet<u32>,
    send: Sender<Done>,
    receive: Receiver<Done>,
}

impl Default for Gallery {
    fn default() -> Self {
        let (send, receive) = channel();
        Self {
            textures: HashMap::new(),
            making: HashSet::new(),
            send,
            receive,
        }
    }
}

impl Gallery {
    /// The picture of a game, if it is ready. Otherwise it is made in the
    /// background and the window is redrawn when it arrives. Ask for the most
    /// wanted games first.
    pub fn get(
        &mut self,
        ctx: &Context,
        dir: &Path,
        crc: u32,
        rom: &Option<PathBuf>,
    ) -> Option<Art> {
        while let Ok(done) = self.receive.try_recv() {
            self.making.remove(&done.crc);
            let art = done.image.map(|i| upload(ctx, done.crc, i));
            self.textures.insert(done.crc, art);
        }
        if let Some(art) = self.textures.get(&crc) {
            return art.clone();
        }
        if self.textures.len() >= KEPT {
            self.textures.clear();
        }
        let cache = dir.join("art").join(format!("{crc:08x}.png"));
        if let Some(image) = load(&cache) {
            let art = upload(ctx, crc, image);
            self.textures.insert(crc, Some(art.clone()));
            return Some(art);
        }
        if self.making.len() < WORKERS && self.making.insert(crc) {
            let (send, ctx, rom) = (self.send.clone(), ctx.clone(), rom.clone());
            std::thread::spawn(move || {
                // A game that upsets the emulator only loses its own picture.
                let image = std::panic::catch_unwind(|| capture(rom.as_deref()))
                    .ok()
                    .flatten();
                if let Some(image) = &image {
                    let _ = save(&cache, image);
                }
                let _ = send.send(Done { crc, image });
                ctx.request_repaint();
            });
        }
        None
    }
}

fn upload(ctx: &Context, crc: u32, image: ColorImage) -> Art {
    let edge = image.pixels.first().copied().unwrap_or(Color32::BLACK);
    Art {
        texture: ctx.load_texture(format!("art-{crc:08x}"), image, TextureOptions::NEAREST),
        edge,
    }
}

fn load(path: &Path) -> Option<ColorImage> {
    let file = std::fs::File::open(path).ok()?;
    let mut reader = png::Decoder::new(file).read_info().ok()?;
    let (w, h) = (reader.info().width, reader.info().height);
    if w > 240 || h > 160 {
        return None;
    }
    let mut bytes = vec![0; reader.output_buffer_size()];
    reader.next_frame(&mut bytes).ok()?;
    let size = [w as usize, h as usize];
    (bytes.len() == size[0] * size[1] * 4).then(|| ColorImage::from_rgba_unmultiplied(size, &bytes))
}

fn save(path: &Path, image: &ColorImage) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Write beside the target so a half-written picture is never read.
    let part = path.with_extension("part");
    let mut encoder = png::Encoder::new(
        std::fs::File::create(&part)?,
        image.width() as u32,
        image.height() as u32,
    );
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let bytes: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_array()).collect();
    encoder.write_header()?.write_image_data(&bytes)?;
    std::fs::rename(part, path)
}

/// Run a game from the start and keep the most picture-like screen.
pub(crate) fn capture(rom: Option<&Path>) -> Option<ColorImage> {
    let gba = rom.is_some_and(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gba")));
    let data = match rom {
        Some(p) => storage::read(p, 32 * 1024 * 1024).ok()?,
        None => storage::STARFALL.to_vec(),
    };
    let size = if gba {
        [afterglow_gba::WIDTH, afterglow_gba::HEIGHT]
    } else {
        [160, 144]
    };
    let start = || -> Option<Box<dyn Console>> {
        Some(if gba {
            Box::new(afterglow_gba::Gba::new(data.clone()).ok()?)
        } else {
            Box::new(Machine::new(data.clone()).ok()?)
        })
    };
    // Left alone, most games stop on their title screen. A single press of A
    // early on answers the language question some ask first.
    let waited = watch(start()?.as_mut(), size, |n| match n {
        240..=246 | 600..=606 => 0x10,
        _ => 0,
    });
    if waited.as_ref().is_some_and(|(score, _)| *score >= PICTURE) {
        return waited.map(|(_, image)| image);
    }
    // Nothing but text so far: press Start to move past it.
    let pressed = watch(start()?.as_mut(), size, |n| match n {
        420..=426 | 900..=906 => 0x80,
        _ => 0,
    });
    [waited, pressed]
        .into_iter()
        .flatten()
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, image)| image)
}

/// Run a game while pressing `buttons`, keeping its most picture-like screen.
fn watch(
    console: &mut dyn Console,
    size: [usize; 2],
    buttons: impl Fn(u32) -> u16,
) -> Option<(f32, ColorImage)> {
    let mut best: Option<(f32, ColorImage)> = None;
    let mut previous: Option<ColorImage> = None;
    for n in 1..=2100u32 {
        console.press(buttons(n));
        console.next_frame();
        if n >= 300 && n % 100 == 0 {
            let image = picture(console.picture(), size);
            // A title screen stays put while it waits to be started.
            let still = previous.as_ref() == Some(&image);
            // Legal notices and company logos come first, titles after them.
            let late = 0.4 + 0.6 * n as f32 / 2100.0;
            let score = interest(&image) * late * if still { 1.3 } else { 1.0 };
            if best.as_ref().is_none_or(|(s, _)| score > *s) {
                best = Some((score, image.clone()));
            }
            previous = Some(image);
        }
    }
    best
}

fn picture(screen: Picture, size: [usize; 2]) -> ColorImage {
    let mut image = ColorImage::new(size, Color32::BLACK);
    if screen.blanked {
        return image;
    }
    if screen.colors.is_empty() {
        let palette = PALETTES[0].1.map(rgb);
        for (dst, &shade) in image.pixels.iter_mut().zip(&screen.shades) {
            *dst = palette[usize::from(shade & 3)];
        }
    } else {
        for (dst, &color) in image.pixels.iter_mut().zip(&screen.colors) {
            *dst = rgb555(color);
        }
    }
    image
}

/// Blank screens and lines of text are mostly one colour; title art is not.
fn interest(image: &ColorImage) -> f32 {
    let mut counts = HashMap::new();
    for pixel in &image.pixels {
        *counts.entry(*pixel).or_insert(0usize) += 1;
    }
    let most = counts.values().copied().max().unwrap_or(0);
    let rest = 1.0 - most as f32 / image.pixels.len().max(1) as f32;
    rest * (1.0 + (counts.len() as f32).ln())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn art_prefers_a_full_picture_over_text_on_black() {
        let mut text = ColorImage::new([16, 16], Color32::BLACK);
        text.pixels[..20].fill(Color32::WHITE);
        let mut art = ColorImage::new([16, 16], Color32::BLACK);
        for (i, p) in art.pixels.iter_mut().enumerate() {
            *p = Color32::from_gray((i % 40) as u8 * 6);
        }
        assert!(interest(&art) > interest(&text));
        assert_eq!(interest(&ColorImage::new([16, 16], Color32::BLACK)), 0.0);
    }

    #[test]
    fn starfall_gets_a_picture_that_survives_the_cache() {
        let image = capture(None).expect("picture");
        assert_eq!(image.size, [160, 144]);
        assert!(interest(&image) > 0.5);
        let dir = std::env::temp_dir().join(format!("afterglow-art-{}", std::process::id()));
        let path = dir.join("art/test.png");
        save(&path, &image).unwrap();
        assert!(load(&path).unwrap() == image);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
