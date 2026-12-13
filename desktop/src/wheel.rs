//! Steering wheels and pedals. Game Boy games only know pressed or released,
//! so a partly turned wheel or half-pressed pedal holds its button for that
//! share of the time. There is no force feedback.
use super::*;
use serde::{Deserialize, Serialize};

/// Wheel support ships in the Windows build.
pub(crate) const ENABLED: bool = cfg!(target_os = "windows");

/// Movement ignored around the resting position, as a share of the travel.
const DEAD: f32 = 0.06;
/// How far an axis must move, out of 32767, to be chosen during setup.
const MOVED: i32 = 3000;
/// Degrees of full steering, lock to lock, that can be chosen.
const LOCK: std::ops::RangeInclusive<u16> = 90..=1800;
/// Degrees a wheel base can be set to turn.
const ROTATION: std::ops::RangeInclusive<u16> = 90..=2000;
const PARTS: [(&str, &str); 3] = [
    (
        "Steering",
        "Center the wheel, press Set, turn right about a quarter turn, then press Done.",
    ),
    (
        "Gas",
        "Release the pedal, press Set, press it fully, then press Done.",
    ),
    (
        "Brake",
        "Release the pedal, press Set, press it fully, then press Done.",
    ),
];

/// One axis of one device as it is now.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub device: String,
    pub axis: u32,
    pub value: i16,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AxisMap {
    device: String,
    axis: u32,
    rest: i16,
    full: i16,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct WheelMap {
    steer: Option<AxisMap>,
    gas: Option<AxisMap>,
    brake: Option<AxisMap>,
    /// Turn steering, gas and brake the other way round.
    invert: [bool; 3],
    /// Degrees from full left to full right in the game.
    lock: u16,
    /// Degrees the wheel base itself is set to turn.
    rotation: u16,
}

impl Default for WheelMap {
    fn default() -> Self {
        Self {
            steer: None,
            gas: None,
            brake: None,
            invert: [false; 3],
            lock: 180,
            rotation: 900,
        }
    }
}

impl WheelMap {
    pub(crate) fn normalize(&mut self) {
        self.lock = self.lock.clamp(*LOCK.start(), *LOCK.end());
        self.rotation = self.rotation.clamp(*ROTATION.start(), *ROTATION.end());
    }

    /// Steering from -1 (left) to 1 (right), or how far a pedal is pressed.
    fn amount(&self, part: usize, map: &AxisMap, readings: &[Reading]) -> f32 {
        if part > 0 {
            let pressed = position(map, readings).max(0.);
            let present = readings.iter().any(|r| map.is(r));
            return match present {
                true if self.invert[part] => 1. - pressed,
                _ => pressed,
            };
        }
        let Some(r) = readings.iter().find(|r| map.is(r)) else {
            return 0.;
        };
        // The axis covers the base's rotation; full lock is part of that.
        let turned = (f32::from(r.value) - f32::from(map.rest)) / f32::from(i16::MAX);
        let degrees = turned * f32::from(self.rotation) / 2.;
        let mut steer = (degrees / (f32::from(self.lock) / 2.)).clamp(-1., 1.);
        if map.full < map.rest {
            steer = -steer;
        }
        if self.invert[0] {
            -steer
        } else {
            steer
        }
    }

    fn part(&mut self, i: usize) -> &mut Option<AxisMap> {
        match i {
            0 => &mut self.steer,
            1 => &mut self.gas,
            _ => &mut self.brake,
        }
    }
}

impl AxisMap {
    fn is(&self, r: &Reading) -> bool {
        r.device == self.device && r.axis == self.axis
    }
}

/// The part being set: the resting values, and the farthest each axis has been.
struct Listening {
    part: usize,
    rest: Vec<Reading>,
    far: Vec<Reading>,
}

#[derive(Default)]
pub(crate) struct Setup {
    pub open: bool,
    listening: Option<Listening>,
}

/// Position from rest (0) to the taught end (1); negative is the other way.
fn position(map: &AxisMap, readings: &[Reading]) -> f32 {
    let travel = f32::from(map.full) - f32::from(map.rest);
    let found = readings.iter().find(|r| map.is(r));
    match found {
        Some(r) if travel != 0. => {
            ((f32::from(r.value) - f32::from(map.rest)) / travel).clamp(-1., 1.)
        }
        _ => 0.,
    }
}

/// Whether to hold the button in this time slot: `amount` of all slots.
fn pulse(amount: f32, slot: u64) -> bool {
    let share = ((amount - DEAD) / (1. - DEAD * 2.)).clamp(0., 1.);
    let held = |n: u64| (n as f64 * f64::from(share) + 1e-6) as u64;
    held(slot + 1) > held(slot)
}

/// The game buttons, in binding order, that the wheel and pedals hold now.
pub(crate) fn mask(map: &WheelMap, readings: &[Reading], frame: u64) -> u16 {
    // Two frames per slot, so games that read every other frame see each press.
    let slot = frame / 2;
    let at = |part, a: &Option<AxisMap>| a.as_ref().map_or(0., |a| map.amount(part, a, readings));
    let mut mask = 0;
    let steer = at(0, &map.steer);
    if pulse(steer.abs(), slot) {
        mask |= if steer > 0. { 1 } else { 2 };
    }
    if pulse(at(1, &map.gas), slot) {
        mask |= 1 << 4;
    }
    if pulse(at(2, &map.brake), slot) {
        mask |= 1 << 5;
    }
    mask
}

/// Keep the farthest value each axis has reached from rest.
fn follow(rest: &[Reading], far: &mut [Reading], now: &[Reading]) {
    for (rest, far) in rest.iter().zip(far.iter_mut()) {
        if let Some(r) = now
            .iter()
            .find(|r| r.device == rest.device && r.axis == rest.axis)
        {
            let away = |v: i16| (i32::from(v) - i32::from(rest.value)).abs();
            if away(r.value) > away(far.value) {
                far.value = r.value;
            }
        }
    }
}

/// The axis that moved the most, if any moved enough to be meant.
fn chosen(rest: &[Reading], far: &[Reading]) -> Option<AxisMap> {
    rest.iter()
        .zip(far)
        .map(|(a, b)| ((i32::from(b.value) - i32::from(a.value)).abs(), a, b))
        .filter(|(moved, ..)| *moved >= MOVED)
        .max_by_key(|(moved, ..)| *moved)
        .map(|(_, a, b)| AxisMap {
            device: a.device.clone(),
            axis: a.axis,
            rest: a.value,
            full: b.value,
        })
}

impl App {
    pub(crate) fn wheel_controls(&mut self, ui: &mut Ui, x: f32) {
        let colors = theme(ui);
        let readings = self.devices.axes();
        if let Some(l) = &mut self.wheel.listening {
            follow(&l.rest, &mut l.far, &readings);
            ui.ctx().request_repaint();
        }
        let names = self.devices.sticks();
        let found = if names.is_empty() {
            "No wheel found. Plug it in and switch it on.".to_owned()
        } else {
            names.join("  ·  ")
        };
        label_fit(ui, rect(x, 190., 770., 30.), &found, 15., colors.muted);
        for (i, (name, help)) in PARTS.iter().enumerate() {
            let y = [236., 386., 476.][i];
            line(ui, x, y, 770.);
            text(ui, x + 5., y + 26., *name, 17., colors.text);
            label_fit(
                ui,
                rect(x + 5., y + 48., 760., 26.),
                help,
                13.,
                colors.muted,
            );
            let listening = self.wheel.listening.as_ref().filter(|l| l.part == i);
            // While setting, show the axis that is moving; afterwards, the saved one.
            let map = match listening {
                Some(l) => chosen(&l.rest, &l.far),
                None => self.cfg.wheel.part(i).clone(),
            };
            let bar = rect(x + 130., y + 18., 290., 16.);
            fill(ui, bar, 8, colors.box_fill);
            if let Some(map) = &map {
                // While setting there is no direction yet, so show raw travel.
                let at = match listening {
                    Some(_) => position(map, &readings),
                    None => self.cfg.wheel.amount(i, map, &readings),
                };
                let (from, to) = if i == 0 {
                    let middle = bar.center().x;
                    let end = middle + at * bar.width() / 2.;
                    (middle.min(end), middle.max(end))
                } else {
                    (bar.left(), bar.left() + at.max(0.) * bar.width())
                };
                fill(
                    ui,
                    rect(from, bar.top(), to - from, bar.height()),
                    8,
                    colors.accent,
                );
            }
            let waiting = listening.is_some();
            let inverted = self.cfg.wheel.invert[i];
            if button(ui, rect(x + 434., y + 9., 94., 34.), "Invert", inverted).clicked() {
                self.cfg.wheel.invert[i] = !inverted;
                self.save_config();
            }
            let label = if waiting { "Done" } else { "Set" };
            if button(ui, rect(x + 540., y + 9., 110., 34.), label, waiting).clicked() {
                if let Some(l) = self.wheel.listening.take().filter(|l| l.part == i) {
                    match chosen(&l.rest, &l.far) {
                        Some(found) => {
                            *self.cfg.wheel.part(i) = Some(found);
                            self.save_config();
                        }
                        None => self.notify("Nothing moved far enough · try again"),
                    }
                } else {
                    self.wheel.listening = Some(Listening {
                        part: i,
                        rest: readings.clone(),
                        far: readings.clone(),
                    });
                }
            }
            if button(ui, rect(x + 660., y + 9., 110., 34.), "Clear", false).clicked() {
                *self.cfg.wheel.part(i) = None;
                self.wheel.listening = None;
                self.save_config();
            }
        }
        let wheel = &mut self.cfg.wheel;
        let mut done = false;
        for (y, name, value, range) in [
            (320., "Steering lock", &mut wheel.lock, LOCK),
            (
                352.,
                "Wheel rotation (as in Pit House)",
                &mut wheel.rotation,
                ROTATION,
            ),
        ] {
            text(ui, x + 5., y, name, 14., colors.text);
            let slider = ui
                .scope(|ui| {
                    ui.spacing_mut().slider_width = 420.;
                    ui.put(
                        rect(x + 260., y - 12., 510., 24.),
                        Slider::new(value, range).suffix("°").step_by(10.),
                    )
                })
                .inner;
            // Save once the handle is let go, not on every step.
            done |= slider.drag_stopped() || (slider.changed() && !slider.dragged());
        }
        if done {
            self.save_config();
        }
        text(
            ui,
            x,
            578.,
            "Gas holds A and brake holds B. No force feedback.",
            14.,
            colors.muted,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(axis: u32, value: i16) -> Reading {
        Reading {
            device: "wheel".into(),
            axis,
            value,
        }
    }

    #[test]
    fn a_button_is_held_for_the_share_the_axis_is_moved() {
        let held = |amount| (0..1000).filter(|&s| pulse(amount, s)).count();
        assert_eq!(held(0.0), 0);
        assert_eq!(held(0.05), 0, "resting play");
        assert_eq!(held(0.5), 500);
        assert_eq!(held(0.95), 1000);
    }

    #[test]
    fn steering_lock_sets_how_far_to_turn_for_full_steering() {
        let axis = AxisMap {
            device: "wheel".into(),
            axis: 0,
            rest: 0,
            full: 8000,
        };
        let mut map = WheelMap::default();
        // A quarter of the travel of a 900 degree base is 112.5 degrees.
        let quarter = [read(0, i16::MAX / 4)];
        for (lock, expected) in [(90, 1.0), (450, 0.5), (900, 0.25), (1800, 0.125)] {
            map.lock = lock;
            let got = map.amount(0, &axis, &quarter);
            assert!((got - expected).abs() < 0.001, "{lock}: {got}");
        }
        map.lock = 5000;
        map.rotation = 0;
        map.normalize();
        assert_eq!((map.lock, map.rotation), (1800, 90));
    }

    #[test]
    fn setup_picks_the_moved_axis_and_drives_the_right_buttons() {
        // Pedals often rest at one end of their range.
        let rest = [read(0, 0), read(1, -32768), read(2, -32768)];
        let mut far = rest.to_vec();
        follow(
            &rest,
            &mut far,
            &[read(0, 200), read(1, 32767), read(2, -32000)],
        );
        follow(&rest, &mut far, &rest);
        let gas = chosen(&rest, &far).unwrap();
        assert_eq!((gas.axis, gas.rest, gas.full), (1, -32768, 32767));
        assert!(chosen(&rest, &rest).is_none());

        let mut map = WheelMap {
            steer: Some(AxisMap {
                device: "wheel".into(),
                axis: 0,
                rest: 0,
                full: 8000,
            }),
            gas: Some(gas),
            ..WheelMap::default()
        };
        let all = |r: &[Reading]| (0..40).fold(0, |m, f| m | mask(&map, r, f));
        assert_eq!(all(&[read(0, 8000), read(1, -32768)]), 1, "right");
        assert_eq!(
            all(&[read(0, -8000), read(1, 32767)]),
            2 | 1 << 4,
            "left and gas"
        );
        assert_eq!(all(&[]), 0, "unplugged");

        map.invert = [true, false, false];
        let all = |r: &[Reading]| (0..40).fold(0, |m, f| m | mask(&map, r, f));
        assert_eq!(all(&[read(0, 8000), read(1, -32768)]), 2, "inverted");
        map.invert = [false, true, false];
        let all = |r: &[Reading]| (0..40).fold(0, |m, f| m | mask(&map, r, f));
        assert_eq!(all(&[read(1, -32768)]), 1 << 4, "inverted pedal");
        assert_eq!(all(&[]), 0, "an unplugged inverted pedal stays off");
    }
}
