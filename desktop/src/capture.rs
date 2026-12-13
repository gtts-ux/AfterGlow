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
        // Live pointer and keyboard events can move an automated run to
        // another page. Isolate only the tests, preserving screenshot events.
        raw.events.retain(|e| matches!(e, Event::Screenshot { .. }));
        raw.modifiers = Modifiers::NONE;
        raw.dropped_files.clear();
        raw.hovered_files.clear();
        if self.settings_check {
            // Resume the chosen disk on the library shelf.
            if matches!(self.frame, 254 | 255) {
                raw.events.push(Event::Key {
                    key: Key::Enter,
                    physical_key: None,
                    pressed: self.frame == 254,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                });
                return;
            }
            // Hold R, then start the game and steer.
            if matches!(self.frame, 261 | 300 | 304 | 308 | 340 | 370) {
                raw.events.push(Event::Key {
                    key: match self.frame {
                        261 | 300 => Key::R,
                        304 | 308 => Key::Enter,
                        _ => Key::ArrowRight,
                    },
                    physical_key: None,
                    pressed: matches!(self.frame, 261 | 304 | 340),
                    repeat: false,
                    modifiers: Modifiers::NONE,
                });
                return;
            }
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
                26..=28 => (26, 294., 261.),  // Midnight
                29..=31 => (29, 361., 444.),  // Sky
                32..=34 => (32, 550., 727.),  // 240
                35..=37 => (35, 846., 306.),  // 2x
                39..=43 => (39, 846., 480.),  // hold the dog preview
                45..=47 => (45, 847., 245.),  // Crisp
                48..=50 => (48, 350., 34.),   // Player
                63..=65 => (63, 1000., 245.), // Detail
                66..=68 => (66, 527., 260.),  // Paper
                69..=71 => (69, 975., 306.),  // 4x
                72..=74 => (72, 151., 727.),  // 30
                75..=77 => (75, 1000., 357.), // Adaptive Clarity
                80..=82 => (80, 350., 34.),
                91..=93 => (91, 410., 260.),    // Ember
                94..=96 => (94, 299., 622.),    // slider
                100..=102 => (100, 982., 122.), // Restore
                108..=110 => (108, 350., 34.),
                244..=246 => (244, 344., 34.), // Library in the compact viewport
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
                            let region = rect(728., 402., 234., 234.);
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

    fn check_prediction(&self, app: &mut App) {
        // Seed a two-frame response time because Starfall normally responds immediately.
        app.page = Page::Player;
        app.cfg.run_ahead = 2;
        app.timeline.delay = Some(2);
        let before = app.machine.snapshot();
        app.run_ahead();
        let ahead = app.timeline.ahead.as_ref().unwrap();
        assert_eq!(ahead.prediction.count, 2);
        app.page = Page::Debugger;
        assert!(!app.prediction_is_current(ahead));
        app.page = Page::Player;
        app.cfg.run_ahead = 1;
        app.run_ahead();
        assert_eq!(app.timeline.ahead.as_ref().unwrap().prediction.count, 1);
        assert!(app.machine.snapshot() == before);
        app.pause();
        assert!(app.timeline.ahead.is_none());
        app.page = Page::Settings;
        app.cfg.run_ahead = 0;
        app.page = Page::Player;
        app.run_ahead();
        assert!(app.timeline.ahead.is_none());
        app.single();
        assert!(app.timeline.ahead.is_none());
        println!("Prediction distance, debugger, pause, disable and step checks passed");
    }

    fn check_unanswered_inputs(&self, app: &mut App) {
        // On the title screen, alternating Right has no visible effect.
        app.open(None);
        app.cfg.run_ahead = 2;
        app.machine.run_until(afterglow_core::FRAME * 15);
        let start = Instant::now();
        for n in 0..24 {
            app.keys = if n % 2 == 0 { 1 } else { 0 };
            app.machine.bus.set_keys(app.keys as u8);
            app.measure_delay(true);
        }
        let elapsed = start.elapsed();
        assert_eq!(app.timeline.delay, None);
        assert!(!app.timeline.probes_exhausted());
        println!(
            "24 unanswered input changes took {:.2} ms total",
            elapsed.as_secs_f64() * 1000.
        );
    }

    fn check_failed_switch(&self, app: &mut App) {
        use std::fs;
        let mut gba = vec![0; 4096];
        gba[0xb2] = 0x96;
        let path = self.dir.join("switch.gba");
        fs::write(&path, gba).unwrap();
        app.open(Some(path.clone()));
        let crc = app.game.crc;
        let running = app.gba.as_mut().unwrap();
        running.cpu.r[3] = 42;
        let mut cart = storage::STARFALL.to_vec();
        cart[0x147] = 3;
        cart[0x149] = 2;
        let gb_path = self.dir.join("incoming.gb");
        fs::write(&gb_path, &cart).unwrap();
        let incoming = Machine::new(cart).unwrap();
        fs::write(app.battery_path(incoming.checksum()), [11]).unwrap();
        app.open(Some(gb_path));
        assert!(app.status.as_ref().unwrap().0.contains("Truncated"));
        assert_eq!(app.game.crc, crc);
        assert_eq!(app.gba.as_ref().unwrap().cpu.r[3], 42);
        let save = app.dir.join(format!("{crc:08x}.gbasav"));
        fs::write(&save, [1, 2, 3]).unwrap();
        app.open(Some(path));
        assert!(app.status.as_ref().unwrap().0.contains("size mismatch"));
        assert_eq!(app.gba.as_ref().unwrap().cpu.r[3], 42);
        app.persist().unwrap();
        assert_eq!(fs::read(save).unwrap(), [1, 2, 3]);
        println!("Failed GB and GBA loads kept the original GBA session and damaged file intact");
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
                assert_eq!(app.cfg.clarity_mode(), pxs::Clarity::Adaptive);
                capture = Some("Paper");
            }
            83 => {
                let saved = storage::load_config(&app.dir.join("library.json")).unwrap();
                assert_eq!(saved.clarity_mode(), pxs::Clarity::Adaptive);
                assert_eq!(saved.pxs_style, pxs::DETAIL);
                assert_eq!(app.cfg.pxs_style, pxs::DETAIL);
                assert_eq!(app.video.size(), Some([640, 576]));
            }
            85 => {
                // Capture all styles on exactly the same game frame.
                match self.view_count {
                    0 => app.paused = true,
                    2 => capture = Some("Detail"),
                    5 => app.cfg.pxs_style = 0,
                    8 => capture = Some("Smooth"),
                    11 => app.cfg.pxs_style = 2,
                    14 => capture = Some("Clean"),
                    17 => app.cfg.pxs_style = 1,
                    20 => capture = Some("Crisp"),
                    23 => app.paused = false,
                    _ => {}
                }
                self.view_count += 1;
                if self.view_count < 24 {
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
                assert_eq!(app.cfg.clarity_mode(), pxs::Clarity::On);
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
                app.cfg.pxs_style = pxs::DETAIL;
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
                app.open(None);
                assert!(app.gba.is_none());
                (app.cfg.rewind, app.cfg.run_ahead) = (30, 0);
            }
            // Two seconds or so of play, then hold R.
            251 => assert!(app.page == Page::Library),
            259 => assert!(app.page == Page::Player && app.running()),
            260 => self.start_lcd = app.machine.bus.ppu.frames,
            298 => {
                assert!(app.timeline.rewinding, "R held");
                let now = app.machine.bus.ppu.frames;
                assert!(now + 16 < self.start_lcd, "rewind {now} {}", self.start_lcd);
                self.start_lcd = now;
                capture = Some("Rewinding");
            }
            330 => {
                assert!(!app.timeline.rewinding && !app.paused);
                assert!(app.machine.bus.ppu.frames > self.start_lcd, "play resumes");
                app.cfg.run_ahead = 2;
                self.start_lcd = app.machine.bus.ppu.frames;
            }
            390 => {
                let frames = app.machine.bus.ppu.frames;
                // Starfall reacts at once, so no frame is skipped.
                assert_eq!(app.timeline.delay, Some(0));
                assert!(app.timeline.ahead.is_none());
                // The machine itself keeps normal speed.
                assert!((40..=75).contains(&(frames - self.start_lcd)), "{frames}");
                app.page = Page::Settings;
                app.options.gameplay = true;
            }
            396 => capture = Some("SettingsGameplay"),
            402 => {
                assert!(self.pending.is_none());
                self.check_prediction(app);
                self.check_unanswered_inputs(app);
                self.check_failed_switch(app);
                println!("Settings checks passed including pointer input, comparison, shortcuts, disk storage, FPS limits, restore, DMG/CGB/GBA PXS textures, rewind and run-ahead");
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
