use super::*;
/// The last two exist only on the Game Boy Advance.
const ACTIONS: [&str; 10] = [
    "Right",
    "Left",
    "Up",
    "Down",
    "A",
    "B",
    "Select",
    "Start",
    "L shoulder",
    "R shoulder",
];
fn key_label(s: &str) -> &str {
    match s {
        "ArrowLeft" => "Left",
        "ArrowRight" => "Right",
        "ArrowUp" => "Up",
        "ArrowDown" => "Down",
        _ => s,
    }
}

impl App {
    pub fn interface(&mut self, ui: &mut Ui) {
        let colors = theme(ui);
        let w = ui.max_rect().width();
        let h = ui.max_rect().height();
        if self.full {
            self.screen(ui, ui.max_rect());
            if ui.input(|i| i.pointer.hover_pos().is_some_and(|p| p.y < 65.))
                && button(ui, rect(w - 158., 16., 140., 38.), "Exit fullscreen", false).clicked()
            {
                self.fullscreen(ui.ctx())
            }
        } else {
            self.header(ui, w);
            match self.page {
                Page::Player | Page::Debugger => {
                    let sidebar = if self.page == Page::Player {
                        300.
                    } else {
                        438.
                    };
                    let sw = w - sidebar;
                    let top = 68.;
                    fill(ui, rect(sw, top, sidebar, h - top), 0, colors.panel);
                    fill(ui, rect(sw, top, 1., h - top), 0, colors.line);
                    let active = self.running();
                    ui.painter().circle_filled(
                        pos2(32., 101.),
                        4.,
                        if active {
                            colors.accent
                        } else {
                            colors.warning
                        },
                    );
                    label_fit(
                        ui,
                        rect(46., 82., sw - 356., 38.),
                        &self.game.title,
                        19.,
                        colors.text,
                    );
                    let stat = if self.timeline.rewinding {
                        "REWINDING".into()
                    } else if active && self.view_fps == 0. {
                        "— FPS".into()
                    } else if active {
                        format!("{:.2} FPS", self.fps)
                    } else {
                        "PAUSED".into()
                    };
                    mono(
                        ui,
                        sw - 292.,
                        101.,
                        stat,
                        13.,
                        if active {
                            colors.accent
                        } else {
                            colors.warning
                        },
                    );
                    mono(
                        ui,
                        sw - 89.,
                        101.,
                        format!("{:.2} ms", self.core_ms),
                        13.,
                        colors.muted,
                    );
                    if active {
                        let view = if self.view_fps > 0. {
                            format!("{:.0} UI FPS", self.view_fps)
                        } else {
                            "— UI FPS".into()
                        };
                        mono(ui, sw - 185., 101., view, 13., colors.muted);
                    }
                    ui.interact(
                        rect(sw - 302., 86., 288., 30.),
                        Id::new("performance"),
                        Sense::hover(),
                    )
                    .on_hover_text(format!(
                        "Game frames per second · Interface redraws per second (limit {}) · CPU time per game frame",
                        self.cfg.max_fps
                    ));
                    let stage = rect(22., 132., sw - 44., h - 242.);
                    let display = self.display_rect(stage);
                    // Only shade the margin that remains visible around the LCD.
                    let mut mesh = Mesh::default();
                    for area in [stage, display] {
                        for p in [
                            area.left_top(),
                            area.right_top(),
                            area.right_bottom(),
                            area.left_bottom(),
                        ] {
                            let t = (p.y - stage.top()) / stage.height();
                            mesh.colored_vertex(p, colors.stage.lerp_to_gamma(colors.bg, t));
                        }
                    }
                    for i in 0..4 {
                        let j = (i + 1) % 4;
                        mesh.add_triangle(i, j, i + 4);
                        mesh.add_triangle(i + 4, j, j + 4);
                    }
                    ui.painter().add(mesh);
                    let covered = display.expand(6.);
                    for i in 0..(stage.width() / 18.) as usize {
                        for j in 0..(stage.height() / 18.) as usize {
                            let dot = stage.min + vec2(9. + i as f32 * 18., 9. + j as f32 * 18.);
                            if covered.contains(dot) {
                                continue;
                            }
                            ui.painter().circle_filled(dot, 0.8, colors.dot);
                        }
                    }
                    self.screen(ui, stage);
                    self.transport(ui, sw, h - 62.);
                    if self.page == Page::Player {
                        self.display_panel(ui, sw + 28., h)
                    } else if self.gba.is_some() {
                        text(ui, sw + 28., 105., "Debugger", 20., colors.text);
                        text(
                            ui,
                            sw + 28.,
                            143.,
                            "Available for Game Boy games only.",
                            14.,
                            colors.muted,
                        );
                    } else {
                        self.inspector(ui, rect(sw + 18., 85., sidebar - 36., h - 99.))
                    }
                }
                Page::Library => self.library(ui, w, h),
                Page::Controls => self.controls(ui, w, h),
                Page::Settings => self.settings(ui, w, h),
            }
        }
        if let Some((msg, time)) = &self.status {
            if time.elapsed().as_secs_f32() < 3. {
                let r = rect(
                    w / 2. - (w * 0.4).min(325.),
                    h - 65.,
                    (w * 0.8).min(650.),
                    46.,
                );
                let painter = ui
                    .ctx()
                    .layer_painter(LayerId::new(Order::Tooltip, Id::new("notice")));
                painter.rect_filled(r, 10, colors.ink);
                painter.rect_stroke(r, 10, Stroke::new(1_f32, colors.accent), StrokeKind::Inside);
                painter.with_clip_rect(r.shrink(5.)).text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    msg,
                    FontId::proportional(14.),
                    colors.accent,
                );
            } else {
                self.status = None
            }
        }
        if ui.input(|i| !i.raw.hovered_files.is_empty()) {
            let r = ui.max_rect().shrink(14.);
            fill(ui, r, 18, colors.bg.gamma_multiply(0.96));
            outline(ui, r, 18, colors.accent);
            center(ui, r, "Drop a Game Boy ROM to play", 28., colors.accent);
        }
    }
    fn header(&mut self, ui: &Ui, w: f32) {
        let colors = theme(ui);
        fill(ui, rect(0., 0., w, 68.), 0, colors.panel);
        mark(ui, 26., 23., settings::COLORS[self.cfg.icon_color].1);
        text(ui, 67., 34., "Afterglow", 22., colors.text);
        let compact = w < 995.;
        let mut x = w / 2. - if compact { 249. } else { 277. };
        for (page, id, title, width) in [
            (Page::Player, "screen", "Player", 96.),
            (Page::Library, "library", "Library", 98.),
            (Page::Debugger, "code", "Debugger", 122.),
            (Page::Controls, "keys", "Controls", 111.),
            (Page::Settings, "settings", "Settings", 108.),
        ] {
            let width = if compact { width - 11. } else { width };
            let r = rect(x, 15., width, 38.);
            let a = hit(ui, r);
            if a.clicked() && self.page != page {
                self.page = page;
                self.binding = None;
                self.save_config();
                self.last = Instant::now();
            }
            let on = self.page == page;
            let t = ui.ctx().animate_bool(a.id.with("tab"), on);
            fill(
                ui,
                r,
                9,
                if a.hovered() {
                    colors.box_fill
                } else {
                    colors.selection.gamma_multiply(t)
                },
            );
            let c = if on {
                colors.accent
            } else if a.hovered() {
                colors.text
            } else {
                colors.muted
            };
            glyph(ui, pos2(x + if compact { 14. } else { 20. }, 34.), id, c);
            text(ui, x + if compact { 30. } else { 39. }, 34., title, 14., c);
            x += width + 5.;
        }
        let r = rect(w - 159., 15., 133., 38.);
        let a = hit(ui, r).on_hover_text("Open cartridge  ·  ⌘ / Ctrl O");
        fill(
            ui,
            r,
            9,
            if a.hovered() {
                colors.accent.lerp_to_gamma(colors.text, 0.12)
            } else {
                colors.accent
            },
        );
        glyph(ui, pos2(r.left() + 22., 34.), "plus", colors.ink);
        text(ui, r.left() + 40., 34., "Open ROM", 15., colors.ink);
        if a.clicked() {
            self.choose()
        }
        line(ui, 0., 67., w);
    }
    fn display_rect(&self, stage: Rect) -> Rect {
        let native = self.screen_size();
        let fit = (stage.width() / native.x).min(stage.height() / native.y);
        let scale = if self.cfg.scale == 0 || self.full {
            fit
        } else {
            fit.min(self.cfg.scale as f32)
        };
        let size = native * scale;
        Rect::from_center_size(stage.center(), size)
    }
    fn screen(&mut self, ui: &Ui, stage: Rect) {
        let r = self.display_rect(stage);
        let native = self.screen_size();
        let scale = r.width() / native.x;
        let texture = self.game_texture(ui.ctx(), scale);
        let uv = video::sample_rect(native, scale * ui.ctx().pixels_per_point(), self.cfg.pxs);
        if !self.full {
            // The screen is opaque. Draw only the visible border and its
            // fading shadow, instead of blending stacked fills underneath.
            for (i, alpha) in [12, 23, 34, 45, 55, 64, 73].into_iter().enumerate() {
                outline(
                    ui,
                    r.expand(15. - i as f32),
                    9,
                    Color32::from_black_alpha(alpha),
                );
            }
            ui.painter().rect_stroke(
                r.expand(8.),
                9,
                Stroke::new(9.0_f32, rgb(0x090b0d)),
                StrokeKind::Inside,
            );
            outline(ui, r.expand(9.), 10, rgb(0x333a3c));
        }
        ui.painter().image(texture, r, uv, Color32::WHITE);
        if ui
            .interact(r, Id::new("screen"), Sense::click())
            .double_clicked()
        {
            self.fullscreen(ui.ctx())
        }
    }
    fn transport(&mut self, ui: &Ui, w: f32, y: f32) {
        let colors = theme(ui);
        let wide = w >= 604.;
        let width = if wide { 546. } else { 440. };
        let x = (w - width) / 2.;
        fill(ui, rect(x, y - 30., width, 60.), 15, colors.box_fill);
        outline(ui, rect(x, y - 30., width, 60.), 15, colors.line);
        let box_at = |dx| rect(x + dx, y - 21., 42., 42.);
        if tool(ui, box_at(9.), "reset", "Reset cartridge", false) {
            self.reset()
        }
        if tool(
            ui,
            box_at(54.),
            if self.paused { "play" } else { "pause" },
            "Pause or resume  ·  Space",
            true,
        ) {
            self.pause()
        }
        if tool(
            ui,
            box_at(99.),
            "fast",
            "Fast forward 4×  ·  Hold Tab",
            self.fast,
        ) {
            self.fast = !self.fast
        }
        fill(ui, rect(x + 151., y - 12., 1., 24.), 0, colors.line);
        if tool(ui, box_at(163.), "save", "Save state  ·  F5", false) {
            self.state(false)
        }
        if tool(ui, box_at(205.), "load", "Load state  ·  F8", false) {
            self.state(true)
        }
        if button(
            ui,
            rect(x + 250., y - 16., 66., 32.),
            &format!("Slot {}", self.cfg.slot),
            false,
        )
        .on_hover_text("Cycle save slot 1–9")
        .clicked()
        {
            self.cfg.slot = self.cfg.slot % 9 + 1
        }
        fill(ui, rect(x + 327., y - 12., 1., 24.), 0, colors.line);
        if tool(
            ui,
            box_at(335.),
            if self.cfg.muted || self.cfg.volume == 0. {
                "mute"
            } else {
                "sound"
            },
            if self.devices.audio_ok() {
                "Mute or unmute"
            } else {
                "No audio device available"
            },
            false,
        ) {
            self.cfg.muted = !self.cfg.muted
        }
        if wide {
            let track = rect(x + 381., y - 12., 95., 24.);
            let response = ui
                .interact(track, Id::new("volume"), Sense::click_and_drag())
                .on_hover_cursor(CursorIcon::PointingHand);
            if let Some(pos) = response.interact_pointer_pos() {
                self.cfg.volume = ((pos.x - track.left()) / 95.).clamp(0., 1.);
                self.cfg.muted = false
            }
            response.on_hover_text(format!("Volume  ·  {:.0}%", self.cfg.volume * 100.));
            let amount = if self.cfg.muted { 0. } else { self.cfg.volume };
            fill(ui, rect(track.left(), y - 2., 95., 4.), 2, colors.muted);
            fill(
                ui,
                rect(track.left(), y - 2., 95. * amount, 4.),
                2,
                colors.accent,
            );
            ui.painter()
                .circle_filled(pos2(track.left() + 95. * amount, y), 5., colors.text);
        }
        if tool(ui, box_at(width - 52.), "full", "Fullscreen  ·  F11", false) {
            self.fullscreen(ui.ctx())
        }
    }
    fn display_panel(&mut self, ui: &Ui, x: f32, h: f32) {
        let colors = theme(ui);
        let dy = ((h - 650.) / 170.).clamp(0., 1.);
        text(ui, x, 105., "Display", 20., colors.text);
        let model = if self.gba.is_some() {
            "GBA"
        } else if self.machine.bus.is_color() {
            "CGB"
        } else {
            "DMG-01"
        };
        mono(ui, x + 176., 106., model, 13., colors.muted);
        let y = 143. + dy * 6.;
        text(ui, x, y, "Color palette", 14., colors.muted);
        let step = 49. + dy * 9.;
        for (i, (name, shades)) in PALETTES.iter().enumerate() {
            let tx = x + (i % 2) as f32 * 126.;
            let ty = y + 17. + (i / 2) as f32 * step;
            let r = rect(tx, ty, 118., step - 6.);
            let a = hit(ui, r);
            if a.clicked() {
                self.cfg.palette = i;
            }
            let on = i == self.cfg.palette;
            fill(
                ui,
                r,
                8,
                if on {
                    colors.selection
                } else if a.hovered() {
                    colors.line
                } else {
                    colors.box_fill
                },
            );
            if on {
                outline(ui, r, 8, colors.accent)
            }
            for (j, &color) in shades.iter().enumerate() {
                fill(
                    ui,
                    rect(tx + 9. + j as f32 * 25., ty + 7., 25., 10. + 3. * dy),
                    1,
                    rgb(color),
                )
            }
            center(
                ui,
                rect(tx, ty + 18. + dy * 4., 118., 21. + dy * 3.),
                name,
                13.,
                if on { colors.accent } else { colors.text },
            );
        }
        let sy = y + 3. * step + 36. + 8. * dy;
        text(ui, x, sy, "Scale", 14., colors.muted);
        for (i, v) in [0, 1, 2, 3, 4].into_iter().enumerate() {
            let label = if v == 0 {
                "Fit".into()
            } else {
                format!("{v}×")
            };
            if button(
                ui,
                rect(x + 50. * i as f32, sy + 16., 44., 31.),
                &label,
                self.cfg.scale == v,
            )
            .clicked()
            {
                self.cfg.scale = v
            }
        }
        toggle(ui, x, sy + 74. + dy * 5., "Pixel grid", &mut self.cfg.grid);
        toggle(
            ui,
            x,
            sy + 110. + dy * 8.,
            "LCD persistence",
            &mut self.cfg.lcd,
        );
        let speed_y = sy + 163. + 24. * dy;
        line(ui, x, speed_y - 28., 244.);
        text(ui, x, speed_y, "Emulation speed", 15., colors.text);
        for (i, v) in [0.5, 1., 2., 3., 4.].into_iter().enumerate() {
            if button(
                ui,
                rect(x + 50. * i as f32, speed_y + 20., 44., 32.),
                &format!("{v}×"),
                self.speed == v && !self.fast,
            )
            .clicked()
            {
                self.speed = v;
                self.fast = false
            }
        }
        if h >= 775. {
            line(ui, x, speed_y + 78., 244.);
            text(ui, x, speed_y + 106., "Cartridge", 15., colors.text);
            let meta = format!("{}  ·  {} KiB", self.game.mapper, self.game.size);
            mono(ui, x, speed_y + 132., meta, 13., colors.muted);
        }
        let bottom = h - 46.;
        if self.game.path.is_none() {
            text(
                ui,
                x,
                bottom - 10.,
                "Catch the stars with your boat.",
                14.,
                colors.text,
            );
            text(
                ui,
                x,
                bottom + 12.,
                format!(
                    "{} to start   ·   {} / {} to steer",
                    key_label(&self.cfg.keys[7]),
                    key_label(&self.cfg.keys[1]),
                    key_label(&self.cfg.keys[0])
                ),
                13.,
                colors.muted,
            );
        } else {
            text(
                ui,
                x,
                bottom - 8.,
                if self.gba.is_some() || self.machine.bus.cart.battery {
                    "Automatic battery saves"
                } else {
                    "Save states available"
                },
                14.,
                colors.text,
            );
            mono(
                ui,
                x,
                bottom + 14.,
                format!("CRC32   {:08X}", self.game.crc),
                13.,
                colors.muted,
            );
        }
    }
    fn library(&mut self, ui: &mut Ui, w: f32, h: f32) {
        let colors = theme(ui);
        let x = (w * 0.08).round();
        let right = w - x;
        text(ui, x, 129., "ROM library", 30., colors.text);
        text(
            ui,
            x,
            166.,
            "Drop a cartridge here or open a local file.",
            15.,
            colors.muted,
        );
        let search = rect(x, 205., right - x - 340., 40.);
        fill(ui, search, 9, colors.box_fill);
        let response = ui.put(
            search,
            TextEdit::singleline(&mut self.search)
                .frame(false)
                .desired_width(search.width() - 24.)
                .hint_text("Search games…")
                .margin(vec2(12., 9.)),
        );
        outline(
            ui,
            search,
            9,
            if response.has_focus() {
                colors.accent
            } else {
                colors.line
            },
        );
        for (i, title) in ["All", "Favorites", "Battery"].iter().enumerate() {
            if button(
                ui,
                rect(right - 315. + i as f32 * 107., 205., 100., 40.),
                title,
                self.filter == i,
            )
            .clicked()
            {
                self.filter = i
            }
        }
        let mut action = None;
        let mut remove = None;
        let mut dirty = false;
        let query = self.search.to_lowercase();
        ui.scope_builder(
            UiBuilder::new().max_rect(rect(x, 274., right - x, h - 302.)),
            |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    let mut count = 0;
                    for (idx, g) in self.cfg.games.iter_mut().enumerate() {
                        if !g.title.to_lowercase().contains(&query)
                            || (self.filter == 1 && !g.favorite)
                            || (self.filter == 2 && !g.battery)
                        {
                            continue;
                        }
                        count += 1;
                        let (r, _) = ui.allocate_exact_size(
                            vec2(ui.available_width() - 12., 82.),
                            Sense::hover(),
                        );
                        // Thousands of entries: lay out only the rows on screen.
                        if !ui.is_rect_visible(r) {
                            continue;
                        }
                        fill(ui, r, 12, colors.panel);
                        outline(ui, r, 12, colors.line);
                        let y = r.center().y;
                        let a = hit(ui, rect(x + 8., y - 23., 44., 46.))
                            .on_hover_text("Toggle favorite");
                        glyph(
                            ui,
                            a.rect.center(),
                            "star",
                            if g.favorite || a.hovered() {
                                colors.accent
                            } else {
                                colors.muted
                            },
                        );
                        if a.clicked() {
                            g.favorite = !g.favorite;
                            dirty = true
                        }
                        label_fit(
                            ui,
                            rect(x + 64., y - 27., r.width() - 340., 28.),
                            &g.title,
                            19.,
                            colors.text,
                        );
                        mono(
                            ui,
                            x + 65.,
                            y + 15.,
                            format!("{}  ·  {} KiB  ·  {:08X}", g.mapper, g.size, g.crc),
                            13.,
                            colors.muted,
                        );
                        if g.path.is_some()
                            && button(
                                ui,
                                rect(r.right() - 226., y - 18., 96., 36.),
                                "Remove",
                                false,
                            )
                            .on_hover_text("Remove from list only")
                            .clicked()
                        {
                            remove = Some(idx)
                        }
                        if button(
                            ui,
                            rect(r.right() - 116., y - 18., 98., 36.),
                            if g.crc == self.game.crc {
                                "Resume"
                            } else {
                                "Play"
                            },
                            true,
                        )
                        .clicked()
                        {
                            action = Some((g.crc, g.path.clone()))
                        }
                    }
                    if count == 0 {
                        text(
                            ui,
                            x + 5.,
                            315.,
                            "No matching cartridges",
                            16.,
                            colors.muted,
                        )
                    }
                });
            },
        );
        if let Some(i) = remove {
            self.cfg.games.remove(i);
            dirty = true
        }
        if dirty {
            self.save_config()
        }
        if let Some((crc, path)) = action {
            if crc == self.game.crc {
                self.page = Page::Player;
                self.paused = false;
                self.resume_clock()
            } else {
                self.open(path)
            }
        }
    }
    fn controls(&mut self, ui: &Ui, w: f32, h: f32) {
        let colors = theme(ui);
        let x = (w - 770.) / 2.;
        let gba = self.gba.is_some();
        let rows = if gba { ACTIONS.len() } else { 8 };
        let step = ((h - 262.) / rows as f32).min(58.);
        text(ui, x, 123., "Controls", 29., colors.text);
        text(
            ui,
            x,
            159.,
            "Select a binding, then press a key or controller button. Escape cancels.",
            15.,
            colors.muted,
        );
        if button(
            ui,
            rect(x + 618., 108., 152., 37.),
            "Restore defaults",
            false,
        )
        .clicked()
        {
            self.cfg.keys = Config::default().keys;
            self.cfg.pad = devices::default_pad();
            self.cfg.shoulder_keys = Config::default().shoulder_keys;
            self.cfg.shoulder_pad = Config::default().shoulder_pad;
            self.binding = None;
            self.save_config();
        }
        let system = if gba { "Game Boy Advance" } else { "Game Boy" };
        text(ui, x, 209., system, 15., colors.muted);
        text(ui, x + 180., 209., "Keyboard", 15., colors.muted);
        label_fit(
            ui,
            rect(x + 458., 190., 310., 38.),
            &self
                .devices
                .controller_name()
                .unwrap_or_else(|| "Controller  ·  Disconnected".into()),
            15.,
            colors.muted,
        );
        let (keys, pad) = (self.cfg.bindings(false), self.cfg.bindings(true));
        for (i, name) in ACTIONS.iter().take(rows).enumerate() {
            let y = 226. + step * i as f32;
            line(ui, x, y, 770.);
            let active = self.keys & (1 << i) != 0;
            text(
                ui,
                x + 5.,
                y + step / 2.,
                name,
                16.,
                if active { colors.accent } else { colors.text },
            );
            for (pad, px, s) in [
                (false, x + 180., key_label(&keys[i])),
                (true, x + 458., pad[i].as_str()),
            ] {
                let waiting = self.binding == Some((pad, i));
                if button(
                    ui,
                    rect(px, y + 6., 245., step - 12.),
                    if waiting { "Listening…" } else { s },
                    waiting,
                )
                .clicked()
                {
                    self.binding = if waiting { None } else { Some((pad, i)) };
                }
            }
        }
        mono(ui,x,h-26.,"Space  Pause     Tab  4×     F5  Save     F8  Restore     F10  Step     F11  Fullscreen",13.,colors.muted);
    }
}

/// Expand a Color palette entry to the display's eight bits per channel.
pub(crate) fn rgb555(value: u16) -> Color32 {
    let channel = |shift: u16| {
        let v = (value >> shift & 31) as u8;
        v << 3 | v >> 2
    };
    Color32::from_rgb(channel(0), channel(5), channel(10))
}
