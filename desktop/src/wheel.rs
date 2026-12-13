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
const PARTS: [(&str, &str); 3] = [
    (
        "Steering",
        "Center the wheel, press Set, turn right as far as you want for full steering, then press Done.",
    ),
    ("Gas", "Release the pedal, press Set, press it fully, then press Done."),
    ("Brake", "Release the pedal, press Set, press it fully, then press Done."),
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

#[derive(Serialize, Deserialize, Clone, Default, Debug, PartialEq)]
#[serde(default)]
pub struct WheelMap {
    steer: Option<AxisMap>,
    gas: Option<AxisMap>,
    brake: Option<AxisMap>,
}

impl WheelMap {
    fn part(&mut self, i: usize) -> &mut Option<AxisMap> {
        match i {
            0 => &mut self.steer,
            1 => &mut self.gas,
            _ => &mut self.brake,
        }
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
    let found = readings
        .iter()
        .find(|r| r.device == map.device && r.axis == map.axis);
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
    let at = |a: &Option<AxisMap>| a.as_ref().map_or(0., |a| position(a, readings));
    let mut mask = 0;
    let steer = at(&map.steer);
    if pulse(steer.abs(), slot) {
        mask |= if steer > 0. { 1 } else { 2 };
    }
    if pulse(at(&map.gas), slot) {
        mask |= 1 << 4;
    }
    if pulse(at(&map.brake), slot) {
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
    pub(crate) fn wheel_controls(&mut self, ui: &Ui, x: f32) {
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
            let y = 236. + i as f32 * 92.;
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
            let bar = rect(x + 130., y + 18., 390., 16.);
            fill(ui, bar, 8, colors.box_fill);
            if let Some(map) = &map {
                let at = position(map, &readings);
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
        text(
            ui,
            x,
            526.,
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

        let map = WheelMap {
            steer: Some(AxisMap {
                device: "wheel".into(),
                axis: 0,
                rest: 0,
                full: 8000,
            }),
            gas: Some(gas),
            brake: None,
        };
        let all = |r: &[Reading]| (0..40).fold(0, |m, f| m | mask(&map, r, f));
        assert_eq!(all(&[read(0, 8000), read(1, -32768)]), 1, "right");
        assert_eq!(
            all(&[read(0, -8000), read(1, 32767)]),
            2 | 1 << 4,
            "left and gas"
        );
        assert_eq!(all(&[]), 0, "unplugged");
    }
}
