//! Generate a macOS iconset from the same artwork as the native window.
#[path = "../src/icon.rs"]
mod icon;

use std::{env, fs, io::BufWriter, path::PathBuf};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let dir = PathBuf::from(env::args_os().nth(1).ok_or("Pass an .iconset path")?);
    fs::create_dir_all(&dir)?;
    for size in [16, 32, 128, 256, 512] {
        for (density, suffix) in [(1, ""), (2, "@2x")] {
            let pixels = size * density;
            let name = format!("icon_{size}x{size}{suffix}.png");
            let file = BufWriter::new(fs::File::create(dir.join(name))?);
            let mut png = png::Encoder::new(file, pixels, pixels);
            png.set_color(png::ColorType::Rgba);
            png.set_depth(png::BitDepth::Eight);
            let mut writer = png.write_header()?;
            writer.write_image_data(&icon::rgba(pixels))?;
            writer.finish()?;
        }
    }
    Ok(())
}
