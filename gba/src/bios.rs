//! Replacements for the console's built-in BIOS calls, written from their
//! documented behaviour. No Nintendo code is included or required.

use crate::{bus::Bus, cpu::Cpu};

/// Where the game's interrupt handler records serviced interrupts.
const FLAGS: u32 = 0x0300_7ff8;

/// Run a software interrupt. `true` asks the CPU to repeat the instruction.
pub(crate) fn call(cpu: &mut Cpu, bus: &mut Bus, number: u32) -> bool {
    bus.internal(20);
    let [r0, r1, r2, r3] = [cpu.r[0], cpu.r[1], cpu.r[2], cpu.r[3]];
    match number {
        0x00 => {
            let flag = bus.peek8(0x0300_7ffa);
            for at in (0x0300_7e00..0x0300_8000).step_by(4) {
                bus.write32(at, 0);
            }
            cpu.reset(if flag == 0 { 0x0800_0000 } else { 0x0200_0000 });
            cpu.cpsr &= !0x20;
        }
        0x01 => register_ram_reset(bus, r0),
        0x02 | 0x03 => cpu.halted = true,
        0x04 | 0x05 => {
            let (discard, mask) = if number == 5 {
                (true, 1)
            } else {
                (r0 != 0, r1 as u16)
            };
            let mut flags = bus.peek16(FLAGS);
            if !cpu.waiting {
                if discard {
                    flags &= !mask;
                    bus.write16(FLAGS, flags);
                }
                cpu.waiting = true;
                bus.ime = true;
            }
            if flags & mask != 0 {
                bus.write16(FLAGS, flags & !mask);
                cpu.waiting = false;
            } else {
                cpu.halted = true;
                return true;
            }
        }
        0x06 => divide(cpu, r0 as i32, r1 as i32),
        0x07 => divide(cpu, r1 as i32, r0 as i32),
        0x08 => cpu.r[0] = (r0 as f64).sqrt() as u32,
        0x09 => cpu.r[0] = arctan(r0 as i16 as i32) as u32,
        0x0a => cpu.r[0] = arctan2(r0 as i16 as i32, r1 as i16 as i32),
        0x0b => cpu_set(bus, r0, r1, r2),
        0x0c => cpu_fast_set(bus, r0, r1, r2),
        0x0d => cpu.r[0] = 0xbaae_187f,
        0x0e => bg_affine(bus, r0, r1, r2),
        0x0f => obj_affine(bus, r0, r1, r2, r3),
        0x10 => bit_unpack(bus, r0, r1, r2),
        0x11 => {
            let out = lz77(bus, r0);
            write_bytes(bus, r1, &out);
        }
        0x12 => {
            let out = lz77(bus, r0);
            write_halves(bus, r1, &out);
        }
        0x13 => huffman(bus, r0, r1),
        0x14 => {
            let out = run_length(bus, r0);
            write_bytes(bus, r1, &out);
        }
        0x15 => {
            let out = run_length(bus, r0);
            write_halves(bus, r1, &out);
        }
        0x16 => {
            let out = unfilter8(bus, r0);
            write_bytes(bus, r1, &out);
        }
        0x17 => {
            let out = unfilter8(bus, r0);
            write_halves(bus, r1, &out);
        }
        0x18 => unfilter16(bus, r0, r1),
        // MidiKey2Freq
        0x1f => {
            let base = bus.read32(r0 + 4) as f64;
            let shift = (180.0 - r1 as f64 - r2 as f64 / 256.0) / 12.0;
            cpu.r[0] = (base / shift.exp2()) as u32;
        }
        // The sound driver calls have no effect on games that ship their own.
        _ => {}
    }
    false
}

fn divide(cpu: &mut Cpu, a: i32, b: i32) {
    let (q, m) = if b == 0 {
        // Real hardware loops or returns junk; return the sign of the input.
        (if a < 0 { -1 } else { 1 }, a)
    } else {
        (a.wrapping_div(b), a.wrapping_rem(b))
    };
    cpu.r[0] = q as u32;
    cpu.r[1] = m as u32;
    cpu.r[3] = q.unsigned_abs();
}

/// The BIOS polynomial, so results match what games were tuned against.
fn arctan(i: i32) -> i16 {
    let a = -((i.wrapping_mul(i)) >> 14);
    let mut b = ((0xa9 * a) >> 14) + 0x390;
    for k in [0x91c, 0xfb6, 0x16aa, 0x2081, 0x3651, 0xa2f9] {
        b = (b.wrapping_mul(a) >> 14) + k;
    }
    (i.wrapping_mul(b) >> 16) as i16
}

fn arctan2(x: i32, y: i32) -> u32 {
    let v = if y == 0 {
        if x >= 0 {
            0
        } else {
            0x8000
        }
    } else if x == 0 {
        if y >= 0 {
            0x4000
        } else {
            0xc000
        }
    } else if y.abs() > x.abs() {
        let base = if y > 0 { 0x4000 } else { 0xc000 };
        base - arctan((x << 14) / y) as i32
    } else if x > 0 {
        arctan((y << 14) / x) as i32 + if y < 0 { 0x1_0000 } else { 0 }
    } else {
        arctan((y << 14) / x) as i32 + 0x8000
    };
    v as u32 & 0xffff
}

fn register_ram_reset(bus: &mut Bus, what: u32) {
    bus.write16(0x0400_0000, 0x80);
    if what & 1 != 0 {
        bus.ewram.fill(0);
    }
    if what & 2 != 0 {
        bus.iwram[..0x7e00].fill(0);
    }
    if what & 4 != 0 {
        bus.ppu.palette.fill(0);
    }
    if what & 8 != 0 {
        bus.ppu.vram.fill(0);
    }
    if what & 16 != 0 {
        bus.ppu.oam.fill(0);
    }
}

fn cpu_set(bus: &mut Bus, mut src: u32, mut dst: u32, control: u32) {
    let count = control & 0x1f_ffff;
    let fixed = control & 1 << 24 != 0;
    let wide = control & 1 << 26 != 0;
    let size = if wide { 4 } else { 2 };
    src &= !(size - 1);
    dst &= !(size - 1);
    for _ in 0..count {
        if wide {
            let v = bus.read32(src);
            bus.write32(dst, v);
        } else {
            let v = bus.read16(src);
            bus.write16(dst, v);
        }
        if !fixed {
            src = src.wrapping_add(size);
        }
        dst = dst.wrapping_add(size);
    }
}

fn cpu_fast_set(bus: &mut Bus, mut src: u32, mut dst: u32, control: u32) {
    let count = (control & 0x1f_ffff).div_ceil(8) * 8;
    let fixed = control & 1 << 24 != 0;
    for _ in 0..count {
        let v = bus.read32(src & !3);
        bus.write32(dst & !3, v);
        if !fixed {
            src = src.wrapping_add(4);
        }
        dst = dst.wrapping_add(4);
    }
}

fn sine(angle: u16) -> (f64, f64) {
    ((angle >> 8) as f64 * std::f64::consts::TAU / 256.0).sin_cos()
}

fn bg_affine(bus: &mut Bus, mut src: u32, mut dst: u32, count: u32) {
    for _ in 0..count.min(256) {
        let ox = bus.read32(src) as i32 as f64;
        let oy = bus.read32(src + 4) as i32 as f64;
        let cx = bus.read16(src + 8) as i16 as f64;
        let cy = bus.read16(src + 10) as i16 as f64;
        let sx = bus.read16(src + 12) as i16 as f64;
        let sy = bus.read16(src + 14) as i16 as f64;
        let (s, c) = sine(bus.read16(src + 16));
        let [pa, pb, pc, pd] = [sx * c, -sx * s, sy * s, sy * c];
        for (i, v) in [pa, pb, pc, pd].into_iter().enumerate() {
            bus.write16(dst + i as u32 * 2, v as i32 as u16);
        }
        bus.write32(dst + 8, (ox - pa * cx - pb * cy) as i64 as u32);
        bus.write32(dst + 12, (oy - pc * cx - pd * cy) as i64 as u32);
        src += 20;
        dst += 16;
    }
}

fn obj_affine(bus: &mut Bus, mut src: u32, mut dst: u32, count: u32, stride: u32) {
    for _ in 0..count.min(128) {
        let sx = bus.read16(src) as i16 as f64;
        let sy = bus.read16(src + 2) as i16 as f64;
        let (s, c) = sine(bus.read16(src + 4));
        for v in [sx * c, -sx * s, sy * s, sy * c] {
            bus.write16(dst, v as i32 as u16);
            dst = dst.wrapping_add(stride);
        }
        src += 8;
    }
}

fn bit_unpack(bus: &mut Bus, src: u32, mut dst: u32, info: u32) {
    let length = bus.read16(info) as u32;
    let from = bus.read8(info + 2) as u32;
    let to = bus.read8(info + 3) as u32;
    let offset = bus.read32(info + 4);
    if !matches!(from, 1 | 2 | 4 | 8) || !matches!(to, 1 | 2 | 4 | 8 | 16 | 32) {
        return;
    }
    let mut word = 0u32;
    let mut filled = 0;
    for i in 0..length {
        let byte = bus.read8(src + i) as u32;
        for bit in (0..8).step_by(from as usize) {
            let mut v = byte >> bit & ((1 << from) - 1);
            if v != 0 || offset & 1 << 31 != 0 {
                v = v.wrapping_add(offset & 0x7fff_ffff);
            }
            word |= v << filled;
            filled += to;
            if filled >= 32 {
                bus.write32(dst, word);
                dst += 4;
                word = 0;
                filled = 0;
            }
        }
    }
}

/// Size field of a compression header, bounded to the largest work RAM.
fn length(bus: &mut Bus, src: u32) -> usize {
    ((bus.read32(src) >> 8) as usize).min(0x4_0000)
}

fn lz77(bus: &mut Bus, mut src: u32) -> Vec<u8> {
    let n = length(bus, src);
    src += 4;
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        let flags = bus.read8(src);
        src += 1;
        for bit in (0..8).rev() {
            if out.len() >= n {
                break;
            }
            if flags & 1 << bit == 0 {
                out.push(bus.read8(src));
                src += 1;
                continue;
            }
            let a = bus.read8(src) as usize;
            let b = bus.read8(src + 1) as usize;
            src += 2;
            let back = ((a & 15) << 8 | b) + 1;
            for _ in 0..(a >> 4) + 3 {
                let v = out
                    .len()
                    .checked_sub(back)
                    .map_or(0, |i| out.get(i).copied().unwrap_or(0));
                out.push(v);
            }
        }
    }
    out.truncate(n);
    out
}

fn run_length(bus: &mut Bus, mut src: u32) -> Vec<u8> {
    let n = length(bus, src);
    src += 4;
    let mut out = Vec::with_capacity(n);
    while out.len() < n {
        let flag = bus.read8(src);
        src += 1;
        if flag & 0x80 != 0 {
            let v = bus.read8(src);
            src += 1;
            out.resize(out.len() + (flag & 0x7f) as usize + 3, v);
        } else {
            for _ in 0..(flag & 0x7f) as usize + 1 {
                out.push(bus.read8(src));
                src += 1;
            }
        }
    }
    out.truncate(n);
    out
}

fn huffman(bus: &mut Bus, src: u32, mut dst: u32) {
    let header = bus.read32(src);
    let bits = header & 15;
    let mut remaining = length(bus, src) as i64;
    if bits != 4 && bits != 8 {
        return;
    }
    let tree = src + 5;
    let mut stream = src + 4 + (bus.read8(src + 4) as u32 + 1) * 2;
    let mut node = tree;
    let (mut word, mut filled) = (0u32, 0);
    while remaining > 0 {
        let code = bus.read32(stream);
        stream += 4;
        for i in (0..32).rev() {
            let side = code >> i & 1;
            let value = bus.read8(node);
            let child = (node & !1) + (value as u32 & 0x3f) * 2 + 2 + side;
            if value & (0x80 >> side) == 0 {
                node = child;
                continue;
            }
            word |= (bus.read8(child) as u32) << filled;
            filled += bits;
            node = tree;
            if filled >= 32 {
                bus.write32(dst, word);
                dst += 4;
                remaining -= 4;
                word = 0;
                filled = 0;
                if remaining <= 0 {
                    break;
                }
            }
        }
    }
}

fn unfilter8(bus: &mut Bus, src: u32) -> Vec<u8> {
    let n = length(bus, src);
    let mut last = 0u8;
    (0..n)
        .map(|i| {
            last = last.wrapping_add(bus.read8(src + 4 + i as u32));
            last
        })
        .collect()
}

fn unfilter16(bus: &mut Bus, src: u32, dst: u32) {
    let n = length(bus, src) / 2;
    let mut last = 0u16;
    for i in 0..n as u32 {
        last = last.wrapping_add(bus.read16(src + 4 + i * 2));
        bus.write16(dst + i * 2, last);
    }
}

fn write_bytes(bus: &mut Bus, dst: u32, data: &[u8]) {
    for (i, &v) in data.iter().enumerate() {
        bus.write8(dst + i as u32, v);
    }
}

/// Video memory only takes halfwords.
fn write_halves(bus: &mut Bus, dst: u32, data: &[u8]) {
    for (i, pair) in data.chunks(2).enumerate() {
        let v = u16::from_le_bytes([pair[0], *pair.get(1).unwrap_or(&0)]);
        bus.write16(dst + i as u32 * 2, v);
    }
}
