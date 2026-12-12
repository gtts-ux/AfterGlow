use afterglow_core::{
    cpu::{disassemble, Cpu},
    Bus,
};

const Z: u8 = 0x80;
const N: u8 = 0x40;
const H: u8 = 0x20;
const C: u8 = 0x10;

fn program(bytes: &[u8]) -> (Cpu, Bus) {
    let mut bus = Bus::default();
    bus.cart.rom[0x100..0x100 + bytes.len()].copy_from_slice(bytes);
    bus.iflag = 0;
    (Cpu::default(), bus)
}

#[test]
fn primary_timing_and_disassembly() {
    // M-cycles for the untaken path, indexed by opcode. Zero means lockup.
    #[rustfmt::skip]
    const CYCLES: [u8;256] = [
        1,3,2,2,1,1,2,1,5,2,2,2,1,1,2,1,
        1,3,2,2,1,1,2,1,3,2,2,2,1,1,2,1,
        2,3,2,2,1,1,2,1,2,2,2,2,1,1,2,1,
        2,3,2,2,3,3,3,1,2,2,2,2,1,1,2,1,
        1,1,1,1,1,1,2,1,1,1,1,1,1,1,2,1,
        1,1,1,1,1,1,2,1,1,1,1,1,1,1,2,1,
        1,1,1,1,1,1,2,1,1,1,1,1,1,1,2,1,
        2,2,2,2,2,2,1,2,1,1,1,1,1,1,2,1,
        1,1,1,1,1,1,2,1,1,1,1,1,1,1,2,1,
        1,1,1,1,1,1,2,1,1,1,1,1,1,1,2,1,
        1,1,1,1,1,1,2,1,1,1,1,1,1,1,2,1,
        1,1,1,1,1,1,2,1,1,1,1,1,1,1,2,1,
        2,3,3,4,3,4,2,4,2,4,3,2,3,6,2,4,
        2,3,3,0,3,4,2,4,2,4,3,0,3,0,2,4,
        3,3,2,0,0,4,2,4,4,1,4,0,0,0,2,4,
        3,3,2,1,0,4,2,4,3,2,4,1,0,0,2,4,
    ];
    // Widths by opcode, independent of branch conditions.
    let widths = [
        "1311112131111121",
        "2311112121111121",
        "2311112121111121",
        "2311112121111121",
        "1111111111111111",
        "1111111111111111",
        "1111111111111111",
        "1111111111111111",
        "1111111111111111",
        "1111111111111111",
        "1111111111111111",
        "1111111111111111",
        "1133312111323321",
        "1131312111313121",
        "2111112121311121",
        "2111112121311121",
    ]
    .concat();
    for op in 0..=255u8 {
        for flags in [0, Z | C] {
            let (mut cpu, mut bus) = program(&[op, 0, 0xc0]);
            cpu.h = 0xc0;
            cpu.f = flags;
            let (text, next) = disassemble(&bus, cpu.pc);
            assert_eq!(bus.ticks, 0);
            assert_eq!(
                next - 0x100,
                (widths.as_bytes()[op as usize] - b'0') as u16,
                "{op:02x} {text}"
            );
            cpu.step(&mut bus);
            let base = CYCLES[op as usize];
            assert_eq!(cpu.locked, base == 0, "{op:02x}");
            assert_eq!(text.starts_with("LOCK"), cpu.locked, "{op:02x}");
            let taken = (op & 8 == 0) == (flags == 0);
            let extra = if taken {
                match op {
                    0x20 | 0x28 | 0x30 | 0x38 | 0xc2 | 0xca | 0xd2 | 0xda => 1,
                    0xc0 | 0xc8 | 0xd0 | 0xd8 | 0xc4 | 0xcc | 0xd4 | 0xdc => 3,
                    _ => 0,
                }
            } else {
                0
            };
            assert_eq!(
                bus.ticks,
                u64::from(base.max(1) + extra) * 4,
                "{op:02x} {text} f={flags:02x}"
            );
            assert_eq!(cpu.f & 15, 0);
        }
    }
}

#[test]
fn every_cb_opcode() {
    // Operand 0x81 has both outer bits set. Carry in is clear, so the
    // through-carry rotations differ from the circular rotations.
    for op in 0..=255u8 {
        let (mut cpu, mut bus) = program(&[0xcb, op]);
        cpu.f = Z | N;
        cpu.a = 0x81;
        cpu.b = 0x81;
        cpu.c = 0x81;
        cpu.d = 0x81;
        cpu.e = 0x81;
        cpu.h = 0x81;
        cpu.l = 0x81;
        let reg = op & 7;
        if reg == 6 {
            cpu.h = 0xc0;
            bus.poke(0xc081, 0x81);
        }
        let (text, next) = disassemble(&bus, cpu.pc);
        assert_eq!(next, 0x102);
        assert_eq!(bus.ticks, 0);
        cpu.step(&mut bus);
        let bit = (op >> 3) & 7;
        let value = [
            cpu.b,
            cpu.c,
            cpu.d,
            cpu.e,
            cpu.h,
            cpu.l,
            bus.peek(0xc081),
            cpu.a,
        ][reg as usize];
        let (expected, flags) = match op >> 6 {
            0 => (
                [3, 0xc0, 2, 0x40, 2, 0xc0, 0x18, 0x40][bit as usize],
                if bit == 6 { 0 } else { C },
            ),
            1 => (0x81, H | if bit == 0 || bit == 7 { 0 } else { Z }),
            2 => (0x81 & !(1 << bit), Z | N),
            _ => (0x81 | (1 << bit), Z | N),
        };
        assert_eq!((value, cpu.f), (expected, flags), "{op:02x} {text}");
        assert_eq!(cpu.pc, 0x102);
        assert_eq!(
            bus.ticks,
            if reg != 6 {
                8
            } else if op >> 6 == 1 {
                12
            } else {
                16
            },
            "{op:02x} {text}"
        );
    }
}

#[test]
fn arithmetic_flags_all_operands_and_carry_inputs() {
    let (mut cpu, mut bus) = program(&[]);
    for op in [0x80, 0x88, 0x90, 0x98, 0xb8] {
        bus.cart.rom[0x100] = op;
        for carry in [0, C] {
            for a in 0..=255u8 {
                for b in 0..=255u8 {
                    cpu.pc = 0x100;
                    cpu.a = a;
                    cpu.b = b;
                    cpu.f = carry | N | Z | H;
                    cpu.step(&mut bus);
                    let sub = op >= 0x90;
                    let cin = (op & 8 != 0 && op != 0xb8 && carry != 0) as i16;
                    let sum = if sub {
                        a as i16 - b as i16 - cin
                    } else {
                        a as i16 + b as i16 + cin
                    };
                    let mut flags = if sub { N } else { 0 };
                    if sum as u8 == 0 {
                        flags |= Z;
                    }
                    if !(0..=255).contains(&sum) {
                        flags |= C;
                    }
                    if (a ^ b ^ sum as u8) & 16 != 0 {
                        flags |= H;
                    }
                    assert_eq!(
                        (cpu.a, cpu.f),
                        (if op == 0xb8 { a } else { sum as u8 }, flags),
                        "{op:02x} a={a} b={b} carry={carry}"
                    );
                }
            }
        }
    }
}

#[test]
fn decimal_adjust_for_all_bcd_pairs() {
    fn bcd(v: i16) -> u8 {
        (((v / 10) << 4) | (v % 10)) as u8
    }
    let (mut cpu, mut bus) = program(&[0, 0x27]);
    for sign in [-1, 1] {
        bus.cart.rom[0x100] = if sign > 0 { 0x80 } else { 0x90 };
        for a in 0..100 {
            for b in 0..100 {
                cpu.pc = 0x100;
                cpu.a = bcd(a);
                cpu.b = bcd(b);
                cpu.step(&mut bus);
                cpu.step(&mut bus);
                let result = a + sign * b;
                let expected = bcd(result.rem_euclid(100));
                let mut flags = if sign < 0 { N } else { 0 };
                if expected == 0 {
                    flags |= Z;
                }
                if !(0..100).contains(&result) {
                    flags |= C;
                }
                assert_eq!((cpu.a, cpu.f), (expected, flags));
            }
        }
    }
}

#[test]
fn signed_sp_boundaries() {
    for (sp, delta, expected, flags) in [
        (0, 0xff, 0xffff, 0),
        (1, 0xff, 0, C | H),
        (0xffff, 1, 0, C | H),
        (0x00f0, 0x10, 0x0100, C),
        (0x000f, 1, 0x0010, H),
        (0, 0x80, 0xff80, 0),
    ] {
        for op in [0xe8, 0xf8] {
            let (mut cpu, mut bus) = program(&[op, delta]);
            cpu.sp = sp;
            cpu.step(&mut bus);
            assert_eq!(cpu.f, flags);
            if op == 0xe8 {
                assert_eq!(cpu.sp, expected);
            } else {
                assert_eq!((cpu.sp, cpu.hl()), (sp, expected));
            }
        }
    }
}

#[test]
fn stack_byte_order_and_pop_af_mask() {
    let (mut cpu, mut bus) = program(&[0xc5, 0xf1]);
    cpu.b = 0x5a;
    cpu.c = 0xff;
    cpu.step(&mut bus);
    assert_eq!(cpu.sp, 0xfffc);
    assert_eq!([bus.peek(0xfffc), bus.peek(0xfffd)], [0xff, 0x5a]);
    cpu.step(&mut bus);
    assert_eq!((cpu.af(), cpu.sp), (0x5af0, 0xfffe));
}

#[test]
fn ei_then_di_cancels_but_second_ei_does_not_postpone() {
    for second in [0, 0xfb, 0xf3] {
        let (mut cpu, mut bus) = program(&[0xfb, second, 0]);
        bus.iflag = 0x1c;
        bus.ie = 0x1f;
        cpu.step(&mut bus);
        assert!(!cpu.ime);
        cpu.step(&mut bus);
        assert_eq!(cpu.ime, second != 0xf3);
        assert_eq!(cpu.pc, 0x102);
        cpu.step(&mut bus);
        if second == 0xf3 {
            assert_eq!(cpu.pc, 0x103);
            assert_eq!(bus.iflag & 0x1c, 0x1c);
        } else {
            assert_eq!(bus.ticks, 28);
            assert_eq!(cpu.pc, 0x50);
            assert_eq!(bus.iflag & 0x1c, 0x18);
            bus.cart.rom[0x50] = 0xd9;
            cpu.step(&mut bus);
            assert_eq!(cpu.pc, 0x102);
            assert!(cpu.ime);
            cpu.step(&mut bus);
            assert_eq!(cpu.pc, 0x58);
        }
    }
}

#[test]
fn interrupt_is_resolved_between_stack_writes() {
    for (sp, request, vector, remaining) in [(0, 4, 0, 4), (1, 4, 0x50, 0), (0, 3, 0x48, 1)] {
        let (mut cpu, mut bus) = program(&[]);
        bus.iflag = request;
        bus.ie = request;
        cpu.pc = 0x0200;
        cpu.ime = true;
        cpu.sp = sp;
        cpu.step(&mut bus);
        assert_eq!((cpu.pc, bus.iflag & request), (vector, remaining));
        assert_eq!(bus.ticks, 20);
        assert!(!cpu.ime);
    }
}

#[test]
fn halt_bug_reuses_opcode_as_immediate() {
    let (mut cpu, mut bus) = program(&[0x76, 0x06, 0x44]);
    bus.ie = 1;
    bus.iflag = 1;
    cpu.step(&mut bus);
    assert!(!cpu.halted);
    cpu.step(&mut bus);
    assert_eq!((cpu.pc, cpu.b), (0x102, 0x06));
}

#[test]
fn ei_halt_returns_to_halt_if_already_pending() {
    let (mut cpu, mut bus) = program(&[0xfb, 0x76, 0]);
    bus.cart.rom[0x40] = 0xd9;
    bus.ie = 1;
    bus.iflag = 1;
    for _ in 0..4 {
        cpu.step(&mut bus);
    }
    assert_eq!(cpu.pc, 0x101);
    cpu.step(&mut bus);
    assert!(cpu.halted);
}

#[test]
fn later_request_wakes_halt_even_without_ime() {
    let (mut cpu, mut bus) = program(&[0x76, 0x04]);
    bus.ie = 4;
    cpu.step(&mut bus);
    cpu.step(&mut bus);
    assert_eq!(cpu.pc, 0x101);
    assert!(cpu.halted);
    bus.iflag = 4;
    cpu.step(&mut bus);
    assert!(!cpu.halted);
    assert_eq!(cpu.b, 1);
    assert_ne!(bus.iflag & 4, 0);
}

#[test]
fn stop_freezes_divider_until_selected_button() {
    let (mut cpu, mut bus) = program(&[0x10, 0, 0x04]);
    bus.poke(0xff00, 0x10);
    cpu.step(&mut bus);
    assert!(cpu.stopped);
    assert_eq!(cpu.pc, 0x102);
    bus.set_keys(1);
    for _ in 0..256 {
        cpu.step(&mut bus);
    }
    assert!(cpu.stopped);
    assert_eq!(bus.peek(0xff04), 0);
    bus.set_keys(0x10);
    cpu.step(&mut bus);
    assert!(!cpu.stopped);
    cpu.step(&mut bus);
    assert_eq!((cpu.b, cpu.pc), (1, 0x103));
}

#[test]
fn relative_disassembly_wraps_and_is_non_mutating() {
    let (_, mut bus) = program(&[]);
    bus.poke(0xfffe, 0x18);
    bus.poke(0xffff, 0xfc);
    assert_eq!(disassemble(&bus, 0xfffe), ("JR $FFFC".into(), 0));
    assert_eq!(bus.ticks, 0);
}

#[test]
fn history_decode_keeps_operands_after_ram_rewrite() {
    let (_, mut bus) = program(&[]);
    let bytes = [0xcd, 0x42, 0x82];
    for (i, &v) in bytes.iter().enumerate() {
        bus.poke(0xc000 + i as u16, v);
    }
    let decoded = disassemble(&bus, 0xc000);
    assert_eq!(decoded, ("CALL $8242".into(), 0xc003));
    bus.poke(0xc001, 0xff);
    assert_ne!(decoded, disassemble(&bus, 0xc000));
    assert_eq!(
        decoded,
        afterglow_core::cpu::disassemble_bytes(0xc000, bytes)
    );
}

#[test]
fn stop_entry_depends_on_wake_and_enabled_pending_interrupt() {
    for (held, pending, stopped, halted, pc) in [
        (false, false, true, false, 0x102),
        (false, true, true, false, 0x101),
        (true, false, false, true, 0x102),
        (true, true, false, false, 0x101),
    ] {
        let (mut cpu, mut bus) = program(&[0x10, 0]);
        if held {
            bus.set_keys(1);
        }
        bus.ie = 1;
        bus.iflag = u8::from(pending);
        cpu.step(&mut bus);
        assert_eq!((cpu.stopped, cpu.halted, cpu.pc), (stopped, halted, pc));
    }
}

#[test]
fn state_roundtrip_during_ei_and_halt_bug() {
    let (cpu, mut bus) = program(&[0xfb, 0x76, 0]);
    bus.ie = 1;
    bus.iflag = 1;
    let mut m = afterglow_core::Machine { cpu, bus };
    m.step();
    let pending = m.save_state().unwrap();
    m.step();
    let bug = m.save_state().unwrap();
    m.step();
    let result = m.save_state().unwrap();
    m.load_state(&pending).unwrap();
    m.step();
    assert_eq!(m.save_state().unwrap(), bug);
    m.load_state(&bug).unwrap();
    m.step();
    assert_eq!(m.save_state().unwrap(), result);
    assert_eq!(m.bus.peek(0xfffc), 1);
}
