//! Run the three menus of RTC3Test v004 and interpret its displayed result
//! tiles. This protocol is deliberately outside the emulator implementation.
use afterglow_core::{Machine, FRAME};

fn hold(machine: &mut Machine, mask: u8, frames: u64) {
    machine.bus.set_keys(mask);
    for _ in 0..frames {
        machine.run_until(machine.bus.ticks + FRAME);
        machine.bus.apu.samples.clear();
    }
}

fn results(machine: &Machine, title: &str, expected: usize) -> Result<usize, String> {
    // Character encoding and result palettes from src/charmap.asm in v004.
    // The bottom row gains "* Return" only when every test has finished.
    const ALPHABET: &[u8] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz. ";
    let mut passed = 0;
    let mut failed = 0;
    let mut complete = false;
    let map = if machine.bus.peek(0xff40) & 8 == 0 {
        0x9800
    } else {
        0x9c00
    };
    for line in 0..18 {
        let mut color = 0;
        let mut text = String::new();
        for x in 0..20 {
            let code = machine.bus.peek(map + line * 32 + x);
            let glyph = match code {
                0xc0..=0xc4 => b">*:/-"[(code - 0xc0) as usize],
                0xc5..=0xff => b' ',
                _ => {
                    color |= code & 0xc0;
                    ALPHABET[(code & 63) as usize]
                }
            };
            text.push(char::from(glyph));
        }
        if line == 0 && text.trim() != title {
            return Err(format!("Expected {title:?}, observed {text:?}"));
        }
        if line == 17 {
            complete = text.trim() == "* Return";
        }
        let status = match color {
            0 => "",
            0x40 => {
                passed += 1;
                "PASS"
            }
            _ => {
                failed += 1;
                "FAIL"
            }
        };
        if !text.trim().is_empty() {
            println!("{text}  {status}");
        }
    }
    if !complete || failed != 0 || passed != expected || machine.cpu.locked {
        Err(format!(
            "{title} returned {passed}/{expected} green results, {failed} red, complete={complete}"
        ))
    } else {
        Ok(passed)
    }
}

fn main() -> Result<(), String> {
    let path = std::env::args_os()
        .nth(1)
        .ok_or("Pass a path to rtc3test.gb v004")?;
    let rom = std::fs::read(path).map_err(|e| e.to_string())?;
    if rom.len() != 32768 || crc32fast::hash(&rom) != 0x3463_0f42 {
        return Err(
            "This display protocol requires the unmodified v004 release. See docs/RTC.md".into(),
        );
    }
    let menus = [
        ("Basic tests", 8),
        ("Range tests", 7),
        ("Sub-second writes", 8),
    ];
    let mut total = 0;
    let mut failures = Vec::new();
    for (index, (title, expected)) in menus.into_iter().enumerate() {
        let mut machine = Machine::new(rom.clone())?;
        hold(&mut machine, 0, 45);
        for _ in 0..index {
            hold(&mut machine, 8, 4); // Down
            hold(&mut machine, 0, 4);
        }
        hold(&mut machine, 16, 5); // A
        hold(&mut machine, 0, 2200);
        match results(&machine, title, expected) {
            Ok(passed) => total += passed,
            Err(error) => failures.push(error),
        }
    }
    if failures.is_empty() {
        println!("Passed {total} RTC tests");
        Ok(())
    } else {
        Err(failures.join("\n"))
    }
}
