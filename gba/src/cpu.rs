//! ARM7TDMI interpreter: the 32-bit ARM and 16-bit Thumb instruction sets.
//!
//! While an instruction runs, `r[15]` holds what the pipeline would expose:
//! its own address plus two instruction widths.

use crate::bus::Bus;
use serde::{Deserialize, Serialize};

pub const N: u32 = 1 << 31;
pub const Z: u32 = 1 << 30;
pub const C: u32 = 1 << 29;
pub const V: u32 = 1 << 28;
const I: u32 = 1 << 7;
const T: u32 = 1 << 5;

const USR: u32 = 0x10;
const FIQ: u32 = 0x11;
const IRQ: u32 = 0x12;
const SVC: u32 = 0x13;
const ABT: u32 = 0x17;
const UND: u32 = 0x1b;
const SYS: u32 = 0x1f;

fn bank(mode: u32) -> usize {
    match mode {
        FIQ => 1,
        IRQ => 2,
        SVC => 3,
        ABT => 4,
        UND => 5,
        _ => 0,
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Cpu {
    pub r: [u32; 16],
    pub cpsr: u32,
    spsr: [u32; 6],
    sp_lr: [[u32; 2]; 6],
    /// r8..r12 of whichever of the FIQ and non-FIQ banks is not live.
    high: [u32; 5],
    pub halted: bool,
    /// Set while an IntrWait BIOS call is pending.
    pub(crate) waiting: bool,
    branched: bool,
}

impl Default for Cpu {
    fn default() -> Self {
        let mut cpu = Self {
            r: [0; 16],
            cpsr: SYS,
            spsr: [0; 6],
            sp_lr: [[0; 2]; 6],
            high: [0; 5],
            halted: false,
            waiting: false,
            branched: false,
        };
        cpu.reset(0x0800_0000);
        cpu
    }
}

#[inline]
fn add(a: u32, b: u32, carry: u32) -> (u32, bool, bool) {
    let wide = a as u64 + b as u64 + carry as u64;
    let out = wide as u32;
    (out, wide >> 32 != 0, (!(a ^ b) & (a ^ out)) >> 31 != 0)
}

/// Shift by an amount taken from a register: zero leaves value and carry alone.
#[inline]
fn shift_reg(kind: u32, value: u32, amount: u32, carry: bool) -> (u32, bool) {
    if amount == 0 {
        return (value, carry);
    }
    match kind {
        0 => match amount {
            1..=31 => (value << amount, value >> (32 - amount) & 1 != 0),
            32 => (0, value & 1 != 0),
            _ => (0, false),
        },
        1 => match amount {
            1..=31 => (value >> amount, value >> (amount - 1) & 1 != 0),
            32 => (0, value >> 31 != 0),
            _ => (0, false),
        },
        2 => {
            if amount < 32 {
                (
                    (value as i32 >> amount) as u32,
                    value >> (amount - 1) & 1 != 0,
                )
            } else {
                ((value as i32 >> 31) as u32, value >> 31 != 0)
            }
        }
        _ => {
            let out = value.rotate_right(amount & 31);
            (out, out >> 31 != 0)
        }
    }
}

/// Immediate shift amounts give zero a special meaning.
#[inline]
fn shift_imm(kind: u32, value: u32, amount: u32, carry: bool) -> (u32, bool) {
    match (kind, amount) {
        (0, 0) => (value, carry),
        (1 | 2, 0) => shift_reg(kind, value, 32, carry),
        (3, 0) => ((value >> 1) | ((carry as u32) << 31), value & 1 != 0),
        _ => shift_reg(kind, value, amount, carry),
    }
}

impl Cpu {
    pub fn reset(&mut self, entry: u32) {
        self.r = [0; 16];
        self.cpsr = SYS;
        self.spsr = [0; 6];
        self.sp_lr = [[0; 2]; 6];
        self.sp_lr[bank(IRQ)][0] = 0x0300_7fa0;
        self.sp_lr[bank(SVC)][0] = 0x0300_7fe0;
        self.r[13] = 0x0300_7f00;
        self.r[15] = entry;
        self.halted = false;
        self.waiting = false;
    }

    #[inline]
    pub fn thumb(&self) -> bool {
        self.cpsr & T != 0
    }
    #[inline]
    fn flag(&self, f: u32) -> bool {
        self.cpsr & f != 0
    }
    #[inline]
    fn set_nz(&mut self, v: u32) {
        self.cpsr = (self.cpsr & !(N | Z)) | (v & N) | if v == 0 { Z } else { 0 };
    }
    #[inline]
    fn set_c(&mut self, c: bool) {
        self.cpsr = (self.cpsr & !C) | if c { C } else { 0 };
    }
    #[inline]
    fn set_nzcv(&mut self, v: u32, c: bool, o: bool) {
        self.set_nz(v);
        self.cpsr = (self.cpsr & !(C | V)) | if c { C } else { 0 } | if o { V } else { 0 };
    }

    fn switch_mode(&mut self, new: u32) {
        let old = self.cpsr & 0x1f;
        let (a, b) = (bank(old), bank(new));
        if a != b {
            self.sp_lr[a] = [self.r[13], self.r[14]];
            [self.r[13], self.r[14]] = self.sp_lr[b];
        }
        if (old == FIQ) != (new == FIQ) {
            for i in 0..5 {
                std::mem::swap(&mut self.r[8 + i], &mut self.high[i]);
            }
        }
        self.cpsr = (self.cpsr & !0x1f) | new;
    }
    fn set_cpsr(&mut self, value: u32) {
        self.switch_mode(value & 0x1f | 0x10);
        self.cpsr = value | 0x10;
    }
    fn spsr(&self) -> u32 {
        let b = bank(self.cpsr & 0x1f);
        if b == 0 {
            self.cpsr
        } else {
            self.spsr[b]
        }
    }

    /// A register as User mode sees it, for LDM/STM with the S bit.
    fn user_reg(&mut self, i: usize) -> &mut u32 {
        let mode = self.cpsr & 0x1f;
        match i {
            8..=12 if mode == FIQ => &mut self.high[i - 8],
            13 | 14 if bank(mode) != 0 => &mut self.sp_lr[0][i - 13],
            _ => &mut self.r[i],
        }
    }

    #[inline]
    fn branch(&mut self, addr: u32) {
        self.r[15] = addr & if self.thumb() { !1 } else { !3 };
        self.branched = true;
    }
    /// Branch that selects the instruction set from bit 0, as BX does.
    fn exchange(&mut self, addr: u32) {
        if addr & 1 != 0 {
            self.cpsr |= T;
        } else {
            self.cpsr &= !T;
        }
        self.branch(addr);
    }
    #[inline]
    fn set_reg(&mut self, i: usize, v: u32) {
        if i == 15 {
            self.branch(v);
        } else {
            self.r[i] = v;
        }
    }

    /// Enter the interrupt exception if one is pending and enabled.
    pub fn interrupt(&mut self) {
        if self.cpsr & I != 0 {
            return;
        }
        let ret = self.r[15].wrapping_add(4);
        let old = self.cpsr;
        self.switch_mode(IRQ);
        self.spsr[bank(IRQ)] = old;
        self.r[14] = ret;
        self.cpsr = (self.cpsr & !T) | I;
        self.r[15] = 0x18;
    }

    #[inline]
    pub fn step(&mut self, bus: &mut Bus) {
        let pc = self.r[15];
        self.branched = false;
        if self.thumb() {
            let op = bus.fetch16(pc);
            self.r[15] = pc.wrapping_add(4);
            self.exec_thumb(bus, op);
            if !self.branched {
                self.r[15] = pc.wrapping_add(2);
            }
        } else {
            let op = bus.fetch32(pc);
            self.r[15] = pc.wrapping_add(8);
            if self.condition(op >> 28) {
                self.exec_arm(bus, op);
            }
            if !self.branched {
                self.r[15] = pc.wrapping_add(4);
            }
        }
    }

    fn condition(&self, cc: u32) -> bool {
        let (n, z, c, v) = (self.flag(N), self.flag(Z), self.flag(C), self.flag(V));
        match cc {
            0 => z,
            1 => !z,
            2 => c,
            3 => !c,
            4 => n,
            5 => !n,
            6 => v,
            7 => !v,
            8 => c && !z,
            9 => !c || z,
            10 => n == v,
            11 => n != v,
            12 => !z && n == v,
            13 => z || n != v,
            14 => true,
            _ => false,
        }
    }

    fn load_word(&mut self, bus: &mut Bus, addr: u32) -> u32 {
        bus.read32(addr & !3).rotate_right((addr & 3) * 8)
    }
    fn load_half(&mut self, bus: &mut Bus, addr: u32) -> u32 {
        (bus.read16(addr & !1) as u32).rotate_right((addr & 1) * 8)
    }
    fn load_signed_half(&mut self, bus: &mut Bus, addr: u32) -> u32 {
        if addr & 1 != 0 {
            bus.read8(addr) as i8 as u32
        } else {
            bus.read16(addr) as i16 as u32
        }
    }

    /// One of the sixteen data-processing operations.
    fn alu(&mut self, code: u32, a: u32, b: u32, carry: bool, flags: bool) -> Option<u32> {
        let c = self.flag(C) as u32;
        let logical = |v: u32| (v, carry, self.flag(V));
        let (out, nc, nv) = match code {
            0x0 | 0x8 => logical(a & b),
            0x1 | 0x9 => logical(a ^ b),
            0x2 | 0xa => add(a, !b, 1),
            0x3 => add(b, !a, 1),
            0x4 | 0xb => add(a, b, 0),
            0x5 => add(a, b, c),
            0x6 => add(a, !b, c),
            0x7 => add(b, !a, c),
            0xc => logical(a | b),
            0xd => logical(b),
            0xe => logical(a & !b),
            _ => logical(!b),
        };
        if flags {
            self.set_nzcv(out, nc, nv);
        }
        (!(8..=11).contains(&code)).then_some(out)
    }

    fn exec_arm(&mut self, bus: &mut Bus, op: u32) {
        let rn = (op >> 16 & 15) as usize;
        let rd = (op >> 12 & 15) as usize;
        let rm = (op & 15) as usize;
        if op & 0x0fff_fff0 == 0x012f_ff10 {
            let target = self.r[rm];
            self.exchange(target);
        } else if op & 0x0fc0_00f0 == 0x0000_0090 {
            // MUL, MLA: the register fields are swapped here.
            let rs = (op >> 8 & 15) as usize;
            let mut out = self.r[rm].wrapping_mul(self.r[rs]);
            if op & 1 << 21 != 0 {
                out = out.wrapping_add(self.r[rd]);
            }
            self.r[rn] = out;
            if op & 1 << 20 != 0 {
                self.set_nz(out);
            }
            bus.internal(2);
        } else if op & 0x0f80_00f0 == 0x0080_0090 {
            let rs = (op >> 8 & 15) as usize;
            let mut out = if op & 1 << 22 != 0 {
                (self.r[rm] as i32 as i64).wrapping_mul(self.r[rs] as i32 as i64) as u64
            } else {
                self.r[rm] as u64 * self.r[rs] as u64
            };
            if op & 1 << 21 != 0 {
                out = out.wrapping_add((self.r[rn] as u64) << 32 | self.r[rd] as u64);
            }
            self.r[rd] = out as u32;
            self.r[rn] = (out >> 32) as u32;
            if op & 1 << 20 != 0 {
                self.cpsr = (self.cpsr & !(N | Z))
                    | ((out >> 32) as u32 & N)
                    | if out == 0 { Z } else { 0 };
            }
            bus.internal(3);
        } else if op & 0x0fb0_0ff0 == 0x0100_0090 {
            let addr = self.r[rn];
            let src = self.r[rm];
            let old = if op & 1 << 22 != 0 {
                let v = bus.read8(addr) as u32;
                bus.write8(addr, src as u8);
                v
            } else {
                let v = self.load_word(bus, addr);
                bus.write32(addr & !3, src);
                v
            };
            self.set_reg(rd, old);
        } else if op & 0x0e00_0090 == 0x0000_0090 && op & 0x60 != 0 {
            self.arm_halfword(bus, op, rn, rd);
        } else if op & 0x0fbf_0fff == 0x010f_0000 {
            let v = if op & 1 << 22 != 0 {
                self.spsr()
            } else {
                self.cpsr
            };
            self.set_reg(rd, v);
        } else if op & 0x0fb0_fff0 == 0x0120_f000 || op & 0x0fb0_f000 == 0x0320_f000 {
            let v = if op & 1 << 25 != 0 {
                (op & 0xff).rotate_right((op >> 8 & 15) * 2)
            } else {
                self.r[rm]
            };
            let mut mask = 0;
            for (bit, bytes) in [(16, 0xff), (17, 0xff00), (18, 0xff_0000), (19, 0xff00_0000)] {
                if op & 1 << bit != 0 {
                    mask |= bytes;
                }
            }
            if op & 1 << 22 != 0 {
                let b = bank(self.cpsr & 0x1f);
                if b != 0 {
                    self.spsr[b] = (self.spsr[b] & !mask) | (v & mask);
                }
            } else {
                if self.cpsr & 0x1f == USR {
                    mask &= 0xff00_0000;
                }
                let new = (self.cpsr & !mask) | (v & mask);
                self.set_cpsr(new);
            }
        } else if op & 0x0c00_0000 == 0 {
            self.arm_data(bus, op, rn, rd);
        } else if op & 0x0c00_0000 == 0x0400_0000 {
            self.arm_single(bus, op, rn, rd);
        } else if op & 0x0e00_0000 == 0x0800_0000 {
            self.arm_block(bus, op, rn);
        } else if op & 0x0e00_0000 == 0x0a00_0000 {
            if op & 1 << 24 != 0 {
                self.r[14] = self.r[15].wrapping_sub(4);
            }
            let offset = ((op << 8) as i32 >> 6) as u32;
            let target = self.r[15].wrapping_add(offset);
            self.branch(target);
        } else if op & 0x0f00_0000 == 0x0f00_0000 {
            self.swi(bus, op >> 16 & 0xff);
        }
    }

    fn arm_data(&mut self, bus: &mut Bus, op: u32, rn: usize, rd: usize) {
        let code = op >> 21 & 15;
        let set = op & 1 << 20 != 0;
        let mut a = self.r[rn];
        let carry_in = self.flag(C);
        let (b, carry) = if op & 1 << 25 != 0 {
            let amount = (op >> 8 & 15) * 2;
            let v = (op & 0xff).rotate_right(amount);
            (v, if amount == 0 { carry_in } else { v >> 31 != 0 })
        } else {
            let rm = (op & 15) as usize;
            let kind = op >> 5 & 3;
            if op & 1 << 4 != 0 {
                // The extra cycle lets the pipeline advance one more word.
                let mut v = self.r[rm];
                if rm == 15 {
                    v = v.wrapping_add(4);
                }
                if rn == 15 {
                    a = a.wrapping_add(4);
                }
                bus.internal(1);
                shift_reg(kind, v, self.r[(op >> 8 & 15) as usize] & 0xff, carry_in)
            } else {
                shift_imm(kind, self.r[rm], op >> 7 & 31, carry_in)
            }
        };
        let restore = set && rd == 15;
        if let Some(out) = self.alu(code, a, b, carry, set && !restore) {
            if restore {
                let saved = self.spsr();
                self.set_cpsr(saved);
            }
            self.set_reg(rd, out);
        }
    }

    fn arm_single(&mut self, bus: &mut Bus, op: u32, rn: usize, rd: usize) {
        let pre = op & 1 << 24 != 0;
        let up = op & 1 << 23 != 0;
        let byte = op & 1 << 22 != 0;
        let load = op & 1 << 20 != 0;
        let offset = if op & 1 << 25 != 0 {
            let carry = self.flag(C);
            shift_imm(op >> 5 & 3, self.r[(op & 15) as usize], op >> 7 & 31, carry).0
        } else {
            op & 0xfff
        };
        let base = self.r[rn];
        let moved = if up {
            base.wrapping_add(offset)
        } else {
            base.wrapping_sub(offset)
        };
        let addr = if pre { moved } else { base };
        let writeback = !pre || op & 1 << 21 != 0;
        if load {
            let v = if byte {
                bus.read8(addr) as u32
            } else {
                self.load_word(bus, addr)
            };
            if writeback {
                self.r[rn] = moved;
            }
            bus.internal(1);
            self.set_reg(rd, v);
        } else {
            let mut v = self.r[rd];
            if rd == 15 {
                v = v.wrapping_add(4);
            }
            if byte {
                bus.write8(addr, v as u8);
            } else {
                bus.write32(addr & !3, v);
            }
            if writeback {
                self.r[rn] = moved;
            }
        }
    }

    fn arm_halfword(&mut self, bus: &mut Bus, op: u32, rn: usize, rd: usize) {
        let pre = op & 1 << 24 != 0;
        let up = op & 1 << 23 != 0;
        let load = op & 1 << 20 != 0;
        let offset = if op & 1 << 22 != 0 {
            (op >> 4 & 0xf0) | (op & 15)
        } else {
            self.r[(op & 15) as usize]
        };
        let base = self.r[rn];
        let moved = if up {
            base.wrapping_add(offset)
        } else {
            base.wrapping_sub(offset)
        };
        let addr = if pre { moved } else { base };
        let writeback = !pre || op & 1 << 21 != 0;
        if load {
            let v = match op >> 5 & 3 {
                1 => self.load_half(bus, addr),
                2 => bus.read8(addr) as i8 as u32,
                _ => self.load_signed_half(bus, addr),
            };
            if writeback {
                self.r[rn] = moved;
            }
            bus.internal(1);
            self.set_reg(rd, v);
        } else {
            let mut v = self.r[rd];
            if rd == 15 {
                v = v.wrapping_add(4);
            }
            bus.write16(addr & !1, v as u16);
            if writeback {
                self.r[rn] = moved;
            }
        }
    }

    fn arm_block(&mut self, bus: &mut Bus, op: u32, rn: usize) {
        let pre = op & 1 << 24 != 0;
        let up = op & 1 << 23 != 0;
        let s = op & 1 << 22 != 0;
        let writeback = op & 1 << 21 != 0;
        let load = op & 1 << 20 != 0;
        let mut list = op & 0xffff;
        // An empty list moves r15 and steps the base by sixteen words.
        let bytes = if list == 0 {
            list = 0x8000;
            64
        } else {
            list.count_ones() * 4
        };
        let base = self.r[rn];
        let end = if up {
            base.wrapping_add(bytes)
        } else {
            base.wrapping_sub(bytes)
        };
        let mut addr = if up { base } else { end };
        if pre == up {
            addr = addr.wrapping_add(4);
        }
        let user = s && !(load && list & 0x8000 != 0);
        let mut first = true;
        for i in 0..16 {
            if list & 1 << i == 0 {
                continue;
            }
            if load {
                let v = bus.read32(addr & !3);
                if first && writeback {
                    self.r[rn] = end;
                }
                if user {
                    *self.user_reg(i) = v;
                } else if i == 15 {
                    if s {
                        let saved = self.spsr();
                        self.set_cpsr(saved);
                    }
                    self.branch(v);
                } else {
                    self.r[i] = v;
                }
            } else {
                let mut v = if user { *self.user_reg(i) } else { self.r[i] };
                if i == 15 {
                    v = v.wrapping_add(4);
                }
                bus.write32(addr & !3, v);
                if first && writeback {
                    self.r[rn] = end;
                }
            }
            first = false;
            addr = addr.wrapping_add(4);
        }
        if load {
            bus.internal(1);
        }
    }

    fn exec_thumb(&mut self, bus: &mut Bus, op: u16) {
        let op = op as u32;
        let rd = (op & 7) as usize;
        let rs = (op >> 3 & 7) as usize;
        let r8 = (op >> 8 & 7) as usize;
        let imm8 = op & 0xff;
        let imm5 = op >> 6 & 31;
        match op >> 11 {
            0..=2 => {
                let carry = self.flag(C);
                let (v, c) = shift_imm(op >> 11, self.r[rs], imm5, carry);
                self.r[rd] = v;
                self.set_nz(v);
                self.set_c(c);
            }
            3 => {
                let n = op >> 6 & 7;
                let b = if op & 0x400 != 0 {
                    n
                } else {
                    self.r[n as usize]
                };
                let code = if op & 0x200 != 0 { 2 } else { 4 };
                let carry = self.flag(C);
                self.r[rd] = self.alu(code, self.r[rs], b, carry, true).unwrap();
            }
            4 => {
                self.r[r8] = imm8;
                self.set_nz(imm8);
            }
            5..=7 => {
                let code = [0xa, 4, 2][(op >> 11) as usize - 5];
                let carry = self.flag(C);
                if let Some(v) = self.alu(code, self.r[r8], imm8, carry, true) {
                    self.r[r8] = v;
                }
            }
            8 if op & 0x400 == 0 => self.thumb_alu(bus, op, rd, rs),
            8 => {
                // High registers and branch exchange.
                let rd = rd | (op >> 4 & 8) as usize;
                let rs = (op >> 3 & 15) as usize;
                let b = self.r[rs];
                match op >> 8 & 3 {
                    0 => {
                        let v = self.r[rd].wrapping_add(b);
                        self.set_reg(rd, v);
                    }
                    1 => {
                        let carry = self.flag(C);
                        self.alu(0xa, self.r[rd], b, carry, true);
                    }
                    2 => self.set_reg(rd, b),
                    _ => self.exchange(b),
                }
            }
            9 => {
                let addr = (self.r[15] & !2).wrapping_add(imm8 * 4);
                self.r[r8] = bus.read32(addr);
                bus.internal(1);
            }
            10 | 11 => {
                let addr = self.r[rs].wrapping_add(self.r[(op >> 6 & 7) as usize]);
                match op >> 9 & 7 {
                    0 => bus.write32(addr & !3, self.r[rd]),
                    1 => bus.write16(addr & !1, self.r[rd] as u16),
                    2 => bus.write8(addr, self.r[rd] as u8),
                    3 => self.r[rd] = bus.read8(addr) as i8 as u32,
                    4 => self.r[rd] = self.load_word(bus, addr),
                    5 => self.r[rd] = self.load_half(bus, addr),
                    6 => self.r[rd] = bus.read8(addr) as u32,
                    _ => self.r[rd] = self.load_signed_half(bus, addr),
                }
            }
            12 => bus.write32(self.r[rs].wrapping_add(imm5 * 4) & !3, self.r[rd]),
            13 => self.r[rd] = self.load_word(bus, self.r[rs].wrapping_add(imm5 * 4)),
            14 => bus.write8(self.r[rs].wrapping_add(imm5), self.r[rd] as u8),
            15 => self.r[rd] = bus.read8(self.r[rs].wrapping_add(imm5)) as u32,
            16 => bus.write16(self.r[rs].wrapping_add(imm5 * 2) & !1, self.r[rd] as u16),
            17 => self.r[rd] = self.load_half(bus, self.r[rs].wrapping_add(imm5 * 2)),
            18 => bus.write32(self.r[13].wrapping_add(imm8 * 4) & !3, self.r[r8]),
            19 => self.r[r8] = self.load_word(bus, self.r[13].wrapping_add(imm8 * 4)),
            20 => self.r[r8] = (self.r[15] & !2).wrapping_add(imm8 * 4),
            21 => self.r[r8] = self.r[13].wrapping_add(imm8 * 4),
            22 | 23 => self.thumb_misc(bus, op),
            24 => {
                let mut addr = self.r[r8];
                if imm8 == 0 {
                    bus.write32(addr & !3, self.r[15].wrapping_add(2));
                    self.r[r8] = addr.wrapping_add(64);
                    return;
                }
                let end = addr.wrapping_add(imm8.count_ones() * 4);
                for i in 0..8 {
                    if imm8 & 1 << i != 0 {
                        bus.write32(addr & !3, self.r[i]);
                        self.r[r8] = end;
                        addr = addr.wrapping_add(4);
                    }
                }
            }
            25 => {
                let mut addr = self.r[r8];
                if imm8 == 0 {
                    let v = bus.read32(addr & !3);
                    self.r[r8] = addr.wrapping_add(64);
                    self.branch(v);
                    return;
                }
                self.r[r8] = addr.wrapping_add(imm8.count_ones() * 4);
                for i in 0..8 {
                    if imm8 & 1 << i != 0 {
                        self.r[i] = bus.read32(addr & !3);
                        addr = addr.wrapping_add(4);
                    }
                }
                bus.internal(1);
            }
            26 | 27 => match op >> 8 & 15 {
                15 => self.swi(bus, imm8),
                14 => {}
                cc => {
                    if self.condition(cc) {
                        let target = self.r[15].wrapping_add((imm8 as i8 as i32 * 2) as u32);
                        self.branch(target);
                    }
                }
            },
            28 => {
                let offset = ((op << 21) as i32 >> 20) as u32;
                let target = self.r[15].wrapping_add(offset);
                self.branch(target);
            }
            30 => {
                let offset = ((op << 21) as i32 >> 9) as u32;
                self.r[14] = self.r[15].wrapping_add(offset);
            }
            31 => {
                let target = self.r[14].wrapping_add((op & 0x7ff) << 1);
                self.r[14] = self.r[15].wrapping_sub(2) | 1;
                self.branch(target);
            }
            _ => {}
        }
    }

    fn thumb_alu(&mut self, bus: &mut Bus, op: u32, rd: usize, rs: usize) {
        let (a, b) = (self.r[rd], self.r[rs]);
        let carry = self.flag(C);
        let code = op >> 6 & 15;
        match code {
            2 | 3 | 4 | 7 => {
                let kind = match code {
                    2 => 0,
                    3 => 1,
                    4 => 2,
                    _ => 3,
                };
                let (v, c) = shift_reg(kind, a, b & 0xff, carry);
                self.r[rd] = v;
                self.set_nz(v);
                self.set_c(c);
                bus.internal(1);
            }
            9 => self.r[rd] = self.alu(3, b, 0, carry, true).unwrap(),
            13 => {
                let v = a.wrapping_mul(b);
                self.r[rd] = v;
                self.set_nz(v);
                bus.internal(2);
            }
            _ => {
                // The remaining operations match the ARM numbering closely.
                let arm = match code {
                    0 => 0x0,
                    1 => 0x1,
                    5 => 0x5,
                    6 => 0x6,
                    8 => 0x8,
                    10 => 0xa,
                    11 => 0xb,
                    12 => 0xc,
                    14 => 0xe,
                    _ => 0xf,
                };
                if let Some(v) = self.alu(arm, a, b, carry, true) {
                    self.r[rd] = v;
                }
            }
        }
    }

    fn thumb_misc(&mut self, bus: &mut Bus, op: u32) {
        match op >> 8 & 15 {
            0 => {
                let v = (op & 0x7f) * 4;
                self.r[13] = if op & 0x80 != 0 {
                    self.r[13].wrapping_sub(v)
                } else {
                    self.r[13].wrapping_add(v)
                };
            }
            4 | 5 => {
                let list = op & 0xff;
                let link = op & 0x100 != 0;
                let count = list.count_ones() + link as u32;
                let mut addr = self.r[13].wrapping_sub(count * 4);
                self.r[13] = addr;
                for i in 0..8 {
                    if list & 1 << i != 0 {
                        bus.write32(addr & !3, self.r[i]);
                        addr = addr.wrapping_add(4);
                    }
                }
                if link {
                    bus.write32(addr & !3, self.r[14]);
                }
            }
            12 | 13 => {
                let list = op & 0xff;
                let mut addr = self.r[13];
                for i in 0..8 {
                    if list & 1 << i != 0 {
                        self.r[i] = bus.read32(addr & !3);
                        addr = addr.wrapping_add(4);
                    }
                }
                if op & 0x100 != 0 {
                    let v = bus.read32(addr & !3);
                    addr = addr.wrapping_add(4);
                    self.branch(v);
                }
                self.r[13] = addr;
                bus.internal(1);
            }
            _ => {}
        }
    }

    fn swi(&mut self, bus: &mut Bus, number: u32) {
        // Calls that wait re-run themselves, so remember where this one is.
        let this = self.r[15].wrapping_sub(if self.thumb() { 4 } else { 8 });
        if crate::bios::call(self, bus, number) {
            self.branch(this);
        }
    }
}
