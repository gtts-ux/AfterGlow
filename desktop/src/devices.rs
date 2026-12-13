//! Native output and controller bridge. SDL owns neither the window nor the
//! event loop. winit alone handles keyboard focus, shortcuts and text entry.
use sdl2::{
    audio::{AudioQueue, AudioSpecDesired, AudioStatus},
    controller::{Axis, Button, GameController},
    joystick::Joystick,
    GameControllerSubsystem, JoystickSubsystem, Sdl,
};
use std::time::{Duration, Instant};

const RATE: u32 = 48_000;
const BYTES_PER_FRAME: u32 = 2 * std::mem::size_of::<f32>() as u32;

const BUTTONS: &[(Button, &str)] = &[
    (Button::DPadRight, "Right"),
    (Button::DPadLeft, "Left"),
    (Button::DPadUp, "Up"),
    (Button::DPadDown, "Down"),
    (Button::A, "A"),
    (Button::B, "B"),
    (Button::Back, "Back"),
    (Button::Start, "Start"),
    (Button::X, "X"),
    (Button::Y, "Y"),
    (Button::Guide, "Guide"),
    (Button::LeftShoulder, "LB"),
    (Button::RightShoulder, "RB"),
    (Button::LeftStick, "L3"),
    (Button::RightStick, "R3"),
    (Button::Misc1, "Misc"),
    (Button::Touchpad, "Touchpad"),
    (Button::Paddle1, "Paddle 1"),
    (Button::Paddle2, "Paddle 2"),
    (Button::Paddle3, "Paddle 3"),
    (Button::Paddle4, "Paddle 4"),
];
const AXES: &[(Axis, i32, &str)] = &[
    (Axis::LeftX, 1, "LS Right"),
    (Axis::LeftX, -1, "LS Left"),
    (Axis::LeftY, -1, "LS Up"),
    (Axis::LeftY, 1, "LS Down"),
    (Axis::RightX, 1, "RS Right"),
    (Axis::RightX, -1, "RS Left"),
    (Axis::RightY, -1, "RS Up"),
    (Axis::RightY, 1, "RS Down"),
    (Axis::TriggerLeft, 1, "LT"),
    (Axis::TriggerRight, 1, "RT"),
];

pub fn default_pad() -> [String; 8] {
    std::array::from_fn(|i| BUTTONS[i].1.to_owned())
}

fn pad_name(index: usize) -> &'static str {
    if index < BUTTONS.len() {
        BUTTONS[index].1
    } else {
        AXES[index - BUTTONS.len()].2
    }
}

fn scan_pad(pad: &GameController, previous: u32) -> u32 {
    let mut held = 0;
    for (i, &(button, _)) in BUTTONS.iter().enumerate() {
        held |= u32::from(pad.button(button)) << i;
    }
    for (i, &(axis, sign, _)) in AXES.iter().enumerate() {
        let bit = 1 << (i + BUTTONS.len());
        // Schmitt trigger prevents drift or a resting thumb from generating
        // repeated remap events near the press threshold.
        let threshold = if previous & bit != 0 { 9000 } else { 16000 };
        if i32::from(pad.axis(axis)) * sign > threshold {
            held |= bit;
        }
    }
    held
}

fn map_pad(mapping: &[String; 10], previous: u32, mut held: u32) -> (u16, Option<String>) {
    let new = held & !previous;
    let pressed = (new != 0).then(|| pad_name(new.trailing_zeros() as usize).to_owned());
    let mut keys = 0;
    while held != 0 {
        let i = held.trailing_zeros() as usize;
        held &= held - 1;
        let name = pad_name(i);
        for (j, label) in mapping.iter().enumerate() {
            if label == name {
                keys |= 1 << j;
            }
        }
        // Unassigned left-stick directions mirror the default D-pad. An
        // explicit analog binding takes priority over that convenience.
        if (BUTTONS.len()..BUTTONS.len() + 4).contains(&i) {
            let dir = i - BUTTONS.len();
            if mapping[dir] == BUTTONS[dir].1 && !mapping.iter().any(|label| label == name) {
                keys |= 1 << dir;
            }
        }
        // Likewise, an unassigned trigger mirrors its default bumper.
        for side in 0..2 {
            if name == ["LT", "RT"][side]
                && mapping[8 + side] == ["LB", "RB"][side]
                && !mapping.iter().any(|label| label == name)
            {
                keys |= 1 << (8 + side);
            }
        }
    }
    (keys, pressed)
}

// Polyphase low-pass interpolation. The source ring holds the last 32
// stereo frames, including a half-filter delay for interpolation across
// arbitrary chunk boundaries. A speed change rebuilds the kernel once.
const TAPS: usize = 32;
const PHASES: usize = 128;
struct Converter {
    table: Vec<[f32; TAPS]>,
    history: [[f32; 2]; TAPS],
    next: usize,
    phase: f64,
    speed: f32,
    volume: f32,
    output: Vec<f32>,
}

impl Converter {
    fn new() -> Self {
        Self {
            table: vec![[0.0; TAPS]; PHASES],
            history: [[0.0; 2]; TAPS],
            next: 0,
            phase: 0.0,
            speed: 0.0,
            volume: 0.0,
            output: Vec::with_capacity(4096),
        }
    }

    fn reset(&mut self) {
        self.history.fill([0.0; 2]);
        self.next = 0;
        self.phase = 0.0;
        self.volume = 0.0;
        self.output.clear();
    }

    fn configure(&mut self, speed: f32) {
        if self.speed == speed {
            return;
        }
        self.speed = speed;
        self.phase = 0.0;
        let cutoff = 0.94 / f64::from(speed.max(1.0));
        for (p, coeff) in self.table.iter_mut().enumerate() {
            let mut sum = 0.0;
            for (tap, c) in coeff.iter_mut().enumerate() {
                let x = tap as f64 - (TAPS / 2 - 1) as f64 - p as f64 / PHASES as f64;
                let angle = std::f64::consts::PI * x;
                let sinc = if x == 0.0 {
                    cutoff
                } else {
                    (angle * cutoff).sin() / angle
                };
                let window = 0.5 + 0.5 * (angle * 2.0 / TAPS as f64).cos();
                *c = (sinc * window) as f32;
                sum += *c;
            }
            for c in coeff {
                *c /= sum;
            }
        }
    }

    fn convert(&mut self, input: &[f32], speed: f32, volume: f32, drift: f64) {
        self.configure(speed);
        self.output.clear();
        let stride = f64::from(speed) * drift;
        for frame in input.as_chunks::<2>().0 {
            self.history[self.next] = [frame[0], frame[1]];
            self.next = (self.next + 1) % TAPS;
            while self.phase < 1.0 {
                let coeff = &self.table[(self.phase * PHASES as f64) as usize];
                let mut out = [0.0; 2];
                for (i, &weight) in coeff.iter().enumerate() {
                    let sample = self.history[(self.next + i) % TAPS];
                    out[0] += sample[0] * weight;
                    out[1] += sample[1] * weight;
                }
                self.volume += (volume - self.volume).clamp(-1.0 / 240.0, 1.0 / 240.0);
                self.output
                    .extend(out.map(|v| (v * self.volume).clamp(-1.0, 1.0)));
                self.phase += stride;
            }
            self.phase -= 1.0;
        }
    }
}

pub struct Backend {
    audio: Option<AudioQueue<f32>>,
    retry: Instant,
    converter: Converter,
    pad: Option<GameController>,
    controllers: Option<GameControllerSubsystem>,
    previous: u32,
    rescan: Instant,
    rumbling: Option<Instant>,
    /// Wheels and pedals, read as plain joysticks.
    joysticks: Option<JoystickSubsystem>,
    sticks: Vec<Joystick>,
    recount: Instant,
    sdl: Option<Sdl>,
}

fn open_audio(sdl: &Sdl) -> Option<AudioQueue<f32>> {
    let audio = sdl.audio().ok()?;
    let spec = AudioSpecDesired {
        freq: Some(RATE as i32),
        channels: Some(2),
        samples: Some(512),
    };
    // A paused device starts playing only after the first short prebuffer.
    audio.open_queue(None, &spec).ok()
}

impl Default for Backend {
    fn default() -> Self {
        Self::new()
    }
}

impl Backend {
    pub fn new() -> Self {
        let sdl = sdl2::init().ok();
        let controllers = sdl.as_ref().and_then(|s| s.game_controller().ok());
        if let Some(subsystem) = &controllers {
            subsystem.set_event_state(false);
            if let Some(sticks) = sdl.as_ref().and_then(|s| s.joystick().ok()) {
                sticks.set_event_state(false);
            }
        }
        let audio = sdl.as_ref().and_then(open_audio);
        let now = Instant::now();
        Self {
            audio,
            retry: now + Duration::from_secs(3),
            converter: Converter::new(),
            pad: None,
            controllers,
            previous: 0,
            rescan: now,
            rumbling: None,
            joysticks: sdl
                .as_ref()
                .filter(|_| crate::wheel::ENABLED)
                .and_then(|s| s.joystick().ok()),
            sticks: Vec::new(),
            recount: now,
            sdl,
        }
    }

    fn poll(&mut self) -> u32 {
        let Some(subsystem) = &self.controllers else {
            return 0;
        };
        subsystem.update();
        let now = Instant::now();
        if self.pad.as_ref().is_some_and(|p| !p.attached()) {
            self.pad = None;
            self.rumbling = None;
            self.previous = 0;
            self.rescan = now;
        }
        if self.pad.is_none() && now >= self.rescan {
            self.rescan = now + Duration::from_millis(500);
            self.pad = (0..subsystem.num_joysticks().unwrap_or(0))
                .filter(|&i| subsystem.is_game_controller(i))
                .find_map(|i| subsystem.open(i).ok());
        }
        let Some(pad) = &self.pad else {
            return 0;
        };
        let held = scan_pad(pad, self.previous);

        self.previous = held;
        held
    }

    pub fn controller_name(&self) -> Option<String> {
        self.pad.as_ref().map(GameController::name)
    }

    /// Every axis of every joystick. Call after `poll`, which updates them.
    fn axes(&mut self) -> (Vec<String>, Vec<Reading>) {
        let Some(subsystem) = &self.joysticks else {
            return Default::default();
        };
        let now = Instant::now();
        if now >= self.recount || self.sticks.iter().any(|j| !j.attached()) {
            self.recount = now + Duration::from_secs(2);
            let count = subsystem.num_joysticks().unwrap_or(0);
            if count as usize != self.sticks.len() || self.sticks.iter().any(|j| !j.attached()) {
                self.sticks = (0..count).filter_map(|i| subsystem.open(i).ok()).collect();
            }
        }
        let names = self.sticks.iter().map(Joystick::name).collect();
        let readings = self
            .sticks
            .iter()
            .flat_map(|stick| {
                let device = stick.guid().string();
                (0..stick.num_axes()).filter_map(move |axis| {
                    Some(Reading {
                        device: device.clone(),
                        axis,
                        value: stick.axis(axis).ok()?,
                    })
                })
            })
            .collect();
        (names, readings)
    }

    pub fn rumble(&mut self, on: bool) {
        let Some(pad) = &mut self.pad else {
            return;
        };
        if !on {
            if self.rumbling.take().is_some() {
                let _ = pad.set_rumble(0, 0, 0);
            }
            return;
        }
        // Refresh a short pulse while the MBC5 rumble line stays asserted.
        // Its timeout also protects the user if the event loop stalls.
        if self
            .rumbling
            .is_none_or(|t| t.elapsed() >= Duration::from_millis(80))
        {
            self.rumbling = Some(Instant::now());
            if pad.has_rumble() {
                let _ = pad.set_rumble(0x7000, 0x5000, 160);
            }
        }
    }

    pub fn audio_ok(&self) -> bool {
        self.audio
            .as_ref()
            .is_some_and(|q| q.status() != AudioStatus::Stopped)
    }

    pub fn queued_ms(&self) -> f32 {
        self.audio.as_ref().map_or(0.0, |q| {
            q.size() as f32 * 1000.0 / (RATE * BYTES_PER_FRAME) as f32
        })
    }

    /// The emulator follows the host clock. Adjust only sample conversion by
    /// up to 0.5% to keep the independent device clock from drifting away.
    pub fn audio(&mut self, samples: &mut Vec<f32>, speed: f32, gain: f32) {
        if !self.audio_ok() && Instant::now() >= self.retry {
            self.audio = None;
            self.audio = self.sdl.as_ref().and_then(open_audio);
            self.retry = Instant::now() + Duration::from_secs(3);
            self.converter.reset();
        }
        if !samples.is_empty() && speed.is_finite() && gain.is_finite() {
            if let Some(q) = &self.audio {
                let queued = self.queued_ms();
                if queued == 0.0 || queued > 100.0 {
                    q.pause();
                    if queued > 100.0 {
                        q.clear();
                    }
                    self.converter.reset();
                }
                let correction = f64::from((queued - 28.0) * 0.00025).clamp(-0.005, 0.005);
                self.converter.convert(
                    samples,
                    speed.clamp(0.25, 8.0),
                    gain.clamp(0.0, 1.0),
                    1.0 + correction,
                );
                // Discard stale audio accumulated during a window drag or host stall.
                let out = &self.converter.output;
                let start = out.len().saturating_sub((RATE as usize / 20) * 2);
                if q.queue_audio(&out[start..]).is_err() {
                    self.audio = None;
                } else if q.status() == AudioStatus::Paused && self.queued_ms() >= 24.0 {
                    q.resume();
                }
            }
        }
        samples.clear();
    }

    pub fn clear(&mut self) {
        if let Some(q) = &self.audio {
            q.pause();
            q.clear();
        }
        self.converter.reset();
        self.rumble(false);
    }
}

// SDL controller drivers can drive a nested run loop on macOS. All SDL handles
// live and die on one dedicated thread. The UI exchanges reusable sample buffers
// and never blocks on a device scan or keeps an unbounded queue of old audio.
use crate::wheel::Reading;
use std::sync::{
    mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender},
    Arc, Mutex,
};
use std::thread::{self, JoinHandle};

#[derive(Default)]
struct Status {
    controller: Option<String>,
    sticks: Vec<String>,
    axes: Vec<Reading>,
    held: u32,
    audio: bool,
    queue: f32,
    rumble: bool,
    clear: bool,
    done: bool,
}
struct Block(Vec<f32>, f32, f32);
pub struct Devices {
    shared: Arc<Mutex<Status>>,
    tx: SyncSender<Block>,
    recycled: Receiver<Vec<f32>>,
    worker: Option<JoinHandle<()>>,
    previous: u32,
}
impl Devices {
    pub fn new() -> Self {
        let (tx, rx) = sync_channel::<Block>(3);
        let (ret, recycled) = sync_channel(4);
        let shared = Arc::new(Mutex::new(Status::default()));
        let target = shared.clone();
        let worker = thread::Builder::new()
            .name("Afterglow devices".into())
            .spawn(move || {
                let mut backend = Backend::new();
                let mut silent = true;
                loop {
                    let data = rx.recv_timeout(Duration::from_millis(6));
                    let held = backend.poll();
                    let (sticks, axes) = backend.axes();
                    let mut status = target.lock().unwrap();
                    if status.done {
                        break;
                    }
                    status.held = held;
                    status.sticks = sticks;
                    status.axes = axes;
                    if backend.pad.is_some() != status.controller.is_some() {
                        status.controller = backend.controller_name()
                    }
                    status.audio = backend.audio_ok();
                    status.queue = backend.queued_ms();
                    let rumble = status.rumble;
                    let clear = std::mem::take(&mut status.clear);
                    drop(status);
                    backend.rumble(rumble);
                    if clear {
                        if !silent {
                            backend.clear();
                            silent = true;
                        }
                        if let Ok(Block(mut buf, _, _)) = data {
                            buf.clear();
                            let _ = ret.try_send(buf);
                        }
                        while let Ok(Block(mut buf, _, _)) = rx.try_recv() {
                            buf.clear();
                            let _ = ret.try_send(buf);
                        }
                    } else {
                        match data {
                            Ok(Block(mut buf, speed, gain)) => {
                                silent = false;
                                backend.audio(&mut buf, speed, gain);
                                let _ = ret.try_send(buf);
                            }
                            Err(RecvTimeoutError::Disconnected) => break,
                            _ => {}
                        }
                    }
                }
                backend.clear();
            })
            .ok();
        Self {
            shared,
            tx,
            recycled,
            worker,
            previous: 0,
        }
    }
    pub fn poll(&mut self, mapping: &[String; 10]) -> (u16, Option<String>) {
        let held = self.shared.lock().unwrap().held;
        let result = map_pad(mapping, self.previous, held);
        self.previous = held;
        result
    }
    pub fn rumble(&mut self, on: bool) {
        self.shared.lock().unwrap().rumble = on
    }
    pub fn audio_ok(&self) -> bool {
        self.shared.lock().unwrap().audio
    }
    pub fn queued_ms(&self) -> f32 {
        self.shared.lock().unwrap().queue
    }
    pub fn controller_name(&self) -> Option<String> {
        self.shared.lock().unwrap().controller.clone()
    }
    pub fn sticks(&self) -> Vec<String> {
        self.shared.lock().unwrap().sticks.clone()
    }
    pub fn axes(&self) -> Vec<Reading> {
        self.shared.lock().unwrap().axes.clone()
    }
    pub fn audio(&mut self, samples: &mut Vec<f32>, speed: f32, gain: f32) {
        if samples.is_empty() {
            return;
        }
        let buf = std::mem::replace(samples, self.recycled.try_recv().unwrap_or_default());
        if let Err(e) = self.tx.try_send(Block(buf, speed, gain)) {
            use std::sync::mpsc::TrySendError::*;
            let (Full(Block(mut buf, _, _)) | Disconnected(Block(mut buf, _, _))) = e;
            buf.clear();
            *samples = buf;
        }
    }
    pub fn clear(&mut self) {
        let mut s = self.shared.lock().unwrap();
        s.clear = true;
        s.rumble = false
    }
}
impl Drop for Devices {
    fn drop(&mut self) {
        self.shared.lock().unwrap().done = true;
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_controls_map_to_bus_bits_and_edge_events() {
        let mut map = crate::storage::Config::default().bindings(true);
        for i in 0..8 {
            let press = 1u32 << i;
            assert_eq!(map_pad(&map, 0, press), (1 << i, Some(map[i].clone())));
            assert_eq!(map_pad(&map, press, press), (1 << i, None));
        }
        let left = 1u32 << (BUTTONS.len() + 1);
        assert_eq!(map_pad(&map, 0, left).0, 2);
        map[5] = "LS Left".into();
        assert_eq!(map_pad(&map, 0, left | 1 << 4), (0x30, Some("A".into())));
        assert_eq!(
            map_pad(&map, 1 << 4, left | 1 << 4),
            (0x30, Some("LS Left".into()))
        );
        assert_eq!(map_pad(&map, left, 0), (0, None));
        let button = |name: &str| {
            (0..BUTTONS.len() + AXES.len())
                .find(|&i| pad_name(i) == name)
                .map(|i| 1u32 << i)
                .unwrap()
        };
        for (name, bit) in [("LB", 256), ("LT", 256), ("RB", 512), ("RT", 512)] {
            assert_eq!(map_pad(&map, 0, button(name)).0, bit, "{name}");
        }
        // A trigger bound elsewhere stops mirroring its bumper.
        map[4] = "LT".into();
        assert_eq!(map_pad(&map, 0, button("LT")).0, 16);
        for i in 0..BUTTONS.len() + AXES.len() {
            map[7] = pad_name(i).into();
            assert_eq!(map_pad(&map, 0, 1 << i).0 & 128, 128);
        }
    }

    #[test]
    fn stereo_rate_and_continuity_are_independent_of_chunk_size() {
        let input: Vec<f32> = (0..4096)
            .flat_map(|i| [((i as f32) * 0.07).sin(), 0.0])
            .collect();
        for speed in [0.25, 0.5, 1.0, 1.5, 2.0, 4.0, 8.0] {
            let mut converter = Converter::new();
            converter.convert(&input, speed, 0.75, 1.0);
            let frames = (4096.0_f32 / speed).ceil() as usize;
            assert_eq!(converter.output.len(), frames * 2);
            assert!(converter.output.iter().step_by(2).any(|s| s.abs() > 0.6));
            assert!(converter
                .output
                .iter()
                .skip(1)
                .step_by(2)
                .all(|s| *s == 0.0));
            let expected = converter.output.clone();
            converter.reset();
            let mut actual = Vec::new();
            for chunk in input.chunks(74) {
                converter.convert(chunk, speed, 0.75, 1.0);
                actual.extend_from_slice(&converter.output);
            }
            assert_eq!(actual, expected);
        }
    }

    #[test]
    fn downsampling_rejects_high_frequencies_and_normalizes_dc() {
        let mut converter = Converter::new();
        let data = [1.0, 0.5, -1.0, 0.5].repeat(4096);
        converter.convert(&data, 8.0, 1.0, 1.0);
        let steady = &converter.output[1024..];
        for pair in steady.as_chunks::<2>().0 {
            assert!(pair[0].abs() < 0.001);
            assert!((pair[1] - 0.5).abs() < 0.001);
        }
    }

    #[test]
    fn drift_correction_keeps_fractional_phase_and_volume_fades_to_zero() {
        let mut converter = Converter::new();
        let input = [0.5, -0.75].repeat(800);
        let mut samples = 0;
        for _ in 0..60 {
            converter.convert(&input, 1.0, 0.5, 1.005);
            samples += converter.output.len() / 2;
        }
        assert_eq!(samples, (48_000.0_f64 / 1.005).ceil() as usize);
        converter.convert(&input, 1.0, 0.0, 1.0);
        assert!(converter.output[512..].iter().all(|v| *v == 0.0));
    }
}
