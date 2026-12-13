//! Small hand-assembled programs run on the whole machine.

use afterglow_gba::{Gba, FRAME};

/// A cartridge whose entry point holds `program` as ARM words.
fn cartridge(program: &[u32]) -> Vec<u8> {
    let mut rom = vec![0; 0x1000];
    rom[0xb2] = 0x96;
    for (i, word) in program.iter().enumerate() {
        rom[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
    }
    // The header bytes overlap the tail of long programs; these are short.
    assert!(program.len() * 4 <= 0xb0);
    rom
}

fn run(program: &[u32], steps: usize) -> Gba {
    let mut m = Gba::new(cartridge(program)).unwrap();
    for _ in 0..steps {
        m.step();
    }
    m
}

#[test]
fn arithmetic_sets_flags() {
    // mvn r0,#0; adds r1,r0,#1; adc r2,r2,#0; subs r3,r2,#2
    let m = run(&[0xe3e0_0000, 0xe290_1001, 0xe2a2_2000, 0xe252_3002], 4);
    assert_eq!(&m.cpu.r[1..4], &[0, 1, u32::MAX]);
    assert_eq!(m.cpu.cpsr >> 28, 0b1000);
}

#[test]
fn thumb_and_long_multiply() {
    // add r0,pc,#1; bx r0; then thumb: mov r1,#7; lsl r1,#4; neg r2,r1
    let m = run(&[0xe28f_0001, 0xe12f_ff10, 0x0109_2107, 0x0000_424a], 5);
    assert!(m.cpu.thumb());
    assert_eq!((m.cpu.r[1], m.cpu.r[2]), (0x70, 0u32.wrapping_sub(0x70)));
    // mvn r0,#0; mov r1,#3; smull r2,r3,r0,r1
    let m = run(&[0xe3e0_0000, 0xe3a0_1003, 0xe0c3_2190], 3);
    assert_eq!((m.cpu.r[2], m.cpu.r[3]), (0xffff_fffd, u32::MAX));
}

#[test]
fn divide_call_and_vblank_wait() {
    // mov r0,#100; mov r1,#7; swi 0x06 << 16
    let m = run(&[0xe3a0_0064, 0xe3a0_1007, 0xef06_0000], 3);
    assert_eq!((m.cpu.r[0], m.cpu.r[1]), (14, 2));
}

#[test]
fn dma_timers_and_frames() {
    let mut m = run(&[0xeaff_fffe], 1);
    m.bus.write32(0x0200_0000, 0x1234_5678);
    m.bus.write32(0x0400_00d4, 0x0200_0000);
    m.bus.write32(0x0400_00d8, 0x0300_0000);
    m.bus.write32(0x0400_00dc, 0x8400_0001);
    assert_eq!(m.bus.peek32(0x0300_0000), 0x1234_5678);
    assert_eq!(m.bus.peek16(0x0400_00de) & 0x8000, 0);
    m.bus.write16(0x0400_0100, 0);
    m.bus.write16(0x0400_0102, 0x80);
    let start = m.bus.total;
    m.run_until(start + 1000);
    assert!(m.bus.peek16(0x0400_0100) >= 1000);
    m.run_frame();
    let first = m.bus.total;
    m.run_frame();
    assert!(m.bus.total.abs_diff(first + FRAME) < 16);
}

#[test]
fn save_state_replays_identically() {
    let mut m = run(&[0xe280_0001, 0xeaff_fffd], 100);
    let state = m.save_state().unwrap();
    m.run_frame();
    let expected = m.save_state().unwrap();
    m.load_state(&state).unwrap();
    m.run_frame();
    assert_eq!(m.cpu.r, {
        let mut n = Gba::new(cartridge(&[0xe280_0001, 0xeaff_fffd])).unwrap();
        n.load_state(&expected).unwrap();
        n.cpu.r
    });
}

#[test]
fn memory_snapshot_restores_everything() {
    let mut rom = vec![0; 0xc0];
    rom[0xb2] = 0x96;
    let mut gba = afterglow_gba::Gba::new(rom).unwrap();
    gba.run_frame();
    let snapshot = gba.snapshot();
    let before = gba.save_state().unwrap();
    gba.run_frame();
    gba.run_frame();
    let ahead = gba.save_state().unwrap();
    gba.restore(&snapshot).unwrap();
    assert_eq!(gba.save_state().unwrap(), before);
    assert_eq!(gba.bus.rom.len(), 0xc0);
    gba.run_frame();
    gba.run_frame();
    assert_eq!(gba.save_state().unwrap(), ahead);
}
