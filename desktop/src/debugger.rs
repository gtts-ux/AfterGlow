use super::*;
use afterglow_core::cpu::{disassemble, disassemble_bytes};
use std::collections::{BTreeSet, VecDeque};

struct Entry {
    pc: u16,
    bytes: [u8; 3],
    bank: Option<usize>,
    tick: u64,
}
#[derive(Default)]
pub struct Debugger {
    pub breaks: BTreeSet<u16>,
    history: VecDeque<Entry>,
    pub tab: usize,
    addr: String,
    edit: String,
    bp: String,
    pub view: usize,
    tex: Option<TextureHandle>,
    sprite: usize,
}
impl Debugger {
    pub fn clear_history(&mut self) {
        self.history.clear()
    }
    pub fn trace(&mut self, m: &Machine) {
        let c = &m.cpu;
        if c.halted || c.stopped || c.locked || c.ime && m.bus.pending() != 0 {
            return;
        }
        if self.history.len() == 256 {
            self.history.pop_front();
        }
        let pc = c.pc;
        self.history.push_back(Entry {
            pc,
            bytes: [
                m.bus.peek(pc),
                m.bus.peek(pc.wrapping_add(1)),
                m.bus.peek(pc.wrapping_add(2)),
            ],
            bank: m.bus.cart.rom_bank_at(pc),
            tick: m.bus.ticks,
        });
    }
}
fn bank_label(bank: Option<usize>) -> String {
    bank.map_or_else(|| "---".to_owned(), |v| format!("{v:03X}"))
}
fn field(ui: &mut Ui, s: &mut String, n: usize, hint: &str) -> Response {
    ui.add(
        TextEdit::singleline(s)
            .font(TextStyle::Monospace)
            .desired_width(n as f32 * 11. + 10.)
            .hint_text(hint)
            .char_limit(n),
    )
}
fn section(ui: &mut Ui, s: &str) {
    ui.add_space(5.);
    ui.label(RichText::new(s).size(16.).color(theme(ui).text));
}
fn mlabel(ui: &mut Ui, s: String) {
    ui.label(
        RichText::new(s)
            .monospace()
            .size(14.)
            .color(theme(ui).muted),
    );
}
impl App {
    pub fn inspector(&mut self, ui: &mut Ui, r: Rect) {
        ui.scope_builder(UiBuilder::new().max_rect(r), |ui| {
            ui.horizontal(|ui| {
                ui.heading("Debugger");
                ui.add_space(8.);
                if ui
                    .button(if self.paused { "Resume" } else { "Pause" })
                    .clicked()
                {
                    self.pause()
                }
                if ui.button("Step  F10").clicked() {
                    self.single()
                }
            });
            ui.add_space(5.);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.;
                for (i, s) in ["CPU", "Memory", "Video", "I/O", "History"]
                    .iter()
                    .enumerate()
                {
                    ui.selectable_value(&mut self.debug.tab, i, *s);
                }
            });
            ui.separator();
            ScrollArea::vertical()
                .id_salt(self.debug.tab)
                .auto_shrink([false, false])
                .show(ui, |ui| match self.debug.tab {
                    0 => self.processor(ui),
                    1 => self.memory(ui),
                    2 => self.video(ui),
                    3 => self.peripherals(ui),
                    _ => {
                        section(ui, "Execution history");
                        ui.label("Latest instructions first · up to 256 entries");
                        if ui.button("Clear history").clicked() {
                            self.debug.clear_history()
                        }
                        mlabel(ui, "   TICKS    BANK   PC    INSTRUCTION".into());
                        for e in self.debug.history.iter().rev() {
                            let op = disassemble_bytes(e.pc, e.bytes).0;
                            let bank = bank_label(e.bank);
                            ui.monospace(format!("{:>10}   {bank}  {:04X}   {op}", e.tick, e.pc));
                        }
                    }
                });
        });
    }
    fn processor(&mut self, ui: &mut Ui) {
        let colors = theme(ui);
        let m = &self.machine;
        let c = &m.cpu;
        section(ui, "Registers");
        Grid::new("regs")
            .num_columns(4)
            .spacing(vec2(17., 8.))
            .show(ui, |ui| {
                for (reg, v) in [
                    ("AF", u16::from_be_bytes([c.a, c.f])),
                    ("BC", u16::from_be_bytes([c.b, c.c])),
                    ("DE", u16::from_be_bytes([c.d, c.e])),
                    ("HL", u16::from_be_bytes([c.h, c.l])),
                    ("SP", c.sp),
                    ("PC", c.pc),
                ] {
                    ui.label(RichText::new(reg).monospace().color(colors.muted));
                    ui.label(
                        RichText::new(format!("{v:04X}"))
                            .monospace()
                            .color(if reg == "PC" {
                                colors.accent
                            } else {
                                colors.text
                            })
                            .size(17.),
                    );
                    if matches!(reg, "BC" | "HL" | "PC") {
                        ui.end_row()
                    }
                }
            });
        ui.horizontal(|ui| {
            for (s, on) in [
                ("Z", c.f & 128 != 0),
                ("N", c.f & 64 != 0),
                ("H", c.f & 32 != 0),
                ("C", c.f & 16 != 0),
                ("IME", c.ime),
            ] {
                ui.label(
                    RichText::new(format!(" {s} "))
                        .monospace()
                        .background_color(if on { colors.accent } else { colors.box_fill })
                        .color(if on { colors.ink } else { colors.muted }),
                );
            }
            ui.label(if c.halted {
                "HALT"
            } else if c.stopped {
                "STOP"
            } else if c.locked {
                "LOCK"
            } else if self.paused {
                "Paused"
            } else {
                "Running"
            });
        });
        ui.separator();
        section(ui, "Breakpoints");
        ui.horizontal(|ui| {
            field(ui, &mut self.debug.bp, 4, "PC");
            if ui.button("Add").clicked() {
                if self.debug.bp.is_empty() {
                    self.debug.breaks.insert(c.pc);
                } else if let Ok(n) = u16::from_str_radix(&self.debug.bp, 16) {
                    self.debug.breaks.insert(n);
                    self.debug.bp.clear();
                } else {
                    self.status = Some(("Enter a hexadecimal address".into(), Instant::now()))
                }
            }
            if ui.button("Clear all").clicked() {
                self.debug.breaks.clear()
            }
        });
        let mut remove = None;
        ui.horizontal_wrapped(|ui| {
            for &addr in &self.debug.breaks {
                if ui.button(format!("{addr:04X}  ×")).clicked() {
                    remove = Some(addr)
                }
            }
        });
        if let Some(a) = remove {
            self.debug.breaks.remove(&a);
        }
        section(ui, "Disassembly");
        let mut pc = c.pc;
        for i in 0..15 {
            let (op, next) = disassemble(&m.bus, pc);
            let mut raw = String::new();
            for j in 0..next.wrapping_sub(pc) {
                raw.push_str(&format!("{:02X} ", m.bus.peek(pc.wrapping_add(j))))
            }
            let breakpoint = self.debug.breaks.contains(&pc);
            let row = format!(
                "{} {pc:04X}   {raw:9}   {op}",
                if breakpoint { "●" } else { " " }
            );
            let color = if breakpoint {
                colors.danger
            } else if i == 0 {
                colors.accent
            } else {
                colors.text
            };
            if ui
                .add(
                    Button::new(RichText::new(row).monospace().color(color).size(14.))
                        .frame(i == 0),
                )
                .on_hover_text("Toggle breakpoint")
                .clicked()
                && !self.debug.breaks.remove(&pc)
            {
                self.debug.breaks.insert(pc);
            }
            pc = next;
        }
    }
    fn memory(&mut self, ui: &mut Ui) {
        let colors = theme(ui);
        section(ui, "Memory editor");
        ui.label(
            "Hexadecimal address and byte. ROM writes control banking. Editing pauses execution.",
        );
        let d = &mut self.debug;
        if d.addr.is_empty() && !ui.ctx().wants_keyboard_input() {
            d.addr = "C000".into()
        }
        ui.horizontal(|ui| {
            field(ui, &mut d.addr, 4, "Addr");
            field(ui, &mut d.edit, 2, "00");
            let pair = u16::from_str_radix(&d.addr, 16)
                .ok()
                .zip(u8::from_str_radix(&d.edit, 16).ok());
            if ui
                .add_enabled(pair.is_some(), Button::new("Write byte"))
                .clicked()
            {
                if let Some((addr, v)) = pair {
                    self.paused = true;
                    self.devices.clear();
                    self.machine.bus.poke(addr, v);
                    self.video.invalidate();
                }
            }
        });
        let addr = u16::from_str_radix(&d.addr, 16).unwrap_or(0);
        ui.horizontal(|ui| {
            for (s, a) in [
                ("− 100", addr.wrapping_sub(256)),
                ("+ 100", addr.wrapping_add(256)),
                ("PC", self.machine.cpu.pc),
                ("SP", self.machine.cpu.sp),
                ("I/O", 0xff00),
            ] {
                if ui.button(s).clicked() {
                    d.addr = format!("{a:04X}")
                }
            }
        });
        mlabel(
            ui,
            format!(
                "ROM bank {}    [{addr:04X}] = {:02X}",
                bank_label(self.machine.bus.cart.rom_bank_at(addr)),
                self.machine.bus.peek(addr)
            ),
        );
        Grid::new("bytes")
            .num_columns(9)
            .spacing(vec2(4., 4.))
            .striped(true)
            .show(ui, |ui| {
                for row in 0..32 {
                    let base = (addr & 0xff00) + (row * 8);
                    ui.label(
                        RichText::new(format!("{base:04X} "))
                            .monospace()
                            .color(colors.muted),
                    );
                    for col in 0..8 {
                        let a = base + col;
                        let v = self.machine.bus.peek(a);
                        let t = RichText::new(format!("{v:02X}"))
                            .monospace()
                            .size(14.)
                            .color(if addr == a {
                                colors.accent
                            } else {
                                colors.text
                            });
                        if ui
                            .add(Label::new(t).sense(Sense::click()))
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked()
                        {
                            d.addr = format!("{a:04X}");
                            d.edit = format!("{v:02X}")
                        }
                    }
                    ui.end_row();
                }
            });
    }
    fn video(&mut self, ui: &mut Ui) {
        let colors = theme(ui);
        let d = &mut self.debug;
        ui.horizontal(|ui| {
            for (j, s) in ["Tiles", "Background", "Sprites"].iter().enumerate() {
                ui.selectable_value(&mut d.view, j, *s);
            }
        });
        let p = &self.machine.bus.ppu;
        let shades = PALETTES[self.cfg.palette].1.map(rgb);
        let (w, h, scale) = [(128, 192, 3.), (256, 256, 1.5), (80, 64, 4.)][d.view];
        let mut image = ColorImage::new([w, h], colors.bg);
        for y in 0..h {
            for x in 0..w {
                let pixel = match d.view {
                    0 => {
                        let base = ((y / 8) * 16 + x / 8) * 16 + (y % 8) * 2;
                        let shift = 7 - x % 8;
                        shades[((p.vram[base] >> shift & 1)
                            | ((p.vram[base + 1] >> shift & 1) << 1))
                            as usize]
                    }
                    1 => shades[p.bg_pixel(x as u8, y as u8) as usize],
                    _ => {
                        let at = ((y / 16) * 10 + x / 8) * 4;
                        let flag = p.oam[at + 3];
                        let tall = p.read(0xff40) & 4 != 0;
                        let height = if tall { 16 } else { 8 };
                        if y % 16 >= height {
                            continue;
                        }
                        let line = if flag & 64 != 0 {
                            height - 1 - y % 16
                        } else {
                            y % 16
                        };
                        let tile = if tall {
                            p.oam[at + 2] & 254
                        } else {
                            p.oam[at + 2]
                        };
                        let base = tile as usize * 16 + line * 2;
                        let shift = if flag & 32 != 0 { x % 8 } else { 7 - x % 8 };
                        let shade =
                            (p.vram[base] >> shift & 1) | ((p.vram[base + 1] >> shift & 1) << 1);
                        if shade == 0 {
                            colors.box_fill
                        } else {
                            shades[((p.read(0xff48 + ((flag >> 4) & 1) as u16) >> (shade * 2)) & 3)
                                as usize]
                        }
                    }
                };
                image.pixels[y * w + x] = pixel;
            }
        }
        let tex = d.tex.get_or_insert_with(|| {
            ui.ctx()
                .load_texture("Inspector", image.clone(), TextureOptions::NEAREST)
        });
        tex.set(image, TextureOptions::NEAREST);
        let r =
            ui.add(Image::new((tex.id(), vec2(w as f32, h as f32) * scale)).sense(Sense::click()));
        if let Some(pos) = r.hover_pos() {
            let q = (pos - r.rect.min) / scale;
            match d.view {
                0 => {
                    let i = q.y as usize / 8 * 16 + q.x as usize / 8;
                    mlabel(ui, format!("Tile {i:03}   VRAM {:04X}", 0x8000 + i * 16));
                }
                1 => {
                    let a = if p.read(0xff40) & 8 != 0 {
                        0x9c00
                    } else {
                        0x9800
                    } + q.y as u16 / 8 * 32
                        + q.x as u16 / 8;
                    mlabel(ui, format!("{a:04X}   ID {:02X}", self.machine.bus.peek(a)));
                }
                _ => {
                    if r.clicked() {
                        d.sprite = (q.y as usize / 16 * 10 + q.x as usize / 8).min(39)
                    }
                }
            }
        }
        if d.view == 2 {
            ui.add(Slider::new(&mut d.sprite, 0..=39).text("OAM index"));
            let i = d.sprite * 4;
            mlabel(
                ui,
                format!(
                    "X {:3}  Y {:3}   Tile {:02X}   Flags {:08b}",
                    p.oam[i + 1] as i16 - 8,
                    p.oam[i] as i16 - 16,
                    p.oam[i + 2],
                    p.oam[i + 3]
                ),
            );
        }
        mlabel(
            ui,
            format!(
                "LY {:03}   LCDC {:02X}   STAT {:02X}",
                p.ly,
                p.read(0xff40),
                p.read(0xff41)
            ),
        );
        mlabel(
            ui,
            format!(
                "SCX {:03}  SCY {:03}   WX {:03}  WY {:03}",
                p.read(0xff43),
                p.read(0xff42),
                p.read(0xff4b),
                p.read(0xff4a)
            ),
        );
    }
    fn peripherals(&self, ui: &mut Ui) {
        let colors = theme(ui);
        let b = &self.machine.bus;
        section(ui, "Interrupts");
        mlabel(
            ui,
            format!("IE  {:08b}    IF  {:08b}", b.ie, b.peek(0xff0f)),
        );
        for (i, name) in ["VBlank", "LCD STAT", "Timer", "Serial", "Joypad"]
            .iter()
            .enumerate()
        {
            let enabled = b.ie & (1 << i) != 0;
            let req = b.iflag & (1 << i) != 0;
            ui.label(
                RichText::new(format!(
                    "{name:10}  {:10}  {}",
                    if enabled { "enabled" } else { "masked" },
                    if req { "requested" } else { "clear" }
                ))
                .monospace()
                .color(if req && enabled {
                    colors.accent
                } else {
                    colors.muted
                }),
            );
        }
        section(ui, "Timers & serial");
        mlabel(
            ui,
            format!(
                "DIV  {:02X}   TIMA {:02X}   TMA {:02X}   TAC {:02X}",
                b.peek(0xff04),
                b.peek(0xff05),
                b.peek(0xff06),
                b.peek(0xff07)
            ),
        );
        mlabel(
            ui,
            format!(
                "SB   {:02X}   SC   {:02X}   DMA {:02X}",
                b.peek(0xff01),
                b.peek(0xff02),
                b.peek(0xff46)
            ),
        );
        section(ui, "Audio channels");
        for (i, name) in ["Pulse 1", "Pulse 2", "Wave", "Noise"].iter().enumerate() {
            ui.horizontal(|ui| {
                ui.monospace(format!("{name:8}"));
                let level = b.apu.levels[i].abs().min(1.);
                ui.add(
                    ProgressBar::new(level)
                        .desired_width(218.)
                        .fill(colors.accent),
                );
                ui.monospace(if b.peek(0xff26) & (1 << i) != 0 {
                    "ON"
                } else {
                    "OFF"
                });
            });
        }
        mlabel(
            ui,
            format!(
                "NR50 {:02X}   NR51 {:02X}   NR52 {:02X}",
                b.peek(0xff24),
                b.peek(0xff25),
                b.peek(0xff26)
            ),
        );
        mlabel(
            ui,
            if self.devices.audio_ok() {
                format!("48 kHz stereo   queue {:.1} ms", self.devices.queued_ms())
            } else {
                "No output device".into()
            },
        );
        section(ui, "Performance");
        mlabel(
            ui,
            format!("{:.2} FPS    {:.2} ms/frame", self.fps, self.core_ms),
        );
        mlabel(
            ui,
            format!("{} ticks   {} LCD frames", b.ticks, b.ppu.frames),
        );
    }
}
