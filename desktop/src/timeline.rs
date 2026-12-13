//! Rewind and run-ahead, both built on in-memory snapshots of the running
//! machine. Neither changes what the game computes.
use super::*;
use std::collections::VecDeque;

/// Game frames between two rewind points.
const STEP: u64 = 4;
/// Upper bound on the memory the older rewind points may use.
const LIMIT: usize = 192 * 1024 * 1024;

/// Recent snapshots. Only the newest is whole; each older one is stored as
/// its difference from the next, which is small between nearby frames.
#[derive(Default)]
pub(crate) struct History {
    newest: Vec<u8>,
    older: VecDeque<Vec<u8>>,
    bytes: usize,
}

impl History {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn push(&mut self, state: Vec<u8>, keep: usize) {
        if !self.newest.is_empty() {
            let delta = difference(&self.newest, &state);
            self.bytes += delta.len();
            self.older.push_back(delta);
        }
        self.newest = state;
        while self.older.len() > keep || self.bytes > LIMIT {
            let Some(old) = self.older.pop_front() else {
                break;
            };
            self.bytes -= old.len();
        }
    }

    /// Step one point back. None once the oldest point is reached.
    pub fn pop(&mut self) -> Option<&[u8]> {
        let delta = self.older.pop_back()?;
        self.bytes -= delta.len();
        apply(&mut self.newest, &delta);
        Some(&self.newest)
    }
}

fn number(out: &mut Vec<u8>, n: usize) {
    out.extend((n as u32).to_le_bytes());
}

/// What turns `next` back into `old`: the length of `old`, then runs of
/// unchanged bytes, each followed by the XOR of a changed stretch.
fn difference(old: &[u8], next: &[u8]) -> Vec<u8> {
    let at = |s: &[u8], i: usize| s.get(i).copied().unwrap_or(0);
    let mut out = Vec::new();
    number(&mut out, old.len());
    let mut i = 0;
    while i < old.len() {
        let start = i;
        // Most of a snapshot is unchanged; skip it a block at a time.
        while i + 64 <= old.len() && i + 64 <= next.len() && old[i..i + 64] == next[i..i + 64] {
            i += 64;
        }
        while i < old.len() && old[i] == at(next, i) {
            i += 1;
        }
        let same = i - start;
        let changed = i;
        // A short unchanged gap costs less inside the stretch than a header.
        let mut end = i;
        while i < old.len() && i - end < 8 {
            if old[i] != at(next, i) {
                end = i + 1;
            }
            i += 1;
        }
        i = end;
        number(&mut out, same);
        number(&mut out, end - changed);
        out.extend((changed..end).map(|j| old[j] ^ at(next, j)));
    }
    out
}

fn apply(state: &mut Vec<u8>, delta: &[u8]) {
    let mut rest = delta;
    let mut take = |n: usize| {
        let (head, tail) = rest.split_at(n);
        rest = tail;
        head
    };
    let len = u32::from_le_bytes(take(4).try_into().expect("four bytes")) as usize;
    state.resize(len, 0);
    let mut i = 0;
    while i < len {
        let same = u32::from_le_bytes(take(4).try_into().expect("four bytes")) as usize;
        let changed = u32::from_le_bytes(take(4).try_into().expect("four bytes")) as usize;
        i += same;
        for (byte, x) in state[i..i + changed].iter_mut().zip(take(changed)) {
            *byte ^= x;
        }
        i += changed;
    }
}

/// The most frames run-ahead offers.
const MOST_AHEAD: u8 = 2;
/// Every probe may simulate seven frames. Bound the total cost even when
/// a title screen or a nonvisual button never produces a visible change.
const MAX_PROBES: u8 = 12;

#[derive(Default)]
struct ProbeBudget {
    attempts: u8,
    retry_at: Option<Instant>,
}

impl ProbeBudget {
    fn begin(&mut self, now: Instant) -> bool {
        if self.attempts >= MAX_PROBES || self.retry_at.is_some_and(|t| t > now) {
            return false;
        }
        self.attempts += 1;
        self.retry_at = None;
        true
    }

    fn miss(&mut self, now: Instant) {
        // Leave opportunities to sample gameplay after an unresponsive menu.
        let ms = 250u64 << self.attempts.saturating_sub(1).min(4);
        self.retry_at = Some(now + Duration::from_millis(ms));
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Prediction {
    pub count: u8,
    pub buttons: u16,
}

#[derive(Clone, PartialEq)]
pub(crate) struct Picture {
    pub shades: Vec<u8>,
    pub colors: Vec<u16>,
    pub blanked: bool,
}

/// The picture computed ahead of the running machine.
pub(crate) struct Ahead {
    /// The machine's frame count when this was computed.
    pub frames: u64,
    pub prediction: Prediction,
    pub picture: Picture,
}

/// What rewind and run-ahead need from either system.
pub(crate) trait Console {
    fn snapshot(&self) -> Vec<u8>;
    fn restore(&mut self, state: &[u8]) -> Result<(), String>;
    /// Hold the buttons of `mask`, in binding order.
    fn press(&mut self, mask: u16);
    fn next_frame(&mut self);
    fn picture(&self) -> Picture;
}

impl Console for Machine {
    fn snapshot(&self) -> Vec<u8> {
        Machine::snapshot(self)
    }
    fn restore(&mut self, state: &[u8]) -> Result<(), String> {
        Machine::restore(self, state)
    }
    fn press(&mut self, mask: u16) {
        self.bus.set_keys(mask as u8);
    }
    fn next_frame(&mut self) {
        // A switched-off screen produces no frames, so bound by time.
        let frame = self.bus.ppu.frames;
        let limit = self.bus.ticks + 2 * afterglow_core::FRAME;
        while self.bus.ppu.frames == frame && self.bus.ticks < limit {
            self.step();
        }
    }
    fn picture(&self) -> Picture {
        let p = &self.bus.ppu;
        let (shades, colors) = match &p.color {
            Some(c) => (Vec::new(), c.frame.clone()),
            None => (p.frame.clone(), Vec::new()),
        };
        Picture {
            shades,
            colors,
            blanked: p.lcd_blanked(),
        }
    }
}

impl Console for afterglow_gba::Gba {
    fn snapshot(&self) -> Vec<u8> {
        afterglow_gba::Gba::snapshot(self)
    }
    fn restore(&mut self, state: &[u8]) -> Result<(), String> {
        afterglow_gba::Gba::restore(self, state)
    }
    fn press(&mut self, mask: u16) {
        self.bus.keys = gba::buttons(mask);
    }
    fn next_frame(&mut self) {
        self.run_frame();
    }
    fn picture(&self) -> Picture {
        Picture {
            shades: Vec::new(),
            colors: self.bus.ppu.frame.clone(),
            blanked: false,
        }
    }
}

/// How many frames of the game's own delay could be skipped when the buttons
/// change from `old` to `new`: 0 if the very next picture already differs.
/// None if nothing changes soon enough to tell. The machine is left as found.
fn input_delay(console: &mut dyn Console, old: u16, new: u16) -> Result<Option<u8>, String> {
    let now = console.snapshot();
    // Start both branches at a frame boundary.
    console.press(old);
    console.next_frame();
    let base = console.snapshot();
    let unchanged: Vec<Picture> = (0..=MOST_AHEAD)
        .map(|_| {
            console.next_frame();
            console.picture()
        })
        .collect();
    console.restore(&base)?;
    console.press(new);
    let mut delay = None;
    for (n, picture) in (0..).zip(&unchanged) {
        console.next_frame();
        if console.picture() != *picture {
            delay = Some(n);
            break;
        }
    }
    console.restore(&now)?;
    Ok(delay)
}

/// The picture `count` frames from now with the buttons held as they are.
fn look_ahead(console: &mut dyn Console, count: u8) -> Result<Picture, String> {
    let now = console.snapshot();
    for _ in 0..count {
        console.next_frame();
    }
    let picture = console.picture();
    console.restore(&now)?;
    Ok(picture)
}

#[derive(Default)]
pub(crate) struct Timeline {
    history: History,
    /// The frame count at the newest rewind point.
    recorded: Option<u64>,
    /// Wall time not yet turned into rewind steps.
    debt: f64,
    pub rewinding: bool,
    pub ahead: Option<Ahead>,
    /// The buttons held at the previous update.
    held: u16,
    /// The shortest delay seen in this game. Running further ahead than this
    /// would show movement the game has not committed to, and it would jump
    /// back when the button is released.
    pub delay: Option<u8>,
    probes: ProbeBudget,
}

impl Timeline {
    pub fn reset_prediction(&mut self) {
        self.ahead = None;
        self.delay = None;
        self.probes = ProbeBudget::default();
    }

    pub fn probes_exhausted(&self) -> bool {
        self.probes.attempts >= MAX_PROBES
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }
}

impl App {
    /// R held during play, unless the player gave R to a game button.
    pub(crate) fn rewind_held(&self, ctx: &Context) -> bool {
        self.cfg.rewind > 0
            && self.running()
            && !ctx.wants_keyboard_input()
            && !self
                .cfg
                .bindings(false)
                .iter()
                .any(|k| Key::from_name(k) == Some(Key::R))
            && ctx.input(|i| !i.modifiers.command && i.key_down(Key::R))
    }

    fn console(&mut self) -> &mut dyn Console {
        match &mut self.gba {
            Some(gba) => gba.as_mut(),
            None => &mut self.machine,
        }
    }

    fn frames(&self) -> u64 {
        match &self.gba {
            Some(gba) => gba.bus.frames,
            None => self.machine.bus.ppu.frames,
        }
    }

    /// Keep a rewind point every few frames of play.
    pub(crate) fn record(&mut self) {
        if self.cfg.rewind == 0 {
            self.timeline.history.clear();
            self.timeline.recorded = None;
            return;
        }
        let frames = self.frames();
        if self
            .timeline
            .recorded
            .is_some_and(|last| frames >= last && frames < last + STEP)
        {
            return;
        }
        let keep = usize::from(self.cfg.rewind) * 60 / STEP as usize;
        let state = self.console().snapshot();
        self.timeline.history.push(state, keep);
        self.timeline.recorded = Some(frames);
    }

    /// Play history backwards at normal speed for `dt` seconds.
    pub(crate) fn rewind(&mut self, dt: f64) {
        let step = STEP as f64 / afterglow_core::FPS;
        // The first step back happens as soon as the key goes down.
        if !self.timeline.rewinding {
            self.timeline.debt = step;
        } else {
            self.timeline.debt += dt;
        }
        self.timeline.rewinding = true;
        self.timeline.ahead = None;
        self.budget = 0.;
        let mut back = 0;
        while self.timeline.debt >= step {
            self.timeline.debt -= step;
            back += 1;
        }
        let mut state = None;
        for _ in 0..back {
            match self.timeline.history.pop() {
                Some(older) => state = Some(older.to_vec()),
                None => break,
            }
        }
        let Some(state) = state else { return };
        let restored = match &mut self.gba {
            Some(gba) => gba.restore(&state).map(|()| {
                // The file on disk no longer matches the restored save memory.
                gba.bus.save.dirty = true;
            }),
            None => self.machine.restore(&state),
        };
        if let Err(e) = restored {
            self.timeline.clear();
            self.notify(e);
            return;
        }
        self.timeline.recorded = Some(self.frames());
        self.debug.clear_history();
        self.video.invalidate();
    }

    fn can_predict(&self) -> bool {
        self.running()
            && self.page == Page::Player
            && self.cfg.run_ahead > 0
            && !self.timeline.rewinding
            && self.debug.breaks.is_empty()
    }

    /// Keep tracking the actual keys when skipping checks, including during
    /// fast-forward. A skipped input must not be replayed as a new press.
    pub(crate) fn measure_delay(&mut self, normal_speed: bool) {
        let new = self.keys;
        let old = std::mem::replace(&mut self.timeline.held, new);
        if old == new
            || !normal_speed
            || !self.can_predict()
            || self.timeline.delay == Some(0)
            || !self.timeline.probes.begin(Instant::now())
        {
            return;
        }
        match input_delay(self.console(), old, new) {
            Ok(Some(delay)) => {
                self.timeline.delay = Some(self.timeline.delay.map_or(delay, |d| d.min(delay)));
            }
            Ok(None) => self.timeline.probes.miss(Instant::now()),
            Err(e) => {
                self.cfg.run_ahead = 0;
                self.timeline.reset_prediction();
                self.notify(e);
            }
        }
    }

    fn prediction(&self) -> Option<Prediction> {
        let count = self.cfg.run_ahead.min(self.timeline.delay?);
        (count > 0 && self.can_predict()).then_some(Prediction {
            count,
            buttons: self.keys,
        })
    }

    // Navigation can change the page between emulation and drawing.
    pub(crate) fn prediction_is_current(&self, ahead: &Ahead) -> bool {
        ahead.frames == self.frames() && Some(ahead.prediction) == self.prediction()
    }

    /// Recompute on a new LCD frame, button change or prediction distance.
    pub(crate) fn run_ahead(&mut self) {
        let Some(prediction) = self.prediction() else {
            self.timeline.ahead = None;
            return;
        };
        if self
            .timeline
            .ahead
            .as_ref()
            .is_some_and(|a| self.prediction_is_current(a))
        {
            return;
        }
        let frames = self.frames();
        match look_ahead(self.console(), prediction.count) {
            Ok(picture) => {
                self.timeline.ahead = Some(Ahead {
                    frames,
                    prediction,
                    picture,
                })
            }
            Err(e) => {
                self.cfg.run_ahead = 0;
                self.timeline.reset_prediction();
                self.notify(e);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unanswered_probes_back_off_then_stop_even_when_delay_is_unknown() {
        let start = Instant::now();
        let mut budget = ProbeBudget::default();
        for n in 0..MAX_PROBES {
            let time = start + Duration::from_secs(u64::from(n) * 5);
            assert!(budget.begin(time));
            budget.miss(time);
            assert!(!budget.begin(time + Duration::from_millis(100)));
            assert_eq!(budget.attempts, n + 1);
        }
        assert!(!budget.begin(start + Duration::from_secs(600)));
    }

    #[test]
    fn retry_after_menu_can_measure_a_real_response() {
        let now = Instant::now();
        let mut timeline = Timeline::default();
        assert!(timeline.probes.begin(now));
        timeline.probes.miss(now);
        assert!(timeline.probes.begin(now + Duration::from_millis(250)));
        let mut game = Late {
            lag: 1,
            pipe: VecDeque::from([0]),
            held: 0,
            shown: 0,
        };
        timeline.delay = input_delay(&mut game, 0, 1).unwrap();
        assert_eq!(timeline.delay, Some(1));
        timeline.reset_prediction();
        assert!(timeline.delay.is_none());
        assert_eq!(timeline.probes.attempts, 0);
    }

    /// States that change in places and in length, like real snapshots.
    fn state(n: usize) -> Vec<u8> {
        let mut s: Vec<u8> = (0..5000 + n % 3 * 7).map(|i| (i / 97) as u8).collect();
        for k in 0..40 {
            let at = (n * 131 + k * k * 53) % s.len();
            s[at] ^= (n + k) as u8;
        }
        s
    }

    #[test]
    fn history_returns_every_point_in_reverse() {
        let mut history = History::default();
        for n in 0..50 {
            history.push(state(n), 100);
        }
        for n in (0..49).rev() {
            assert_eq!(history.pop().unwrap(), state(n), "point {n}");
        }
        assert!(history.pop().is_none());
        // Recording carries on from where rewinding stopped.
        history.push(state(60), 100);
        assert_eq!(history.pop().unwrap(), state(0));
    }

    /// A console whose picture follows its buttons after `lag` frames.
    #[derive(Clone)]
    struct Late {
        lag: usize,
        pipe: VecDeque<u16>,
        held: u16,
        shown: u16,
    }
    impl Console for Late {
        fn snapshot(&self) -> Vec<u8> {
            let mut s = self.held.to_le_bytes().to_vec();
            s.extend(self.shown.to_le_bytes());
            s.extend(self.pipe.iter().flat_map(|k| k.to_le_bytes()));
            s
        }
        fn restore(&mut self, s: &[u8]) -> Result<(), String> {
            let mut words = s.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]]));
            self.held = words.next().unwrap();
            self.shown = words.next().unwrap();
            self.pipe = words.collect();
            Ok(())
        }
        fn press(&mut self, mask: u16) {
            self.held = mask;
        }
        fn next_frame(&mut self) {
            self.pipe.push_back(self.held);
            self.shown = self.pipe.pop_front().unwrap();
        }
        fn picture(&self) -> Picture {
            Picture {
                shades: Vec::new(),
                colors: vec![self.shown],
                blanked: false,
            }
        }
    }

    #[test]
    fn delay_is_what_run_ahead_may_skip() {
        for lag in 0..4 {
            let mut console = Late {
                lag,
                pipe: std::iter::repeat_n(0, lag).collect(),
                held: 0,
                shown: 0,
            };
            let before = console.snapshot();
            let expected = (lag <= usize::from(MOST_AHEAD)).then_some(console.lag as u8);
            assert_eq!(input_delay(&mut console, 0, 1).unwrap(), expected);
            assert_eq!(console.snapshot(), before, "left as found");
        }
    }

    #[test]
    fn starfall_reacts_at_once_so_nothing_is_skipped() {
        let mut m = Machine::new(storage::STARFALL.to_vec()).unwrap();
        for _ in 0..60 {
            m.next_frame();
        }
        m.press(0x80);
        for _ in 0..10 {
            m.next_frame();
        }
        m.press(0);
        for _ in 0..30 {
            m.next_frame();
        }
        let before = m.save_state().unwrap();
        for (old, new) in [(0, 1), (1, 0)] {
            assert_eq!(input_delay(&mut m, old, new).unwrap(), Some(0));
        }
        m.press(0);
        assert_eq!(m.save_state().unwrap(), before);
    }

    /// `cargo test --release -p afterglow snapshot_cost -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn snapshot_cost() {
        let mut rom = vec![0; 0xc0];
        rom[0xb2] = 0x96;
        let mut gba = afterglow_gba::Gba::new(rom).unwrap();
        let mut machine = Machine::new(storage::STARFALL.to_vec()).unwrap();
        for name in ["GB", "GBA"] {
            let mut history = History::default();
            let mut times = [0.; 3];
            let mut size = 0;
            for n in 1..=200 {
                let t = Instant::now();
                if name == "GB" {
                    machine.run_until(n * STEP * afterglow_core::FRAME);
                } else {
                    for _ in 0..STEP {
                        gba.run_frame();
                    }
                }
                times[0] += t.elapsed().as_secs_f64() / STEP as f64;
                let t = Instant::now();
                let state = if name == "GB" {
                    machine.snapshot()
                } else {
                    gba.snapshot()
                };
                size = state.len();
                history.push(state.clone(), 450);
                times[1] += t.elapsed().as_secs_f64();
                let t = Instant::now();
                if name == "GB" {
                    machine.restore(&state).unwrap();
                } else {
                    gba.restore(&state).unwrap();
                }
                times[2] += t.elapsed().as_secs_f64();
            }
            println!(
                "{name}: frame {:.2} ms, record {:.2} ms, restore {:.2} ms, state {} KiB, 200 points {} KiB",
                times[0] * 5.,
                times[1] * 5.,
                times[2] * 5.,
                size / 1024,
                history.bytes / 1024
            );
        }
    }

    #[test]
    fn history_forgets_the_oldest_points() {
        let mut history = History::default();
        for n in 0..50 {
            history.push(state(n), 5);
        }
        for n in (44..49).rev() {
            assert_eq!(history.pop().unwrap(), state(n));
        }
        assert!(history.pop().is_none());
        assert_eq!(history.bytes, 0);
    }
}
