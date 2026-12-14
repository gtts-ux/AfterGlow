use crate::devices;
use afterglow_core::Machine;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
};

pub const STARFALL: &[u8] = include_bytes!("../../homebrew/Starfall.gb");
pub const BAHIA: &[u8] = include_bytes!("../../homebrew/BahiaDrive.gba");
const BAHIA_FILE: &str = "Bahia Drive.gba";

/// The games that ship with Afterglow. They can't be removed from the library.
pub fn bundled(game: &Game, dir: &Path) -> bool {
    game.path
        .as_ref()
        .is_none_or(|path| *path == dir.join(BAHIA_FILE))
}

/// Unpack Bahia Drive into the data folder, where it loads like any other
/// cartridge, and shelve it next to Starfall.
pub fn shelve_bahia(dir: &Path, games: &mut Vec<Game>) -> Result<(), String> {
    let path = dir.join(BAHIA_FILE);
    if fs::read(&path).ok().as_deref() != Some(BAHIA) {
        write(&path, BAHIA)?;
    }
    if games.iter().any(|g| g.path.as_ref() == Some(&path)) {
        return Ok(());
    }
    let machine = afterglow_gba::Gba::new(BAHIA.to_vec())?;
    let beside = games
        .iter()
        .position(|g| g.path.is_none())
        .map_or(games.len(), |i| i + 1);
    games.insert(
        beside,
        Game {
            path: Some(path),
            title: "Bahia Drive".into(),
            mapper: "GBA".into(),
            size: BAHIA.len() / 1024,
            favorite: false,
            battery: true,
            crc: machine.checksum(),
        },
    );
    Ok(())
}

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
    /// Game Boy Advance L and R. Kept apart so older settings files still load.
    pub shoulder_keys: [String; 2],
    pub shoulder_pad: [String; 2],
    pub wheel: crate::wheel::WheelMap,
    pub palette: usize,
    pub volume: f32,
    pub grid: bool,
    pub lcd: bool,
    pub scale: usize,
    pub slot: u8,
    pub muted: bool,
    pub max_fps: u16,
    pub style: usize,
    pub icon_color: usize,
    /// 1 leaves the original pixels untouched.
    pub pxs: usize,
    /// 0 Smooth, 1 Crisp, 2 Clean, 3 Detail.
    pub pxs_style: usize,
    /// Extra local contrast for PXS on colour games.
    pub clarity: bool,
    /// Separate flag so earlier builds can still read the Clarity toggle.
    pub adaptive_clarity: bool,
    /// Seconds of play that can be rewound; 0 turns rewind off.
    pub rewind: u16,
    /// Frames computed ahead to cut input delay; 0 turns it off.
    pub run_ahead: u8,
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
            shoulder_keys: ["A", "S"].map(String::from),
            shoulder_pad: ["LB", "RB"].map(String::from),
            wheel: Default::default(),
            palette: 0,
            volume: 0.65,
            grid: false,
            lcd: false,
            scale: 0,
            slot: 1,
            muted: false,
            max_fps: 60,
            style: 0,
            icon_color: 0,
            pxs: 1,
            pxs_style: 0,
            clarity: true,
            adaptive_clarity: false,
            rewind: 30,
            run_ahead: 0,
        }
    }
}
impl Config {
    pub fn clarity_mode(&self) -> crate::pxs::Clarity {
        use crate::pxs::Clarity;
        if !self.clarity {
            Clarity::Off
        } else if self.adaptive_clarity {
            Clarity::Adaptive
        } else {
            Clarity::On
        }
    }

    /// All bindings in `ACTIONS` order: the eight Game Boy inputs, then L and R.
    pub fn bindings(&self, pad: bool) -> [String; 10] {
        let (main, shoulders) = if pad {
            (&self.pad, &self.shoulder_pad)
        } else {
            (&self.keys, &self.shoulder_keys)
        };
        std::array::from_fn(|i| main.get(i).unwrap_or_else(|| &shoulders[i - 8]).clone())
    }
    /// Assign `value` to an action. A value already in use swaps places.
    pub fn bind(&mut self, pad: bool, index: usize, value: String) {
        let mut all = self.bindings(pad);
        match all.iter().position(|s| *s == value) {
            Some(other) => all.swap(index, other),
            None => all[index] = value,
        }
        let (main, shoulders) = if pad {
            (&mut self.pad, &mut self.shoulder_pad)
        } else {
            (&mut self.keys, &mut self.shoulder_keys)
        };
        main.clone_from_slice(&all[..8]);
        shoulders.clone_from_slice(&all[8..]);
    }
    pub fn normalize(&mut self) {
        self.wheel.normalize();
        // Settings saved before L and R existed may already use their defaults.
        free_shoulders(
            &self.keys,
            &mut self.shoulder_keys,
            &["A", "S", "Q", "W", "D", "C"],
        );
        free_shoulders(
            &self.pad,
            &mut self.shoulder_pad,
            &["LB", "RB", "LT", "RT", "X", "Y"],
        );
        self.palette = self.palette.min(crate::style::PALETTES.len() - 1);
        self.scale = self.scale.min(4);
        self.slot = self.slot.clamp(1, 9);
        self.volume = self.volume.clamp(0., 1.);
        self.max_fps = self.max_fps.clamp(30, 240);
        if self.pxs_style > crate::pxs::DETAIL {
            self.pxs_style = 0
        }
        if !matches!(self.rewind, 0 | 10 | 30 | 60) {
            self.rewind = 30
        }
        self.run_ahead = self.run_ahead.min(2);
        if self.style >= crate::style::THEMES.len() {
            self.style = 0
        }
        if self.icon_color >= crate::settings::COLORS.len() {
            self.icon_color = 0
        }
        if !matches!(self.pxs, 1 | 2 | 4) {
            self.pxs = 1
        }
    }
}
fn free_shoulders(used: &[String; 8], shoulders: &mut [String; 2], spares: &[&str]) {
    for i in 0..2 {
        if used.contains(&shoulders[i]) || (i == 1 && shoulders[0] == shoulders[1]) {
            if let Some(free) = spares
                .iter()
                .find(|s| !used.iter().chain(shoulders.iter()).any(|u| u == *s))
            {
                shoulders[i] = (*free).to_owned();
            }
        }
    }
}
const LIBRARY_LIMIT: usize = 32 * 1024 * 1024;

pub fn load_config(path: &Path) -> Result<Config, String> {
    if !path.try_exists().map_err(|e| e.to_string())? {
        return Ok(Config::default());
    }
    let bytes = read(path, LIBRARY_LIMIT as u64)?;
    serde_json::from_slice(&bytes).map_err(|e| format!("Invalid library.json ({e})"))
}

pub fn save_config(path: &Path, cfg: &Config) -> Result<(), String> {
    let data = serde_json::to_vec_pretty(cfg).map_err(|e| e.to_string())?;
    if data.len() > LIBRARY_LIMIT {
        return Err("Library too large to save · Previous file kept".to_owned());
    }
    write(path, &data)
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
    fn bahia_drive_is_shelved_once_beside_starfall() {
        let dir = std::env::temp_dir().join(format!("afterglow-bahia-{}", std::process::id()));
        let m = Machine::new(STARFALL.to_vec()).unwrap();
        let other = Game::from(&m, Some("demo.gb".into()));
        let mut games = vec![Game::from(&m, None), other];
        shelve_bahia(&dir, &mut games).unwrap();
        shelve_bahia(&dir, &mut games).unwrap();
        assert_eq!(games.len(), 3);
        assert_eq!(games[1].title, "Bahia Drive");
        assert!(bundled(&games[0], &dir) && bundled(&games[1], &dir));
        assert!(!bundled(&games[2], &dir));
        assert_eq!(fs::read(games[1].path.as_ref().unwrap()).unwrap(), BAHIA);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn large_library_round_trips_and_invalid_json_is_reported() {
        let dir =
            std::env::temp_dir().join(format!("afterglow-library-test-{}", std::process::id()));
        let path = dir.join("library.json");
        let mut cfg = load_config(&path).unwrap();
        let m = Machine::new(STARFALL.to_vec()).unwrap();
        let game = Game::from(&m, Some("demo.gb".into()));
        cfg.games = vec![game; 16_000];
        save_config(&path, &cfg).unwrap();
        assert!(fs::metadata(&path).unwrap().len() > 2_000_000);
        assert_eq!(load_config(&path).unwrap().games.len(), 16_000);
        write(&path, b"{").unwrap();
        assert!(load_config(&path).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"{");
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
    #[test]
    fn settings_migrate_clamp_and_roundtrip() {
        let old: Config = serde_json::from_str(r#"{"volume":0.2,"grid":true}"#).unwrap();
        assert_eq!(
            (old.max_fps, old.pxs, old.icon_color, old.style),
            (60, 1, 0, 0)
        );
        assert!(old.grid);
        assert_eq!(old.pxs_style, 0);
        assert_eq!(old.clarity_mode(), crate::pxs::Clarity::On);
        let disabled: Config = serde_json::from_str(r#"{"clarity":false}"#).unwrap();
        assert_eq!(disabled.clarity_mode(), crate::pxs::Clarity::Off);
        let mut cfg: Config =
            serde_json::from_str(r#"{"max_fps":300,"pxs":3,"icon_color":200,"style":200}"#)
                .unwrap();
        cfg.normalize();
        assert_eq!(
            (cfg.max_fps, cfg.pxs, cfg.icon_color, cfg.style),
            (240, 1, 0, 0)
        );
        assert_eq!((cfg.rewind, cfg.run_ahead), (30, 0));
        cfg.rewind = 7;
        cfg.run_ahead = 9;
        cfg.normalize();
        assert_eq!((cfg.rewind, cfg.run_ahead), (30, 2));
        cfg.pxs_style = usize::MAX;
        cfg.normalize();
        assert_eq!(cfg.pxs_style, 0);
        cfg.pxs = 4;
        cfg.pxs_style = crate::pxs::DETAIL;
        cfg.normalize();
        cfg.adaptive_clarity = true;
        cfg.style = 2;
        cfg.icon_color = 3;
        let restored: Config = serde_json::from_slice(&serde_json::to_vec(&cfg).unwrap()).unwrap();
        assert_eq!(restored.pxs_style, crate::pxs::DETAIL);
        assert_eq!(restored.clarity_mode(), crate::pxs::Clarity::Adaptive);
        assert_eq!(
            (
                restored.max_fps,
                restored.pxs,
                restored.icon_color,
                restored.style
            ),
            (240, 4, 3, 2)
        );
    }

    #[test]
    fn shoulder_bindings_migrate_and_swap() {
        let mut cfg: Config = serde_json::from_str(
            r#"{"keys":["Right","Left","Up","Down","A","Z","Backspace","Enter"]}"#,
        )
        .unwrap();
        cfg.normalize();
        assert_eq!(cfg.shoulder_keys, ["Q", "S"]);
        assert_eq!(cfg.shoulder_pad, ["LB", "RB"]);
        cfg.bind(false, 8, "Z".into());
        assert_eq!(
            (cfg.keys[5].as_str(), cfg.shoulder_keys[0].as_str()),
            ("Q", "Z")
        );
        cfg.bind(true, 4, "RB".into());
        assert_eq!(
            (cfg.pad[4].as_str(), cfg.shoulder_pad[1].as_str()),
            ("RB", "A")
        );
    }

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
