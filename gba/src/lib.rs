//! Game Boy Advance machine. All host time and input enter through explicit
//! calls, as in the Game Boy core.

// Register and layer numbers are the hardware's own names, so loops over
// them read better than iterator chains.
#![allow(clippy::needless_range_loop)]

mod bios;
pub mod bus;
pub mod cpu;
pub mod ppu;
pub mod save;

use bincode::Options;
pub use bus::{Bus, CLOCK, SAMPLE_RATE};
pub use cpu::Cpu;
pub use ppu::{HEIGHT, WIDTH};
use serde::{Deserialize, Serialize};

/// Clock cycles in one video frame.
pub const FRAME: u64 = 280_896;

#[derive(Clone, Serialize, Deserialize)]
pub struct Gba {
    pub cpu: Cpu,
    pub bus: Bus,
}

impl Gba {
    pub fn new(rom: Vec<u8>) -> Result<Self, String> {
        if rom.len() < 0xc0 || rom.len() > 32 * 1024 * 1024 {
            return Err("Expected a GBA cartridge of at most 32 MiB".into());
        }
        if rom[0xb2] != 0x96 {
            return Err("Not a Game Boy Advance cartridge".into());
        }
        Ok(Self {
            cpu: Cpu::default(),
            bus: Bus::new(rom),
        })
    }

    pub fn checksum(&self) -> u32 {
        crc32fast::hash(&self.bus.rom)
    }

    /// Restart the cartridge, keeping its save memory.
    pub fn reset(&mut self) {
        let mut fresh = Bus::new(std::mem::take(&mut self.bus.rom));
        fresh.save.data.copy_from_slice(&self.bus.save.data);
        fresh.save.dirty = self.bus.save.dirty;
        *self = Self {
            cpu: Cpu::default(),
            bus: fresh,
        };
    }

    /// Versioned snapshot without the cartridge image or queued audio.
    pub fn save_state(&self) -> Result<Vec<u8>, String> {
        let mut buf = b"AGGBA001".to_vec();
        buf.extend(self.checksum().to_le_bytes());
        bincode::options()
            .serialize_into(&mut buf, self)
            .map_err(|e| e.to_string())?;
        buf.extend(crc32fast::hash(&buf).to_le_bytes());
        Ok(buf)
    }

    pub fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        if data.len() < 16 || &data[..8] != b"AGGBA001" {
            return Err("Unknown or truncated save state".into());
        }
        let (body, crc) = data.split_at(data.len() - 4);
        if crc32fast::hash(body).to_le_bytes() != crc {
            return Err("Damaged save state".into());
        }
        if body[8..12] != self.checksum().to_le_bytes() {
            return Err("State belongs to a different cartridge".into());
        }
        let mut next: Self = bincode::options()
            .with_limit(2 * 1024 * 1024)
            .deserialize(&body[12..])
            .map_err(|e| e.to_string())?;
        next.bus.rom = std::mem::take(&mut self.bus.rom);
        // The file on disk no longer matches the restored save memory.
        next.bus.save.dirty = true;
        *self = next;
        Ok(())
    }

    /// An unchecked snapshot for rewind and run-ahead, held in memory only.
    /// Fields keep their offsets, so successive snapshots compare well.
    pub fn snapshot(&self) -> Vec<u8> {
        bincode::serialize(self).expect("machine state serializes")
    }

    pub fn restore(&mut self, data: &[u8]) -> Result<(), String> {
        let mut next: Self = bincode::deserialize(data).map_err(|e| e.to_string())?;
        next.bus.rom = std::mem::take(&mut self.bus.rom);
        *self = next;
        Ok(())
    }

    #[inline]
    pub fn step(&mut self) {
        let pending = self.bus.ie & self.bus.iflag != 0;
        if self.cpu.halted {
            if pending {
                self.cpu.halted = false;
            } else {
                self.bus.idle();
                self.bus.settle();
                return;
            }
        }
        if pending && self.bus.ime {
            self.cpu.interrupt();
        }
        self.cpu.step(&mut self.bus);
        self.bus.settle();
    }

    pub fn run_until(&mut self, cycle: u64) {
        while self.bus.total < cycle {
            self.step();
        }
    }

    /// Run to the start of the next vertical blank.
    pub fn run_frame(&mut self) {
        let frame = self.bus.frames;
        while self.bus.frames == frame {
            self.step();
        }
    }
}
