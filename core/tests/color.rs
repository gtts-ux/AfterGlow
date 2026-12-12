//! Game Boy Color behaviour, driven through the public machine.
use afterglow_core::{Machine, FRAME};

fn color_rom(program: &[u8]) -> Vec<u8> {
    let mut rom = vec![0; 0x8000];
    rom[0x143] = 0x80;
    rom[0x100..0x104].copy_from_slice(&[0x00, 0xc3, 0x50, 0x01]);
    rom[0x150..0x150 + program.len()].copy_from_slice(program);
    rom
}

fn idle_machine() -> Machine {
    // jr -2
    Machine::new(color_rom(&[0x18, 0xfe])).unwrap()
}

#[test]
fn header_flag_selects_color_hardware() {
    let m = idle_machine();
    assert!(m.bus.is_color());
    assert_eq!((m.cpu.a, m.bus.peek(0xff70)), (0x11, 0xf8));
    let plain = Machine::new(vec![0; 0x8000]).unwrap();
    assert!(!plain.bus.is_color());
    assert_eq!((plain.cpu.a, plain.bus.peek(0xff70)), (1, 0xff));
}

#[test]
fn work_and_video_ram_are_banked() {
    let mut m = idle_machine();
    for bank in 1..8 {
        m.bus.poke(0xff70, bank);
        m.bus.poke(0xd000, bank * 3);
    }
    for bank in 1..8 {
        m.bus.poke(0xff70, bank);
        assert_eq!(m.bus.peek(0xd000), bank * 3);
    }
    m.bus.poke(0xff70, 0); // bank zero selects bank one
    assert_eq!(m.bus.peek(0xf000), 3);
    m.bus.poke(0x8000, 1);
    m.bus.poke(0xff4f, 1);
    m.bus.poke(0x8000, 2);
    assert_eq!(m.bus.peek(0x8000), 2);
    m.bus.poke(0xff4f, 0);
    assert_eq!(m.bus.peek(0x8000), 1);
}

#[test]
fn stop_switches_speed_and_the_frame_rate_stays() {
    // ld a,1; ldh (4d),a; stop; jr -2
    let mut m = Machine::new(color_rom(&[0x3e, 1, 0xe0, 0x4d, 0x10, 0, 0x18, 0xfe])).unwrap();
    m.run_until(FRAME);
    assert_eq!(m.bus.peek(0xff4d), 0xfe);
    let (ticks, frames) = (m.bus.ticks, m.bus.ppu.frames);
    m.run_until(ticks + FRAME * 10);
    assert_eq!(m.bus.ppu.frames - frames, 10);
}

#[test]
fn vram_dma_copies_at_once_or_per_hblank() {
    for (control, immediate) in [(0x01, true), (0x81, false)] {
        let mut m = idle_machine();
        for i in 0..32 {
            m.bus.poke(0xc000 + i, i as u8 + 1);
        }
        m.run_until(FRAME * 2);
        m.bus.poke(0xff40, 0x11); // LCD off
        for (reg, value) in [(0xff51, 0xc0), (0xff52, 0), (0xff53, 0), (0xff54, 0)] {
            m.bus.poke(reg, value);
        }
        m.bus.poke(0xff55, control);
        m.step();
        assert_eq!(m.bus.peek(0x800f), 16);
        assert_eq!(m.bus.peek(0x801f), if immediate { 32 } else { 0 });
        m.bus.poke(0xff40, 0x91);
        m.run_until(m.bus.ticks + 2000);
        assert_eq!(m.bus.peek(0xff55), 0xff);
        assert_eq!(m.bus.ppu.vram[31], 32);
    }
}

#[test]
fn palettes_colour_the_picture_and_survive_a_save_state() {
    let mut m = idle_machine();
    m.run_until(FRAME);
    m.bus.poke(0xff40, 0);
    m.bus.poke(0xff68, 0x80);
    m.bus.poke(0xff69, 0x1f);
    m.bus.poke(0xff69, 0x00);
    m.bus.poke(0xff40, 0x91);
    m.run_until(m.bus.ticks + FRAME * 3);
    assert_eq!(m.bus.ppu.color.as_ref().unwrap().frame[0], 0x001f);
    let state = m.save_state().unwrap();
    m.run_until(m.bus.ticks + FRAME);
    let expected = m.save_state().unwrap();
    m.load_state(&state).unwrap();
    m.run_until(m.bus.ticks + FRAME);
    assert_eq!(m.save_state().unwrap(), expected);
}
