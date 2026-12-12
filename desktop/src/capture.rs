//! Optional native UI smoke run. Captures actual framebuffer events from egui.
use super::*;
pub struct Run {
    dir: PathBuf,
    frame: u32,
    pending: Option<&'static str>,
    begin: Instant,
    start_lcd: u64,
    saved: Vec<u8>,
}
impl Run {
    pub fn new(dir: PathBuf) -> Self {
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("AFTERGLOW_HOME", dir.join("session"));
        Self {
            dir,
            frame: 0,
            pending: None,
            begin: Instant::now(),
            start_lcd: 0,
            saved: Vec::new(),
        }
    }
    pub fn inject(&self, raw: &mut RawInput) {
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
                    }
                }
            }
        });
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
}
