//! The Game Boy Advance side of the player. The Game Boy machine stays idle
//! while a `.gba` cartridge is loaded.

use super::*;
use afterglow_gba::{Gba, CLOCK, HEIGHT, WIDTH};

pub const EXTRA_KEYS: [(Key, u16); 2] = [(Key::S, 1 << 8), (Key::A, 1 << 9)];

/// Game Boy binding order (Right Left Up Down A B Select Start) to the GBA
/// register order (A B Select Start Right Left Up Down).
pub fn buttons(mask: u8) -> u16 {
    ((mask >> 4) | (mask << 4)) as u16
}

impl App {
    pub fn open_gba(&mut self, path: PathBuf) {
        let save_dir = self.dir.clone();
        let attempt = || -> Result<Box<Gba>, String> {
            let rom = storage::read(&path, 32 * 1024 * 1024)?;
            let mut machine = Box::new(Gba::new(rom)?);
            let save = save_dir.join(format!("{:08x}.gbasav", machine.checksum()));
            if save.try_exists().map_err(|e| e.to_string())? {
                machine.bus.save.load(&storage::read(&save, 256 * 1024)?);
            }
            Ok(machine)
        };
        // Store the running game first so reopening it sees its latest save.
        let result = self.persist().and_then(|_| attempt());
        let machine = match result {
            Ok(m) => m,
            Err(e) => {
                self.notify(e);
                return;
            }
        };
        let mut game = Game {
            title: path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default(),
            mapper: "GBA".into(),
            size: machine.bus.rom.len() / 1024,
            favorite: false,
            battery: true,
            crc: machine.checksum(),
            path: Some(path),
        };
        if let Some(idx) = self.cfg.games.iter().position(|g| g.path == game.path) {
            game.favorite = self.cfg.games.remove(idx).favorite
        }
        self.cfg.games.insert(0, game.clone());
        self.game = game;
        self.gba = Some(machine);
        self.paused = false;
        self.fast = false;
        self.status = None;
        self.page = Page::Player;
        self.reset_clock();
        self.save_config();
    }

    pub fn persist_gba(&mut self) -> Result<(), String> {
        let path = self.dir.join(format!("{:08x}.gbasav", self.game.crc));
        if let Some(gba) = &mut self.gba {
            if gba.bus.save.dirty {
                storage::write(&path, &gba.bus.save.data)?;
                gba.bus.save.dirty = false;
            }
        }
        Ok(())
    }

    pub fn reset_gba(&mut self) {
        let Some(gba) = &mut self.gba else { return };
        gba.reset();
        self.paused = false;
        self.reset_clock();
        self.notify("Cartridge reset");
    }

    pub fn state_gba(&mut self, load: bool) {
        let path = self.state_path();
        let Some(gba) = &mut self.gba else { return };
        let result = if load {
            storage::read(&path, 2 * 1024 * 1024).and_then(|data| gba.load_state(&data))
        } else {
            gba.save_state()
                .and_then(|data| storage::write(&path, &data))
        };
        match result {
            Ok(()) => {
                if load {
                    self.reset_clock();
                }
                self.notify(format!(
                    "State {}  ·  Slot {}",
                    if load { "restored" } else { "saved" },
                    self.cfg.slot
                ))
            }
            Err(e) => self.notify(e),
        }
    }

    /// Run the machine for `dt` seconds of wall time.
    pub fn advance_gba(&mut self, dt: f64, speed: f32) {
        let gain = if self.cfg.muted { 0. } else { self.cfg.volume };
        let Some(gba) = &mut self.gba else { return };
        self.budget += dt * CLOCK as f64 * speed as f64;
        let (start, frames) = (gba.bus.total, gba.bus.frames);
        gba.run_until(start + self.budget.max(0.) as u64);
        self.frame_count += gba.bus.frames - frames;
        self.budget -= (gba.bus.total - start) as f64;
        self.devices.rumble(false);
        self.devices.audio(&mut gba.bus.samples, speed, gain);
    }

    pub fn screen_size(&self) -> Vec2 {
        if self.gba.is_some() {
            vec2(WIDTH as f32, HEIGHT as f32)
        } else {
            vec2(160., 144.)
        }
    }

    pub fn gba_texture(&mut self, ctx: &Context) {
        let Some(gba) = &self.gba else { return };
        if self.texture.is_some() && self.last_frame == gba.bus.frames {
            return;
        }
        let mut image = ColorImage::new([WIDTH, HEIGHT], Color32::BLACK);
        for (out, &v) in image.pixels.iter_mut().zip(&gba.bus.ppu.frame) {
            *out = player::rgb555(v);
        }
        if let Some(t) = &mut self.texture {
            t.set(image, TextureOptions::NEAREST)
        } else {
            self.texture = Some(ctx.load_texture("LCD", image, TextureOptions::NEAREST))
        }
        self.last_frame = gba.bus.frames;
    }
}
