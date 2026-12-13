//! DMG and CGB LCD pipeline, clocked once per dot by the shared bus.
//!
//! The physical line, readable LY and mode, and the sources of the STAT
//! interrupt do not all change together. Keep those signals distinct. In
//! particular, LY advances before the visible mode number changes and it
//! reads zero for most of line 153.

use serde::{Deserialize, Serialize};

const OAM: u8 = 2;
const TRANSFER: u8 = 3;
const HBLANK: u8 = 0;
const VBLANK: u8 = 1;

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
struct Sprite {
    x: u8,
    row: u8,
    oam: u8,
}

/// The BG FIFO stores an eight-pixel row as two bitplanes. Fetching the
/// next row overlaps output of the current one. An OBJ fetch steals dots
/// from the background fetcher and merges into a separate eight-pixel ring.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Pipeline {
    x: u8,
    discard: u8,
    window: bool,
    tile_x: u8,
    phase: u8,
    tile_id: u8,
    lo: u8,
    hi: u8,
    row_lo: u8,
    row_hi: u8,
    remaining: u8,

    sprites: [Sprite; 10],
    count: u8,
    next: u8,
    last_tile: Option<i16>,
    obj_wait: u8,
    obj_row: u16,
    obj_attr: u8,
    obj_lo: u8,
    obj_pixels: [u8; 8],
}

/// State that exists only on Game Boy Color. It is kept apart so that
/// original Game Boy save states keep their layout.
#[derive(Clone, Serialize, Deserialize)]
pub struct Color {
    /// Last completed frame as RGB555, red in the low bits.
    pub frame: Vec<u16>,
    drawing: Vec<u16>,
    bg_ram: Vec<u8>,
    obj_ram: Vec<u8>,
    bcps: u8,
    ocps: u8,
    vbk: u8,
    fetch_attr: u8,
    row_attr: u8,
    obj_pal: [u8; 8],
    obj_index: [u8; 8],
    /// Set on entry to HBlank; the bus consumes it to step HDMA.
    pub(crate) hblank: bool,
}

impl Default for Color {
    fn default() -> Self {
        Self {
            frame: vec![0x7fff; 160 * 144],
            drawing: vec![0x7fff; 160 * 144],
            bg_ram: vec![0xff; 64],
            obj_ram: vec![0xff; 64],
            bcps: 0,
            ocps: 0,
            vbk: 0,
            fetch_attr: 0,
            row_attr: 0,
            obj_pal: [0; 8],
            obj_index: [0; 8],
            hblank: false,
        }
    }
}

impl Color {
    fn valid(&self) -> bool {
        self.frame.len() == 160 * 144
            && self.drawing.len() == 160 * 144
            && self.bg_ram.len() == 64
            && self.obj_ram.len() == 64
            && self.vbk <= 1
            && self.obj_pal.iter().all(|&p| p < 8)
    }
}

fn rgb555(ram: &[u8], palette: u8, color: u8) -> u16 {
    let at = (palette as usize & 7) * 8 + color as usize * 2;
    u16::from_le_bytes([ram[at], ram[at + 1]]) & 0x7fff
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Ppu {
    /// Last completed frame. Each byte is already mapped through BGP/OBPx.
    pub frame: Vec<u8>,
    pub frames: u64,
    pub vram: Vec<u8>,
    pub oam: Vec<u8>,
    pub dma_active: bool,
    pub ly: u8,
    pub dot: u16,
    pub mode: u8,
    line: u8,
    lcdc: u8,
    stat: u8,
    lyc: u8,
    coincidence: bool,
    stat_line: bool,
    stat_sources: u8,
    stat_glitch: u8,
    scy: u8,
    scx: u8,
    bgp: u8,
    obp0: u8,
    obp1: u8,
    wy: u8,
    wx: u8,
    sampled_wx: u8,
    wy_met: bool,
    window_line: u8,
    wx_carry: bool,
    first_frame: bool,
    drawing: Vec<u8>,
    pipe: Pipeline,
    lcd_sample: Option<(u16, u8, u8)>,
    #[serde(skip)]
    pub color: Option<Box<Color>>,
}

impl Default for Ppu {
    fn default() -> Self {
        // DMG after the boot ROM has unmapped itself. LY already reads 0
        // during the tail of VBlank. No proprietary boot graphics are used.
        Self {
            frame: vec![0; 160 * 144],
            frames: 0,
            vram: vec![0; 0x2000],
            oam: vec![0; 0xa0],
            dma_active: false,
            ly: 0,
            dot: 432,
            line: 153,
            mode: VBLANK,
            lcdc: 0x91,
            stat: 0,
            lyc: 0,
            coincidence: true,
            stat_line: false,
            stat_sources: 0x10,
            stat_glitch: 0,
            scy: 0,
            scx: 0,
            bgp: 0xfc,
            obp0: 0xff,
            obp1: 0xff,
            wy: 0,
            wx: 0,
            sampled_wx: 0,
            wy_met: false,
            window_line: 0,
            wx_carry: false,
            first_frame: false,
            drawing: vec![0; 160 * 144],
            pipe: Pipeline::default(),
            lcd_sample: None,
            color: None,
        }
    }
}

impl Ppu {
    /// Recreate the VRAM layout left by the boot sequence using *only* the
    /// active cartridge's 48 header bytes. Each source bit covers a 2x2
    /// square in the 12x2 tile banner. Tile 25 holds a registration mark.
    pub(crate) fn after_boot(rom: &[u8]) -> Self {
        let mut p = Self::default();
        for (pair, &byte) in rom[0x104..0x134].iter().enumerate() {
            for row in 0..2 {
                let nibble = byte >> (4 - 4 * row);
                let mut pixels = 0u8;
                for bit in 0..4 {
                    if nibble & (1 << bit) != 0 {
                        pixels |= 3 << (bit * 2);
                    }
                }
                let addr = 16 + pair * 8 + row * 4;
                p.vram[addr] = pixels;
                p.vram[addr + 2] = pixels;
            }
        }
        let circled_r = [
            0b00111100, 0b01000010, 0b10111001, 0b10100101, 0b10111001, 0b10100101, 0b01000010,
            0b00111100,
        ];
        for (i, pixels) in circled_r.into_iter().enumerate() {
            p.vram[0x190 + i * 2] = pixels;
        }
        for i in 0..12 {
            p.vram[0x1904 + i] = 1 + i as u8;
            p.vram[0x1924 + i] = 13 + i as u8;
        }
        p.vram[0x1910] = 25;
        p
    }

    /// Color hardware after boot: two VRAM banks and white palettes.
    pub(crate) fn after_color_boot() -> Self {
        Self {
            vram: vec![0; 0x4000],
            color: Some(Box::default()),
            ..Self::default()
        }
    }

    #[inline]
    fn vram_bank(&self) -> usize {
        self.color.as_ref().map_or(0, |c| c.vbk as usize * 0x2000)
    }

    /// CPU-side VRAM address in the selected bank, ignoring display locks.
    pub(crate) fn vram_index(&self, addr: u16) -> usize {
        (addr as usize & 0x1fff) + self.vram_bank()
    }

    #[inline]
    fn window_enabled(&self) -> bool {
        // On CGB, LCDC bit 0 is object priority and no longer hides the window.
        self.lcdc & 0x20 != 0 && (self.lcdc & 1 != 0 || self.color.is_some())
    }

    /// Bound all indices restored from an external snapshot before resuming.
    pub fn valid(&self) -> bool {
        let p = &self.pipe;
        self.vram.len() == if self.color.is_some() { 0x4000 } else { 0x2000 }
            && self.color.as_ref().is_none_or(|c| c.valid())
            && self.oam.len() == 160
            && self.frame.len() == 160 * 144
            && self.drawing.len() == 160 * 144
            && self.frame.iter().chain(&self.drawing).all(|&v| v < 4)
            && self.line < 154
            && self.ly < 154
            && self.dot < 456
            && self.mode <= 3
            && p.x <= 160
            && p.remaining <= 8
            && p.phase <= 6
            && p.discard <= 15
            && self
                .lcd_sample
                .is_none_or(|(ptr, pal, idx)| ptr < 23040 && pal < 3 && idx < 4)
            && p.count <= 10
            && p.next <= p.count
            && (p.obj_wait == 0 || (p.next != 0 && p.sprites[p.next as usize - 1].x < 168))
            && p.obj_row < 4095
            && p.sprites.iter().all(|s| s.oam <= 156 && s.row < 16)
    }

    #[inline]
    fn enabled(&self) -> bool {
        self.lcdc & 0x80 != 0
    }

    /// Powering the LCD off clears the displayed image without incrementing
    /// the frame counter. It stays blank through the first scan after startup.
    pub fn lcd_blanked(&self) -> bool {
        !self.enabled() || self.first_frame
    }

    pub fn read(&self, addr: u16) -> u8 {
        match addr {
            // The read lock arrives a machine cycle ahead of the visible
            // mode transition. LCD startup does not have the first OAM scan.
            0x8000..=0x9fff if self.mode != TRANSFER && !(self.mode == OAM && self.dot >= 76) => {
                self.vram[self.vram_index(addr)]
            }
            0xfe00..=0xfe9f
                if self.mode < OAM && !(self.dot >= 452 && self.line < 143) && !self.dma_active =>
            {
                self.oam[(addr - 0xfe00) as usize]
            }
            0xff40 => self.lcdc,
            0xff41 => 0x80 | self.stat | (self.coincidence as u8) << 2 | self.mode,
            0xff42 => self.scy,
            0xff43 => self.scx,
            0xff44 => self.ly,
            0xff45 => self.lyc,
            0xff47 => self.bgp,
            0xff48 => self.obp0,
            0xff49 => self.obp1,
            0xff4a => self.wy,
            0xff4b => self.wx,
            0xff4f | 0xff68..=0xff6b => self.color.as_ref().map_or(0xff, |c| match addr {
                0xff4f => 0xfe | c.vbk,
                0xff68 => 0x40 | c.bcps,
                0xff6a => 0x40 | c.ocps,
                _ if self.mode == TRANSFER => 0xff,
                0xff69 => c.bg_ram[(c.bcps & 63) as usize],
                _ => c.obj_ram[(c.ocps & 63) as usize],
            }),
            _ => 0xff,
        }
    }

    pub fn write(&mut self, addr: u16, val: u8, iflag: &mut u8) {
        match addr {
            0x8000..=0x9fff if self.mode != TRANSFER => {
                let at = self.vram_index(addr);
                self.vram[at] = val
            }
            // OAM has a brief write-only slot at the end of the scan.
            0xfe00..=0xfe9f
                if !self.dma_active && (self.mode < OAM || self.mode == OAM && self.dot >= 76) =>
            {
                self.oam[(addr - 0xfe00) as usize] = val
            }
            0xff40 => {
                let was_on = self.enabled();
                self.lcdc = val;
                if was_on && !self.enabled() {
                    self.line = 0;
                    self.dot = 0;
                    self.ly = 0;
                    self.mode = HBLANK;
                    self.stat_sources = 0;
                    self.stat_glitch = 0;
                    self.wy_met = false;
                    self.wx_carry = false;
                    self.window_line = 0;
                    self.lcd_sample = None;
                    self.frame.fill(0);
                    if let Some(c) = &mut self.color {
                        c.frame.fill(0x7fff);
                    }
                    // The LY comparator retains its last output with LCD
                    // power off, including whether that source held STAT high.
                    self.stat_line = self.stat & 0x40 != 0 && self.coincidence;
                } else if !was_on && self.enabled() {
                    self.first_frame = true;
                    self.coincidence = self.lyc == 0;
                    self.wy_met = self.wy == 0;
                    self.pipe = Pipeline::default();
                    self.update_stat(iflag);
                }
            }
            0xff41 => {
                self.stat = val & 0x78;
                if self.enabled() {
                    // DMG briefly drives all four interrupt selects high.
                    if self.color.is_none() {
                        self.stat_glitch = 4;
                    }
                    self.update_stat(iflag);
                }
            }
            0xff42 => self.scy = val,
            0xff43 => self.scx = val,
            0xff45 => {
                self.lyc = val;
                if self.enabled() {
                    self.coincidence = self.comparing() && self.ly == self.lyc;
                    self.update_stat(iflag);
                }
            }
            0xff47..=0xff49 => {
                // A coincident palette write combines the old and new shade bits.
                if let Some((pos, reg, color)) = self.lcd_sample {
                    if addr == 0xff47 + reg as u16 {
                        self.drawing[pos as usize] |= palette(val, color);
                    }
                }
                match addr {
                    0xff47 => self.bgp = val,
                    0xff48 => self.obp0 = val,
                    _ => self.obp1 = val,
                }
            }
            0xff4a => self.wy = val,
            0xff4b => self.wx = val,
            0xff4f | 0xff68..=0xff6b => {
                let locked = self.mode == TRANSFER;
                let Some(c) = &mut self.color else { return };
                match addr {
                    0xff4f => c.vbk = val & 1,
                    0xff68 => c.bcps = val & 0xbf,
                    0xff6a => c.ocps = val & 0xbf,
                    _ => {
                        let (ram, index) = if addr == 0xff69 {
                            (&mut c.bg_ram, &mut c.bcps)
                        } else {
                            (&mut c.obj_ram, &mut c.ocps)
                        };
                        // The index still advances when the write is locked out.
                        if !locked {
                            ram[(*index & 63) as usize] = val;
                        }
                        if *index & 0x80 != 0 {
                            *index = 0x80 | (*index + 1) & 63;
                        }
                    }
                }
            }
            _ => (),
        }
    }

    fn comparing(&self) -> bool {
        if self.line == 153 {
            !(4..8).contains(&self.dot)
        } else {
            self.dot < 452
        }
    }

    fn update_stat(&mut self, iflag: &mut u8) {
        let mask = if self.stat_glitch > 0 {
            0x78
        } else {
            self.stat
        };
        let sources = self.stat_sources | if self.coincidence { 0x40 } else { 0 };
        let high = sources & mask != 0;
        if high && !self.stat_line {
            *iflag |= 2;
        }
        self.stat_line = high;
    }

    fn start_line(&mut self, iflag: &mut u8) {
        self.dot = 0;
        self.line = if self.line == 153 { 0 } else { self.line + 1 };
        self.ly = self.line;
        self.coincidence = self.ly == self.lyc;
        self.lcd_sample = None;
        if self.line < 144 {
            self.mode = OAM;
            self.stat_sources = 0x20;
            self.wy_met |= self.ly == self.wy;
            self.scan_sprite(4);
        } else {
            self.mode = VBLANK;
            self.stat_sources = 0x10;
            if self.line == 144 {
                // Both the VBlank and OAM STAT sources pulse here on DMG.
                self.stat_sources |= 0x20;
                *iflag |= 1;
                self.frames = self.frames.wrapping_add(1);
                if !self.first_frame {
                    std::mem::swap(&mut self.frame, &mut self.drawing);
                    if let Some(c) = &mut self.color {
                        std::mem::swap(&mut c.frame, &mut c.drawing);
                    }
                }
                self.first_frame = false;
                self.wy_met = false;
                self.window_line = 0;
                self.wx_carry = false;
            }
        }
        self.update_stat(iflag);
    }

    #[inline]
    pub fn tick(&mut self, iflag: &mut u8) {
        self.dot_inner(iflag);
        // The left-edge comparator sees WX from the previous dot.
        self.sampled_wx = self.wx;
    }

    fn dot_inner(&mut self, iflag: &mut u8) {
        if !self.enabled() {
            return;
        }
        self.dot += 1;
        self.lcd_sample = None;
        if self.stat_glitch != 0 {
            self.stat_glitch -= 1;
            if self.stat_glitch == 0 {
                self.update_stat(iflag);
            }
        }
        match self.dot {
            456 => self.start_line(iflag),
            452 if self.line < 153 => {
                self.ly = self.line + 1;
                self.coincidence = false;
                if self.line < 143 {
                    self.stat_sources = 0x20;
                }
                self.update_stat(iflag);
            }
            // Dot 0 is the LY comparator latch. The 80-dot OAM search
            // straddles the boundary, starting three dots before it.
            453 if self.line < 143 || self.line == 153 => {
                self.mode = OAM;
                self.pipe = Pipeline::default();
            }
            454 if self.mode == OAM => self.scan_sprite(0),
            4 if self.line == 144 => {
                self.stat_sources = 0x10;
                self.update_stat(iflag);
            }
            4 if self.line == 153 => {
                self.ly = 0;
                self.coincidence = false;
                self.update_stat(iflag);
            }
            8 if self.line == 153 => {
                self.coincidence = self.lyc == 0;
                self.update_stat(iflag);
            }
            _ if self.line >= 144 => (),
            1..=76 => {
                if self.dot & 1 == 0 && self.mode == OAM {
                    self.scan_sprite(self.dot as usize * 2 + 4);
                }
            }
            77 => {
                self.mode = TRANSFER;
                self.stat_sources = 0;
                self.update_stat(iflag);
            }
            85 => {
                self.pipe.discard = self.scx & 7;
            }
            // Fetch the initial BG row on dots 87–92. The LCD starts on 95.
            87 => self.fetch_bg(),
            88..=451 if self.pipe.x < 160 => {
                if self.dot < 95
                    && !self.pipe.window
                    && self.sampled_wx as u16 == self.dot - 88
                    && self.window_enabled()
                    && self.wy_met
                {
                    let fine = self.pipe.discard;
                    self.start_window();
                    self.pipe.discard = 7 - self.sampled_wx;
                    if self.sampled_wx == 0 && fine > 0 {
                        self.pipe.discard += fine + 1;
                    }
                }
                if self.dot < 95 && !self.pipe.window {
                    self.fetch_bg();
                    return;
                }
                if self.stat_sources == 8 {
                    if self.mode != HBLANK {
                        if let Some(c) = &mut self.color {
                            c.hblank = true;
                        }
                    }
                    self.mode = HBLANK;
                }
                self.transfer_dot();
                if self.pipe.x >= 154 && self.stat_sources == 0 && self.tail_ready() {
                    self.stat_sources = 8;
                    self.update_stat(iflag);
                }
            }
            _ => (),
        }
    }

    // STAT can signal HBlank while the final six pixels drain to the LCD.
    // Account for remaining stalls before releasing CPU access to VRAM.
    fn tail_ready(&self) -> bool {
        let p = &self.pipe;
        let pending_fetch = if p.remaining == 0 { 6 - p.phase } else { 0 };
        let pending_obj =
            self.lcdc & 2 != 0 && p.next < p.count && p.sprites[p.next as usize].x < 168;
        let pending_win =
            self.wy_met && !p.window && self.window_enabled() && (p.x + 7..166).contains(&self.wx);
        !pending_obj
            && !pending_win
            && (p.obj_wait as usize + pending_fetch as usize + p.discard as usize + 160
                - p.x as usize)
                <= 6
    }

    /// During an OAM scan, the DMG CPU address bus and 16-bit incrementer
    /// interfere with the row under the PPU read head, even for FEa0..FEff.
    /// This is distinct from the ordinary access lockout. The address and
    /// value on the CPU side don't select which *bytes* are corrupted.
    pub(crate) fn corrupt_oam(&mut self, read: bool, idu: bool) {
        if self.color.is_some() || self.mode != OAM || self.dot >= 76 || self.dma_active {
            return;
        }
        // At the bus sample following an M-cycle, the first row is already
        // latched. The remaining 19 rows are susceptible, one per M-cycle.
        let row = (self.dot as usize / 4 + 1) * 8;
        let ram = &mut self.oam;
        if read && idu && (32..152).contains(&row) {
            for i in row..row + 2 {
                let (a, b, c, d) = (ram[i - 16], ram[i - 8], ram[i], ram[i - 4]);
                ram[i - 8] = (b & (a | c | d)) | (a & c & d);
            }
            ram.copy_within(row - 8..row, row - 16);
            ram.copy_within(row - 8..row, row);
        }
        // Both buses operate on words. Applying the same bitwise formula to
        // each of the two bytes is independent of host byte order.
        for i in row..row + 2 {
            let (a, b, c) = (ram[i], ram[i - 8], ram[i - 4]);
            ram[i] = if read {
                b | (a & c)
            } else {
                ((a ^ c) & (b ^ c)) ^ c
            };
        }
        ram.copy_within(row - 6..row, row + 2);
    }

    fn scan_sprite(&mut self, offset: usize) {
        if self.dma_active || self.pipe.count == 10 {
            return;
        }
        let row = (self.ly + 16).wrapping_sub(self.oam[offset]);
        if row >= if self.lcdc & 4 == 0 { 8 } else { 16 } {
            return;
        }
        let sprite = Sprite {
            x: self.oam[offset + 1],
            row,
            oam: offset as u8,
        };
        // Selection is in OAM order, but drawing is in increasing X order.
        // Stable insertion keeps lower OAM addresses ahead on ties.
        let mut i = self.pipe.count as usize;
        while i > 0 && self.pipe.sprites[i - 1].x > sprite.x {
            self.pipe.sprites[i] = self.pipe.sprites[i - 1];
            i -= 1;
        }
        self.pipe.sprites[i] = sprite;
        self.pipe.count += 1;
    }

    #[inline]
    fn tile_index(&self, col: u8, y: u8, window: bool) -> u8 {
        let base = if self.lcdc & if window { 0x40 } else { 8 } == 0 {
            0x1800
        } else {
            0x1c00
        };
        self.vram[base + (y as usize / 8) * 32 + (col as usize & 31)]
    }

    #[inline]
    fn tile_row(&self, id: u8, y: u8) -> usize {
        let tile = if self.lcdc & 0x10 != 0 {
            id as usize
        } else {
            (256 + id as i8 as i16) as usize
        };
        tile * 16 + (y as usize & 7) * 2
    }

    /// Row address for the tile being fetched, honouring CGB bank and Y flip.
    #[inline]
    fn fetch_address(&self, id: u8, y: u8) -> usize {
        let attr = self.color.as_ref().map_or(0, |c| c.fetch_attr);
        let y = if attr & 0x40 != 0 { !y } else { y };
        self.tile_row(id, y) + if attr & 8 != 0 { 0x2000 } else { 0 }
    }

    /// The entire selected background map in display shades, without the
    /// scrolling viewport, sprites, CPU VRAM locks or window overlay.
    pub fn bg_pixel(&self, x: u8, y: u8) -> u8 {
        let row = self.tile_row(self.tile_index(x / 8, y, false), y);
        let bit = 7 - (x & 7);
        let color = (self.vram[row] >> bit & 1) | ((self.vram[row + 1] >> bit & 1) << 1);
        palette(self.bgp, color)
    }

    #[inline]
    fn fetch_bg(&mut self) {
        if self.pipe.phase == 6 {
            return;
        }
        self.pipe.phase += 1;
        if self.pipe.phase & 1 != 0 {
            return;
        }
        // Disabling the window changes the next tile-map read. Pixels
        // already in the FIFO still drain without a restart penalty.
        if self.pipe.phase == 2 && self.pipe.window && !self.window_enabled() {
            self.pipe.window = false;
            self.pipe.tile_x = (self.pipe.x + self.pipe.remaining).div_ceil(8);
            self.pipe.last_tile = None;
        }
        // On DMG, SCY is sampled separately for each bitplane.
        let y = if self.pipe.window {
            self.window_line.wrapping_sub(1)
        } else {
            self.line.wrapping_add(self.scy)
        };
        match self.pipe.phase {
            2 => {
                let col = if self.pipe.window {
                    self.pipe.tile_x
                } else {
                    self.pipe.tile_x.wrapping_add(self.scx / 8)
                };
                self.pipe.tile_id = self.tile_index(col, y, self.pipe.window);
                let map = if self.lcdc & if self.pipe.window { 0x40 } else { 8 } == 0 {
                    0x3800
                } else {
                    0x3c00
                };
                if let Some(c) = &mut self.color {
                    c.fetch_attr = self.vram[map + (y as usize / 8) * 32 + (col as usize & 31)];
                }
            }
            4 => self.pipe.lo = self.vram[self.fetch_address(self.pipe.tile_id, y)],
            6 => self.pipe.hi = self.vram[self.fetch_address(self.pipe.tile_id, y) + 1],
            _ => (),
        }
    }

    #[inline]
    fn start_window(&mut self) {
        self.pipe.window = true;
        self.pipe.tile_x = 0;
        self.pipe.phase = 0;
        self.pipe.remaining = 0;
        self.pipe.last_tile = None;
        self.window_line = self.window_line.wrapping_add(1);
        self.pipe.discard = 0;
    }

    fn begin_obj(&mut self, sprite: Sprite) {
        let pos = if self.pipe.window {
            sprite.x as i16 - 1 - self.wx as i16
        } else {
            sprite.x as i16 - 8
                + if sprite.x == 0 {
                    0
                } else {
                    (self.scx & 7) as i16
                }
        };
        // Only the first object beginning on this BG tile needs to wait for
        // the BG fetcher. Each object itself occupies three two-dot stages.
        let tile = pos >> 3;
        let extra = if self.pipe.last_tile == Some(tile) {
            0
        } else {
            5u8.saturating_sub((pos & 7) as u8)
        };
        self.pipe.last_tile = Some(tile);
        self.pipe.obj_wait = 6 + extra;
    }

    fn fetch_obj(&mut self) {
        let s = self.pipe.sprites[(self.pipe.next - 1) as usize];
        match self.pipe.obj_wait {
            // BG can complete its last fetch on the dot the OBJ takes over.
            6.. => self.fetch_bg(),
            3 => {
                let attr = self.oam[s.oam as usize + 3];
                let tall = self.lcdc & 4 != 0;
                let id = self.oam[s.oam as usize + 2] & if tall { 0xfe } else { 0xff };
                let mask = if tall { 15 } else { 7 };
                let row = if attr & 0x40 != 0 { !s.row } else { s.row } & mask;
                self.pipe.obj_row = id as u16 * 16 + row as u16 * 2;
                self.pipe.obj_attr = attr;
                self.pipe.obj_lo = self.vram[self.pipe.obj_row as usize + self.obj_bank()];
            }
            1 => {
                let lo = self.pipe.obj_lo;
                let hi = self.vram[self.pipe.obj_row as usize + 1 + self.obj_bank()];
                let attr = self.pipe.obj_attr;
                for col in 8u8.saturating_sub(s.x)..8 {
                    let bit = if attr & 0x20 == 0 { 7 - col } else { col };
                    let color = (lo >> bit & 1) | ((hi >> bit & 1) << 1);
                    let slot = ((s.x + col) & 7) as usize;
                    let dest = &mut self.pipe.obj_pixels[slot];
                    if let Some(c) = &mut self.color {
                        // CGB priority follows OAM order, not X position.
                        if color != 0 && (*dest == 0 || s.oam < c.obj_index[slot]) {
                            *dest = (attr & 0x80) | color;
                            c.obj_pal[slot] = attr & 7;
                            c.obj_index[slot] = s.oam;
                        }
                    } else if *dest == 0 && color != 0 {
                        *dest = (attr & 0x90) | color;
                    }
                }
            }
            _ => (),
        }
        self.pipe.obj_wait -= 1;
    }

    #[inline]
    fn obj_bank(&self) -> usize {
        if self.color.is_some() && self.pipe.obj_attr & 8 != 0 {
            0x2000
        } else {
            0
        }
    }

    #[inline]
    fn latch_row(&mut self) {
        self.pipe.row_lo = self.pipe.lo;
        self.pipe.row_hi = self.pipe.hi;
        if let Some(c) = &mut self.color {
            c.row_attr = c.fetch_attr;
            if c.row_attr & 0x20 != 0 {
                self.pipe.row_lo = self.pipe.row_lo.reverse_bits();
                self.pipe.row_hi = self.pipe.row_hi.reverse_bits();
            }
        }
        self.pipe.remaining = 8;
        self.pipe.phase = 0;
        self.pipe.tile_x = self.pipe.tile_x.wrapping_add(1);
    }

    fn transfer_dot(&mut self) {
        if self.pipe.obj_wait > 0 {
            self.fetch_obj();
            return;
        }
        let x = self.pipe.x;
        if self.pipe.discard == 0 && (self.pipe.remaining > 0 || self.pipe.phase == 6) {
            // Objects left of screen X zero are fetched before WX = 7 can
            // start the first window row. Their visible pixels survive the switch.
            if x == 0 && !self.pipe.window && self.lcdc & 2 != 0 && self.pipe.next < self.pipe.count
            {
                let s = self.pipe.sprites[self.pipe.next as usize];
                if s.x < 8 {
                    self.pipe.next += 1;
                    self.begin_obj(s);
                    self.fetch_obj();
                    return;
                }
            }
            let enabled = self.window_enabled();
            if self.pipe.window
                && enabled
                && self.pipe.remaining == 0
                && self.wx == x + 7
                && self.pipe.tile_x > 0
            {
                // Re-triggering the window at a tile boundary inserts a blank pixel.
                let at = self.line as usize * 160 + x as usize;
                self.drawing[at] = palette(self.bgp, 0);
                if let Some(c) = &mut self.color {
                    self.drawing[at] = 0;
                    c.drawing[at] = rgb555(&c.bg_ram, c.row_attr, 0);
                }
                self.pipe.x += 1;
                return;
            } else if !self.pipe.window && self.wy_met && enabled {
                let carry = self.wx_carry && x == 0;
                self.wx_carry = false;
                if self.wx == 166 && x == 159 {
                    // DMG carries the last-column trigger into the next line.
                    self.wx_carry = true;
                } else if carry || self.wx == x + 7 {
                    self.start_window();
                }
            }
            if self.pipe.remaining == 0
                && self.pipe.phase == 6
                && self.pipe.next < self.pipe.count
                && self.pipe.sprites[self.pipe.next as usize].x == x + 8
            {
                // An aligned object fetch can stall the next tile after this one latches.
                self.latch_row();
            }
            if self.pipe.remaining > 0 || self.pipe.phase == 6 {
                while self.pipe.next < self.pipe.count {
                    let s = self.pipe.sprites[self.pipe.next as usize];
                    if s.x > x + 8 {
                        break;
                    }
                    self.pipe.next += 1;
                    if self.lcdc & 2 != 0 {
                        self.begin_obj(s);
                        self.fetch_obj();
                        return;
                    }
                }
            }
        }

        if self.pipe.remaining == 0 {
            if self.pipe.phase < 6 {
                self.fetch_bg();
                return;
            }
            self.latch_row();
        }
        self.fetch_bg();
        self.pipe.remaining -= 1;
        if self.pipe.discard > 0 {
            self.pipe.discard -= 1;
            return;
        }

        let bit = self.pipe.remaining;
        let bg = if self.lcdc & 1 != 0 || self.color.is_some() {
            (self.pipe.row_lo >> bit & 1) | ((self.pipe.row_hi >> bit & 1) << 1)
        } else {
            0
        };
        let obj = std::mem::take(&mut self.pipe.obj_pixels[(x & 7) as usize]);
        // Resolve object priority before comparing the winning object with
        // the raw BG index. Palette conversion happens only at the LCD.
        let pos = self.line as u16 * 160 + x as u16;
        if let Some(c) = &mut self.color {
            let above = self.lcdc & 1 != 0 && bg != 0 && (obj | c.row_attr) & 0x80 != 0;
            let (index, rgb) = if self.lcdc & 2 != 0 && obj != 0 && !above {
                let palette = c.obj_pal[(x & 7) as usize];
                (obj & 3, rgb555(&c.obj_ram, palette, obj & 3))
            } else {
                (bg, rgb555(&c.bg_ram, c.row_attr, bg))
            };
            self.drawing[pos as usize] = index;
            c.drawing[pos as usize] = rgb;
            self.pipe.x += 1;
            return;
        }
        let shade = if self.lcdc & 2 != 0 && obj != 0 && (obj & 0x80 == 0 || bg == 0) {
            self.lcd_sample = Some((pos, 1 + ((obj >> 4) & 1), obj & 3));
            palette(
                if obj & 0x10 == 0 {
                    self.obp0
                } else {
                    self.obp1
                },
                obj & 3,
            )
        } else if self.lcdc & 1 != 0 {
            self.lcd_sample = Some((pos, 0, bg));
            palette(self.bgp, bg)
        } else {
            0
        };
        self.drawing[self.line as usize * 160 + x as usize] = shade;
        self.pipe.x += 1;
    }
}

#[inline]
fn palette(map: u8, color: u8) -> u8 {
    (map >> (color * 2)) & 3
}

#[cfg(test)]
mod tests {
    use super::*;

    fn advance(p: &mut Ppu, dots: usize) -> u8 {
        let mut flags = 0;
        for _ in 0..dots {
            p.tick(&mut flags);
        }
        flags
    }

    fn before_scan() -> Ppu {
        let mut p = Ppu {
            bgp: 0xe4,
            obp0: 0xe4,
            ..Ppu::default()
        };
        advance(&mut p, 20);
        p
    }

    fn line_zero() -> Ppu {
        let mut p = before_scan();
        advance(&mut p, 4);
        p
    }

    #[test]
    fn exact_frame_period_and_early_ly_reset() {
        let mut p = line_zero();
        assert_eq!((p.mode, p.ly), (OAM, 0));
        assert_eq!(advance(&mut p, 456 * 144 - 1) & 1, 0);
        assert_eq!(advance(&mut p, 1) & 1, 1);
        assert_eq!((p.mode, p.ly, p.frames), (VBLANK, 144, 1));
        advance(&mut p, 456 * 9);
        assert_eq!(p.ly, 153);
        advance(&mut p, 4);
        assert_eq!((p.mode, p.ly), (VBLANK, 0));
        advance(&mut p, 452);
        assert_eq!((p.mode, p.ly, p.dot), (OAM, 0, 0));
        advance(&mut p, 70224);
        assert_eq!(p.frames, 2);
    }

    #[test]
    fn lcd_power_cycle_invalidates_display_before_next_frame() {
        let mut p = line_zero();
        let mut flags = 0;
        let frames = p.frames;
        p.frame[0] = 3;
        assert!(!p.lcd_blanked());
        p.write(0xff40, 0, &mut flags);
        assert!(p.lcd_blanked());
        p.write(0xff40, 0x91, &mut flags);
        assert_eq!(p.frames, frames);
        assert_eq!(p.frame[0], 0);
        assert!(p.lcd_blanked());
        advance(&mut p, 70224);
        assert!(!p.lcd_blanked());
    }

    #[test]
    fn startup_and_bus_locks() {
        let mut p = line_zero();
        let mut f = 0;
        p.write(0xff40, 0, &mut f);
        p.write(0x8000, 7, &mut f);
        p.write(0xfe00, 9, &mut f);
        advance(&mut p, 456 * 3);
        assert_eq!((p.dot, p.ly), (0, 0));
        p.write(0xff40, 0x91, &mut f);
        advance(&mut p, 76);
        assert_eq!((p.mode, p.read(0x8000), p.read(0xfe00)), (HBLANK, 7, 9));
        advance(&mut p, 4);
        p.write(0x8000, 1, &mut f);
        p.write(0xfe00, 1, &mut f);
        assert_eq!(
            (p.mode, p.read(0x8000), p.read(0xfe00)),
            (TRANSFER, 255, 255)
        );
        advance(&mut p, 172);
        assert_eq!((p.mode, p.read(0x8000), p.read(0xfe00)), (HBLANK, 7, 9));
        advance(&mut p, 200);
        assert_eq!((p.ly, p.mode, p.read(0xfe00)), (1, HBLANK, 255));
        advance(&mut p, 4);
        assert_eq!((p.mode, p.read(0x8000), p.read(0xfe00)), (OAM, 7, 255));
        advance(&mut p, 76);
        assert_eq!(p.read(0x8000), 255);
        p.write(0xfe00, 3, &mut f);
        assert_eq!(p.oam[0], 3);
    }

    #[test]
    fn stat_is_an_edge_of_the_combined_sources() {
        let mut p = line_zero();
        let mut flags = 0;
        p.write(0xff41, 0x78, &mut flags);
        assert_eq!(flags, 2);
        // Coincidence keeps STAT high throughout the first transfer.
        assert_eq!(advance(&mut p, 456), 0);
        assert_eq!(advance(&mut p, 247), 0);
        assert_eq!(advance(&mut p, 1), 2);
        assert_eq!(advance(&mut p, 209), 0);
    }

    #[test]
    fn disabled_lcd_latches_comparison() {
        let mut p = line_zero();
        let mut f = 0;
        p.write(0xff40, 0, &mut f);
        p.write(0xff45, 1, &mut f);
        assert_eq!(p.read(0xff41), 0x84);
        p.write(0xff40, 0x91, &mut f);
        assert_eq!(p.read(0xff41), 0x80);
    }

    #[test]
    fn scx_window_and_sprite_fetch_costs() {
        for fine in 0..8 {
            let mut p = line_zero();
            p.scx = fine;
            advance(&mut p, 77 + 172 + fine as usize - 1);
            assert_eq!(p.mode, TRANSFER);
            advance(&mut p, 1);
            assert_eq!(p.mode, HBLANK);
        }
        let mut p = before_scan();
        p.lcdc |= 0x22;
        p.wx = 40;
        p.oam[..8].copy_from_slice(&[16, 8, 2, 0, 16, 9, 3, 0]);
        // Window restart + two sprites on a single tile.
        advance(&mut p, 4 + 77 + 172 + 6 + 11 + 6 - 1);
        assert_eq!(p.mode, TRANSFER);
        advance(&mut p, 1);
        assert_eq!(p.mode, HBLANK);
    }

    #[test]
    fn signed_tiles_wrapped_scrolling_and_palette_write() {
        let mut p = line_zero();
        p.lcdc &= !0x10;
        p.scx = 255;
        p.scy = 255;
        p.vram[0x1bff] = 0xff;
        p.vram[0x0fff] = 1;
        p.vram[0x100e] = 255;
        assert_eq!(p.bg_pixel(255, 255), 2);
        // At dot 99 fine scrolling still discards pixels before the LCD.
        let mut early = p.clone();
        advance(&mut early, 88 + 7 + 4);
        assert_eq!(early.pipe.x, 0);
        early.write(0xff47, 0xfc, &mut 0);
        advance(&mut early, 144 * 456);
        assert_eq!(&early.frame[..8], &[3; 8]);

        advance(&mut p, 94 + 7 + 4);
        assert_eq!(p.pipe.x, 4);
        advance(&mut p, 1);
        p.write(0xff47, 0xfc, &mut 0);
        advance(&mut p, 144 * 456);
        assert_eq!(&p.frame[..8], &[2, 1, 1, 1, 3, 3, 3, 3]);
    }

    #[test]
    fn scy_between_bitplane_reads_mixes_two_rows() {
        let mut p = line_zero();
        p.vram[0] = 0xff;
        p.vram[3] = 0xff;
        advance(&mut p, 90);
        p.write(0xff42, 1, &mut 0);
        advance(&mut p, 144 * 456);
        assert_eq!(&p.frame[0..8], &[3; 8]);
        assert_eq!(&p.frame[8..16], &[2; 8]);
    }

    #[test]
    fn disabling_window_drains_already_fetched_pixels() {
        let mut p = line_zero();
        p.lcdc |= 0x60;
        p.wx = 7;
        p.vram[0x1c00] = 1;
        p.vram[16] = 0xff;
        p.vram[1] = 0xff;
        advance(&mut p, 101);
        assert_eq!(p.pipe.x, 1);
        p.write(0xff40, p.lcdc & !0x20, &mut 0);
        advance(&mut p, 144 * 456);
        assert_eq!(&p.frame[..8], &[1; 8]);
        assert_eq!(&p.frame[8..16], &[2; 8]);
    }

    #[test]
    fn window_only_advances_on_lines_that_trigger_it() {
        let mut p = line_zero();
        p.lcdc |= 0x60;
        p.wx = 15;
        p.vram[0x1c00] = 1;
        p.vram[16] = 128;
        p.vram[19] = 128;
        advance(&mut p, 456);
        p.wx = 167;
        advance(&mut p, 456);
        p.wx = 15;
        advance(&mut p, 142 * 456);
        assert_eq!(&p.frame[7..10], &[0, 1, 0]);
        assert_eq!(p.frame[160 + 8], 0);
        assert_eq!(p.frame[320 + 8], 2);
    }

    #[test]
    fn first_ten_sprites_count_even_when_offscreen() {
        let mut p = before_scan();
        p.lcdc |= 2;
        for i in 0..11 {
            p.oam[4 * i] = 16;
        }
        p.oam[41] = 8;
        p.oam[42] = 1;
        p.vram[16] = 255;
        advance(&mut p, 4 + 144 * 456);
        assert_eq!(p.frame[0], 0);
    }

    #[test]
    fn sprite_priority_before_bg_and_transparency() {
        let mut p = before_scan();
        p.lcdc |= 2;
        p.oam[..12].copy_from_slice(&[16, 9, 2, 0, 16, 8, 1, 128, 16, 8, 3, 0]);
        p.vram[0x1801] = 4; // Blank tile after the first eight pixels.
        p.vram[0] = 0xc0; // BG index 1 at pixels 0..1
        p.vram[17] = 0xe0; // leftmost sprite index 2 at 0..2
        p.vram[32] = 255;
        p.vram[48] = 255;
        p.vram[49] = 255; // same X as winning sprite, but later in OAM
        advance(&mut p, 4 + 456 * 144);
        assert_eq!(&p.frame[..10], &[1, 1, 2, 3, 3, 3, 3, 3, 1, 0]);
    }

    #[test]
    fn tall_sprite_selects_even_tile_then_flips_both_axes() {
        let mut p = before_scan();
        p.lcdc |= 6;
        p.obp1 = 0x0c;
        p.oam[..4].copy_from_slice(&[16, 8, 3, 0x70]);
        p.vram[62] = 1;
        p.vram[32] = 0x80;
        advance(&mut p, 4 + 456 * 144);
        assert_eq!(p.frame[0], 3);
        assert_eq!(p.frame[7], 0);
        assert_eq!(p.frame[15 * 160 + 7], 3);
        assert!(p.valid());
    }
}
