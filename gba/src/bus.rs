//! Memory map, I/O registers, DMA, timers, interrupts and sound FIFOs.

use crate::{ppu::Ppu, save::Save};
use serde::{Deserialize, Serialize};

pub const CLOCK: u32 = 16_777_216;
pub const SAMPLE_RATE: u32 = 48_000;
const LINE: u32 = 1232;
const HDRAW: u32 = 1006;

pub const IRQ_VBLANK: u16 = 1;
pub const IRQ_HBLANK: u16 = 2;
pub const IRQ_VCOUNT: u16 = 4;

/// The interrupt dispatcher that the console keeps at address 0x18: save
/// the scratch registers, call the game's handler through 0x03FFFFFC and
/// return from the exception.
const IRQ_STUB: [u32; 6] = [
    0xe92d_500f, // stmfd sp!, {r0-r3, r12, lr}
    0xe3a0_0301, // mov r0, #0x04000000
    0xe28f_e000, // add lr, pc, #0
    0xe510_f004, // ldr pc, [r0, #-4]
    0xe8bd_500f, // ldmfd sp!, {r0-r3, r12, lr}
    0xe25e_f004, // subs pc, lr, #4
];

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
struct Dma {
    source: u32,
    dest: u32,
    count: u32,
    control: u16,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
struct Timer {
    reload: u16,
    counter: u16,
    control: u16,
    fraction: u32,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Fifo {
    data: Vec<i8>,
    current: i8,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Bus {
    #[serde(skip)]
    pub rom: Vec<u8>,
    bios: Vec<u8>,
    pub ewram: Vec<u8>,
    pub iwram: Vec<u8>,
    pub ppu: Ppu,
    io: Vec<u8>,
    pub save: Save,
    pub ie: u16,
    pub iflag: u16,
    pub ime: bool,
    /// Active high: A B Select Start Right Left Up Down R L.
    pub keys: u16,
    dma: [Dma; 4],
    timer: [Timer; 4],
    fifo: [Fifo; 2],
    line_cycle: u32,
    pub line: u16,
    hblank: bool,
    pub frames: u64,
    pub total: u64,
    /// Cycles spent by the instruction in progress.
    cycles: u32,
    sample_clock: u32,
    #[serde(skip)]
    pub samples: Vec<f32>,
    filter: [f32; 4],
}

impl Bus {
    pub fn new(rom: Vec<u8>) -> Self {
        let mut bios = vec![0; 0x4000];
        for (i, word) in IRQ_STUB.iter().enumerate() {
            bios[0x18 + i * 4..0x1c + i * 4].copy_from_slice(&word.to_le_bytes());
        }
        let save = Save::detect(&rom);
        let mut bus = Self {
            rom,
            bios,
            ewram: vec![0; 0x4_0000],
            iwram: vec![0; 0x8000],
            ppu: Ppu::default(),
            io: vec![0; 0x400],
            save,
            ie: 0,
            iflag: 0,
            ime: false,
            keys: 0,
            dma: Default::default(),
            timer: Default::default(),
            fifo: Default::default(),
            line_cycle: 0,
            line: 0,
            hblank: false,
            frames: 0,
            total: 0,
            cycles: 0,
            sample_clock: 0,
            samples: Vec::new(),
            filter: [0.0; 4],
        };
        // Affine backgrounds start as the identity transform.
        for reg in [0x20, 0x26, 0x30, 0x36] {
            bus.io[reg + 1] = 1;
        }
        bus.io[0x89] = 2;
        bus
    }

    #[inline]
    fn io16(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.io[at], self.io[at + 1]])
    }
    #[inline]
    pub(crate) fn internal(&mut self, n: u32) {
        self.cycles += n;
    }

    /// Cycle cost of one access by region and width.
    #[inline]
    fn cost(&mut self, addr: u32, wide: bool) {
        self.cycles += match addr >> 24 {
            2 => 3 << wide as u32,
            5 | 6 => 1 + wide as u32,
            8..=13 => 3 << wide as u32,
            14 | 15 => 5,
            _ => 1,
        };
    }

    #[inline]
    pub fn fetch16(&mut self, addr: u32) -> u16 {
        // The cartridge prefetch buffer hides most sequential ROM waits.
        self.cycles += match addr >> 24 {
            2 => 3,
            8..=13 => 2,
            _ => 1,
        };
        self.peek16(addr)
    }
    #[inline]
    pub fn fetch32(&mut self, addr: u32) -> u32 {
        self.cycles += match addr >> 24 {
            2 => 6,
            8..=13 => 4,
            _ => 1,
        };
        self.peek32(addr)
    }

    #[inline]
    pub fn read8(&mut self, addr: u32) -> u8 {
        self.cost(addr, false);
        self.peek8(addr)
    }
    #[inline]
    pub fn read16(&mut self, addr: u32) -> u16 {
        self.cost(addr, false);
        self.peek16(addr)
    }
    #[inline]
    pub fn read32(&mut self, addr: u32) -> u32 {
        self.cost(addr, true);
        self.peek32(addr)
    }

    fn rom_byte(&self, addr: u32) -> u8 {
        let at = (addr & 0x01ff_ffff) as usize;
        match self.rom.get(at) {
            Some(&v) => v,
            // Past the end the bus still carries the halfword address.
            None => ((at >> 1) >> ((at & 1) * 8)) as u8,
        }
    }

    pub fn peek8(&self, addr: u32) -> u8 {
        let a = addr as usize;
        match addr >> 24 {
            0 => self.bios.get(a).copied().unwrap_or(0),
            2 => self.ewram[a & 0x3_ffff],
            3 => self.iwram[a & 0x7fff],
            4 => self.io_read(addr),
            5 => self.ppu.palette[a & 0x3ff],
            6 => self.ppu.vram[vram_index(addr)],
            7 => self.ppu.oam[a & 0x3ff],
            8..=12 => self.rom_byte(addr),
            13 => {
                if self.save.is_eeprom(addr, self.rom.len()) {
                    (self.save.eeprom_peek() & 1) as u8
                } else {
                    self.rom_byte(addr)
                }
            }
            14 | 15 => self.save.read(addr),
            _ => 0,
        }
    }
    #[inline]
    pub fn peek16(&self, addr: u32) -> u16 {
        let a = addr as usize & !1;
        match addr >> 24 {
            2 => le16(&self.ewram, a & 0x3_ffff),
            3 => le16(&self.iwram, a & 0x7fff),
            8..=12 => {
                let at = a & 0x01ff_ffff;
                if at + 1 < self.rom.len() {
                    le16(&self.rom, at)
                } else {
                    (at >> 1) as u16
                }
            }
            // The 8-bit save bus repeats its byte.
            14 | 15 => self.save.read(addr) as u16 * 0x101,
            13 if self.save.is_eeprom(addr, self.rom.len()) => self.save.eeprom_peek(),
            _ => {
                let a = addr & !1;
                u16::from_le_bytes([self.peek8(a), self.peek8(a + 1)])
            }
        }
    }
    #[inline]
    pub fn peek32(&self, addr: u32) -> u32 {
        let a = addr & !3;
        self.peek16(a) as u32 | (self.peek16(a + 2) as u32) << 16
    }

    pub fn write8(&mut self, addr: u32, v: u8) {
        self.cost(addr, false);
        let a = addr as usize;
        match addr >> 24 {
            2 => self.ewram[a & 0x3_ffff] = v,
            3 => self.iwram[a & 0x7fff] = v,
            4 => self.io_write8(addr, v),
            // Video memory has no byte lanes: both halves receive the value.
            5 => {
                let at = a & 0x3fe;
                self.ppu.palette[at..at + 2].fill(v);
            }
            6 => {
                let at = vram_index(addr) & !1;
                let bitmap = self.io[0] & 7 >= 3;
                if at < if bitmap { 0x1_4000 } else { 0x1_0000 } {
                    self.ppu.vram[at..at + 2].fill(v);
                }
            }
            14 | 15 => self.save.write(addr, v),
            _ => {}
        }
    }
    pub fn write16(&mut self, addr: u32, v: u16) {
        self.cost(addr, false);
        self.store16(addr, v);
    }
    pub fn write32(&mut self, addr: u32, v: u32) {
        self.cost(addr, true);
        if addr >> 24 >= 14 {
            self.save.write(addr, v.rotate_right((addr & 3) * 8) as u8);
            return;
        }
        self.store16(addr & !3, v as u16);
        self.store16((addr & !3) + 2, (v >> 16) as u16);
    }
    fn store16(&mut self, addr: u32, v: u16) {
        let a = addr as usize & !1;
        let b = v.to_le_bytes();
        match addr >> 24 {
            2 => self.ewram[a & 0x3_ffff..(a & 0x3_ffff) + 2].copy_from_slice(&b),
            3 => self.iwram[a & 0x7fff..(a & 0x7fff) + 2].copy_from_slice(&b),
            4 => self.io_write16(addr & !1, v),
            5 => self.ppu.palette[a & 0x3ff..(a & 0x3ff) + 2].copy_from_slice(&b),
            6 => {
                let at = vram_index(addr) & !1;
                self.ppu.vram[at..at + 2].copy_from_slice(&b);
            }
            7 => self.ppu.oam[a & 0x3ff..(a & 0x3ff) + 2].copy_from_slice(&b),
            13 if self.save.is_eeprom(addr, self.rom.len()) => self.save.eeprom_write(v),
            14 | 15 => self.save.write(addr, v.rotate_right((addr & 1) * 8) as u8),
            _ => {}
        }
    }

    fn io_read(&self, addr: u32) -> u8 {
        let at = (addr & 0x00ff_ffff) as usize;
        if at >= 0x400 {
            return 0;
        }
        let half = at & !1;
        let v: u16 = match half {
            0x004 => {
                let lyc = self.io[5] as u16;
                (self.io16(4) & 0xff38)
                    | (160..227).contains(&self.line) as u16
                    | (self.hblank as u16) << 1
                    | ((self.line == lyc) as u16) << 2
            }
            0x006 => self.line,
            0x100..=0x10e => {
                let t = &self.timer[(half - 0x100) / 4];
                if half & 2 == 0 {
                    t.counter
                } else {
                    t.control
                }
            }
            0x130 => !self.keys & 0x3ff,
            0x200 => self.ie,
            0x202 => self.iflag,
            0x208 => self.ime as u16,
            _ => self.io16(half),
        };
        (v >> ((at & 1) * 8)) as u8
    }

    fn io_write8(&mut self, addr: u32, v: u8) {
        let at = (addr & 0x00ff_ffff) as usize;
        match at {
            0x301 => return, // handled by the CPU halt flag
            // Writing a one acknowledges an interrupt, so never merge bytes.
            0x202 | 0x203 => {
                self.iflag &= !((v as u16) << ((at & 1) * 8));
                return;
            }
            _ => {}
        }
        if at >= 0x400 {
            return;
        }
        let half = at & !1;
        let mut bytes = match half {
            0x100..=0x10e if half & 2 == 0 => self.timer[(half - 0x100) / 4].reload,
            0x200 => self.ie,
            _ => self.io16(half),
        }
        .to_le_bytes();
        bytes[at & 1] = v;
        self.io_write16(0x0400_0000 + half as u32, u16::from_le_bytes(bytes));
    }

    fn io_write16(&mut self, addr: u32, v: u16) {
        let at = (addr & 0x00ff_ffff) as usize;
        if at >= 0x400 {
            return;
        }
        match at {
            0x0a0 | 0x0a2 | 0x0a4 | 0x0a6 => {
                let f = &mut self.fifo[(at >= 0x0a4) as usize];
                if f.data.len() > 30 {
                    f.data.clear();
                }
                f.data.extend(v.to_le_bytes().map(|b| b as i8));
                return;
            }
            0x200 => self.ie = v & 0x3fff,
            0x202 => {
                self.iflag &= !v;
                return;
            }
            0x208 => self.ime = v & 1 != 0,
            _ => {}
        }
        let old = self.io16(at);
        self.io[at..at + 2].copy_from_slice(&v.to_le_bytes());
        match at {
            // Writing a reference point reloads the internal counter.
            0x028..=0x02e => self.ppu.reload_reference(0, &self.io),
            0x038..=0x03e => self.ppu.reload_reference(1, &self.io),
            0x082 => {
                for (i, bit) in [11, 15].into_iter().enumerate() {
                    if v & 1 << bit != 0 {
                        self.fifo[i] = Fifo::default();
                    }
                }
            }
            0x0ba | 0x0c6 | 0x0d2 | 0x0de => {
                let n = (at - 0x0ba) / 12;
                if old & 0x8000 == 0 && v & 0x8000 != 0 {
                    self.dma_latch(n);
                    if v & 0x3000 == 0 {
                        self.run_dma(n);
                    }
                } else {
                    self.dma[n].control = v;
                }
            }
            0x100..=0x10e => {
                let t = &mut self.timer[(at - 0x100) / 4];
                if at & 2 == 0 {
                    t.reload = v;
                } else {
                    if t.control & 0x80 == 0 && v & 0x80 != 0 {
                        t.counter = t.reload;
                        t.fraction = 0;
                    }
                    t.control = v & 0xc7;
                }
            }
            _ => {}
        }
    }

    fn dma_latch(&mut self, n: usize) {
        let base = 0x0b0 + n * 12;
        let word = |at: usize| self.io16(at) as u32 | (self.io16(at + 2) as u32) << 16;
        let mask = if n == 3 { 0xffff } else { 0x3fff };
        let mut count = self.io16(base + 8) as u32 & mask;
        if count == 0 {
            count = mask + 1;
        }
        self.dma[n] = Dma {
            source: word(base) & 0x0fff_ffff,
            dest: word(base + 4) & 0x0fff_ffff,
            count,
            control: self.io16(base + 10),
        };
    }

    fn run_dma(&mut self, n: usize) {
        let mut d = self.dma[n];
        let timing = d.control >> 12 & 3;
        // Sound FIFO refills move four words to a fixed port.
        let sound = timing == 3 && (n == 1 || n == 2);
        let wide = sound || d.control & 0x400 != 0;
        let size = if wide { 4 } else { 2 };
        let count = if sound { 4 } else { d.count };
        let step = |mode: u16| match mode {
            1 => -size,
            2 => 0,
            _ => size,
        };
        let src_step = if (8..14).contains(&(d.source >> 24)) {
            size
        } else {
            step(d.control >> 7 & 3)
        };
        let dst_mode = if sound { 2 } else { d.control >> 5 & 3 };
        let dst_step = step(dst_mode);
        if d.dest >> 24 == 13 {
            self.save.eeprom_begin(count);
        }
        for _ in 0..count {
            if wide {
                let v = self.read32(d.source & !3);
                self.write32(d.dest & !3, v);
            } else {
                let v = self.read16(d.source & !1);
                self.write16(d.dest & !1, v);
                if d.source >> 24 == 13 {
                    self.save.eeprom_advance();
                }
            }
            d.source = d.source.wrapping_add_signed(src_step);
            d.dest = d.dest.wrapping_add_signed(dst_step);
        }
        if d.dest >> 24 == 13 {
            self.save.eeprom_finish();
        }
        if d.control & 0x4000 != 0 {
            self.iflag |= 0x100 << n;
        }
        // Repeating transfers keep their addresses and reload the count.
        if d.control & 0x200 != 0 && timing != 0 {
            let base = 0x0b0 + n * 12;
            if dst_mode == 3 {
                d.dest =
                    (self.io16(base + 4) as u32 | (self.io16(base + 6) as u32) << 16) & 0x0fff_ffff;
            }
            self.dma[n] = d;
        } else {
            d.control &= !0x8000;
            self.dma[n] = d;
            self.io[0x0bb + n * 12] &= 0x7f;
        }
    }

    fn trigger_dma(&mut self, timing: u16) {
        for n in 0..4 {
            let c = self.dma[n].control;
            if c & 0x8000 != 0 && c >> 12 & 3 == timing {
                self.run_dma(n);
            }
        }
    }

    fn timer_overflow(&mut self, n: usize) {
        if self.timer[n].control & 0x40 != 0 {
            self.iflag |= 8 << n;
        }
        if n < 2 {
            let select = self.io16(0x82);
            for i in 0..2 {
                if (select >> (10 + i * 4)) as usize & 1 != n {
                    continue;
                }
                if !self.fifo[i].data.is_empty() {
                    self.fifo[i].current = self.fifo[i].data.remove(0);
                }
                if self.fifo[i].data.len() <= 16 {
                    let port = 0x0400_00a0 + i as u32 * 4;
                    for ch in 1..3 {
                        let d = self.dma[ch];
                        if d.control & 0xb000 == 0xb000 && d.dest == port {
                            self.run_dma(ch);
                        }
                    }
                }
            }
        }
        if n < 3 && self.timer[n + 1].control & 0x84 == 0x84 {
            self.timer_count(n + 1, 1);
        }
    }

    fn timer_count(&mut self, n: usize, mut ticks: u32) {
        while ticks > 0 {
            let room = 0x1_0000 - self.timer[n].counter as u32;
            if ticks < room {
                self.timer[n].counter += ticks as u16;
                break;
            }
            ticks -= room;
            self.timer[n].counter = self.timer[n].reload;
            self.timer_overflow(n);
        }
    }

    /// Spend the cycles gathered by the CPU and advance everything else.
    #[inline]
    pub(crate) fn settle(&mut self) {
        let mut spent = 0;
        // DMA started by a peripheral adds cycles that must be run as well.
        while self.cycles > spent {
            let n = self.cycles - spent;
            spent = self.cycles;
            self.advance(n);
        }
        self.cycles = 0;
    }

    fn advance(&mut self, n: u32) {
        self.total += n as u64;
        for i in 0..4 {
            let c = self.timer[i].control;
            if c & 0x80 != 0 && (i == 0 || c & 4 == 0) {
                let shift = [0, 6, 8, 10][(c & 3) as usize];
                let t = &mut self.timer[i];
                t.fraction += n;
                let ticks = t.fraction >> shift;
                t.fraction &= (1 << shift) - 1;
                if ticks != 0 {
                    self.timer_count(i, ticks);
                }
            }
        }
        self.sample_clock += n * SAMPLE_RATE / 16;
        while self.sample_clock >= CLOCK / 16 {
            self.sample_clock -= CLOCK / 16;
            self.sample();
        }
        self.line_cycle += n;
        if !self.hblank && self.line_cycle >= HDRAW {
            self.hblank = true;
            if self.line < 160 {
                self.ppu.render_line(self.line as usize, &self.io);
                self.trigger_dma(2);
            }
            if self.io[4] & 0x10 != 0 {
                self.iflag |= IRQ_HBLANK;
            }
        }
        if self.line_cycle >= LINE {
            self.line_cycle -= LINE;
            self.hblank = false;
            self.line = if self.line == 227 { 0 } else { self.line + 1 };
            if self.line == 160 {
                self.frames += 1;
                self.ppu.present(&self.io);
                if self.io[4] & 8 != 0 {
                    self.iflag |= IRQ_VBLANK;
                }
                self.trigger_dma(1);
            }
            if self.line == self.io[5] as u16 && self.io[4] & 0x20 != 0 {
                self.iflag |= IRQ_VCOUNT;
            }
        }
    }

    /// Mix the two DirectSound channels into one stereo sample.
    fn sample(&mut self) {
        let control = self.io16(0x82);
        let mut out = [0.0f32; 2];
        if self.io[0x84] & 0x80 != 0 {
            for (i, f) in self.fifo.iter().enumerate() {
                let volume = if control & (4 << i) != 0 { 1.0 } else { 0.5 };
                let v = f.current as f32 / 128.0 * volume * 0.6;
                if control & (0x200 << (i * 4)) != 0 {
                    out[0] += v;
                }
                if control & (0x100 << (i * 4)) != 0 {
                    out[1] += v;
                }
            }
        }
        // Remove the constant offset that a held sample would leave behind.
        for side in 0..2 {
            let filtered = out[side] - self.filter[side] + 0.999 * self.filter[side + 2];
            self.filter[side] = out[side];
            self.filter[side + 2] = filtered;
            if self.samples.len() < 16_384 {
                self.samples.push(filtered.clamp(-1.0, 1.0));
            }
        }
    }

    /// Jump close to the next event while the CPU sleeps.
    pub(crate) fn idle(&mut self) {
        let next = if self.hblank { LINE } else { HDRAW };
        let mut n = next.saturating_sub(self.line_cycle).max(1);
        for i in 0..4 {
            let c = self.timer[i].control;
            if c & 0x80 != 0 && c & 0x40 != 0 && (i == 0 || c & 4 == 0) {
                let shift = [0, 6, 8, 10][(c & 3) as usize];
                let left = (0x1_0000 - self.timer[i].counter as u32) << shift;
                n = n.min(left.saturating_sub(self.timer[i].fraction).max(1));
            }
        }
        self.cycles += n.min(64);
    }
}

#[inline]
fn le16(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([data[at], data[at + 1]])
}

/// 96 KiB of VRAM appear in a 128 KiB window with the last 32 KiB repeated.
#[inline]
fn vram_index(addr: u32) -> usize {
    let at = addr as usize & 0x1_ffff;
    if at >= 0x1_8000 {
        at - 0x8000
    } else {
        at
    }
}
