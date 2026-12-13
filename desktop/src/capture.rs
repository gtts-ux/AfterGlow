//! Optional native UI smoke run. Captures actual framebuffer events from egui.
use super::*;
pub struct Run {
    dir: PathBuf,
    settings_check: bool,
    view_count: u32,
    frame: u32,
    pending: Option<&'static str>,
    begin: Instant,
    start_lcd: u64,
    saved: Vec<u8>,
}
impl Run {
    pub fn new(dir: PathBuf, settings_check: bool) -> Self {
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("AFTERGLOW_HOME", dir.join("session"));
        Self {
            dir,
            settings_check,
            view_count: 0,
            frame: 0,
            pending: None,
            begin: Instant::now(),
            start_lcd: 0,
            saved: Vec::new(),
        }
    }
    pub fn inject(&self, raw: &mut RawInput) {
        if self.settings_check {
            if matches!(self.frame, 135 | 136 | 148 | 149) {
                let shortcut = self.frame >= 148;
                raw.modifiers = if shortcut {
                    Modifiers::COMMAND
                } else {
                    Modifiers::NONE
                };
                raw.events.push(Event::Key {
                    key: if shortcut { Key::Comma } else { Key::Escape },
                    physical_key: None,
                    pressed: matches!(self.frame, 135 | 148),
                    repeat: false,
                    modifiers: raw.modifiers,
                });
                return;
            }
            // Exercise the actual hit targets in the default 1160 × 820 viewport.
            let (start, x, y) = match self.frame {
                20..=22 => (20, 805., 34.),
                60..=62 => (60, 805., 34.),
                86..=88 => (86, 805., 34.),
                116..=118 => (116, 805., 34.),
                26..=28 => (26, 294., 261.), // Midnight
                29..=31 => (29, 361., 444.), // Sky
                32..=34 => (32, 550., 727.), // 240
                35..=37 => (35, 846., 306.), // 2x
                39..=43 => (39, 846., 480.), // hold the dog preview
                45..=47 => (45, 913., 245.), // Crisp
                48..=50 => (48, 350., 34.),  // Player
                65..=67 => (65, 527., 260.), // Paper
                68..=70 => (68, 975., 306.), // 4x
                71..=73 => (71, 151., 727.), // 30
                80..=82 => (80, 350., 34.),
                91..=93 => (91, 410., 260.),    // Ember
                94..=96 => (94, 299., 622.),    // slider
                100..=102 => (100, 982., 122.), // Restore
                108..=110 => (108, 350., 34.),
                _ => {
                    raw.events.push(Event::PointerGone);
                    return;
                }
            };
            let pos = pos2(x, y);
            raw.events.push(Event::PointerMoved(pos));
            if self.frame > start && !matches!(self.frame, 41 | 42) {
                raw.events.push(Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: self.frame == start + 1,
                    modifiers: Modifiers::NONE,
                });
            }
            return;
        }
        if self.frame == 270 {
            raw.dropped_files.push(DroppedFile {
                path: Some(self.dir.join("Starfall external.gb")),
                ..Default::default()
            });
        }
        let key = match self.frame {
            127 | 131 => Key::Enter,
            150 | 158 => Key::ArrowRight,
            166 | 167 | 196 | 197 => Key::Space,
            170 | 171 => Key::F5,
            175 | 176 => Key::F10,
            181 | 182 => Key::F8,
            _ => return,
        };
        let pressed = matches!(self.frame, 127 | 150 | 166 | 170 | 175 | 181 | 196);
        raw.events.push(Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        });
    }
    pub fn step(&mut self, ctx: &Context, app: &mut App) {
        ctx.input(|i| {
            for e in &i.events {
                if let Event::Screenshot { image, .. } = e {
                    if let Some(name) = self.pending.take() {
                        let file =
                            std::fs::File::create(self.dir.join(format!("{name}.png"))).unwrap();
                        let mut enc =
                            png::Encoder::new(file, image.width() as u32, image.height() as u32);
                        enc.set_color(png::ColorType::Rgba);
                        let pixels = image
                            .pixels
                            .iter()
                            .flat_map(|p| p.to_array())
                            .collect::<Vec<_>>();
                        enc.write_header()
                            .unwrap()
                            .write_image_data(&pixels)
                            .unwrap();
                        if matches!(name, "SettingsDefault" | "Compare" | "Settings") {
                            // Compare only the sprite, excluding all theme-dependent chrome.
                            let region = rect(712., 366., 248., 248.);
                            let dog = image.region(&region, Some(i.pixels_per_point()));
                            let rgba: Vec<_> =
                                dog.pixels.iter().flat_map(|p| p.to_array()).collect();
                            match name {
                                "SettingsDefault" => self.saved = rgba,
                                "Compare" => {
                                    assert!(self.saved == rgba, "hold must show native pixels")
                                }
                                _ => assert!(self.saved != rgba, "release must restore PXS"),
                            }
                        }
                    }
                }
            }
        });
        if self.settings_check {
            self.settings(ctx, app);
            return;
        }
        let mut capture = None;
        if self.frame == 119 && self.begin.elapsed().as_secs_f64() < 8.0 {
            return;
        }
        match self.frame {
            15 => {
                self.begin = Instant::now();
                self.start_lcd = app.machine.bus.ppu.frames
            }
            120 => {
                let seconds = self.begin.elapsed().as_secs_f64();
                let lcd = app.machine.bus.ppu.frames - self.start_lcd;
                println!("Native run: {lcd} LCD frames in {seconds:.4}s = {:.3} FPS, core {:.3} ms/frame, audio {} (queue {:.2} ms)",lcd as f64/seconds,app.core_ms,app.devices.audio_ok(),app.devices.queued_ms());
                capture = Some("Player")
            }
            149 => assert_eq!(app.machine.bus.peek(0xc000), 1, "Start key"),
            163 => {
                assert!(app.machine.bus.peek(0xc001) > 80, "Right key");
                capture = Some("Gameplay")
            }
            172 => {
                assert!(app.paused);
                self.saved = app.machine.save_state().unwrap();
                assert_eq!(std::fs::read(app.state_path()).unwrap(), self.saved)
            }
            178 => assert_ne!(self.saved, app.machine.save_state().unwrap(), "single step"),
            184 => {
                assert_eq!(self.saved, app.machine.save_state().unwrap(), "restore");
                app.status = None;
                app.page = Page::Debugger
            }
            192 => capture = Some("Debugger"),
            200 => {
                assert!(!app.paused);
                app.debug.tab = 2;
                app.cfg.palette = 3;
            }
            210 => capture = Some("Video"),
            213 => app.debug.view = 1,
            217 => capture = Some("Background"),
            219 => app.debug.view = 2,
            222 => capture = Some("Sprites"),
            224 => app.debug.tab = 1,
            228 => capture = Some("Memory"),
            230 => {
                app.page = Page::Controls;
                app.cfg.palette = 0
            }
            241 => capture = Some("Controls"),
            247 => app.page = Page::Library,
            258 => capture = Some("Library"),
            266 => {
                assert!(self.pending.is_none());
                std::fs::write(self.dir.join("Starfall external.gb"), storage::STARFALL).unwrap();
            }
            272 => {
                assert!(app.page == Page::Player);
                assert_eq!(app.game.title, "Starfall external");
                assert_eq!(app.cfg.games.len(), 2);
                app.page = Page::Debugger;
                app.debug.tab = 4;
            }
            300 => {
                // Compute the next PC with an independent copy. The debugger
                // must stop there before executing the instruction.
                app.paused = true;
                let mut next = app.machine.clone();
                next.step();
                app.debug.breaks.insert(next.cpu.pc);
                app.page = Page::Debugger;
                app.pause();
            }
            304 => {
                assert!(app.paused && app.debug.breaks.contains(&app.machine.cpu.pc));
                app.debug.breaks.clear();
                app.status = None;
                app.debug.tab = 4;
            }
            310 => capture = Some("History"),
            316 => {
                app.debug.tab = 3;
                app.pause();
            }
            327 => capture = Some("Devices"),
            336 => {
                assert!(self.pending.is_none());
                println!(
                    "Native smoke checks passed including drop, breakpoint and state restoration"
                );
                ctx.send_viewport_cmd(ViewportCommand::Close)
            }
            _ => {}
        }
        if let Some(name) = capture {
            assert!(self.pending.is_none());
            self.pending = Some(name);
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()))
        }
        self.frame += 1;
    }

    fn settings(&mut self, ctx: &Context, app: &mut App) {
        let mut capture = None;
        match self.frame {
            19 | 55 | 84 => {
                if self.view_count == 0 {
                    self.begin = Instant::now();
                    self.start_lcd = app.machine.bus.ppu.frames;
                }
                let s = self.begin.elapsed().as_secs_f64();
                if s < 1.6 {
                    self.view_count += 1;
                    return;
                }
                let views = f64::from(self.view_count) / s;
                let lcd = (app.machine.bus.ppu.frames - self.start_lcd) as f64 / s;
                println!(
                    "Cap {} FPS, {:.1} UI updates/s, {:.2} LCD frames/s, {:.3} s",
                    app.cfg.max_fps, views, lcd, s
                );
                assert!(views <= f64::from(app.cfg.max_fps) + 2.);
                assert!(
                    app.view_fps.round() <= f64::from(app.cfg.max_fps),
                    "UI FPS readout was {:.2}",
                    app.view_fps
                );
                assert!(
                    (57.0..=62.0).contains(&lcd),
                    "game frame rate was {lcd:.2} FPS"
                );
                assert!(
                    (app.fps - lcd).abs() < 3.0,
                    "player FPS readout was {:.2}",
                    app.fps
                );
                self.view_count = 0;
                capture = Some(match self.frame {
                    55 => "PXS2",
                    84 => "PXS4",
                    _ => "Native",
                });
            }
            25 => {
                assert!(app.page == Page::Settings);
                capture = Some("SettingsDefault");
            }
            41 => capture = Some("Compare"),
            45 => {
                println!(
                    "Settings applied {:?}",
                    (
                        app.cfg.style,
                        app.cfg.icon_color,
                        app.cfg.max_fps,
                        app.cfg.pxs
                    )
                );
                assert_eq!(
                    (
                        app.cfg.style,
                        app.cfg.icon_color,
                        app.cfg.max_fps,
                        app.cfg.pxs
                    ),
                    (1, 2, 240, 2)
                );
                capture = Some("Settings");
            }
            53 => {
                assert!(app.page == Page::Player);
                assert_eq!(app.video.size(), Some([320, 288]));
                let cfg: Config =
                    serde_json::from_slice(&std::fs::read(app.dir.join("library.json")).unwrap())
                        .unwrap();
                assert_eq!(cfg.pxs_style, 1);
                assert_eq!(
                    (cfg.style, cfg.icon_color, cfg.max_fps, cfg.pxs),
                    (1, 2, 240, 2)
                );
            }
            78 => {
                assert_eq!((app.cfg.style, app.cfg.max_fps, app.cfg.pxs), (3, 30, 4));
                capture = Some("Paper");
            }
            83 => {
                assert_eq!(app.cfg.pxs_style, 1);
                assert_eq!(app.video.size(), Some([640, 576]));
            }
            85 => {
                // Capture all three filters on exactly the same game frame.
                match self.view_count {
                    0 => app.paused = true,
                    2 => capture = Some("Crisp"),
                    5 => app.cfg.pxs_style = 0,
                    8 => capture = Some("Smooth"),
                    11 => app.cfg.pxs_style = 2,
                    14 => capture = Some("Clean"),
                    17 => {
                        app.cfg.pxs_style = 1;
                        app.paused = false;
                    }
                    _ => {}
                }
                self.view_count += 1;
                if self.view_count < 18 {
                    if let Some(name) = capture {
                        assert!(self.pending.is_none());
                        self.pending = Some(name);
                        ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
                    }
                    return;
                }
                self.view_count = 0;
            }
            98 => {
                assert_eq!(app.cfg.style, 2);
                assert!((90..=130).contains(&app.cfg.max_fps));
                capture = Some("Ember");
            }
            106 => assert_eq!(
                (
                    app.cfg.style,
                    app.cfg.icon_color,
                    app.cfg.max_fps,
                    app.cfg.pxs
                ),
                (0, 0, 60, 1)
            ),
            114 => {
                assert_eq!(app.cfg.pxs_style, 0);
                assert_eq!(app.video.size(), Some([160, 144]));
            }
            121 => ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(920., 650.))),
            133 => capture = Some("Compact"),
            138 => {
                assert!(app.page == Page::Player);
                // Exercise both RGB555 paths on paused, in-memory test cartridges.
                let mut color = storage::STARFALL.to_vec();
                color[0x143] = 0x80;
                app.machine = Machine::new(color).unwrap();
                assert!(app.machine.bus.is_color());
                app.paused = true;
                app.cfg.pxs = 4;
                app.cfg.pxs_style = 2;
                app.reset_clock();
            }
            140 => {
                assert_eq!(app.video.size(), Some([640, 576]));
                let mut rom = vec![0; 0xc0];
                rom[0xb2] = 0x96;
                app.gba = Some(Box::new(afterglow_gba::Gba::new(rom).unwrap()));
                app.reset_clock();
            }
            142 => {
                assert_eq!(app.video.size(), Some([960, 640]));
                app.cfg.pxs = 2;
            }
            144 => {
                assert_eq!(app.video.size(), Some([480, 320]));
                app.cfg.pxs = 1;
            }
            146 => {
                assert_eq!(app.video.size(), Some([240, 160]));
                app.cfg.pxs_style = 0;
            }
            150 => app.page = Page::Controls,
            153 => capture = Some("ControlsGba"),
            158 => {
                assert!(app.page == Page::Controls);
                assert!(self.pending.is_none());
                println!("Settings checks passed including pointer input, comparison, shortcuts, disk storage, FPS limits, restore and DMG/CGB/GBA PXS textures");
                ctx.send_viewport_cmd(ViewportCommand::Close)
            }
            _ => {}
        }
        if let Some(name) = capture {
            assert!(self.pending.is_none());
            self.pending = Some(name);
            ctx.send_viewport_cmd(ViewportCommand::Screenshot(Default::default()));
        }
        self.frame += 1;
    }
}
