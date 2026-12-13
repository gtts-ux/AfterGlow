//! Cartridge save memory: battery SRAM, flash chips and serial EEPROM.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize, Debug)]
pub enum Kind {
    Sram,
    Flash64,
    Flash128,
    Eeprom,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Save {
    pub kind: Kind,
    pub data: Vec<u8>,
    /// Set whenever the game writes; the host clears it after saving.
    pub dirty: bool,
    // Flash command state.
    stage: u8,
    id_mode: bool,
    erase: bool,
    program: bool,
    select_bank: bool,
    bank: usize,
    // EEPROM serial state.
    address_bits: u32,
    input: Vec<u8>,
    output_block: usize,
    output_bit: u32,
}

impl Save {
    /// Official libraries embed a version string that names the chip.
    pub fn detect(rom: &[u8]) -> Self {
        let has = |tag: &[u8]| rom.windows(tag.len()).any(|w| w == tag);
        let (kind, size) = if has(b"EEPROM_V") {
            (Kind::Eeprom, 0x2000)
        } else if has(b"FLASH1M_V") {
            (Kind::Flash128, 0x2_0000)
        } else if has(b"FLASH_V") || has(b"FLASH512_V") {
            (Kind::Flash64, 0x1_0000)
        } else {
            (Kind::Sram, 0x8000)
        };
        Self {
            kind,
            data: vec![0xff; size],
            dirty: false,
            stage: 0,
            id_mode: false,
            erase: false,
            program: false,
            select_bank: false,
            bank: 0,
            address_bits: 0,
            input: Vec::new(),
            output_block: 0,
            output_bit: 0,
        }
    }

    pub fn load(&mut self, data: &[u8]) -> Result<(), String> {
        // Small serial EEPROM holds 64 blocks of eight bytes. The emulated
        // backing array also accommodates the larger chip.
        if data.len() != self.data.len() && !(self.kind == Kind::Eeprom && data.len() == 512) {
            return Err(format!(
                "GBA save size mismatch ({} bytes) · Original file kept",
                data.len()
            ));
        }
        self.data.fill(0xff);
        self.data[..data.len()].copy_from_slice(data);
        self.dirty = false;
        Ok(())
    }

    pub fn read(&self, addr: u32) -> u8 {
        let at = addr as usize & 0xffff;
        match self.kind {
            Kind::Sram => self.data[at & 0x7fff],
            Kind::Flash64 | Kind::Flash128 => {
                if self.id_mode && at < 2 {
                    // Macronix identifiers for the two capacities.
                    let id = if self.kind == Kind::Flash128 {
                        [0xc2, 0x09]
                    } else {
                        [0xc2, 0x1c]
                    };
                    id[at]
                } else {
                    self.data[self.bank * 0x1_0000 + at]
                }
            }
            Kind::Eeprom => 0xff,
        }
    }

    pub fn write(&mut self, addr: u32, v: u8) {
        let at = addr as usize & 0xffff;
        match self.kind {
            Kind::Sram => {
                self.data[at & 0x7fff] = v;
                self.dirty = true;
            }
            Kind::Flash64 | Kind::Flash128 => self.flash(at, v),
            Kind::Eeprom => {}
        }
    }

    fn flash(&mut self, at: usize, v: u8) {
        if self.program {
            self.data[self.bank * 0x1_0000 + at] = v;
            self.program = false;
            self.dirty = true;
            return;
        }
        if self.select_bank && at == 0 {
            self.bank = v as usize & (self.data.len() / 0x1_0000 - 1);
            self.select_bank = false;
            return;
        }
        match (self.stage, at, v) {
            (0, 0x5555, 0xaa) => self.stage = 1,
            (1, 0x2aaa, 0x55) => self.stage = 2,
            (2, _, 0x30) if self.erase => {
                let start = self.bank * 0x1_0000 + (at & 0xf000);
                self.data[start..start + 0x1000].fill(0xff);
                self.erase = false;
                self.dirty = true;
                self.stage = 0;
            }
            (2, 0x5555, _) => {
                match v {
                    0x90 => self.id_mode = true,
                    0xf0 => self.id_mode = false,
                    0x80 => self.erase = true,
                    0x10 if self.erase => {
                        self.data.fill(0xff);
                        self.erase = false;
                        self.dirty = true;
                    }
                    0xa0 => self.program = true,
                    0xb0 => self.select_bank = true,
                    _ => {}
                }
                self.stage = 0;
            }
            (_, _, 0xf0) => {
                self.id_mode = false;
                self.stage = 0;
            }
            _ => self.stage = 0,
        }
    }

    /// EEPROM sits at the top of the ROM space; large ROMs leave it 256 bytes.
    pub(crate) fn is_eeprom(&self, addr: u32, rom_len: usize) -> bool {
        self.kind == Kind::Eeprom && (rom_len <= 0x0100_0000 || addr >= 0x0dff_ff00)
    }

    /// The transfer length reveals whether addresses are 6 or 14 bits wide.
    pub(crate) fn eeprom_begin(&mut self, count: u32) {
        if self.kind != Kind::Eeprom {
            return;
        }
        match count {
            9 | 73 => self.address_bits = 6,
            17 | 81 => self.address_bits = 14,
            _ => {}
        }
        self.input.clear();
    }
    pub(crate) fn eeprom_write(&mut self, v: u16) {
        if self.input.len() < 96 {
            self.input.push(v as u8 & 1);
        }
    }
    pub(crate) fn eeprom_finish(&mut self) {
        let bits = self.address_bits as usize;
        if self.kind != Kind::Eeprom || bits == 0 || self.input.len() < bits + 3 {
            return;
        }
        let value = |b: &[u8]| b.iter().fold(0usize, |a, &x| a << 1 | x as usize);
        let block = value(&self.input[2..2 + bits]) & 0x3ff;
        if self.input[..2] == [1, 1] {
            self.output_block = block;
            self.output_bit = 0;
        } else if self.input[..2] == [1, 0] && self.input.len() >= bits + 66 {
            for i in 0..8 {
                let byte = value(&self.input[2 + bits + i * 8..10 + bits + i * 8]) as u8;
                self.data[block * 8 + i] = byte;
            }
            self.dirty = true;
        }
        self.input.clear();
    }
    /// Four dummy bits, then 64 data bits. Idle reads report "ready".
    pub(crate) fn eeprom_peek(&self) -> u16 {
        match self.output_bit {
            0..=3 => 1,
            4..=67 => {
                let bit = (self.output_bit - 4) as usize;
                (self.data[self.output_block * 8 + bit / 8] >> (7 - bit % 8) & 1) as u16
            }
            _ => 1,
        }
    }
    pub(crate) fn eeprom_advance(&mut self) {
        if self.kind == Kind::Eeprom && self.output_bit < 68 {
            self.output_bit += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_bad_save_never_partially_replaces_memory() {
        for header in [b"SRAM_V".as_slice(), b"FLASH_V", b"FLASH1M_V", b"EEPROM_V"] {
            let mut save = Save::detect(header);
            let bytes = vec![42; save.data.len()];
            save.load(&bytes).unwrap();
            assert!(save.load(&[1, 2, 3]).is_err());
            assert!(save.load(&vec![0; bytes.len() + 1]).is_err());
            assert_eq!(save.data, bytes);
            assert!(!save.dirty);
        }
        let mut small = Save::detect(b"EEPROM_V");
        small.load(&[0x5a; 512]).unwrap();
        assert_eq!(small.data[511], 0x5a);
        assert_eq!(small.data[512], 0xff);
    }
}
