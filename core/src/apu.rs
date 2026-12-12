//! DMG sound unit. The bus clocks oscillators in dots (T-cycles) and
//! calls div_fall on falling edges of the divider's bit 12, including
//! register writes. See https://gbdev.io/pandocs/Audio_details.html.
use serde::{Deserialize, Serialize};

// Bits read as one, with registers indexed relative to FF10.
const MASKS: [u8; 22] = [
    0x80, 0x3f, 0, 0xff, 0xbf, 0xff, 0x3f, 0, 0xff, 0xbf, 0x7f, 0xff, 0x9f, 0xff, 0xbf, 0xff, 0xff,
    0, 0, 0xbf, 0, 0,
];
const DUTY: [u8; 4] = [0b00000001, 0b10000001, 0b10000111, 0b01111110];
const LENGTH_MAX: [u16; 4] = [64, 64, 256, 64];

fn pace(v: u8) -> u8 {
    if v & 7 == 0 {
        8
    } else {
        v & 7
    }
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
struct Envelope {
    volume: u8,
    timer: u8,
    automatic: bool,
}

impl Envelope {
    fn trigger(&mut self, env: u8, next_envelope: bool) {
        self.volume = env >> 4;
        self.timer = pace(env) + u8::from(next_envelope);
        self.automatic = true;
    }

    fn clock(&mut self, env: u8) {
        if !self.automatic {
            return;
        }
        self.timer -= 1;
        if self.timer != 0 {
            return;
        }
        self.timer = pace(env);
        if env & 7 == 0 {
            return;
        }
        match (env & 8 != 0, self.volume) {
            (true, 15) | (false, 0) => self.automatic = false,
            (true, _) => self.volume += 1,
            (false, _) => self.volume -= 1,
        }
    }

    // Mid-note writes ("zombie mode") vary by silicon revision. This models
    // the manual zero-pace increment, direction inversion and four-bit wrap.
    fn rewrite(&mut self, old: u8, new: u8) {
        let delta = if old & 7 == 0 && self.automatic {
            1
        } else if old & 8 == 0 {
            2
        } else {
            0
        };
        let v = self.volume + delta;
        self.volume = if (old ^ new) & 8 != 0 {
            16u8.wrapping_sub(v)
        } else {
            v
        } & 15;
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Sweep {
    shadow: u16,
    negated: bool,
    timer: u8,
    enabled: bool,
}

impl Sweep {
    fn calculate(&mut self, control: u8) -> u16 {
        let delta = self.shadow >> (control & 7);
        if control & 8 != 0 {
            self.negated = true;
            self.shadow - delta
        } else {
            self.shadow + delta
        }
    }
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
struct Pulse {
    timer: u16,
    phase: u8,
    primed: bool,
}

impl Pulse {
    #[inline]
    fn tick(&mut self, period: u16) -> bool {
        if self.timer == 0 {
            return false;
        }
        self.timer -= 1;
        if self.timer != 0 {
            return false;
        }
        self.timer = period;
        self.phase = (self.phase + 1) & 7;
        self.primed = true;
        true
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Wave {
    bytes: [u8; 16],
    buffer: u8,
    position: u8,
    timer: u16,
    access: u8,
}

impl Wave {
    fn trigger(&mut self, was_playing: bool, period: u16) {
        // The fetch begins before the byte is visible to the CPU. A trigger
        // colliding with that fetch resets the destination address mid-read.
        if was_playing && self.timer == 2 {
            let next = ((self.position + 1) & 31) as usize / 2;
            if next < 4 {
                self.bytes[0] = self.bytes[next];
            } else {
                let base = next & !3;
                self.bytes.copy_within(base..base + 4, 0);
            }
        }
        self.timer = period + 6;
        self.position = 0;
        self.access = 0;
    }

    fn tick(&mut self, period: u16) -> bool {
        self.access = self.access.saturating_sub(1);
        self.timer -= 1;
        if self.timer != 0 {
            return false;
        }
        self.position = (self.position + 1) & 31;
        self.timer = period;
        self.buffer = self.bytes[self.position as usize / 2];
        self.access = 2;
        true
    }

    fn output(&self, level: u8) -> u8 {
        let sample = if self.position & 1 == 0 {
            self.buffer >> 4
        } else {
            self.buffer & 15
        };
        sample >> [4, 0, 1, 2][((level >> 5) & 3) as usize]
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct Noise {
    timer: u32,
    lfsr: u16,
}

impl Noise {
    fn period(poly: u8) -> u32 {
        [8, 16, 32, 48, 64, 80, 96, 112][(poly & 7) as usize] << (poly >> 4)
    }

    fn tick(&mut self, poly: u8) -> bool {
        if poly >= 0xe0 {
            return false;
        }
        self.timer -= 1;
        if self.timer != 0 {
            return false;
        }
        self.timer = Self::period(poly);
        let feedback = (self.lfsr ^ (self.lfsr >> 1) ^ 1) & 1;
        self.lfsr = (self.lfsr >> 1) | (feedback << 14);
        if poly & 8 != 0 {
            self.lfsr = (self.lfsr & !0x40) | (feedback << 6);
        }
        true
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Apu {
    regs: [u8; 22],
    power: bool,
    seq: u8,
    skip_div: bool,
    active: [bool; 4],
    length: [u16; 4],
    env: [Envelope; 4],
    pulse: [Pulse; 2],
    sweep: Sweep,
    wave: Wave,
    noise: Noise,
    signal: [i32; 2],
    connected: bool,
    phase: i32,
    integral: [i32; 2],
    capacitor: [f32; 2],
    /// Latest pre-mixer DAC codes normalized to [0, 1].
    pub levels: [f32; 4],
    /// Interleaved left/right. The host drains this after each simulation slice.
    #[serde(skip)]
    pub samples: Vec<f32>,
}

impl Default for Apu {
    fn default() -> Self {
        // Starting immediately after DMG boot, the final pulse is still
        // enabled but its envelope has decayed. Wave RAM is unit-dependent;
        // use one measured pattern from the gbdev sound hardware notes.
        let mut apu = Self {
            regs: [
                0, 0x80, 0xf3, 0xc1, 7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x77, 0xf3,
            ],
            power: true,
            seq: 0,
            skip_div: false,
            active: [true, false, false, false],
            length: [1, 0, 0, 0],
            env: [Envelope::default(); 4],
            pulse: [Pulse::default(); 2],
            sweep: Sweep::default(),
            wave: Wave {
                bytes: [
                    0x84, 0x40, 0x43, 0xaa, 0x2d, 0x78, 0x92, 0x3c, 0x60, 0x59, 0x59, 0xb0, 0x34,
                    0xb8, 0x2e, 0xda,
                ],
                ..Wave::default()
            },
            noise: Noise::default(),
            signal: [0, 0],
            connected: false,
            phase: 0,
            integral: [0, 0],
            capacitor: [0.25, 0.25],
            levels: [0.0; 4],
            samples: Vec::with_capacity(2 * 1024),
        };
        apu.pulse[0].timer = apu.period(0);
        apu.pulse[0].primed = true;
        apu.mix();
        apu
    }
}

impl Apu {
    pub const SAMPLE_RATE: u32 = 48_000;

    /// Check snapshot invariants before clocking deserialized counters.
    pub fn valid(&self) -> bool {
        self.seq < 8
            && (0..32768).contains(&self.phase)
            && self.signal.iter().all(|v| v.unsigned_abs() <= 480)
            && self
                .integral
                .iter()
                .all(|v| v.unsigned_abs() <= 480 * 32768)
            && self.capacitor.iter().all(|v| v.abs() <= 1.01)
            && self.levels.iter().all(|v| (0.0..=1.0).contains(v))
            && self
                .env
                .iter()
                .all(|e| e.volume < 16 && e.timer <= 9 && (!e.automatic || e.timer > 0))
            && self.pulse.iter().all(|p| p.phase < 8 && p.timer <= 8195)
            && self.sweep.shadow < 2048
            && (!self.sweep.enabled || self.sweep.timer > 0)
            && self.wave.position < 32
            && self.wave.access <= 2
            && (!self.active[2] || self.wave.timer != 0)
            && (!self.active[3] || self.noise.timer != 0)
            && (0..4).all(|i| {
                self.length[i] <= LENGTH_MAX[i] && (!self.active[i] || (self.power && self.dac(i)))
            })
    }

    // Powering up in the high half of DIV bit 4 does not provide a full
    // input pulse. Length writes can still perform their immediate clock.
    pub fn power_write(&mut self, data: u8, div_high: bool) {
        if !self.power && data & 0x80 != 0 {
            self.skip_div = div_high;
        }
        self.write(0xff26, data);
    }

    fn wave_index(&self, addr: u16) -> Option<usize> {
        if !self.active[2] {
            Some((addr & 15) as usize)
        } else if self.wave.access != 0 {
            Some(self.wave.position as usize / 2)
        } else {
            None
        }
    }

    pub fn read(&self, addr: u16) -> u8 {
        match addr {
            0xff10..=0xff25 => {
                let i = (addr - 0xff10) as usize;
                self.regs[i] | MASKS[i]
            }
            0xff26 => {
                let mut status = 0x70 | (u8::from(self.power) << 7);
                for (i, active) in self.active.iter().enumerate() {
                    status |= u8::from(*active) << i;
                }
                status
            }
            0xff30..=0xff3f => self.wave_index(addr).map_or(0xff, |i| self.wave.bytes[i]),
            _ => 0xff,
        }
    }

    pub fn write(&mut self, addr: u16, data: u8) {
        match addr {
            0xff26 => {
                self.power = data & 0x80 != 0;
                if !self.power {
                    self.regs.fill(0);
                    self.seq = 0;
                    self.skip_div = false;
                    self.active.fill(false);
                    self.env.fill(Envelope::default());
                    self.pulse.fill(Pulse::default());
                    self.sweep = Sweep::default();
                    self.wave = Wave {
                        bytes: self.wave.bytes,
                        ..Wave::default()
                    };
                    self.noise = Noise::default();
                    // DMG retains its four length counters and wave RAM.
                    self.mix();
                }
                return;
            }
            0xff30..=0xff3f => {
                if let Some(i) = self.wave_index(addr) {
                    self.wave.bytes[i] = data;
                }
                return;
            }
            0xff10..=0xff25 => {}
            _ => return,
        }
        let i = (addr - 0xff10) as usize;
        let ch = i / 5;
        if matches!(i, 1 | 6 | 11 | 16) {
            let max = LENGTH_MAX[ch];
            self.length[ch] = max - (data as u16 & (max - 1));
        }
        if !self.power || i == 5 || i == 15 {
            return;
        }
        let old = self.regs[i];
        self.regs[i] = data;
        match i {
            0 if self.sweep.negated && old & 8 != 0 && data & 8 == 0 => self.active[0] = false,
            2 | 7 | 17 => {
                if self.active[ch] {
                    self.env[ch].rewrite(old, data);
                }
                self.active[ch] &= self.dac(ch);
            }
            10 => self.active[2] &= self.dac(2),
            4 | 9 | 14 | 19 => self.control(ch, old, data),
            _ => {}
        }
        self.mix();
    }

    fn dac(&self, ch: usize) -> bool {
        if ch == 2 {
            self.regs[10] & 128 != 0
        } else {
            self.regs[ch * 5 + 2] & 0xf8 != 0
        }
    }

    fn frequency(&self, ch: usize) -> u16 {
        (self.regs[ch * 5 + 3] as u16) | ((self.regs[ch * 5 + 4] as u16 & 7) << 8)
    }

    fn period(&self, ch: usize) -> u16 {
        (2048 - self.frequency(ch)) * if ch == 2 { 2 } else { 4 }
    }

    fn length_clock(&mut self, ch: usize) {
        if self.length[ch] != 0 {
            self.length[ch] -= 1;
            if self.length[ch] == 0 {
                self.active[ch] = false;
            }
        }
    }

    fn control(&mut self, ch: usize, old: u8, data: u8) {
        let playing = self.active[ch];
        let extra = (self.skip_div || self.seq & 1 != 0) && data & 0x40 != 0;
        if extra && old & 0x40 == 0 {
            self.length_clock(ch);
        }
        if data & 0x80 == 0 {
            return;
        }
        if self.length[ch] == 0 {
            self.length[ch] = LENGTH_MAX[ch] - u16::from(extra);
        }
        self.active[ch] = self.dac(ch);
        if ch != 2 {
            self.env[ch].trigger(self.regs[ch * 5 + 2], self.seq == 7);
        }
        match ch {
            0 | 1 => {
                self.pulse[ch].timer = self.period(ch) + (self.pulse[ch].timer & 3);
                if ch == 0 {
                    let control = self.regs[0];
                    self.sweep = Sweep {
                        shadow: self.frequency(0),
                        negated: false,
                        timer: pace(control >> 4),
                        enabled: control & 0x77 != 0,
                    };
                    if control & 7 != 0 && self.sweep.calculate(control) > 2047 {
                        self.active[0] = false;
                    }
                }
            }
            2 => self.wave.trigger(playing, self.period(2)),
            _ => {
                self.noise.lfsr = 0;
                self.noise.timer = Noise::period(self.regs[18]);
            }
        }
    }

    fn sweep_clock(&mut self) {
        if !self.sweep.enabled {
            return;
        }
        self.sweep.timer -= 1;
        if self.sweep.timer != 0 {
            return;
        }
        let control = self.regs[0];
        self.sweep.timer = pace(control >> 4);
        if control & 0x70 == 0 {
            return;
        }
        let freq = self.sweep.calculate(control);
        if freq > 2047 {
            self.active[0] = false;
        } else if control & 7 != 0 {
            self.sweep.shadow = freq;
            self.regs[3] = freq as u8;
            self.regs[4] = (self.regs[4] & !7) | (freq >> 8) as u8;
            // Hardware also checks (but does not commit) the next result.
            if self.sweep.calculate(control) > 2047 {
                self.active[0] = false;
            }
        }
    }

    pub fn div_fall(&mut self) {
        if !self.power {
            return;
        }
        if self.skip_div {
            self.skip_div = false;
            return;
        }
        if self.seq & 1 == 0 {
            for ch in 0..4 {
                if self.regs[ch * 5 + 4] & 0x40 != 0 {
                    self.length_clock(ch);
                }
            }
        }
        if self.seq & 3 == 2 {
            self.sweep_clock();
        }
        if self.seq == 7 {
            for ch in [0, 1, 3] {
                self.env[ch].clock(self.regs[ch * 5 + 2]);
            }
        }
        self.seq = (self.seq + 1) & 7;
        self.mix();
    }

    fn digital(&self, ch: usize) -> u8 {
        if !self.active[ch] {
            return 0;
        }
        match ch {
            0 | 1 => {
                let osc = self.pulse[ch];
                let duty = DUTY[(self.regs[ch * 5 + 1] >> 6) as usize];
                if osc.primed && duty & (0x80 >> osc.phase) != 0 {
                    self.env[ch].volume
                } else {
                    0
                }
            }
            2 => self.wave.output(self.regs[12]),
            _ => (self.noise.lfsr as u8 & 1) * self.env[ch].volume,
        }
    }

    // Recompute only on register or generator transitions. The DMG DAC has a
    // negative slope. Even idle channels produce DC while their DAC is on.
    fn mix(&mut self) {
        self.signal = [0; 2];
        self.connected = false;
        for i in 0..4 {
            let code = self.digital(i);
            self.levels[i] = code as f32 / 15.0;
            if self.dac(i) {
                self.connected = true;
                let voltage = 15 - 2 * code as i32;
                if self.regs[21] & (0x10 << i) != 0 {
                    self.signal[0] += voltage;
                }
                if self.regs[21] & (1 << i) != 0 {
                    self.signal[1] += voltage;
                }
            }
        }
        self.signal[0] *= ((self.regs[20] >> 4 & 7) + 1) as i32;
        self.signal[1] *= ((self.regs[20] & 7) + 1) as i32;
    }

    /// DIV edges, register accesses and DMA are handled at machine-cycle
    /// boundaries. With no oscillator edge in the next four dots, the DACs
    /// stay constant and we can integrate the whole interval at once.
    #[inline]
    pub(crate) fn machine_cycle(&mut self) {
        if self.power {
            let wave = self.active[2];
            let noise = self.active[3] && self.regs[18] < 0xe0;
            if (1..=4).contains(&self.pulse[0].timer)
                || (1..=4).contains(&self.pulse[1].timer)
                || (wave && self.wave.timer <= 4)
                || (noise && self.noise.timer <= 4)
            {
                for _ in 0..4 {
                    self.tick();
                }
                return;
            }
            // A zero pulse timer denotes an oscillator that never started.
            for pulse in &mut self.pulse {
                pulse.timer = pulse.timer.saturating_sub(4);
            }
            if wave {
                self.wave.timer -= 4;
                self.wave.access = 0; // the CPU access window lasts only two dots
            }
            if noise {
                self.noise.timer -= 4;
            }
        }
        self.integrate(4);
    }

    #[inline]
    pub fn tick(&mut self) {
        if self.power {
            let mut changed = self.pulse[0].tick(self.period(0));
            changed |= self.pulse[1].tick(self.period(1));
            if self.active[2] {
                changed |= self.wave.tick(self.period(2));
            }
            if self.active[3] {
                changed |= self.noise.tick(self.regs[18]);
            }
            if changed {
                self.mix();
            }
        }
        self.integrate(1);
    }

    #[inline]
    fn integrate(&mut self, dots: i32) {
        // Exact rational resampling. emit() carries the part of this constant
        // signal beyond the sample boundary into the next window.
        const STEP: i32 = Apu::SAMPLE_RATE as i32 / 128;
        const WINDOW: i32 = 4_194_304 / 128;
        let duration = STEP * dots;
        self.phase += duration;
        self.integral[0] += self.signal[0] * duration;
        self.integral[1] += self.signal[1] * duration;
        if self.phase >= WINDOW {
            self.phase -= WINDOW;
            self.emit();
        }
    }

    fn emit(&mut self) {
        // Effective DMG capacitor charge factor at 48 kHz:
        // 0.999958 ^ (4_194_304 / 48_000).
        const DECAY: f32 = 0.9963366;
        for i in 0..2 {
            let excess = self.phase * self.signal[i];
            let input = (self.integral[i] - excess) as f32 / (32768.0 * 4.0 * 15.0 * 8.0);
            self.integral[i] = excess;
            let filtered = if self.connected {
                let out = input - self.capacitor[i];
                self.capacitor[i] = input - out * DECAY;
                out
            } else {
                0.0
            };
            self.samples.push(filtered.clamp(-1.0, 1.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clear() -> Apu {
        let mut a = Apu::default();
        a.write(0xff26, 0);
        a.write(0xff26, 0x80);
        a
    }

    fn clock(a: &mut Apu, ticks: usize) {
        for _ in 0..ticks {
            a.tick();
        }
    }

    #[test]
    fn machine_cycles_match_individual_dots_and_stereo_samples() {
        for offset in 0..4 {
            let mut reference = clear();
            // Two different pulse periods, sweep, stereo routing, wave RAM
            // and narrow noise. Run at each phase relative to the bus.
            for (addr, value) in [
                (0xff10, 0x19),
                (0xff11, 0x80),
                (0xff12, 0xf1),
                (0xff13, 0xf6),
                (0xff14, 0x87),
                (0xff16, 0xc0),
                (0xff17, 0x2a),
                (0xff18, 0xf4),
                (0xff19, 0x87),
                (0xff1a, 0x80),
                (0xff1c, 0x20),
                (0xff1d, 0xf9),
                (0xff1e, 0x87),
                (0xff21, 0xa1),
                (0xff22, 0x08),
                (0xff23, 0x80),
                (0xff24, 0x67),
                (0xff25, 0xe7),
            ] {
                reference.write(addr, value);
            }
            clock(&mut reference, offset);
            let mut batched = reference.clone();
            for cycle in 0..32768 {
                for a in [&mut reference, &mut batched] {
                    if cycle % 2048 == 2047 {
                        a.div_fall();
                    }
                    match cycle {
                        3000 => a.write(0xff22, 0xe0), // freeze the LFSR
                        5000 => a.write(0xff22, 0x23),
                        8000 => a.write(0xff1d, 0xff), // two wave edges per M-cycle
                        9000 => a.write(0xff1e, 0x87),
                        10000 => a.write(0xff1a, 0),
                        18000 => a.write(0xff26, 0),
                        19000 => a.write(0xff26, 0x80),
                        19001 => a.write(0xff17, 0xf1),
                        19002 => a.write(0xff19, 0x87),
                        _ => {}
                    }
                }
                clock(&mut reference, 4);
                batched.machine_cycle();
                assert_eq!(batched.read(0xff30), reference.read(0xff30));
                if cycle % 256 == 255 {
                    // Snapshots skip the host output queue, so compare it too.
                    assert_eq!(
                        bincode::serialize(&batched).unwrap(),
                        bincode::serialize(&reference).unwrap()
                    );
                    assert_eq!(
                        bincode::serialize(&batched.samples).unwrap(),
                        bincode::serialize(&reference.samples).unwrap()
                    );
                    batched.samples.clear();
                    reference.samples.clear();
                }
            }
        }
    }

    #[test]
    fn register_masks_and_dmg_power_off_writes() {
        let mut a = Apu::default();
        assert_eq!(a.read(0xff26), 0xf1);
        assert!(a.valid());
        a.write(0xff26, 0);
        a.write(0xff30, 0x53);
        for (i, &mask) in MASKS.iter().enumerate() {
            let addr = i as u16 + 0xff10;
            a.write(addr, 0xff);
            assert_eq!(a.read(addr), mask);
        }
        assert_eq!(a.read(0xff26), 0x70);
        a.write(0xff26, 0x80);
        assert_eq!(a.read(0xff30), 0x53);
        assert_eq!(a.length, [1; 4]);
        assert!(a.valid());
    }

    #[test]
    fn dac_gate_does_not_follow_envelope_volume() {
        let mut a = clear();
        a.write(0xff17, 0x11);
        a.write(0xff19, 0x80);
        for _ in 0..8 {
            a.div_fall();
        }
        assert_eq!(a.env[1].volume, 0);
        assert_eq!(a.read(0xff26), 0xf2);
        a.write(0xff17, 7);
        assert_eq!(a.read(0xff26), 0xf0);
        a.write(0xff19, 0x80);
        assert_eq!(a.read(0xff26), 0xf0);
        assert!(a.valid());
    }

    #[test]
    fn pulse_duty_and_phase_survive_retrigger() {
        let mut a = clear();
        a.write(0xff16, 0x80);
        a.write(0xff17, 0xf0);
        a.write(0xff18, 0xff);
        a.write(0xff19, 0x87);
        assert_eq!(a.digital(1), 0);
        let mut seq = [0; 8];
        for v in &mut seq {
            clock(&mut a, 4);
            *v = a.digital(1);
        }
        assert_eq!(seq, [0, 0, 0, 0, 15, 15, 15, 15]);
        clock(&mut a, 4);
        a.write(0xff19, 0x87);
        assert_eq!(a.pulse[1].phase, 1);
        assert!(a.valid());
    }

    #[test]
    fn length_enable_and_div_high_power_up() {
        let mut a = clear();
        a.power_write(0, true);
        a.power_write(0x80, true);
        a.write(0xff11, 0x3e);
        a.write(0xff12, 0x08);
        a.write(0xff14, 0xc0);
        assert_eq!(a.length[0], 1);
        a.div_fall();
        assert!(a.active[0]);
        a.div_fall();
        assert!(!a.active[0]);
        a.write(0xff14, 0xc0);
        assert_eq!(a.length[0], 63);
        assert!(a.valid());
    }

    #[test]
    fn sweep_double_overflow_and_negate_exit() {
        let mut a = clear();
        a.write(0xff10, 0x11);
        a.write(0xff12, 0xf3);
        a.write(0xff14, 0x84);
        assert!(a.active[0]);
        for _ in 0..3 {
            a.div_fall();
        }
        assert_eq!(a.frequency(0), 1536);
        assert!(!a.active[0]);
        a.write(0xff10, 0x19);
        a.write(0xff14, 0x84);
        assert!(a.active[0]);
        a.write(0xff10, 0x11);
        assert!(!a.active[0]);
        assert!(a.valid());
    }

    #[test]
    fn wave_first_fetch_and_access_window() {
        let mut a = clear();
        a.write(0xff30, 0x27);
        a.write(0xff31, 0xb8);
        a.write(0xff1a, 0x80);
        a.write(0xff1c, 0x20);
        a.write(0xff1d, 0xfe);
        a.write(0xff1e, 0x87);
        assert_eq!(a.digital(2), 0);
        assert_eq!(a.read(0xff30), 0xff);
        a.write(0xff30, 0x43);
        clock(&mut a, 10);
        assert_eq!(a.digital(2), 7);
        assert_eq!(a.read(0xff3f), 0x27);
        clock(&mut a, 2);
        assert_eq!(a.read(0xff30), 0xff);
        clock(&mut a, 2);
        assert_eq!(a.digital(2), 11);
        a.write(0xff1c, 0x40);
        assert_eq!(a.digital(2), 5);
        assert!(a.valid());
    }

    #[test]
    fn wave_retrigger_copies_aligned_fetch_block() {
        let mut a = clear();
        for i in 0..16 {
            a.write(0xff30 + i, i as u8);
        }
        a.write(0xff1a, 0x80);
        a.write(0xff1d, 0xfe);
        a.write(0xff1e, 0x87);
        clock(&mut a, 10 + 16 * 4 + 2);
        assert_eq!(a.wave.position, 17);
        a.write(0xff1e, 0x87);
        a.write(0xff1a, 0);
        assert_eq!(&a.wave.bytes[..4], &[8, 9, 10, 11]);
    }

    #[test]
    fn noise_short_and_long_sequences_and_hold() {
        for (width, length) in [(0, 15), (8, 7)] {
            let mut a = clear();
            a.write(0xff21, 0xb0);
            a.write(0xff22, width);
            a.write(0xff23, 0x80);
            clock(&mut a, 8 * length - 1);
            assert_eq!(a.digital(3), 0);
            a.tick();
            assert_eq!(a.digital(3), 11);
            a.write(0xff22, 0xe0);
            let held = a.noise.lfsr;
            clock(&mut a, 2048);
            assert_eq!(a.noise.lfsr, held);
            assert!(a.valid());
        }
    }

    #[test]
    fn exact_sample_count_stereo_routing_and_high_pass() {
        let mut a = clear();
        a.write(0xff24, 0x77);
        a.write(0xff25, 0x20);
        a.write(0xff16, 0x80);
        a.write(0xff17, 0xf0);
        a.write(0xff18, 0x80);
        a.write(0xff19, 0x87);
        clock(&mut a, 4_194_304);
        assert_eq!(a.samples.len(), 96_000);
        let audio = &a.samples[88_000..];
        assert!(audio.iter().all(|n| n.abs() <= 1.0));
        assert!(audio.iter().skip(1).step_by(2).all(|n| n.abs() < 0.0001));
        assert!(audio.iter().step_by(2).any(|&n| n < -0.15));
        assert!(audio.iter().step_by(2).any(|&n| n > 0.15));
        assert!(a.valid());
    }

    #[test]
    fn invalid_snapshot_counters_are_rejected() {
        let mut a = clear();
        a.pulse[1].phase = 8;
        assert!(!a.valid());
        let mut a = clear();
        a.capacitor[0] = f32::NAN;
        assert!(!a.valid());
    }
}
