//! Scanline renderer for the six video modes, sprites, windows and blending.

use serde::{Deserialize, Serialize};

pub const WIDTH: usize = 240;
pub const HEIGHT: usize = 160;
/// Marks a transparent pixel; real colours use only fifteen bits.
const CLEAR: u16 = 0x8000;

#[derive(Clone, Serialize, Deserialize)]
pub struct Ppu {
    pub vram: Vec<u8>,
    pub palette: Vec<u8>,
    pub oam: Vec<u8>,
    /// Last completed frame as BGR555 (red in the low bits).
    pub frame: Vec<u16>,
    drawing: Vec<u16>,
    /// Internal affine reference points of BG2 and BG3.
    reference: [[i32; 2]; 2],
}

impl Default for Ppu {
    fn default() -> Self {
        Self {
            vram: vec![0; 0x1_8000],
            palette: vec![0; 0x400],
            oam: vec![0; 0x400],
            frame: vec![0; WIDTH * HEIGHT],
            drawing: vec![0; WIDTH * HEIGHT],
            reference: [[0; 2]; 2],
        }
    }
}

#[inline]
fn io16(io: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([io[at], io[at + 1]])
}

#[derive(Clone, Copy)]
struct ObjPixel {
    color: u16,
    priority: u8,
    semi: bool,
}

struct Line {
    bg: [[u16; WIDTH]; 4],
    obj: [ObjPixel; WIDTH],
    obj_window: [bool; WIDTH],
}

impl Ppu {
    pub(crate) fn reload_reference(&mut self, index: usize, io: &[u8]) {
        let base = 0x28 + index * 16;
        for axis in 0..2 {
            let at = base + axis * 4;
            let v = io16(io, at) as u32 | (io16(io, at + 2) as u32) << 16;
            // 28-bit signed fixed point.
            self.reference[index][axis] = ((v << 4) as i32) >> 4;
        }
    }

    pub(crate) fn present(&mut self, io: &[u8]) {
        std::mem::swap(&mut self.frame, &mut self.drawing);
        self.reload_reference(0, io);
        self.reload_reference(1, io);
    }

    #[inline]
    fn color(&self, index: usize) -> u16 {
        u16::from_le_bytes([self.palette[index * 2], self.palette[index * 2 + 1]]) & 0x7fff
    }

    pub(crate) fn render_line(&mut self, y: usize, io: &[u8]) {
        let control = io16(io, 0);
        let mode = control & 7;
        let mut line = Line {
            bg: [[CLEAR; WIDTH]; 4],
            obj: [ObjPixel {
                color: CLEAR,
                priority: 4,
                semi: false,
            }; WIDTH],
            obj_window: [false; WIDTH],
        };
        let mut layers = 0u16;
        if control & 0x80 == 0 {
            for n in 0..4 {
                if control & (0x100 << n) == 0 {
                    continue;
                }
                let kind = match (mode, n) {
                    (0, _) | (1, 0 | 1) => 0,
                    (1, 2) | (2, 2 | 3) => 1,
                    (3..=5, 2) => 2,
                    _ => continue,
                };
                layers |= 1 << n;
                match kind {
                    0 => self.text_line(n, y, io, &mut line.bg[n]),
                    1 => self.affine_line(n, io, &mut line.bg[n]),
                    _ => self.bitmap_line(control, io, &mut line.bg[n]),
                }
            }
            if control & 0x1000 != 0 {
                self.sprite_line(y, control, io, &mut line);
                layers |= 16;
            }
        }
        for (i, r) in self.reference.iter_mut().enumerate() {
            r[0] = r[0].wrapping_add(io16(io, 0x22 + i * 16) as i16 as i32);
            r[1] = r[1].wrapping_add(io16(io, 0x26 + i * 16) as i16 as i32);
        }
        if y >= HEIGHT {
            return;
        }
        if control & 0x80 != 0 {
            self.drawing[y * WIDTH..(y + 1) * WIDTH].fill(0x7fff);
            return;
        }
        self.compose(y, control, io, layers, &line);
    }

    fn text_line(&self, n: usize, y: usize, io: &[u8], out: &mut [u16; WIDTH]) {
        let cnt = io16(io, 8 + n * 2);
        let chars = (cnt as usize >> 2 & 3) * 0x4000;
        let screen = (cnt as usize >> 8 & 31) * 0x800;
        let wide = cnt & 0x4000 != 0;
        let tall = cnt & 0x8000 != 0;
        let deep = cnt & 0x80 != 0;
        let mosaic = if cnt & 0x40 != 0 {
            let m = io[0x4c] as usize;
            ((m & 15) + 1, (m >> 4) + 1)
        } else {
            (1, 1)
        };
        let sx = io16(io, 0x10 + n * 4) as usize & 511;
        let sy = io16(io, 0x12 + n * 4) as usize & 511;
        let py = (y - y % mosaic.1 + sy) & if tall { 511 } else { 255 };
        for x in 0..WIDTH {
            let px = (x - x % mosaic.0 + sx) & if wide { 511 } else { 255 };
            let block = (px >> 8) + (py >> 8) * if wide { 2 } else { 1 };
            let at = screen + block * 0x800 + ((py >> 3 & 31) * 32 + (px >> 3 & 31)) * 2;
            let entry = u16::from_le_bytes([self.vram[at & 0xffff], self.vram[(at + 1) & 0xffff]]);
            let tile = entry as usize & 1023;
            let tx = if entry & 0x400 != 0 {
                7 - (px & 7)
            } else {
                px & 7
            };
            let ty = if entry & 0x800 != 0 {
                7 - (py & 7)
            } else {
                py & 7
            };
            let index = if deep {
                let at = chars + tile * 64 + ty * 8 + tx;
                if at >= 0x1_0000 {
                    0
                } else {
                    self.vram[at] as usize
                }
            } else {
                let at = chars + tile * 32 + ty * 4 + tx / 2;
                let v = if at >= 0x1_0000 {
                    0
                } else {
                    (self.vram[at] >> ((tx & 1) * 4) & 15) as usize
                };
                if v == 0 {
                    0
                } else {
                    (entry as usize >> 12) * 16 + v
                }
            };
            if index != 0 {
                out[x] = self.color(index);
            }
        }
    }

    fn affine_line(&self, n: usize, io: &[u8], out: &mut [u16; WIDTH]) {
        let cnt = io16(io, 8 + n * 2);
        let chars = (cnt as usize >> 2 & 3) * 0x4000;
        let screen = (cnt as usize >> 8 & 31) * 0x800;
        let size = 128i32 << (cnt >> 14);
        let wrap = cnt & 0x2000 != 0;
        let [mut fx, mut fy] = self.reference[n - 2];
        let pa = io16(io, 0x20 + (n - 2) * 16) as i16 as i32;
        let pc = io16(io, 0x24 + (n - 2) * 16) as i16 as i32;
        for pixel in out.iter_mut() {
            let (mut x, mut y) = (fx >> 8, fy >> 8);
            fx = fx.wrapping_add(pa);
            fy = fy.wrapping_add(pc);
            if wrap {
                x &= size - 1;
                y &= size - 1;
            } else if x < 0 || y < 0 || x >= size || y >= size {
                continue;
            }
            let tile = self.vram[(screen + (y / 8 * (size / 8) + x / 8) as usize) & 0xffff];
            let at = chars + tile as usize * 64 + (y & 7) as usize * 8 + (x & 7) as usize;
            let index = self.vram[at & 0xffff] as usize;
            if index != 0 {
                *pixel = self.color(index);
            }
        }
    }

    fn bitmap_line(&self, control: u16, io: &[u8], out: &mut [u16; WIDTH]) {
        let mode = control & 7;
        let page = if control & 0x10 != 0 { 0xa000 } else { 0 };
        let (w, h) = if mode == 5 {
            (160, 128)
        } else {
            (WIDTH as i32, HEIGHT as i32)
        };
        let [mut fx, mut fy] = self.reference[0];
        let pa = io16(io, 0x20) as i16 as i32;
        let pc = io16(io, 0x24) as i16 as i32;
        for pixel in out.iter_mut() {
            let (x, y) = (fx >> 8, fy >> 8);
            fx = fx.wrapping_add(pa);
            fy = fy.wrapping_add(pc);
            if x < 0 || y < 0 || x >= w || y >= h {
                continue;
            }
            let at = (y * w + x) as usize;
            if mode == 4 {
                let index = self.vram[page + at] as usize;
                if index != 0 {
                    *pixel = self.color(index);
                }
            } else {
                let at = at * 2 + if mode == 5 { page } else { 0 };
                *pixel = u16::from_le_bytes([self.vram[at], self.vram[at + 1]]) & 0x7fff;
            }
        }
    }

    fn sprite_line(&self, y: usize, control: u16, io: &[u8], line: &mut Line) {
        const SIZES: [[(i32, i32); 4]; 3] = [
            [(8, 8), (16, 16), (32, 32), (64, 64)],
            [(16, 8), (32, 8), (32, 16), (64, 32)],
            [(8, 16), (8, 32), (16, 32), (32, 64)],
        ];
        let linear = control & 0x40 != 0;
        let bitmap = control & 7 >= 3;
        let mosaic_x = (io[0x4d] & 15) as i32 + 1;
        let mosaic_y = (io[0x4d] >> 4) as i32 + 1;
        for entry in self.oam.as_chunks::<8>().0 {
            let a0 = u16::from_le_bytes([entry[0], entry[1]]);
            let a1 = u16::from_le_bytes([entry[2], entry[3]]);
            let a2 = u16::from_le_bytes([entry[4], entry[5]]);
            let affine = a0 & 0x100 != 0;
            if !affine && a0 & 0x200 != 0 {
                continue;
            }
            let mode = a0 >> 10 & 3;
            let shape = (a0 >> 14) as usize;
            if shape == 3 || mode == 3 {
                continue;
            }
            let (w, h) = SIZES[shape][(a1 >> 14) as usize];
            let double = affine && a0 & 0x200 != 0;
            let (box_w, box_h) = if double { (w * 2, h * 2) } else { (w, h) };
            let mut row = (y as i32 - (a0 & 255) as i32) & 255;
            if row >= box_h {
                continue;
            }
            let mut left = (a1 & 511) as i32;
            if left >= 256 {
                left -= 512;
            }
            let mosaic = a0 & 0x1000 != 0;
            if mosaic {
                row = (row - y as i32 % mosaic_y).max(0);
            }
            let deep = a0 & 0x2000 != 0;
            let tile = (a2 & 1023) as usize;
            let priority = (a2 >> 10 & 3) as u8;
            let bank = (a2 >> 12) as usize;
            let matrix = affine.then(|| {
                let group = (a1 >> 9 & 31) as usize * 32;
                [6, 14, 22, 30].map(|o| {
                    i16::from_le_bytes([self.oam[group + o], self.oam[group + o + 1]]) as i32
                })
            });
            let step = if deep { 2 } else { 1 };
            let pitch = if linear { w as usize / 8 * step } else { 32 };
            for dx in 0..box_w {
                let x = left + dx;
                if !(0..WIDTH as i32).contains(&x) {
                    continue;
                }
                let x = x as usize;
                let dx = if mosaic {
                    (dx - x as i32 % mosaic_x).max(0)
                } else {
                    dx
                };
                let (tx, ty) = if let Some([pa, pb, pc, pd]) = matrix {
                    let (cx, cy) = (dx - box_w / 2, row - box_h / 2);
                    let tx = ((pa * cx + pb * cy) >> 8) + w / 2;
                    let ty = ((pc * cx + pd * cy) >> 8) + h / 2;
                    if tx < 0 || ty < 0 || tx >= w || ty >= h {
                        continue;
                    }
                    (tx, ty)
                } else {
                    (
                        if a1 & 0x1000 != 0 { w - 1 - dx } else { dx },
                        if a1 & 0x2000 != 0 { h - 1 - row } else { row },
                    )
                };
                let (tx, ty) = (tx as usize, ty as usize);
                let base = if deep && !linear { tile & !1 } else { tile };
                let number = (base + ty / 8 * pitch + tx / 8 * step) & 1023;
                // Bitmap modes take the lower half of sprite memory.
                if bitmap && number < 512 {
                    continue;
                }
                let start = number * 32;
                let index = if deep {
                    let at = (start + (ty & 7) * 8 + (tx & 7)) & 0x7fff;
                    self.vram[0x1_0000 + at] as usize
                } else {
                    let at = (start + (ty & 7) * 4 + (tx & 7) / 2) & 0x7fff;
                    let v = (self.vram[0x1_0000 + at] >> ((tx & 1) * 4) & 15) as usize;
                    if v == 0 {
                        0
                    } else {
                        bank * 16 + v
                    }
                };
                if index == 0 {
                    continue;
                }
                if mode == 2 {
                    line.obj_window[x] = true;
                } else if priority < line.obj[x].priority {
                    line.obj[x] = ObjPixel {
                        color: self.color(256 + index),
                        priority,
                        semi: mode == 1,
                    };
                }
            }
        }
    }

    fn compose(&mut self, y: usize, control: u16, io: &[u8], layers: u16, line: &Line) {
        // Back-to-front order is by priority; lower backgrounds win ties.
        let mut order = [(0u8, 0usize); 4];
        let mut count = 0;
        for priority in 0..4 {
            for n in 0..4 {
                if layers & 1 << n != 0 && io[8 + n * 2] & 3 == priority {
                    order[count] = (priority, n);
                    count += 1;
                }
            }
        }
        let windows = control & 0xe000 != 0;
        let inside = |n: usize| {
            if control & (0x2000 << n) == 0 {
                return None;
            }
            let h = io16(io, 0x40 + n * 2);
            let v = io16(io, 0x44 + n * 2);
            let range = |a: u16, limit: usize| {
                let (start, mut end) = ((a >> 8) as usize, (a & 255) as usize);
                if end > limit || start > end && end == 0 {
                    end = limit;
                }
                (start, end)
            };
            let (top, bottom) = range(v, HEIGHT);
            let in_y = if top <= bottom {
                (top..bottom).contains(&y)
            } else {
                y >= top || y < bottom
            };
            in_y.then(|| range(h, WIDTH))
        };
        let spans = [inside(0), inside(1)];
        let backdrop = self.color(0);
        let blend = io16(io, 0x50);
        let effect = blend >> 6 & 3;
        let alpha = io16(io, 0x52);
        let eva = (alpha & 31).min(16) as u32;
        let evb = (alpha >> 8 & 31).min(16) as u32;
        let evy = (io16(io, 0x54) & 31).min(16) as u32;
        for x in 0..WIDTH {
            let mut mask = 0x3f;
            if windows {
                mask = io[0x4a];
                if control & 0x8000 != 0 && line.obj_window[x] {
                    mask = io[0x4b];
                }
                for n in [1, 0] {
                    if let Some((l, r)) = spans[n] {
                        let hit = if l <= r {
                            (l..r).contains(&x)
                        } else {
                            x >= l || x < r
                        };
                        if hit {
                            mask = io[0x48 + n];
                        }
                    }
                }
            }
            // The two front-most opaque layers; 4 is sprites, 5 the backdrop.
            let mut top = [(backdrop, 5usize); 2];
            let mut found = 0;
            let obj = line.obj[x];
            let mut obj_pending = obj.color != CLEAR && mask & 16 != 0;
            for &(priority, n) in &order[..count] {
                if obj_pending && obj.priority <= priority {
                    top[found] = (obj.color, 4);
                    found += 1;
                    obj_pending = false;
                    if found == 2 {
                        break;
                    }
                }
                let c = line.bg[n][x];
                if c != CLEAR && mask & 1 << n != 0 {
                    top[found] = (c, n);
                    found += 1;
                    if found == 2 {
                        break;
                    }
                }
            }
            if obj_pending && found < 2 {
                top[found] = (obj.color, 4);
            }
            let (mut out, first) = top[0];
            let (under, second) = top[1];
            let second_ok = blend & (0x100 << second) != 0;
            let mix = |a: u16, b: u16, wa: u32, wb: u32| {
                let channel = |s: u16| {
                    let v = ((a >> s & 31) as u32 * wa + (b >> s & 31) as u32 * wb) / 16;
                    (v.min(31) as u16) << s
                };
                channel(0) | channel(5) | channel(10)
            };
            if first == 4 && obj.semi && second_ok {
                out = mix(out, under, eva, evb);
            } else if mask & 32 != 0 && blend & (1 << first) != 0 {
                out = match effect {
                    1 if second_ok => mix(out, under, eva, evb),
                    2 => mix(out, 0x7fff, 16 - evy, evy),
                    3 => mix(out, 0, 16 - evy, evy),
                    _ => out,
                };
            }
            self.drawing[y * WIDTH + x] = out;
        }
    }
}
