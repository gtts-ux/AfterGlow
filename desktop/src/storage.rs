use crate::devices;
use afterglow_core::Machine;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub const STARFALL: &[u8] = include_bytes!("../../homebrew/Starfall.gb");

#[derive(Serialize, Deserialize, Clone)]
pub struct Game {
    pub path: Option<PathBuf>,
    pub title: String,
    pub mapper: String,
    pub size: usize,
    pub favorite: bool,
    #[serde(default)]
    pub battery: bool,
    pub crc: u32,
}
impl Game {
    pub fn from(m: &Machine, path: Option<PathBuf>) -> Self {
        let title = path
            .as_ref()
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "Starfall".into());
        Self {
            path,
            title,
            mapper: m.bus.cart.mapper_name().into(),
            size: m.bus.cart.rom.len() / 1024,
            favorite: false,
            battery: m.bus.cart.battery,
            crc: m.checksum(),
        }
    }
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub games: Vec<Game>,
    pub keys: [String; 8],
    pub pad: [String; 8],
    pub palette: usize,
    pub volume: f32,
    pub grid: bool,
    pub lcd: bool,
    pub scale: usize,
    pub slot: u8,
    pub muted: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            games: vec![],
            keys: [
                "Right",
                "Left",
                "Up",
                "Down",
                "X",
                "Z",
                "Backspace",
                "Enter",
            ]
            .map(String::from),
            pad: devices::default_pad(),
            palette: 0,
            volume: 0.65,
            grid: false,
            lcd: false,
            scale: 0,
            slot: 1,
            muted: false,
        }
    }
}
pub fn read(path: &Path, max: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(max + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("{} · {e}", path.display()))?;
    if bytes.len() as u64 > max {
        return Err("File is too large".into());
    }
    Ok(bytes)
}
pub fn write(path: &Path, data: &[u8]) -> Result<(), String> {
    let inner = || -> std::io::Result<()> {
        fs::create_dir_all(path.parent().unwrap())?;
        let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
        let mut f = fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        fs::rename(tmp, path)
    };
    inner().map_err(|e| format!("Couldn't save {} · {e}", path.display()))
}
pub fn load_battery(m: &mut Machine, path: &Path) -> Result<(), String> {
    if m.bus.cart.battery && path.try_exists().map_err(|e| e.to_string())? {
        m.bus.cart.load_battery(&read(path, 256 * 1024)?)?;
        let secs = fs::metadata(path)
            .and_then(|s| s.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .map_or(0, |t| t.as_secs());
        m.bus.cart.advance_seconds(secs);
    }
    Ok(())
}
pub fn home() -> PathBuf {
    std::env::var_os("AFTERGLOW_HOME")
        .map(PathBuf::from)
        .or_else(|| {
            directories::ProjectDirs::from("io", "Afterglow", "Afterglow")
                .map(|d| d.data_local_dir().to_owned())
        })
        .unwrap_or_else(|| PathBuf::from("afterglow-data"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::Key;
    #[test]
    fn defaults_use_canonical_key_names_and_survive_serialization() {
        let cfg = Config::default();
        for name in &cfg.keys {
            assert_eq!(Key::from_name(name).unwrap().name(), name);
        }
        let restored: Config = serde_json::from_slice(&serde_json::to_vec(&cfg).unwrap()).unwrap();
        assert_eq!(restored.keys, cfg.keys);
        assert_eq!(restored.pad, cfg.pad);
    }

    #[test]
    fn replace_battery_save_and_reject_oversized_input() {
        let dir = std::env::temp_dir().join(format!("afterglow-test-{}", std::process::id()));
        let path = dir.join("cartridge.sav");
        let mut rom = STARFALL.to_vec();
        rom[0x147] = 3;
        rom[0x149] = 2;
        let mut m = Machine::new(rom).unwrap();
        let g = Game::from(&m, None);
        assert!(g.battery);
        write(&path, &m.bus.cart.battery_data()).unwrap();
        m.bus.cart.ram[2] = 0x42;
        write(&path, &m.bus.cart.battery_data()).unwrap();
        m.bus.cart.ram[2] = 0xff;
        load_battery(&mut m, &path).unwrap();
        assert_eq!(m.bus.cart.ram[2], 0x42);
        assert!(read(&path, 8191).is_err());
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}
