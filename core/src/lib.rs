//! Deterministic DMG and CGB machine. All host time and input enter through explicit calls.
pub mod apu;
mod bus;
pub mod cartridge;
pub mod cpu;
pub mod ppu;
use bincode::Options;
pub use bus::Bus;
use serde::{Deserialize, Serialize};
pub const HZ: u64 = 4_194_304;
pub const FRAME: u64 = 70_224;
pub const FPS: f64 = HZ as f64 / FRAME as f64;

#[derive(Clone, Serialize, Deserialize, Default)]
pub struct Machine {
    pub cpu: cpu::Cpu,
    pub bus: Bus,
}
impl Machine {
    pub fn new(rom: Vec<u8>) -> Result<Self, String> {
        let cart = cartridge::Cartridge::new(rom)?;
        let mut cpu = cpu::Cpu::default();
        if cart.rom[0x14d] == 0 {
            cpu.f = 0x80;
        }
        if cart.rom[0x143] & 0x80 != 0 {
            // Register values left by the Color boot sequence.
            (cpu.a, cpu.f) = (0x11, 0x80);
            (cpu.b, cpu.c, cpu.d, cpu.e, cpu.h, cpu.l) = (0, 0, 0xff, 0x56, 0, 0x0d);
        }
        Ok(Self {
            cpu,
            bus: Bus::with_cart(cart),
        })
    }
    #[inline]
    pub fn step(&mut self) {
        self.cpu.step(&mut self.bus)
    }
    pub fn run_until(&mut self, tick: u64) {
        while self.bus.ticks < tick {
            self.step();
        }
    }
    pub fn checksum(&self) -> u32 {
        crc32fast::hash(&self.bus.cart.rom)
    }
    /// An unchecked snapshot for rewind and run-ahead, held in memory only.
    /// Fields keep their offsets, so successive snapshots compare well.
    pub fn snapshot(&self) -> Vec<u8> {
        bincode::serialize(&(self, &self.bus.color, &self.bus.ppu.color))
            .expect("machine state serializes")
    }
    pub fn restore(&mut self, data: &[u8]) -> Result<(), String> {
        let mut next: Self;
        let (color, ppu);
        (next, color, ppu) = bincode::deserialize(data).map_err(|e| e.to_string())?;
        next.bus.color = color;
        next.bus.ppu.color = ppu;
        next.bus.cart.rom = std::mem::take(&mut self.bus.cart.rom);
        *self = next;
        Ok(())
    }
    /// Versioned snapshot. Immutable cartridge bytes and host audio queues are excluded.
    pub fn save_state(&self) -> Result<Vec<u8>, String> {
        let mut buf = b"AGDMG001".to_vec();
        buf.extend(self.checksum().to_le_bytes());
        bincode::options()
            .serialize_into(&mut buf, self)
            .map_err(|e| e.to_string())?;
        if let (Some(bus), Some(ppu)) = (&self.bus.color, &self.bus.ppu.color) {
            bincode::options()
                .serialize_into(&mut buf, &(bus, ppu))
                .map_err(|e| e.to_string())?;
        }
        buf.extend(crc32fast::hash(&buf).to_le_bytes());
        Ok(buf)
    }
    pub fn load_state(&mut self, data: &[u8]) -> Result<(), String> {
        if data.len() < 16 || data.len() > 1024 * 1024 || &data[..8] != b"AGDMG001" {
            return Err("Unknown or truncated save state".into());
        }
        let (body, crc) = data.split_at(data.len() - 4);
        if crc32fast::hash(body).to_le_bytes() != crc {
            return Err("Damaged save state".into());
        }
        if body[8..12] != self.checksum().to_le_bytes() {
            return Err("State belongs to a different cartridge".into());
        }
        let mut rest = &body[12..];
        let options = bincode::options().with_limit(1024 * 1024);
        let mut next: Self = options
            .deserialize_from(&mut rest)
            .map_err(|e| e.to_string())?;
        if self.bus.is_color() {
            let (bus, ppu) = options
                .deserialize_from(&mut rest)
                .map_err(|e| e.to_string())?;
            next.bus.color = Some(bus);
            next.bus.ppu.color = Some(ppu);
        }
        if !rest.is_empty() {
            return Err("Invalid machine state".into());
        }
        if !next.cpu.valid()
            || !next.bus.valid_sizes()
            || !next.bus.cart.valid(&self.bus.cart)
            || !next.bus.apu.valid()
        {
            return Err("Invalid machine state".into());
        }
        next.bus.cart.rom = std::mem::take(&mut self.bus.cart.rom);
        *self = next;
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deterministic_resume() {
        let mut m = Machine::default();
        m.bus.cart.rom[0x100..0x104].copy_from_slice(&[0x04, 0xc3, 0, 1]);
        m.run_until(1312);
        let state = m.save_state().unwrap();
        m.run_until(FRAME * 2);
        let expected = m.save_state().unwrap();
        m.load_state(&state).unwrap();
        m.run_until(FRAME * 2);
        assert_eq!(expected, m.save_state().unwrap());
    }
    #[test]
    fn memory_snapshot_restores_everything() {
        for color in [false, true] {
            let mut rom = vec![0; 0x8000];
            rom[0x100..0x104].copy_from_slice(&[0x04, 0xc3, 0, 1]);
            rom[0x143] = if color { 0x80 } else { 0 };
            let mut m = Machine::new(rom).unwrap();
            m.run_until(FRAME + 1312);
            let snapshot = m.snapshot();
            let before = m.save_state().unwrap();
            m.run_until(FRAME * 3);
            let ahead = m.save_state().unwrap();
            m.restore(&snapshot).unwrap();
            assert_eq!(m.save_state().unwrap(), before);
            assert_eq!(m.bus.is_color(), color);
            assert_eq!(m.bus.cart.rom.len(), 0x8000);
            m.run_until(FRAME * 3);
            assert_eq!(m.save_state().unwrap(), ahead);
        }
    }
    #[test]
    fn corrupt_or_unrelated_snapshot_is_transactional() {
        let mut m = Machine::default();
        let mut state = m.save_state().unwrap();
        m.bus.cart.rom[0x100] = 0x76;
        assert!(m.load_state(&state).is_err());
        m.bus.cart.rom[0x100] = 0;
        state[15] ^= 1;
        assert!(m.load_state(&state).is_err());
        assert_eq!(m.cpu.pc, 0x100);
    }
}
