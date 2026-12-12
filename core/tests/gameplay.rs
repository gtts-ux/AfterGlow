//! Exercise the bundled homebrew with ordinary joypad transitions. The
//! addresses below are the WRAM symbols from homebrew/starfall.asm. No test
//! writes to RAM, modifies ROM code, or skips game logic.
use afterglow_core::{Machine, FRAME};

const STARFALL: &[u8] = include_bytes!("../../homebrew/Starfall.gb");
const PLAYING: u16 = 0xc000;
const BOAT: u16 = 0xc001;
const STAR_X: u16 = 0xc002;
const STAR_Y: u16 = 0xc003;
const LIVES: u16 = 0xc004;
const TENS: u16 = 0xc005;
const ONES: u16 = 0xc006;
const RIGHT: u8 = 1;
const LEFT: u8 = 2;
const A: u8 = 16;
const START: u8 = 128;

fn run(m: &mut Machine, keys: u8, frames: u64) {
    m.bus.set_keys(keys);
    m.run_until(m.bus.ticks + FRAME * frames);
    assert!(!m.cpu.locked, "CPU locked at {:04X}", m.cpu.pc);
}

fn title() -> Machine {
    let mut m = Machine::new(STARFALL.to_vec()).unwrap();
    run(&mut m, 0, 12);
    assert_eq!(m.bus.peek(PLAYING), 0);
    // Independently computed from the 23,040 raw shade indices of the
    // finished title Surface in homebrew/art.rs, before tile encoding.
    assert_eq!(crc32fast::hash(&m.bus.ppu.frame), 0x1a5e_5bf4);
    m.bus.apu.samples.clear();
    m
}

fn start(m: &mut Machine, key: u8) {
    run(m, key, 2);
    run(m, 0, 10);
    assert_eq!(m.bus.peek(PLAYING), 1);
    assert_eq!(m.bus.peek(BOAT), 80);
    assert_eq!(m.bus.peek(LIVES), 3);
    assert_eq!((m.bus.peek(TENS), m.bus.peek(ONES)), (0, 0));
    assert_eq!(&m.bus.ppu.oam[..8], &[142, 80, 0, 0, 142, 88, 1, 0]);
}

#[test]
fn title_movement_and_chime() {
    let mut m = title();
    let title_frame = m.bus.ppu.frame.clone();
    run(&mut m, RIGHT, 3);
    assert_eq!(m.bus.ppu.frame, title_frame);
    start(&mut m, START);
    assert_ne!(m.bus.ppu.frame, title_frame);
    let sound = &m.bus.apu.samples;
    assert!(sound.iter().all(|v| v.is_finite() && v.abs() <= 1.0));
    assert!(sound.windows(2).any(|p| p[0] > 0.05 && p[1] > 0.05));
    assert!(sound.windows(2).any(|p| p[0] < -0.05 && p[1] < -0.05));
    let before = m.bus.peek(STAR_Y);
    run(&mut m, RIGHT, 6);
    assert_eq!(m.bus.peek(BOAT), 92);
    assert_eq!(m.bus.ppu.oam[1], 92);
    run(&mut m, LEFT, 9);
    assert_eq!(m.bus.peek(BOAT), 74);
    assert_eq!(m.bus.peek(STAR_Y), before + 15);
}

#[test]
fn catch_miss_game_over_and_restart() {
    let mut m = title();
    let title_frame = m.bus.ppu.frame.clone();
    start(&mut m, A);
    // The first star is directly above the starting boat.
    assert_eq!(m.bus.peek(STAR_X), 84);
    run(&mut m, 0, 110);
    assert_eq!(m.bus.peek(ONES), 1);
    assert_eq!(m.bus.peek(LIVES), 3);
    assert_eq!(m.bus.ppu.oam[18], 4, "units sprite should display 1");

    // Steer away from each new target, then let it reach the water.
    for expected in [2, 1, 0] {
        let direction = if m.bus.peek(STAR_X) < 80 { RIGHT } else { LEFT };
        run(&mut m, direction, 60);
        run(&mut m, 0, 51);
        assert_eq!(m.bus.peek(LIVES), expected);
        assert_eq!(m.bus.peek(ONES), 1);
        assert_eq!(m.bus.peek(PLAYING), u8::from(expected != 0));
        if expected != 0 {
            let hearts = [20, 24, 28]
                .into_iter()
                .filter(|&i| m.bus.ppu.oam[i] != 0)
                .count();
            assert_eq!(hearts, usize::from(expected));
        }
    }
    run(&mut m, 0, 10);
    assert_eq!(m.bus.ppu.frame, title_frame);
    start(&mut m, START);
}

#[test]
fn mid_note_snapshot_replays_same_picture_sound_and_machine() {
    let mut m = title();
    start(&mut m, START);
    let checkpoint = m.save_state().unwrap();
    let replay = |m: &mut Machine| {
        m.bus.apu.samples.clear();
        for (key, n) in [(RIGHT, 8), (0, 3), (LEFT, 7), (0, 6)] {
            run(m, key, n);
        }
        (
            m.bus.ppu.frame.clone(),
            m.bus.apu.samples.clone(),
            m.save_state().unwrap(),
        )
    };
    let (frame, audio, bytes) = replay(&mut m);
    assert!(audio.iter().any(|v| v.abs() > 0.03));
    m.load_state(&checkpoint).unwrap();
    assert!(m.bus.apu.samples.is_empty());
    let (actual_frame, actual_audio, actual_bytes) = replay(&mut m);
    assert!(actual_frame == frame);
    assert!(actual_audio == audio);
    assert!(actual_bytes == bytes);
}
