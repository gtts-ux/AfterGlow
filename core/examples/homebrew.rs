//! Input-only regression for the independent Unbricked ROM. See docs/HOMEBREW.md.
use afterglow_core::{Machine, FRAME};
use std::{env, fs};

const RIGHT: u8 = 1;
const LEFT: u8 = 2;

fn play(m: &mut Machine, key: u8, until: u64) {
    m.bus.set_keys(key);
    m.run_until(until * FRAME);
    assert!(!m.cpu.locked, "CPU locked during interval {until}");
    m.bus.apu.samples.clear();
    println!(
        "{until:3}   paddle X {:3}   ball ({:3}, {:3})   brick tiles {:2}   LCD CRC32 {:08x}",
        m.bus.ppu.oam[1],
        m.bus.ppu.oam[5],
        m.bus.ppu.oam[4],
        brick_tiles(m),
        crc32fast::hash(&m.bus.ppu.frame)
    );
}

fn brick_tiles(m: &Machine) -> usize {
    m.bus.ppu.vram[0x1800..0x1c00]
        .iter()
        .filter(|&&tile| matches!(tile, 5 | 6))
        .count()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = env::args_os()
        .nth(1)
        .ok_or("Pass unbricked.gb as described in docs/HOMEBREW.md")?;
    let rom = fs::read(path)?;
    if rom.len() != 32768 || crc32fast::hash(&rom) != 0x067ff8af {
        return Err("Expected Unbricked bricks chapter built with RGBDS v0.8.0".into());
    }
    let mut m = Machine::new(rom)?;
    play(&mut m, 0, 12);
    assert_eq!(m.bus.ppu.oam[1], 24);
    let initial = brick_tiles(&m);
    assert!(initial > 2 && initial.is_multiple_of(2));

    play(&mut m, RIGHT, 28);
    assert_eq!(m.bus.ppu.oam[1], 24 + 16);
    play(&mut m, LEFT, 65);
    assert_eq!(m.bus.ppu.oam[1], 16);
    assert_eq!(brick_tiles(&m), initial - 2);

    let mut miss = m.clone();
    println!("Hold Right");
    play(&mut m, RIGHT, 120);
    println!("Release all buttons");
    play(&mut miss, 0, 120);

    // The paths share the ball's horizontal motion. Only the player who
    // returns to the ball should turn it upward before the bottom wall.
    assert_eq!(m.bus.ppu.oam[5], miss.bus.ppu.oam[5]);
    assert!(m.bus.ppu.oam[4] < m.bus.ppu.oam[0]);
    assert!(miss.bus.ppu.oam[4] > miss.bus.ppu.oam[0]);
    assert_eq!(m.bus.peek(0xc001), 0xff); // wBallMomentumY = -1
    assert_eq!(miss.bus.peek(0xc001), 1);
    assert_ne!(m.bus.ppu.frame, miss.bus.ppu.frame);
    println!("Keep holding Right");
    play(&mut m, RIGHT, 160);
    assert_eq!(m.bus.ppu.oam[1], 104);
    println!("Passed paddle motion, edge limits, brick removal and hit versus miss");
    Ok(())
}
