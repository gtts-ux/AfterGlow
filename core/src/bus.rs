use crate::{apu::Apu, cartridge::Cartridge, ppu::Ppu};
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
struct Timer {
    div: u16,
    tima: u8,
    tma: u8,
    tac: u8,
    overflow: bool,
    reloaded: bool,
}
impl Timer {
    #[inline]
    fn signal(&self) -> bool {
        self.tac & 4 != 0 && self.div & [512, 8, 32, 128][(self.tac & 3) as usize] != 0
    }
    #[inline]
    fn edge(&mut self, was: bool) {
        if was && !self.signal() {
            self.tima = self.tima.wrapping_add(1);
            self.overflow = self.tima == 0;
        }
    }
    #[inline]
    fn set_div(&mut self, v: u16, apu: &mut Apu, apu_bit: u16) {
        let old = self.signal();
        if self.div & !v & apu_bit != 0 {
            apu.div_fall()
        }
        self.div = v;
        self.edge(old);
    }
    // Register writes and divider edges are M-cycle aligned. TIMA has a
    // cancellable overflow cycle followed by a write-protected reload cycle.
    #[inline]
    fn advance(&mut self, iflag: &mut u8, apu: &mut Apu, tac: Option<u8>, apu_bit: u16) {
        self.reloaded = self.overflow;
        if self.overflow {
            self.overflow = false;
            self.tima = self.tma;
            *iflag |= 4
        }
        // TAC gates the *old* divider level before its next increment.
        // Fall-through on this write can start a fresh overflow, which
        // must not be reloaded until the following M-cycle.
        if let Some(v) = tac {
            self.set_tac(v);
        }
        self.set_div(self.div.wrapping_add(4), apu, apu_bit);
    }

    // The serial clock edge precedes the CPU-visible DIV transition
    // by one M-cycle. Its half-period is 256 T-cycles, so SC writes
    // can restart the bit counter without resetting the source clock.
    #[inline]
    fn serial_counter(&self) -> u8 {
        (self.div as u8).wrapping_add(4)
    }

    fn set_tac(&mut self, v: u8) {
        let old = self.signal();
        self.tac = v & 7;
        self.edge(old);
    }
}
#[derive(Clone, Serialize, Deserialize, Default)]
struct Serial {
    sb: u8,
    sc: u8,
    count: u8,
    shifted: u8,
    half_clock: bool,
}
#[derive(Clone, Serialize, Deserialize)]
struct Dma {
    reg: u8,
    next: u8,
    page: u8,
    pos: u8,
    byte: u8,
}

/// Speed switch, work RAM banking and VRAM DMA of the Game Boy Color.
#[derive(Clone, Serialize, Deserialize, Default)]
pub(crate) struct Color {
    svbk: u8,
    armed: bool,
    double: bool,
    apu_half: bool,
    infrared: u8,
    source: u16,
    target: u16,
    /// Remaining 16-byte blocks, minus one.
    blocks: u8,
    hblank_dma: bool,
    general_dma: bool,
    block_due: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Bus {
    pub cart: Cartridge,
    pub ppu: Ppu,
    pub apu: Apu,
    pub ticks: u64,
    pub iflag: u8,
    pub ie: u8,
    #[serde(skip)]
    pub serial_out: Vec<u8>,
    pub(crate) wram: Vec<u8>,
    pub(crate) hram: Vec<u8>,
    pub(crate) buttons: u8,
    pub(crate) select: u8,
    timer: Timer,
    serial: Serial,
    dma: Dma,
    #[serde(skip)]
    pub(crate) color: Option<Color>,
}
impl Default for Bus {
    fn default() -> Self {
        Self {
            cart: Cartridge::default(),
            ppu: Ppu::default(),
            apu: Apu::default(),
            ticks: 0,
            iflag: 1,
            ie: 0,
            serial_out: Vec::new(),
            wram: vec![0; 8192],
            hram: vec![0; 127],
            buttons: 0,
            select: 0,
            timer: Timer {
                div: 0xabc8,
                tima: 0,
                tma: 0,
                tac: 0,
                overflow: false,
                reloaded: false,
            },
            serial: Serial::default(),
            dma: Dma {
                reg: 0xff,
                next: 0,
                page: 0,
                pos: 160,
                byte: 0xff,
            },
            color: None,
        }
    }
}
impl Bus {
    pub(crate) fn with_cart(cart: Cartridge) -> Self {
        if cart.rom[0x143] & 0x80 == 0 {
            return Self {
                ppu: Ppu::after_boot(&cart.rom),
                cart,
                ..Self::default()
            };
        }
        Self {
            ppu: Ppu::after_color_boot(),
            cart,
            wram: vec![0; 0x8000],
            color: Some(Color {
                blocks: 0x7f,
                ..Color::default()
            }),
            ..Self::default()
        }
    }
    /// True when this cartridge runs on Game Boy Color hardware.
    pub fn is_color(&self) -> bool {
        self.color.is_some()
    }
    #[inline]
    fn double_speed(&self) -> bool {
        self.color.as_ref().is_some_and(|c| c.double)
    }
    #[inline]
    fn apu_bit(&self) -> u16 {
        if self.double_speed() {
            0x2000
        } else {
            0x1000
        }
    }
    #[inline]
    fn wram_index(&self, addr: u16) -> usize {
        let at = addr as usize & 0x1fff;
        match &self.color {
            Some(c) if at >= 0x1000 => (c.svbk.max(1) as usize) * 0x1000 + (at - 0x1000),
            _ => at,
        }
    }
    /// STOP with KEY1 armed changes CPU speed instead of stopping.
    pub(crate) fn switch_speed(&mut self) -> bool {
        if !self.color.as_ref().is_some_and(|c| c.armed) {
            return false;
        }
        for _ in 0..2050 {
            self.idle();
        }
        self.reset_div();
        if let Some(c) = &mut self.color {
            c.armed = false;
            c.double = !c.double;
        }
        true
    }
    /// Run any VRAM DMA that is due. The CPU is stalled while it copies.
    #[inline]
    pub(crate) fn run_vram_dma(&mut self) {
        if self
            .color
            .as_ref()
            .is_some_and(|c| c.block_due || c.general_dma)
        {
            self.vram_dma();
        }
    }
    fn vram_dma(&mut self) {
        loop {
            let Some(c) = &self.color else { return };
            let (source, target) = (c.source, c.target);
            for i in 0..16 {
                let from = source.wrapping_add(i);
                let byte = if (0x8000..0xa000).contains(&from) {
                    0xff
                } else {
                    self.mapped_read(from)
                };
                let at = self.ppu.vram_index(target.wrapping_add(i));
                self.ppu.vram[at] = byte;
            }
            for _ in 0..if self.double_speed() { 16 } else { 8 } {
                self.idle();
            }
            let Some(c) = &mut self.color else { return };
            c.source = c.source.wrapping_add(16);
            c.target = (c.target + 16) & 0x1fff;
            c.block_due = false;
            if c.blocks == 0 {
                c.blocks = 0x7f;
                c.hblank_dma = false;
                c.general_dma = false;
                return;
            }
            c.blocks -= 1;
            if !c.general_dma {
                return;
            }
        }
    }
    fn color_read(&self, addr: u16) -> u8 {
        let Some(c) = &self.color else { return 0xff };
        match addr {
            0xff4d => (c.double as u8) << 7 | 0x7e | c.armed as u8,
            0xff55 => {
                let idle = !(c.hblank_dma || c.general_dma);
                (idle as u8) << 7 | c.blocks
            }
            0xff56 => 0x3e | c.infrared,
            0xff70 => 0xf8 | c.svbk,
            _ => 0xff,
        }
    }
    fn color_write(&mut self, addr: u16, v: u8) {
        let in_hblank = self.ppu.mode == 0;
        let Some(c) = &mut self.color else { return };
        match addr {
            0xff4d => c.armed = v & 1 != 0,
            0xff51 => c.source = (c.source & 0x00ff) | (v as u16) << 8,
            0xff52 => c.source = (c.source & 0xff00) | (v & 0xf0) as u16,
            0xff53 => c.target = (c.target & 0x00ff) | ((v & 0x1f) as u16) << 8,
            0xff54 => c.target = (c.target & 0x1f00) | (v & 0xf0) as u16,
            0xff55 => {
                if c.hblank_dma && v & 0x80 == 0 {
                    c.hblank_dma = false;
                    c.block_due = false;
                } else {
                    c.blocks = v & 0x7f;
                    c.hblank_dma = v & 0x80 != 0;
                    c.general_dma = !c.hblank_dma;
                    c.block_due = c.hblank_dma && in_hblank;
                }
            }
            0xff56 => c.infrared = v & 0xc1,
            0xff70 => c.svbk = v & 7,
            _ => {}
        }
    }
    pub(crate) fn valid_sizes(&self) -> bool {
        let color = self.color.as_ref();
        self.wram.len() == if color.is_some() { 0x8000 } else { 0x2000 }
            && color.is_some() == self.ppu.color.is_some()
            && color.is_none_or(|c| c.svbk < 8 && c.blocks < 128 && c.target < 0x2000)
            && self.hram.len() == 127
            && self.ppu.valid()
            && self.serial.count < 8
            && self.serial.sc & !0x81 == 0
            && self.timer.tac <= 7
            && self.timer.div & 3 == 0
            && self.dma.next <= 2
            && self.dma.pos <= 160
            && self.dma.page < 0xe0
            && self.select & !0x30 == 0
            && self.ticks & if color.is_some() { 1 } else { 3 } == 0
    }
    #[inline]
    pub fn pending(&self) -> u8 {
        self.iflag & self.ie & 31
    }
    fn joy(&self) -> u8 {
        let mut pressed = 0;
        if self.select & 0x10 == 0 {
            pressed |= self.buttons & 15
        }
        if self.select & 0x20 == 0 {
            pressed |= self.buttons >> 4
        }
        (0xcf | self.select) & !pressed
    }
    /// Active high, least significant first: Right Left Up Down A B Select Start.
    pub fn set_keys(&mut self, mask: u8) {
        let old = self.joy();
        self.buttons = mask;
        if old & !self.joy() & 15 != 0 {
            self.iflag |= 16
        }
    }
    pub fn stop_wake(&self) -> bool {
        self.joy() & 15 != 15
    }
    pub fn stop(&mut self) {
        self.reset_div();
    }

    fn reset_div(&mut self) {
        if self.timer.serial_counter() & 0x80 != 0 {
            self.serial_edge();
        }
        let apu_bit = self.apu_bit();
        self.timer.set_div(0, &mut self.apu, apu_bit);
    }
    pub fn stopped_idle(&mut self) {
        self.ticks += 4;
        for _ in 0..4 {
            self.cart.tick()
        }
    }
    /// Exchange one bit with an external clock master. An idle line floats high.
    pub fn serial_clock(&mut self, incoming: bool) -> bool {
        if self.serial.sc & 0x81 == 0x80 {
            self.shift(incoming)
        } else {
            true
        }
    }
    fn shift(&mut self, incoming: bool) -> bool {
        let s = &mut self.serial;
        let bit = s.sb >> 7;
        s.shifted = (s.shifted << 1) | bit;
        s.sb = (s.sb << 1) | incoming as u8;
        s.count += 1;
        if s.count == 8 {
            s.sc &= !128;
            self.iflag |= 8;
            self.serial_out.push(s.shifted);
            s.count = 0;
        }
        bit != 0
    }
    #[inline]
    pub fn idle(&mut self) {
        self.cycle(None);
    }
    #[inline]
    fn cycle(&mut self, tac: Option<u8>) {
        // `ticks` counts LCD dots. At double speed one CPU M-cycle is two.
        let double = self.double_speed();
        let dots = if double { 2 } else { 4 };
        self.ticks += dots;
        let apu_bit = self.apu_bit();
        self.timer
            .advance(&mut self.iflag, &mut self.apu, tac, apu_bit);
        if self.timer.serial_counter() == 0 {
            self.serial_edge();
        }
        if self.dma.next != 0 || self.ppu.dma_active {
            self.dma_cycle()
        }
        for _ in 0..dots {
            self.cart.tick();
            self.ppu.tick(&mut self.iflag);
        }
        let mut sound = true;
        if let Some(c) = &mut self.color {
            if let Some(p) = &mut self.ppu.color {
                if std::mem::take(&mut p.hblank) && c.hblank_dma {
                    c.block_due = true;
                }
            }
            if double {
                c.apu_half = !c.apu_half;
                sound = !c.apu_half;
            }
        }
        if sound {
            self.apu.machine_cycle();
        }
    }
    fn serial_edge(&mut self) {
        if self.serial.sc == 0x81 {
            self.serial.half_clock = !self.serial.half_clock;
            if !self.serial.half_clock {
                self.shift(true);
            }
        }
    }

    fn dma_cycle(&mut self) {
        if self.dma.next > 0 {
            self.dma.next -= 1;
            if self.dma.next == 0 {
                self.dma.page = self.dma.reg;
                if self.dma.page >= 0xe0 {
                    self.dma.page -= 0x20
                }
                self.dma.pos = 0;
            }
        }
        self.ppu.dma_active = self.dma.pos < 160;
        if self.ppu.dma_active {
            let at = self.dma.pos;
            let src = (self.dma.page as u16) << 8 | at as u16;
            self.dma.byte = self.mapped_read(src);
            self.ppu.oam[at as usize] = self.dma.byte;
            self.dma.pos += 1;
        }
    }
    fn conflict(&self, addr: u16) -> bool {
        if !self.ppu.dma_active || addr >= 0xff00 {
            return false;
        }
        if addr >= 0xfe00 {
            return true;
        }
        (0x8000..0xa000).contains(&addr) == (0x80..0xa0).contains(&self.dma.page)
    }
    #[inline]
    pub fn read(&mut self, addr: u16) -> u8 {
        self.cpu_read(addr, false)
    }
    #[inline]
    pub(crate) fn read_idu(&mut self, addr: u16) -> u8 {
        self.cpu_read(addr, true)
    }
    #[inline]
    pub(crate) fn idle_idu(&mut self, addr: u16) {
        self.idle();
        if addr >> 8 == 0xfe {
            self.ppu.corrupt_oam(false, true);
        }
    }
    #[inline]
    fn cpu_read(&mut self, addr: u16, idu: bool) -> u8 {
        self.idle();
        if addr >> 8 == 0xfe {
            self.ppu.corrupt_oam(true, idu);
        }
        if self.conflict(addr) {
            return if addr >= 0xfe00 { 0xff } else { self.dma.byte };
        }
        self.mapped_read(addr)
    }
    #[inline]
    pub fn write(&mut self, addr: u16, v: u8) {
        if addr == 0xff07 {
            self.cycle(Some(v));
            return;
        }
        self.idle();
        if addr >> 8 == 0xfe {
            self.ppu.corrupt_oam(false, false);
        }
        if !self.conflict(addr) {
            self.mapped_write(addr, v)
        }
    }
    /// Debugger access bypasses CPU display lockouts and consumes no clocks.
    pub fn peek(&self, addr: u16) -> u8 {
        match addr {
            0x8000..=0x9fff => self.ppu.vram[self.ppu.vram_index(addr)],
            0xfe00..=0xfe9f => self.ppu.oam[addr as usize - 0xfe00],
            _ => self.mapped_read(addr),
        }
    }
    pub fn poke(&mut self, addr: u16, v: u8) {
        match addr {
            0x8000..=0x9fff => {
                let at = self.ppu.vram_index(addr);
                self.ppu.vram[at] = v
            }
            0xfe00..=0xfe9f => self.ppu.oam[addr as usize - 0xfe00] = v,
            _ => self.mapped_write(addr, v),
        }
    }
    fn mapped_read(&self, addr: u16) -> u8 {
        match addr {
            0..=0x7fff | 0xa000..=0xbfff => self.cart.read(addr),
            0xc000..=0xfdff => self.wram[self.wram_index(addr)],
            0xfea0..=0xfeff => {
                if self.ppu.read(0xff41) & 2 != 0 {
                    0xff
                } else {
                    0
                }
            }
            0xff00 => self.joy(),
            0xff01 => self.serial.sb,
            0xff02 => self.serial.sc | 0x7e,
            0xff04 => (self.timer.div >> 8) as u8,
            0xff05 => self.timer.tima,
            0xff06 => self.timer.tma,
            0xff07 => self.timer.tac | 0xf8,
            0xff0f => self.iflag | 0xe0,
            0xff10..=0xff3f => self.apu.read(addr),
            0xff46 => self.dma.reg,
            0x8000..=0x9fff | 0xfe00..=0xfe9f | 0xff40..=0xff4b | 0xff4f | 0xff68..=0xff6b => {
                self.ppu.read(addr)
            }
            0xff4d | 0xff51..=0xff56 | 0xff70 => self.color_read(addr),
            0xff80..=0xfffe => self.hram[addr as usize - 0xff80],
            0xffff => self.ie,
            _ => 0xff,
        }
    }
    fn mapped_write(&mut self, addr: u16, v: u8) {
        match addr {
            0..=0x7fff | 0xa000..=0xbfff => self.cart.write(addr, v),
            0xc000..=0xfdff => {
                let at = self.wram_index(addr);
                self.wram[at] = v
            }
            0xff00 => {
                let old = self.joy();
                self.select = v & 0x30;
                if old & !self.joy() & 15 != 0 {
                    self.iflag |= 16
                }
            }
            0xff01 => self.serial.sb = v,
            0xff02 => {
                self.serial.sc = v & 0x81;
                self.serial.count = 0;
                self.serial.half_clock = false;
                self.serial.shifted = 0;
            }
            0xff04 => self.reset_div(),
            0xff05 => {
                if !self.timer.reloaded {
                    self.timer.tima = v;
                    self.timer.overflow = false;
                }
            }
            0xff06 => {
                self.timer.tma = v;
                if self.timer.reloaded {
                    self.timer.tima = v
                }
            }
            0xff07 => self.timer.set_tac(v),
            0xff0f => self.iflag = v & 31,
            0xff26 => self
                .apu
                .power_write(v, self.timer.div & self.apu_bit() != 0),
            0xff10..=0xff3f => self.apu.write(addr, v),
            0xff46 => {
                self.dma.reg = v;
                self.dma.next = 2;
            }
            0x8000..=0x9fff | 0xfe00..=0xfe9f | 0xff40..=0xff4b | 0xff4f | 0xff68..=0xff6b => {
                self.ppu.write(addr, v, &mut self.iflag)
            }
            0xff4d | 0xff51..=0xff56 | 0xff70 => self.color_write(addr, v),
            0xff80..=0xfffe => self.hram[addr as usize - 0xff80] = v,
            0xffff => self.ie = v,
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn div_and_tac_falling_edge() {
        let mut b = Bus::default();
        b.poke(0xff04, 0);
        b.poke(0xff07, 5);
        for _ in 0..2 {
            b.idle()
        }
        b.poke(0xff04, 0);
        assert_eq!(b.peek(0xff05), 1);
        for _ in 0..2 {
            b.idle()
        }
        b.poke(0xff07, 0);
        assert_eq!(b.peek(0xff05), 2);
    }
    #[test]
    fn tac_samples_pre_increment_divider_and_defers_reload() {
        let mut b = Bus::default();
        b.poke(0xff04, 0);
        b.poke(0xff07, 5);
        b.idle(); // DIV = 4, bit 3 is still clear
        b.write(0xff07, 0); // disable just before rising edge
        assert_eq!(b.peek(0xff05), 0);
        b.poke(0xff07, 5);
        b.poke(0xff05, 0xff);
        b.poke(0xff06, 0x42);
        b.write(0xff07, 0); // disable while bit 3 is high
        assert_eq!(b.peek(0xff05), 0);
        assert_eq!(b.iflag & 4, 0);
        b.idle();
        assert_eq!(b.peek(0xff05), 0x42);
        assert_eq!(b.iflag & 4, 4);
    }

    #[test]
    fn serial_transfer_phase_and_restart() {
        // After boot, the first half-period ends 52 T-cycles in.
        // Starting SC just after it moves completion by 64 M-cycles.
        for (start, end) in [(0, 973), (12, 973), (13, 1037), (26, 1037)] {
            let mut b = Bus::default();
            for _ in 0..start {
                b.idle();
            }
            b.poke(0xff01, 0x3c);
            b.poke(0xff02, 0x81);
            for _ in start..end - 1 {
                b.idle();
            }
            assert_eq!(b.iflag & 8, 0);
            b.idle();
            assert_eq!(b.iflag & 8, 8);
            assert_eq!(b.serial_out, [0x3c]);
        }
        let mut b = Bus::default();
        b.poke(0xff02, 0x81);
        for _ in 0..13 {
            b.idle();
        }
        b.poke(0xff02, 0x81);
        for _ in 0..64 {
            b.idle();
        }
        assert_eq!(b.peek(0xff01), 0); // only one half-period since restart
        for _ in 0..64 {
            b.idle();
        }
        assert_eq!(b.peek(0xff01), 1);
    }

    #[test]
    fn serial_resets_on_div_falling_edges() {
        let mut b = Bus::default();
        b.poke(0xff02, 0x81);
        b.poke(0xff04, 0); // bit 7 high after boot
        b.poke(0xff04, 0); // already low
        assert_eq!(b.peek(0xff01), 0);
        for _ in 0..32 {
            b.idle();
        }
        b.poke(0xff04, 0);
        assert_eq!(b.peek(0xff01), 1);
    }

    #[test]
    fn reload_collisions() {
        let mut b = Bus::default();
        b.poke(0xff04, 0);
        b.poke(0xff07, 5);
        b.poke(0xff05, 255);
        b.poke(0xff06, 20);
        for _ in 0..4 {
            b.idle()
        }
        assert_eq!(b.peek(0xff05), 0);
        assert_eq!(b.iflag & 4, 0);
        let mut cancelled = b.clone();
        cancelled.poke(0xff05, 7);
        cancelled.idle();
        assert_eq!(cancelled.peek(0xff05), 7);
        assert_eq!(cancelled.iflag & 4, 0);
        b.write(0xff05, 6);
        assert_eq!(b.peek(0xff05), 20);
        assert_eq!(b.iflag & 4, 4);
        b.poke(0xff06, 33);
        assert_eq!(b.peek(0xff05), 33);
    }
    #[test]
    fn dma_latency_echo_and_lockout() {
        let mut b = Bus::default();
        b.poke(0xff40, 0);
        for i in 0..160 {
            b.poke(0xe000 + i, 1 + i as u8)
        }
        assert_eq!(b.peek(0xc023), 36);
        b.write(0xff46, 0xc0);
        assert_eq!(b.read(0xfe00), 0);
        assert_eq!(b.read(0xfe00), 255);
        assert_eq!(b.peek(0xfe00), 1);
        b.write(0xff80, 32);
        assert_eq!(b.read(0xff80), 32);
        for _ in 3..160 {
            b.idle()
        }
        assert_eq!(b.read(0xfe9f), 160);
    }
    #[test]
    fn joypad_selection_and_edges() {
        let mut b = Bus::default();
        b.poke(0xff00, 0x30);
        b.set_keys(1 | 32);
        assert_eq!(b.iflag & 16, 0);
        b.poke(0xff00, 0x20);
        assert_eq!(b.iflag & 16, 16);
        assert_eq!(b.peek(0xff00), 0xee);
        b.iflag = 0;
        b.set_keys(1);
        assert_eq!(b.iflag, 0);
        b.poke(0xff00, 0);
        b.set_keys(33);
        assert_eq!(b.peek(0xff00), 0xcc);
        assert_eq!(b.iflag, 16);
    }
    #[test]
    fn internal_and_external_serial() {
        let mut b = Bus::default();
        b.poke(0xff01, 0x41);
        b.poke(0xff02, 0x81);
        for _ in 0..1024 {
            b.idle()
        }
        assert_eq!(b.serial_out, b"A");
        assert_eq!(b.peek(0xff01), 255);
        assert_eq!(b.peek(0xff02), 0x7f);
        assert_eq!(b.iflag & 8, 8);
        b.poke(0xff02, 0x80);
        for i in (0..8).rev() {
            assert!(b.serial_clock((0x85 >> i) & 1 != 0));
        }
        assert_eq!(b.peek(0xff01), 0x85);
    }
}
