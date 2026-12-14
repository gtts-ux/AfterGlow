#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod art;
mod capture;
mod debugger;
mod devices;
mod disk;
mod gba;
mod icon;
mod pacing;
mod player;
mod pxs;
mod settings;
mod shelf;
mod storage;
mod style;
mod timeline;
mod video;
mod wheel;

use afterglow_core::{Machine, HZ};
use eframe::egui::*;
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
use storage::{Config, Game};
use style::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Player,
    Library,
    Debugger,
    Controls,
    Settings,
}

struct App {
    machine: Machine,
    /// Present while a Game Boy Advance cartridge is loaded.
    gba: Option<Box<afterglow_gba::Gba>>,
    game: Game,
    cfg: Config,
    library_error: Option<String>,
    dir: PathBuf,
    devices: devices::Devices,
    debug: debugger::Debugger,
    page: Page,
    paused: bool,
    fast: bool,
    speed: f32,
    full: bool,
    last: Instant,
    save_time: Instant,
    measure: Option<Instant>,
    frame_count: u64,
    fps: f64,
    core_ms: f64,
    work: f64,
    budget: f64,
    keys: u16,
    status: Option<(String, Instant)>,
    binding: Option<(bool, usize)>,
    video: video::Video,
    options: settings::Preferences,
    pacer: pacing::Pacer,
    view_frames: u64,
    view_fps: f64,
    search: String,
    filter: usize,
    shelf: shelf::Shelf,
    wheel: wheel::Setup,
    capture: Option<capture::Run>,
    skip_break: bool,
    timeline: timeline::Timeline,
}
impl App {
    fn new(
        cc: &eframe::CreationContext<'_>,
        rom: Option<PathBuf>,
        capture: Option<capture::Run>,
        devices: devices::Devices,
    ) -> Self {
        if capture.is_some() {
            eprintln!("Window created")
        }
        style::configure(&cc.egui_ctx);
        let dir = storage::home();
        let (mut cfg, library_error) = match storage::load_config(&dir.join("library.json")) {
            Ok(cfg) => (cfg, None),
            Err(error) => (
                Config::default(),
                Some(format!(
                    "Library read failed · {error} · Changes won't be saved"
                )),
            ),
        };
        cfg.normalize();
        style::apply_theme(&cc.egui_ctx, cfg.style);
        for name in cfg.keys.iter_mut().chain(&mut cfg.shoulder_keys) {
            if let Some(key) = Key::from_name(name) {
                *name = key.name().to_owned()
            }
        }
        let machine = Machine::new(storage::STARFALL.to_vec()).expect("bundled Starfall");
        let game = Game::from(&machine, None);
        if !cfg.games.iter().any(|g| g.path.is_none()) {
            cfg.games.push(game.clone())
        }
        let shelved = storage::shelve_bahia(&dir, &mut cfg.games);
        let now = Instant::now();
        let mut app = Self {
            machine,
            gba: None,
            game,
            cfg,
            library_error,
            dir,
            devices,
            debug: Default::default(),
            page: Page::Player,
            paused: false,
            fast: false,
            speed: 1.,
            full: false,
            last: now,
            save_time: now,
            measure: None,
            frame_count: 0,
            fps: 0.,
            core_ms: 0.,
            work: 0.,
            budget: 0.,
            keys: 0,
            status: None,
            binding: None,
            video: Default::default(),
            options: Default::default(),
            pacer: Default::default(),
            view_frames: 0,
            view_fps: 0.,
            search: String::new(),
            filter: 0,
            shelf: Default::default(),
            wheel: Default::default(),
            capture,
            skip_break: false,
            timeline: Default::default(),
        };
        if let Err(error) = shelved {
            app.notify(error);
        }
        if let Some(error) = app.library_error.clone() {
            app.notify(error);
        }
        if let Some(p) = rom {
            app.open(Some(p))
        }
        app
    }
    fn notify(&mut self, s: impl Into<String>) {
        self.status = Some((s.into(), Instant::now()));
    }
    fn save_config(&mut self) {
        // A failed read must never authorize replacing an existing library with defaults.
        if let Some(error) = &self.library_error {
            self.notify(error.clone());
            return;
        }
        if let Err(e) = storage::save_config(&self.dir.join("library.json"), &self.cfg) {
            self.notify(e);
        }
    }
    fn battery_path(&self, crc: u32) -> PathBuf {
        self.dir.join(format!("{crc:08x}.sav"))
    }
    fn state_path(&self) -> PathBuf {
        self.dir
            .join(format!("{:08x}-{}.ags", self.game.crc, self.cfg.slot))
    }
    fn persist(&mut self) -> Result<(), String> {
        if self.gba.is_some() {
            return self.persist_gba();
        }
        if self.machine.bus.cart.battery {
            storage::write(
                &self.battery_path(self.game.crc),
                &self.machine.bus.cart.battery_data(),
            )?;
        }
        Ok(())
    }
    fn open(&mut self, path: Option<PathBuf>) {
        if let Some(p) = path
            .as_ref()
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gba")))
        {
            self.open_gba(p.clone());
            return;
        }
        let attempt = || -> Result<Machine, String> {
            let data = match &path {
                Some(p) => storage::read(p, 8 * 1024 * 1024)?,
                None => storage::STARFALL.to_vec(),
            };
            Machine::new(data)
        };
        let mut machine = match attempt() {
            Ok(m) => m,
            Err(e) => {
                self.notify(e);
                return;
            }
        };
        let mut game = Game::from(&machine, path);
        // Persist first so reopening a cartridge sees its newest data. Commit
        // the switch only after the incoming battery data has also loaded.
        if let Err(e) = self
            .persist()
            .and_then(|_| storage::load_battery(&mut machine, &self.battery_path(game.crc)))
        {
            self.notify(e);
            return;
        }
        self.gba = None;
        if let Some(idx) = self.cfg.games.iter().position(|g| g.path == game.path) {
            game.favorite = self.cfg.games.remove(idx).favorite
        }
        self.cfg.games.insert(0, game.clone());
        self.game = game;
        self.machine = machine;
        self.paused = false;
        self.fast = false;
        self.debug = Default::default();
        self.status = None;
        self.page = Page::Player;
        self.reset_clock();
        self.save_config();
    }
    fn reset_rates(&mut self) {
        self.measure = None;
        self.view_frames = 0;
        self.view_fps = 0.;
        self.fps = 0.;
        self.core_ms = 0.;
        self.work = 0.;
        self.frame_count = 0;
    }
    fn resume_clock(&mut self) {
        self.last = Instant::now();
        self.reset_rates();
        self.budget = 0.;
        self.devices.clear();
        self.video.invalidate();
        self.pacer.idle();
        self.skip_break = true;
    }
    fn reset_clock(&mut self) {
        self.resume_clock();
        self.timeline.clear();
    }
    fn reset(&mut self) {
        if self.gba.is_some() {
            return self.reset_gba();
        }
        let data = self.machine.bus.cart.battery_data();
        let mut fresh = Machine::new(self.machine.bus.cart.rom.clone()).unwrap();
        if self.machine.bus.cart.battery {
            if let Err(e) = fresh.bus.cart.load_battery(&data) {
                self.notify(e);
                return;
            }
        }
        self.machine = fresh;
        self.debug.clear_history();
        self.paused = false;
        self.reset_clock();
        self.notify("Cartridge reset");
    }
    fn state(&mut self, load: bool) {
        if self.gba.is_some() {
            return self.state_gba(load);
        }
        let path = self.state_path();
        let result = if load {
            storage::read(&path, 1024 * 1024).and_then(|data| self.machine.load_state(&data))
        } else {
            self.machine
                .save_state()
                .and_then(|data| storage::write(&path, &data))
        };
        match result {
            Ok(()) => {
                if load {
                    self.reset_clock();
                    self.debug.clear_history()
                }
                self.notify(format!(
                    "State {}  ·  Slot {}",
                    if load { "restored" } else { "saved" },
                    self.cfg.slot
                ))
            }
            Err(e) => self.notify(e),
        }
    }
    fn pause(&mut self) {
        self.paused = !self.paused;
        self.timeline.ahead = None;
        self.devices.clear();
        self.skip_break = true;
        self.budget = 0.;
        self.last = Instant::now();
    }
    fn single(&mut self) {
        if self.gba.is_some() {
            return self.notify("Stepping is available for Game Boy games only");
        }
        self.paused = true;
        self.devices.clear();
        self.debug.trace(&self.machine);
        self.machine.step();
        self.machine.bus.apu.samples.clear();
        self.timeline.ahead = None;
    }
    fn running(&self) -> bool {
        !self.paused && matches!(self.page, Page::Player | Page::Debugger)
    }
    fn fullscreen(&mut self, ctx: &Context) {
        self.full = !self.full;
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(self.full));
    }
    fn choose(&mut self) {
        self.devices.clear();
        if let Some(p) = rfd::FileDialog::new()
            .add_filter("Game Boy", &["gb", "gbc", "gba", "bin"])
            .pick_file()
        {
            self.open(Some(p))
        }
        self.last = Instant::now();
    }
    fn input(&mut self, ctx: &Context) {
        let (pad, button) = self.devices.poll(&self.cfg.bindings(true));
        let key = |k| ctx.input(|i| i.key_pressed(k));
        if let Some((is_pad, index)) = self.binding {
            let value = if is_pad {
                button
            } else {
                ctx.input(|i| {
                    i.events.iter().find_map(|e| {
                        if let Event::Key {
                            key,
                            pressed: true,
                            repeat: false,
                            ..
                        } = e
                        {
                            Some(key.name().to_owned())
                        } else {
                            None
                        }
                    })
                })
            };
            if key(Key::Escape) {
                self.binding = None
            } else if let Some(v) = value {
                if !is_pad
                    && matches!(
                        Key::from_name(&v),
                        Some(Key::Space | Key::Tab | Key::F5 | Key::F8 | Key::F10 | Key::F11)
                    )
                {
                    self.notify("Reserved shortcut · choose another key");
                    return;
                }
                self.cfg.bind(is_pad, index, v);
                self.binding = None;
                self.save_config()
            }
            return;
        }
        if let Some(path) = ctx.input(|i| i.raw.dropped_files.first().and_then(|f| f.path.clone()))
        {
            self.open(Some(path))
        }
        if key(Key::Escape) {
            if self.full {
                self.fullscreen(ctx)
            } else {
                self.page = Page::Player
            }
        }
        let typing = ctx.wants_keyboard_input();
        if !typing && !self.full && ctx.input(|i| i.modifiers.command && i.key_pressed(Key::Comma))
        {
            self.page = if self.page == Page::Settings {
                Page::Player
            } else {
                Page::Settings
            };
        }
        if !typing && ctx.input(|i| i.modifiers.command && i.key_pressed(Key::O)) {
            self.choose()
        }
        let mut mask = pad;
        if !typing && matches!(self.page, Page::Player | Page::Debugger) {
            if key(Key::Space) {
                self.pause()
            }
            if key(Key::F5) {
                self.state(false)
            }
            if key(Key::F8) {
                self.state(true)
            }
            if key(Key::F10) {
                self.single()
            }
            if key(Key::F11) {
                self.fullscreen(ctx)
            }
            if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::R)) {
                self.reset()
            }
            let keys = self.cfg.bindings(false);
            ctx.input(|i| {
                if !i.modifiers.command {
                    for (j, s) in keys.iter().enumerate() {
                        if Key::from_name(s).is_some_and(|k| i.key_down(k)) {
                            mask |= 1 << j
                        }
                    }
                }
            });
        }
        if wheel::ENABLED && !typing && matches!(self.page, Page::Player | Page::Debugger) {
            let frame = match &self.gba {
                Some(gba) => gba.bus.frames,
                None => self.machine.bus.ppu.frames,
            };
            mask |= wheel::mask(&self.cfg.wheel, &self.devices.axes(), frame);
        }
        self.keys = mask;
        if let Some(machine) = &mut self.gba {
            machine.bus.keys = gba::buttons(mask);
        } else {
            self.machine.bus.set_keys(mask as u8);
        }
    }
    fn update_rates(&mut self, now: Instant) {
        if !self.running() {
            self.reset_rates();
            return;
        }
        let Some(start) = self.measure else {
            // The first redraw after a pause starts the interval. Only count
            // complete redraw periods so this reading doesn't gain a frame.
            self.reset_rates();
            self.measure = Some(now);
            return;
        };
        self.view_frames += 1;
        let s = now.duration_since(start).as_secs_f64();
        if s >= 1. {
            self.view_fps = self.view_frames as f64 / s;
            self.view_frames = 0;
            self.fps = self.frame_count as f64 / s;
            self.core_ms = self.work * 1000. / self.frame_count.max(1) as f64;
            self.frame_count = 0;
            self.work = 0.;
            self.measure = Some(now);
        }
    }
    fn advance(&mut self, ctx: &Context) {
        let now = Instant::now();
        // Never make up more than three frames at once. A computer that cannot
        // keep up then runs a little slow instead of showing a few pictures a
        // second.
        let dt = now.duration_since(self.last).as_secs_f64().min(0.05);
        self.last = now;
        if self.rewind_held(ctx) {
            self.rewind(dt);
            self.devices.rumble(false);
            self.devices.clear();
            self.update_rates(now);
            return;
        }
        self.timeline.rewinding = false;
        let speed = if self.fast || ctx.input(|i| i.key_down(Key::Tab)) {
            4.
        } else {
            self.speed
        };
        if self.running() {
            self.measure_delay(speed <= 1.);
        } else {
            self.timeline.ahead = None;
        }
        if self.running() && self.gba.is_some() {
            self.advance_gba(dt, speed);
            self.record();
            if speed <= 1. {
                self.run_ahead();
            } else {
                self.timeline.ahead = None;
            }
            self.work += now.elapsed().as_secs_f64();
        } else if self.running() {
            self.budget += dt * HZ as f64 * speed as f64;
            let bus = &self.machine.bus;
            let start = bus.ticks;
            let frames = bus.ppu.frames;
            let target = start + self.budget.max(0.) as u64;
            if self.page != Page::Debugger && self.debug.breaks.is_empty() {
                self.machine.run_until(target);
            } else {
                while self.machine.bus.ticks < target {
                    let pc = self.machine.cpu.pc;
                    if !self.skip_break && self.debug.breaks.contains(&pc) {
                        self.paused = true;
                        self.devices.clear();
                        self.notify(format!("Breakpoint  ·  ${pc:04X}"));
                        break;
                    }
                    self.skip_break = false;
                    self.debug.trace(&self.machine);
                    self.machine.step();
                }
            }
            self.frame_count += self.machine.bus.ppu.frames - frames;
            self.budget -= (self.machine.bus.ticks - start) as f64;
            if self.machine.cpu.locked {
                self.paused = true;
                self.notify("CPU locked on illegal opcode · reset to continue")
            }
            let bus = &mut self.machine.bus;
            bus.serial_out.clear();
            self.devices.rumble(bus.cart.rumble);
            self.devices.audio(
                &mut bus.apu.samples,
                speed,
                if self.cfg.muted { 0. } else { self.cfg.volume },
            );
            self.record();
            if speed <= 1. {
                self.run_ahead();
            } else {
                self.timeline.ahead = None;
            }
            self.work += now.elapsed().as_secs_f64();
        } else {
            self.devices.rumble(false);
            self.devices.clear();
        }
        self.update_rates(now);
        if self.save_time.elapsed().as_secs() >= 5 {
            self.save_time = now;
            if let Err(e) = self.persist() {
                self.notify(e)
            }
        }
    }
}
impl eframe::App for App {
    // Let the renderer clear to the actual background once. This avoids
    // drawing a second window-sized quad over the clear on Retina displays.
    fn clear_color(&self, _: &Visuals) -> [f32; 4] {
        let bg = if self.full {
            Color32::BLACK
        } else {
            THEMES[self.cfg.style].bg
        };
        bg.to_normalized_gamma_f32()
    }

    fn raw_input_hook(&mut self, _: &Context, raw: &mut RawInput) {
        if self.running() {
            self.pacer.begin(self.cfg.max_fps);
        } else {
            self.pacer.idle();
        }
        if let Some(c) = &self.capture {
            c.inject(raw)
        }
    }
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.input(ctx);
        self.advance(ctx);
        CentralPanel::default()
            .frame(Frame::NONE)
            .show(ctx, |ui| self.interface(ui));
        if let Some(mut cap) = self.capture.take() {
            cap.step(ctx, self);
            self.capture = Some(cap)
        }
        self.apply_preferences(ctx);
        if self.running() {
            self.pacer.schedule(ctx);
        } else {
            // Menus and paused screens repaint on interaction.
            ctx.request_repaint_after(Duration::from_millis(48));
        }
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        if let Err(e) = self.persist() {
            eprintln!("{e}")
        }
        self.save_config();
    }
}
fn main() -> eframe::Result {
    let mut args = std::env::args_os().skip(1);
    let mut path = args.next().map(PathBuf::from);
    let settings_check = path.as_deref() == Some(std::path::Path::new("--smoke-settings"));
    let capture = if settings_check || path.as_deref() == Some(std::path::Path::new("--smoke")) {
        path = None;
        Some(capture::Run::new(
            args.next().expect("Output directory").into(),
            settings_check,
        ))
    } else {
        None
    };
    let options = eframe::NativeOptions {
        // Presentation is paced by the user limit. A compositor may still
        // synchronize swaps to its own display refresh.
        vsync: false,
        viewport: ViewportBuilder::default()
            .with_inner_size([1160., 820.])
            .with_min_inner_size([920., 650.])
            .with_icon(style::icon()),
        ..Default::default()
    };
    eframe::run_native(
        "Afterglow",
        options,
        Box::new(move |cc| {
            Ok(Box::new(App::new(
                cc,
                path,
                capture,
                devices::Devices::new(),
            )))
        }),
    )
}
