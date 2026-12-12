//! Sharp SM83. Each bus read, write and idle consumes exactly one M-cycle.
//! The instruction boundary is immediately before the opcode fetch.

use crate::Bus;
use serde::{Deserialize, Serialize};

#[path = "disasm.rs"]
mod disasm;
pub use disasm::disassemble_bytes;

/// Return assembly and the next sequential address (ignores branch outcomes).
pub fn disassemble(bus: &Bus, pc: u16) -> (String, u16) {
    let bytes = [
        bus.peek(pc),
        bus.peek(pc.wrapping_add(1)),
        bus.peek(pc.wrapping_add(2)),
    ];
    disassemble_bytes(pc, bytes)
}

const Z: u8 = 0x80;
const N: u8 = 0x40;
const H: u8 = 0x20;
const C: u8 = 0x10;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Cpu {
    pub a: u8,
    pub f: u8,
    pub b: u8,
    pub c: u8,
    pub d: u8,
    pub e: u8,
    pub h: u8,
    pub l: u8,
    pub sp: u16,
    pub pc: u16,
    pub ime: bool,
    pub halted: bool,
    pub stopped: bool,
    pub locked: bool,
    enable_pending: bool,
    halt_bug: bool,
}

impl Default for Cpu {
    fn default() -> Self {
        Self {
            a: 1,
            f: 0xb0,
            b: 0,
            c: 0x13,
            d: 0,
            e: 0xd8,
            h: 1,
            l: 0x4d,
            sp: 0xfffe,
            pc: 0x100,
            ime: false,
            halted: false,
            stopped: false,
            locked: false,
            enable_pending: false,
            halt_bug: false,
        }
    }
}

impl Cpu {
    /// Invariants shared by normal execution and restored snapshots.
    pub fn valid(&self) -> bool {
        self.f & 0x0f == 0
            && (self.halted as u8 + self.stopped as u8 + self.locked as u8) <= 1
            && (!self.halt_bug || !(self.halted || self.stopped || self.locked))
    }

    pub fn af(&self) -> u16 {
        u16::from_be_bytes([self.a, self.f])
    }
    pub fn bc(&self) -> u16 {
        u16::from_be_bytes([self.b, self.c])
    }
    pub fn de(&self) -> u16 {
        u16::from_be_bytes([self.d, self.e])
    }
    pub fn hl(&self) -> u16 {
        u16::from_be_bytes([self.h, self.l])
    }

    fn pair(&self, n: u8) -> u16 {
        match n {
            0 => self.bc(),
            1 => self.de(),
            2 => self.hl(),
            _ => self.sp,
        }
    }

    fn set_pair(&mut self, n: u8, value: u16) {
        match n {
            0 => [self.b, self.c] = value.to_be_bytes(),
            1 => [self.d, self.e] = value.to_be_bytes(),
            2 => [self.h, self.l] = value.to_be_bytes(),
            _ => self.sp = value,
        }
    }

    fn read8(&self, bus: &mut Bus, idx: u8) -> u8 {
        match idx {
            0 => self.b,
            1 => self.c,
            2 => self.d,
            3 => self.e,
            4 => self.h,
            5 => self.l,
            6 => bus.read(self.hl()),
            _ => self.a,
        }
    }

    fn write8(&mut self, bus: &mut Bus, idx: u8, value: u8) {
        match idx {
            0 => self.b = value,
            1 => self.c = value,
            2 => self.d = value,
            3 => self.e = value,
            4 => self.h = value,
            5 => self.l = value,
            6 => bus.write(self.hl(), value),
            _ => self.a = value,
        }
    }

    fn next8(&mut self, bus: &mut Bus) -> u8 {
        let v = bus.read_idu(self.pc);
        self.pc = self.pc.wrapping_add(1);
        v
    }

    fn next16(&mut self, bus: &mut Bus) -> u16 {
        u16::from_le_bytes([self.next8(bus), self.next8(bus)])
    }

    fn push_byte(&mut self, bus: &mut Bus, value: u8) {
        self.sp = self.sp.wrapping_sub(1);
        bus.write(self.sp, value);
    }

    fn push(&mut self, bus: &mut Bus, value: u16) {
        let [hi, lo] = value.to_be_bytes();
        bus.idle_idu(self.sp);
        self.push_byte(bus, hi);
        self.push_byte(bus, lo);
    }

    fn pop(&mut self, bus: &mut Bus) -> u16 {
        let lo = bus.read_idu(self.sp);
        self.sp = self.sp.wrapping_add(1);
        let hi = bus.read(self.sp);
        self.sp = self.sp.wrapping_add(1);
        u16::from_le_bytes([lo, hi])
    }

    fn interrupt(&mut self, bus: &mut Bus) {
        self.ime = false;
        self.enable_pending = false;
        // EI followed by a bugged HALT suppresses the increment of the
        // discarded opcode fetch, so RETI will return to the HALT.
        let ret = self.pc.wrapping_sub(self.halt_bug as u16);
        self.halt_bug = false;
        let [hi, lo] = ret.to_be_bytes();
        bus.idle();
        bus.idle_idu(self.sp);
        self.push_byte(bus, hi);
        // If SP wrapped to FFFF the upper byte just changed IE. A write to
        // IE on the low byte, by contrast, arrives too late to cancel entry.
        let pending = bus.pending();
        if pending == 0 {
            self.pc = 0;
        } else {
            let bit = pending.trailing_zeros();
            bus.iflag &= !(1 << bit);
            self.pc = 0x40 + 8 * bit as u16;
        }
        self.push_byte(bus, lo);
        bus.idle();
    }

    fn condition(&self, cc: u8) -> bool {
        let mask = if cc & 2 == 0 { Z } else { C };
        (self.f & mask != 0) == (cc & 1 != 0)
    }

    fn flags(&mut self, value: u8, subtract: bool, half: bool, carry: bool) {
        self.f =
            ((value == 0) as u8 * Z) | (subtract as u8 * N) | (half as u8 * H) | (carry as u8 * C);
    }

    fn alu(&mut self, op: u8, v: u8) {
        let a = self.a;
        let carry = (self.f & C != 0) as u8;
        match op {
            0 | 1 => {
                // ADD / ADC
                let extra = if op == 1 { carry } else { 0 };
                let sum = a as u16 + v as u16 + extra as u16;
                self.a = sum as u8;
                self.flags(self.a, false, (a & 15) + (v & 15) + extra > 15, sum > 255);
            }
            2 | 3 | 7 => {
                // SUB / SBC / CP
                let extra = if op == 3 { carry } else { 0 };
                let diff = a.wrapping_sub(v).wrapping_sub(extra);
                self.flags(
                    diff,
                    true,
                    (a & 15) < (v & 15) + extra,
                    (a as u16) < v as u16 + extra as u16,
                );
                if op != 7 {
                    self.a = diff;
                }
            }
            _ => {
                // AND / XOR / OR
                self.a = match op {
                    4 => a & v,
                    5 => a ^ v,
                    _ => a | v,
                };
                self.flags(self.a, false, op == 4, false);
            }
        }
    }

    fn daa(&mut self) {
        let subtract = self.f & N != 0;
        let high = self.f & C != 0 || (!subtract && self.a > 0x99);
        let low = self.f & H != 0 || (!subtract && self.a & 15 > 9);
        let correction = (high as u8 * 0x60) | (low as u8 * 6);
        self.a = if subtract {
            self.a.wrapping_sub(correction)
        } else {
            self.a.wrapping_add(correction)
        };
        self.flags(self.a, subtract, false, high);
    }

    fn add_sp(&mut self, offset: u8) -> u16 {
        // The flags come from the low-byte add, before sign extension.
        let sp = self.sp as u8;
        self.f =
            (((sp & 15) + (offset & 15) > 15) as u8 * H) | (sp.overflowing_add(offset).1 as u8 * C);
        self.sp.wrapping_add_signed(offset as i8 as i16)
    }

    fn shift(&mut self, op: u8, v: u8) -> u8 {
        let cin = (self.f & C != 0) as u8;
        let (value, carry) = match op {
            0 => (v.rotate_left(1), v & 0x80),   // RLC
            1 => (v.rotate_right(1), v & 1),     // RRC
            2 => ((v << 1) | cin, v & 0x80),     // RL
            3 => ((v >> 1) | (cin << 7), v & 1), // RR
            4 => (v << 1, v & 0x80),             // SLA
            5 => ((v >> 1) | (v & 0x80), v & 1), // SRA
            6 => (v.rotate_left(4), 0),          // SWAP
            _ => (v >> 1, v & 1),                // SRL
        };
        self.flags(value, false, false, carry != 0);
        value
    }

    fn extended(&mut self, bus: &mut Bus, op: u8) {
        let reg = op & 7;
        let y = (op >> 3) & 7;
        let v = self.read8(bus, reg);
        let result = match op >> 6 {
            0 => self.shift(y, v),
            1 => {
                // BIT is read-only, including BIT n,(HL).
                self.flags(v & (1 << y), false, true, self.f & C != 0);
                return;
            }
            2 => v & !(1 << y),
            _ => v | (1 << y),
        };
        self.write8(bus, reg, result);
    }

    /// Retire one instruction, dispatch an interrupt, or poll a suspended CPU
    /// for one M-cycle. A locked CPU cannot be awakened by interrupts.
    pub fn step(&mut self, bus: &mut Bus) {
        if self.locked {
            bus.idle();
            return;
        }
        if self.stopped {
            if !bus.stop_wake() {
                bus.stopped_idle();
                return;
            }
            self.stopped = false;
            bus.idle();
            return;
        }
        if self.halted || self.ime {
            if bus.pending() != 0 {
                self.halted = false;
                if self.ime {
                    self.interrupt(bus);
                    return;
                }
            } else if self.halted {
                bus.idle();
                return;
            }
        }
        bus.run_vram_dma();
        let op = if self.halt_bug {
            self.halt_bug = false;
            bus.read(self.pc)
        } else {
            self.next8(bus)
        };
        let enable = std::mem::take(&mut self.enable_pending);
        self.execute(bus, op);
        // A second EI cannot postpone the first. DI cancels both.
        if enable && op != 0xf3 {
            self.ime = true;
        }
    }

    fn execute(&mut self, bus: &mut Bus, op: u8) {
        let y = (op >> 3) & 7;
        let z = op & 7;
        let p = y >> 1;
        match op {
            0x00 => {}
            0x08 => {
                let addr = self.next16(bus);
                let [lo, hi] = self.sp.to_le_bytes();
                bus.write(addr, lo);
                bus.write(addr.wrapping_add(1), hi);
            }
            0x10 => {
                if bus.switch_speed() {
                    self.pc = self.pc.wrapping_add(1);
                    return;
                }
                let pending = bus.pending() != 0;
                let wake = bus.stop_wake();
                if !pending {
                    self.pc = self.pc.wrapping_add(1);
                }
                if !wake {
                    bus.stop();
                    self.stopped = true;
                } else if !pending {
                    self.halted = true;
                }
            }
            0x18 | 0x20 | 0x28 | 0x30 | 0x38 => {
                let rel = self.next8(bus) as i8;
                if op == 0x18 || self.condition(y) {
                    bus.idle();
                    self.pc = self.pc.wrapping_add_signed(rel as i16);
                }
            }
            0x01 | 0x11 | 0x21 | 0x31 => {
                let v = self.next16(bus);
                self.set_pair(p, v);
            }
            0x09 | 0x19 | 0x29 | 0x39 => {
                let hl = self.hl();
                let rhs = self.pair(p);
                let (sum, carry) = hl.overflowing_add(rhs);
                let half = (hl & 0xfff) + (rhs & 0xfff) > 0xfff;
                self.f = (self.f & Z) | (half as u8 * H) | (carry as u8 * C);
                bus.idle();
                self.set_pair(2, sum);
            }
            0x02 | 0x0a | 0x12 | 0x1a | 0x22 | 0x2a | 0x32 | 0x3a => {
                let addr = self.pair(p.min(2));
                if y & 1 == 0 {
                    bus.write(addr, self.a);
                } else if p >= 2 {
                    self.a = bus.read_idu(addr);
                } else {
                    self.a = bus.read(addr);
                }
                if p == 2 {
                    self.set_pair(2, addr.wrapping_add(1));
                }
                if p == 3 {
                    self.set_pair(2, addr.wrapping_sub(1));
                }
            }
            0x03 | 0x0b | 0x13 | 0x1b | 0x23 | 0x2b | 0x33 | 0x3b => {
                let delta = if y & 1 == 0 { 1 } else { -1 };
                bus.idle_idu(self.pair(p));
                self.set_pair(p, self.pair(p).wrapping_add_signed(delta));
            }
            0x04 | 0x0c | 0x14 | 0x1c | 0x24 | 0x2c | 0x34 | 0x3c | 0x05 | 0x0d | 0x15 | 0x1d
            | 0x25 | 0x2d | 0x35 | 0x3d => {
                let value = self.read8(bus, y);
                let decrement = z == 5;
                let result = if decrement {
                    value.wrapping_sub(1)
                } else {
                    value.wrapping_add(1)
                };
                self.flags(
                    result,
                    decrement,
                    (value ^ result) & 0x10 != 0,
                    self.f & C != 0,
                );
                self.write8(bus, y, result);
            }
            0x06 | 0x0e | 0x16 | 0x1e | 0x26 | 0x2e | 0x36 | 0x3e => {
                let v = self.next8(bus);
                self.write8(bus, y, v);
            }
            0x07 | 0x0f | 0x17 | 0x1f => {
                self.a = self.shift(y, self.a);
                self.f &= !Z;
            }
            0x27 => self.daa(),
            0x2f => {
                self.a = !self.a;
                self.f |= N | H;
            }
            0x37 => self.f = (self.f & Z) | C,
            0x3f => self.f = (self.f & Z) | (!self.f & C),
            0x76 => {
                if !self.ime && bus.pending() != 0 {
                    self.halt_bug = true;
                } else {
                    self.halted = true;
                }
            }
            0x40..=0x7f => {
                let value = self.read8(bus, z);
                self.write8(bus, y, value);
            }
            0x80..=0xbf => {
                let v = self.read8(bus, z);
                self.alu(y, v);
            }
            0xc0 | 0xc8 | 0xd0 | 0xd8 | 0xc9 | 0xd9 => {
                if z == 0 {
                    bus.idle();
                    if !self.condition(y) {
                        return;
                    }
                }
                self.pc = self.pop(bus);
                bus.idle();
                if op == 0xd9 {
                    self.ime = true;
                }
            }
            0xc1 | 0xd1 | 0xe1 | 0xf1 => {
                let value = self.pop(bus);
                if p == 3 {
                    [self.a, self.f] = (value & 0xfff0).to_be_bytes();
                } else {
                    self.set_pair(p, value);
                }
            }
            0xc2 | 0xca | 0xd2 | 0xda | 0xc3 => {
                let target = self.next16(bus);
                if op == 0xc3 || self.condition(y) {
                    bus.idle();
                    self.pc = target;
                }
            }
            0xc4 | 0xcc | 0xd4 | 0xdc | 0xcd => {
                let target = self.next16(bus);
                if op == 0xcd || self.condition(y) {
                    self.push(bus, self.pc);
                    self.pc = target;
                }
            }
            0xc5 | 0xd5 | 0xe5 | 0xf5 => {
                self.push(bus, if p == 3 { self.af() } else { self.pair(p) });
            }
            0xc6 | 0xce | 0xd6 | 0xde | 0xe6 | 0xee | 0xf6 | 0xfe => {
                let v = self.next8(bus);
                self.alu(y, v);
            }
            0xc7 | 0xcf | 0xd7 | 0xdf | 0xe7 | 0xef | 0xf7 | 0xff => {
                self.push(bus, self.pc);
                self.pc = y as u16 * 8;
            }
            0xcb => {
                let cb = self.next8(bus);
                self.extended(bus, cb);
            }
            0xe0 | 0xf0 | 0xe2 | 0xf2 | 0xea | 0xfa => {
                let addr = match op & 0xf {
                    0 => 0xff00 | self.next8(bus) as u16,
                    2 => 0xff00 | self.c as u16,
                    _ => self.next16(bus),
                };
                if op & 0x10 == 0 {
                    bus.write(addr, self.a);
                } else {
                    self.a = bus.read(addr);
                }
            }
            0xe8 | 0xf8 => {
                let displacement = self.next8(bus);
                let sum = self.add_sp(displacement);
                bus.idle();
                if op == 0xe8 {
                    bus.idle();
                    self.sp = sum;
                } else {
                    self.set_pair(2, sum);
                }
            }
            0xe9 => self.pc = self.hl(),
            0xf9 => {
                bus.idle();
                self.sp = self.hl();
            }
            0xf3 => self.ime = false,
            0xfb => self.enable_pending = true,
            0xd3 | 0xdb | 0xdd | 0xe3 | 0xe4 | 0xeb | 0xec | 0xed | 0xf4 | 0xfc | 0xfd => {
                self.locked = true;
            }
        }
    }
}
