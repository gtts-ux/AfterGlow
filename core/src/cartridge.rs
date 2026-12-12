//! Cartridge address lines, battery SRAM and deterministic MBC3 clock.
//! Register specifications: https://gbdev.io/pandocs/MBCs.html
//! Counter edge cases: https://github.com/aaaaaa123456789/rtc3test/blob/master/tests.md
use serde::{Deserialize, Serialize};

const BANK: usize = 0x4000;
const SECOND: u32 = 4_194_304;
const RTC_MASK: [u8; 5] = [63, 63, 31, 255, 0xc1];

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum Mapper {
    Fixed,
    Mbc1,
    Mbc1M,
    Mbc2,
    Mbc3,
    Mbc30,
    Mbc5,
    Mbc5Rumble,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Clock {
    current: [u8; 5],
    captured: [u8; 5],
    latch: u8,
    fraction: u32,
}

impl Clock {
    fn write(&mut self, i: usize, data: u8) {
        self.current[i] = data & RTC_MASK[i];
        if i == 0 {
            self.fraction = 0;
        }
    }

    fn halted(&self) -> bool {
        self.current[4] & 0x40 != 0
    }

    /// The range comparator fires at exactly 59 or 23. Larger values
    /// wrap through the underlying binary counter without a carry.
    fn add_digit(value: &mut u8, add: u128, base: u128, width: u128) -> u128 {
        let mut sum = *value as u128 + add;
        if *value as u128 >= base {
            if sum < width {
                *value = sum as u8;
                return 0;
            }
            sum -= width;
        }
        *value = (sum % base) as u8;
        sum / base
    }

    fn advance(&mut self, seconds: u64) {
        let r = &mut self.current;
        let minutes = Self::add_digit(&mut r[0], seconds.into(), 60, 64);
        let hours = Self::add_digit(&mut r[1], minutes, 60, 64);
        let days = Self::add_digit(&mut r[2], hours, 24, 32);
        let day = (r[3] as u128) + ((r[4] as u128 & 1) << 8) + days;
        r[3] = day as u8;
        r[4] = (r[4] & 0xc0) | ((day >> 8) as u8 & 1) | (u8::from(day >= 512) << 7);
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Cartridge {
    #[serde(skip)]
    pub rom: Vec<u8>,
    pub ram: Vec<u8>,
    pub battery: bool,
    pub rumble: bool,
    mapper: Mapper,
    enabled: bool,
    advanced: bool,
    select: u8,
    low_bank: u16,
    /// Cached byte offsets for the CPU's two 16 KiB windows.
    offsets: [usize; 2],
    clock: Option<Clock>,
}

impl Default for Cartridge {
    fn default() -> Self {
        Self::new(vec![0; BANK * 2]).unwrap()
    }
}

impl Cartridge {
    pub fn new(rom: Vec<u8>) -> Result<Self, String> {
        use Mapper::*;
        if !(2 * BANK..=512 * BANK).contains(&rom.len()) || !rom.len().is_multiple_of(BANK) {
            return Err("Expected 32 KiB to 8 MiB of ROM in 16 KiB banks".into());
        }
        let expected = match rom[0x148] {
            n @ 0..=8 => 2 << n,
            0x52 => 72,
            0x53 => 80,
            0x54 => 96,
            n => return Err(format!("Invalid ROM size code {n:#04x}")),
        };
        if rom.len() < expected * BANK {
            return Err(format!("Truncated ROM (expected {expected} banks)"));
        }

        let kind = rom[0x147];
        let ram_len = match kind {
            0x05 | 0x06 => 512,
            0x02 | 0x03 | 0x08 | 0x09 | 0x10 | 0x12 | 0x13 | 0x1a | 0x1b | 0x1d | 0x1e => {
                match rom[0x149] {
                    0 => 0,
                    1 => 2048,
                    2 => 8192,
                    3 => 32768,
                    4 => 131072,
                    5 => 65536,
                    n => return Err(format!("Invalid RAM size code {n:#04x}")),
                }
            }
            _ => 0,
        };

        // Multicarts repeat the header logo in the second 256 KiB block.
        // Compare within this file, without embedding a boot ROM or logo.
        let multicart = rom.len() == 64 * BANK
            && rom[0x104..0x134].iter().any(|&v| v != 0)
            && rom[0x104..0x134] == rom[0x40104..0x40134];
        let mapper = match kind {
            0 | 8 | 9 => Fixed,
            1..=3 if multicart => Mbc1M,
            1..=3 => Mbc1,
            5 | 6 => Mbc2,
            0x0f..=0x13 if rom.len() > BANK * 128 || ram_len > 32768 => Mbc30,
            0x0f..=0x13 => Mbc3,
            0x19..=0x1b => Mbc5,
            0x1c..=0x1e => Mbc5Rumble,
            n => return Err(format!("Unsupported cartridge type {n:#04x}")),
        };
        Ok(Self {
            rom,
            ram: vec![0xff; ram_len],
            battery: matches!(kind, 3 | 6 | 9 | 0x0f | 0x10 | 0x13 | 0x1b | 0x1e),
            rumble: false,
            mapper,
            enabled: mapper == Fixed,
            advanced: false,
            select: 0,
            low_bank: 1,
            offsets: [0, BANK],
            clock: matches!(kind, 0x0f | 0x10).then(Clock::default),
        })
    }

    pub fn mapper_name(&self) -> &'static str {
        use Mapper::*;
        match self.mapper {
            Fixed => "ROM",
            Mbc1 => "MBC1",
            Mbc1M => "MBC1M",
            Mbc2 => "MBC2",
            Mbc3 => "MBC3",
            Mbc30 => "MBC30",
            Mbc5 | Mbc5Rumble => "MBC5",
        }
    }

    pub fn bank(&self) -> usize {
        self.offsets[1] / BANK
    }

    /// Physical ROM bank for a CPU address, including MBC1 mode 1's lower window.
    pub fn rom_bank_at(&self, addr: u16) -> Option<usize> {
        self.offsets
            .get(addr as usize / BANK)
            .map(|offset| offset / BANK)
    }

    /// Validate a snapshot before reconnecting the immutable ROM.
    pub fn valid(&self, original: &Self) -> bool {
        use Mapper::*;
        let (banks, select) = match self.mapper {
            Fixed => (1..=1, 0),
            Mbc1 | Mbc1M => (1..=31, 3),
            Mbc2 => (1..=15, 0),
            Mbc3 => (1..=127, 15),
            Mbc30 => (1..=255, 15),
            Mbc5 => (0..=511, 15),
            Mbc5Rumble => (0..=511, 7),
        };
        let count = original.rom.len() / BANK;
        self.mapper == original.mapper
            && self.battery == original.battery
            && self.ram.len() == original.ram.len()
            && count >= 2
            && banks.contains(&self.low_bank)
            && self.select <= select
            && self.offsets == self.windows(count)
            && self.has_rtc() == original.has_rtc()
            && self.clock.as_ref().is_none_or(|c| {
                c.fraction < SECOND
                    && (0..5).all(|i| (c.current[i] | c.captured[i]) & !RTC_MASK[i] == 0)
            })
            && (!self.rumble || self.mapper == Mbc5Rumble)
            && (!self.advanced || matches!(self.mapper, Mbc1 | Mbc1M))
            && (self.mapper != Fixed || self.enabled)
    }

    fn windows(&self, count: usize) -> [usize; 2] {
        let mut bank = self.low_bank as usize;
        let mut lower = 0;
        if matches!(self.mapper, Mapper::Mbc1 | Mapper::Mbc1M) {
            let shift = if self.mapper == Mapper::Mbc1M { 4 } else { 5 };
            let upper = (self.select as usize) << shift;
            bank = upper | (bank & ((1 << shift) - 1));
            if self.advanced {
                lower = upper;
            }
        }
        [lower % count * BANK, bank % count * BANK]
    }

    fn ram_index(&self, addr: u16) -> Option<usize> {
        if self.ram.is_empty() {
            return None;
        }
        let bank = match self.mapper {
            Mapper::Mbc1 | Mapper::Mbc1M if !self.advanced => 0,
            Mapper::Mbc3 if self.select > 3 => return None,
            Mapper::Mbc30 if self.select > 7 => return None,
            _ => self.select as usize,
        };
        Some((bank * 0x2000 + (addr as usize & 0x1fff)) & (self.ram.len() - 1))
    }

    #[inline]
    pub fn read(&self, addr: u16) -> u8 {
        match addr {
            0..=0x7fff => {
                let base = self.offsets[addr as usize >> 14];
                self.rom[base + (addr as usize & (BANK - 1))]
            }
            0xa000..=0xbfff if self.enabled => {
                if let Some(i) = self.ram_index(addr) {
                    if self.mapper == Mapper::Mbc2 {
                        return self.ram[i] | 0xf0;
                    }
                    return self.ram[i];
                }
                if let (Some(clock), 8..=12) = (&self.clock, self.select) {
                    return clock.captured[(self.select - 8) as usize];
                }
                0xff
            }
            _ => 0xff,
        }
    }

    pub fn write(&mut self, addr: u16, data: u8) {
        use Mapper::*;
        match (self.mapper, addr) {
            (_, 0xa000..=0xbfff) if self.enabled => {
                if let Some(i) = self.ram_index(addr) {
                    self.ram[i] = if self.mapper == Mbc2 { data & 15 } else { data };
                } else if let (Some(clock), 8..=12) = (&mut self.clock, self.select) {
                    clock.write((self.select - 8) as usize, data);
                }
                return;
            }
            (Fixed, _) => return,
            (Mbc2, 0..=0x3fff) if addr & 0x100 != 0 => self.low_bank = (data & 15).max(1) as u16,
            (Mbc2, 0..=0x3fff) | (_, 0..=0x1fff) => {
                self.enabled = data & 15 == 10;
                return;
            }
            (Mbc1 | Mbc1M, 0x2000..=0x3fff) => self.low_bank = (data & 31).max(1) as u16,
            (Mbc1 | Mbc1M, 0x4000..=0x5fff) => self.select = data & 3,
            (Mbc1 | Mbc1M, 0x6000..=0x7fff) => self.advanced = data & 1 != 0,
            (Mbc3, 0x2000..=0x3fff) => self.low_bank = (data & 127).max(1) as u16,
            (Mbc30, 0x2000..=0x3fff) => self.low_bank = data.max(1) as u16,
            (Mbc3 | Mbc30, 0x4000..=0x5fff) => {
                self.select = data & 15;
                return;
            }
            (Mbc3 | Mbc30, 0x6000..=0x7fff) => {
                if let Some(clock) = &mut self.clock {
                    if clock.latch == 0 && data == 1 {
                        clock.captured = clock.current;
                    }
                    clock.latch = data;
                }
                return;
            }
            (Mbc5 | Mbc5Rumble, 0x2000..=0x2fff) => {
                self.low_bank = (self.low_bank & 256) | data as u16;
            }
            (Mbc5 | Mbc5Rumble, 0x3000..=0x3fff) => {
                self.low_bank = (self.low_bank & 255) | ((data as u16 & 1) << 8);
            }
            (Mbc5 | Mbc5Rumble, 0x4000..=0x5fff) => {
                self.rumble = self.mapper == Mbc5Rumble && data & 8 != 0;
                self.select = data & if self.mapper == Mbc5Rumble { 7 } else { 15 };
                return;
            }
            _ => return,
        }
        self.offsets = self.windows(self.rom.len() / BANK);
    }

    pub fn has_rtc(&self) -> bool {
        self.clock.is_some()
    }

    #[inline]
    pub fn tick(&mut self) {
        if let Some(c) = &mut self.clock {
            if !c.halted() {
                c.fraction += 1;
                if c.fraction == SECOND {
                    c.fraction = 0;
                    c.advance(1);
                }
            }
        }
    }

    pub fn advance_seconds(&mut self, seconds: u64) {
        if let Some(c) = &mut self.clock {
            if !c.halted() {
                c.advance(seconds);
            }
        }
    }

    /// Raw SRAM with an optional 13-byte RTC extension. The host supplies
    /// elapsed offline time separately so replays contain no OS clock reads.
    pub fn battery_data(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.ram.len() + 13);
        bytes.extend_from_slice(&self.ram);
        if let Some(c) = &self.clock {
            bytes.extend_from_slice(b"RTC1");
            bytes.extend_from_slice(&c.current);
            bytes.extend_from_slice(&c.fraction.to_le_bytes());
        }
        bytes
    }

    pub fn load_battery(&mut self, data: &[u8]) -> Result<(), String> {
        if data.len() < self.ram.len() {
            return Err("Truncated battery RAM".into());
        }
        let (ram, suffix) = data.split_at(self.ram.len());
        if !suffix.is_empty() {
            let Some(c) = &mut self.clock else {
                return Err("Battery size mismatch".into());
            };
            if suffix.len() != 13 || !suffix.starts_with(b"RTC1") {
                return Err("Unrecognized RTC data".into());
            }
            let fraction = u32::from_le_bytes(suffix[9..].try_into().unwrap());
            let regs = &suffix[4..9];
            if fraction >= SECOND || regs.iter().zip(RTC_MASK).any(|(&n, mask)| n & !mask != 0) {
                return Err("Invalid RTC data".into());
            }
            c.current.copy_from_slice(regs);
            c.captured = c.current;
            c.fraction = fraction;
        }
        self.ram.copy_from_slice(ram);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cart(kind: u8, banks: usize, ram_size: u8) -> Cartridge {
        let mut rom = vec![0; BANK * banks];
        for i in 0..banks {
            rom[i * BANK..i * BANK + 2].copy_from_slice(&(i as u16).to_le_bytes());
        }
        rom[0x147] = kind;
        rom[0x148] = banks.trailing_zeros() as u8 - 1;
        rom[0x149] = ram_size;
        Cartridge::new(rom).unwrap()
    }

    #[test]
    fn debugger_bank_follows_both_mbc1_windows() {
        let mut c = cart(1, 128, 0);
        c.write(0x4000, 3);
        assert_eq!(c.rom_bank_at(0), Some(0));
        c.write(0x6000, 1);
        assert_eq!(c.rom_bank_at(0x3fff), Some(96));
        assert_eq!(c.rom_bank_at(0x4000), Some(97));
        assert_eq!(c.rom_bank_at(0x8000), None);
    }

    #[test]
    fn header_validation() {
        assert!(Cartridge::new(vec![0; 0x14f]).is_err());
        let mut rom = vec![0; 0x8000];
        rom[0x148] = 4;
        assert!(Cartridge::new(rom.clone()).is_err());
        rom[0x148] = 0;
        rom[0x147] = 0x43;
        assert!(Cartridge::new(rom).is_err());
    }

    #[test]
    fn unbanked_sram_always_enabled() {
        let mut c = cart(9, 2, 2);
        c.write(0, 0);
        c.write(0xbfff, 0x56);
        assert!(c.battery);
        assert_eq!(c.read(0xbfff), 0x56);
    }

    #[test]
    fn mbc1_modes_and_mirroring() {
        let mut c = cart(1, 128, 0);
        c.write(0x2000, 0x20);
        c.write(0x4000, 3);
        assert_eq!((c.read(0), c.read(0x4000)), (0, 97));
        c.write(0x6000, 1);
        assert_eq!((c.read(0), c.read(0x4000)), (96, 97));
        let mut c = cart(3, 16, 3);
        c.write(0x2000, 16);
        assert_eq!(c.read(0x4000), 0);
        c.write(0, 0xfa);
        c.write(0x4000, 2);
        c.write(0xa000, 13);
        c.write(0x6000, 1);
        c.write(0xa000, 21);
        c.write(0x6000, 0);
        assert_eq!(c.read(0xa000), 13);
        c.write(0x6000, 1);
        assert_eq!(c.read(0xa000), 21);
        c.write(0, 0);
        assert_eq!(c.read(0xa000), 0xff);
    }

    #[test]
    fn mbc1m_address_lines() {
        let mut rom = cart(1, 64, 0).rom;
        rom[0x104] = 0x33;
        rom[0x40104] = 0x33;
        let mut c = Cartridge::new(rom).unwrap();
        c.write(0x6000, 1);
        c.write(0x4000, 2);
        c.write(0x2000, 0x10);
        assert_eq!((c.read(0), c.read(0x4000)), (32, 32));
        c.write(0x2000, 0x1f);
        assert_eq!(c.read(0x4000), 47);
    }

    #[test]
    fn mbc2_nibble_ram_and_address_decoder() {
        let mut c = cart(6, 16, 0);
        c.write(0x0100, 0xfb);
        assert_eq!(c.read(0x4000), 11);
        c.write(0x2000, 0x1a);
        c.write(0xa1ff, 0x43);
        assert_eq!(c.read(0xbfff), 0xf3);
        c.write(0x2100, 0);
        assert_eq!(c.read(0x4000), 1);
        c.write(0x0000, 0);
        assert_eq!(c.read(0xa1ff), 0xff);
    }

    fn set(c: &mut Cartridge, n: u8, value: u8) {
        c.write(0x4000, n);
        c.write(0xa000, value);
    }
    fn latch(c: &mut Cartridge) {
        c.write(0x6000, 0);
        c.write(0x6000, 1);
    }
    fn rtc(c: &mut Cartridge) -> [u8; 5] {
        [8, 9, 10, 11, 12].map(|n| {
            c.write(0x4000, n);
            c.read(0xbfff)
        })
    }

    #[test]
    fn mbc3_latch_halt_and_sticky_carry() {
        let mut c = cart(0x10, 128, 3);
        c.write(0x2000, 0x40);
        assert_eq!(c.read(0x4000), 64);
        c.write(0, 10);
        for (n, v) in [59, 59, 23, 255, 1].into_iter().enumerate() {
            set(&mut c, n as u8 + 8, v);
        }
        latch(&mut c);
        c.advance_seconds(1);
        c.write(0x6000, 1);
        assert_eq!(rtc(&mut c), [59, 59, 23, 255, 1]);
        latch(&mut c);
        assert_eq!(rtc(&mut c), [0, 0, 0, 0, 0x80]);
        c.advance_seconds(86403);
        latch(&mut c);
        assert_eq!(rtc(&mut c), [3, 0, 0, 1, 0x80]);
        set(&mut c, 12, 0x40);
        c.advance_seconds(u64::MAX);
        latch(&mut c);
        assert_eq!(rtc(&mut c), [3, 0, 0, 1, 0x40]);
    }

    #[test]
    fn mbc3_invalid_digits_wrap_without_carry() {
        let mut c = cart(0xf, 2, 0);
        c.write(0, 10);
        for n in 8..=10 {
            set(&mut c, n, 0xff);
        }
        c.advance_seconds(1);
        latch(&mut c);
        assert_eq!(rtc(&mut c), [0, 63, 31, 0, 0]);
        c.advance_seconds(60);
        latch(&mut c);
        assert_eq!(rtc(&mut c), [0, 0, 31, 0, 0]);
        c.advance_seconds(3600);
        latch(&mut c);
        assert_eq!(rtc(&mut c), [0; 5]);
    }

    #[test]
    fn mbc3_persistence_and_subsecond_phase() {
        let mut c = cart(0x10, 2, 3);
        c.write(0, 10);
        set(&mut c, 3, 19);
        c.clock.as_mut().unwrap().fraction = SECOND - 1;
        set(&mut c, 9, 38);
        let mut recovered = cart(0x10, 2, 3);
        let mut save = c.battery_data();
        recovered.load_battery(&save).unwrap();
        recovered.write(0, 10);
        recovered.write(0x4000, 3);
        assert_eq!(recovered.read(0xa000), 19);
        recovered.tick();
        latch(&mut recovered);
        assert_eq!(rtc(&mut recovered), [1, 38, 0, 0, 0]);
        recovered.clock.as_mut().unwrap().fraction = SECOND - 1;
        set(&mut recovered, 8, 2);
        recovered.tick();
        latch(&mut recovered);
        assert_eq!(rtc(&mut recovered), [2, 38, 0, 0, 0]);
        let before = recovered.battery_data();
        save[0] = 1;
        *save.last_mut().unwrap() = 0xff;
        assert!(recovered.load_battery(&save).is_err());
        assert_eq!(before, recovered.battery_data());
    }

    #[test]
    fn mbc5_nine_bit_rom_and_rumble_pin() {
        let mut c = cart(0x1b, 512, 4);
        c.write(0x2000, 0);
        assert_eq!(c.read(0x4000), 0);
        c.write(0x3000, 1);
        c.write(0x2000, 0xff);
        assert_eq!((c.read(0x4000), c.read(0x4001)), (255, 1));
        c.write(0, 10);
        set(&mut c, 15, 42);
        set(&mut c, 7, 23);
        c.write(0x4000, 15);
        assert_eq!(c.read(0xa000), 42);
        let mut rumble = cart(0x1e, 2, 5);
        rumble.write(0, 10);
        set(&mut rumble, 8, 37);
        assert!(rumble.rumble);
        rumble.write(0x4000, 0);
        assert_eq!(rumble.read(0xa000), 37);
        assert!(!rumble.rumble);
    }
}

#[cfg(test)]
mod save_validation {
    use super::*;
    #[test]
    fn refuses_mismatched_metadata_or_windows() {
        let c = Cartridge::default();
        let mut snapshot = c.clone();
        snapshot.rom.clear();
        assert!(snapshot.valid(&c));
        snapshot.offsets[1] = usize::MAX;
        assert!(!snapshot.valid(&c));
        snapshot.offsets[1] = BANK;
        snapshot.ram.push(1);
        assert!(!snapshot.valid(&c));
    }
}
