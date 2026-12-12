//! Test protocols belong to this executable only. No test hooks in the emulated machine.
use afterglow_core::{Machine, FPS, FRAME};
use std::{
    env, fs,
    path::{Path, PathBuf},
    time::Instant,
};

fn png_write(path: &Path, m: &Machine) {
    let mut enc = png::Encoder::new(fs::File::create(path).unwrap(), 160, 144);
    enc.set_color(png::ColorType::Grayscale);
    let gray: Vec<_> = m.bus.ppu.frame.iter().map(|v| 255 - v * 85).collect();
    enc.write_header().unwrap().write_image_data(&gray).unwrap();
}
fn compare(path: &Path, m: &Machine) -> Result<usize, String> {
    let file = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    compare_png(file, m).map_err(|e| format!("{}: {e}", path.display()))
}
fn compare_png(file: impl std::io::Read, m: &Machine) -> Result<usize, String> {
    let mut dec = png::Decoder::new(file);
    dec.set_transformations(png::Transformations::EXPAND);
    let mut reader = dec.read_info().map_err(|e| e.to_string())?;
    let info = reader.info();
    if (info.width, info.height, info.color_type) != (160, 144, png::ColorType::Grayscale)
        || info.bit_depth == png::BitDepth::Sixteen
    {
        return Err("expected 160 × 144 grayscale PNG with 1, 2, 4 or 8 bits per pixel".into());
    }
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
    if info.color_type != png::ColorType::Grayscale || info.buffer_size() != 160 * 144 {
        return Err("expected a full opaque grayscale frame".into());
    }
    Ok(m.bus
        .ppu
        .frame
        .iter()
        .zip(buf)
        .filter(|(px, r)| 255 - **px * 85 != *r)
        .count())
}
// Some Blargg cartridges have no external RAM and produce no serial log.
// Their console uses ASCII tile indices on the scrolling background. Look
// only at complete rows in the visible 20 x 18 area of that console.
fn console_result(m: &Machine) -> Option<bool> {
    let lcdc = m.bus.peek(0xff40);
    let scx = m.bus.peek(0xff43);
    let scy = m.bus.peek(0xff42);
    if lcdc & 0xa1 != 0x81 || (scx | scy) & 7 != 0 {
        return None;
    }
    let base = if lcdc & 8 == 0 { 0x9800 } else { 0x9c00 };
    let mut passed = false;
    for y in 0..18 {
        let start = base + ((u16::from(scy) / 8 + y) & 31) * 32;
        let mut row = [0; 20];
        for (x, byte) in row.iter_mut().enumerate() {
            *byte = m.bus.peek(start + ((u16::from(scx) / 8 + x as u16) & 31));
        }
        let line = row.trim_ascii();
        if line == b"Failed" || line.starts_with(b"Failed #") {
            return Some(false);
        }
        passed |= line == b"Passed";
    }
    passed.then_some(true)
}

fn run(
    path: &Path,
    mode: &str,
    frames: u64,
    reference: Option<&Path>,
) -> Result<(bool, String), String> {
    let mut m = Machine::new(fs::read(path).map_err(|e| e.to_string())?)?;
    let t = Instant::now();
    let mut last_console = None;
    for frame in 1..=frames {
        match mode {
            "raster" => {
                // Mealybug marks the completed display with LD B,B. Capture it
                // before executing that instruction, even inside a frame.
                while m.bus.ticks < frame * FRAME {
                    if m.bus.peek(m.cpu.pc) == 0x40 {
                        let n = compare(reference.ok_or("Missing reference")?, &m)?;
                        return Ok((
                            n == 0,
                            format!(
                                "{n} of 23040 pixels differ  LD B,B at {:04X}  frame {frame}",
                                m.cpu.pc
                            ),
                        ));
                    }
                    m.step();
                }
            }
            "signature" => {
                while m.bus.ticks < frame * FRAME {
                    let c = &m.cpu;
                    if c.b == 3 || c.b == 0x42 {
                        let regs = [c.b, c.c, c.d, c.e, c.h, c.l];
                        if (regs == [3, 5, 8, 13, 21, 34] || regs == [0x42; 6])
                            && m.bus.peek(c.pc) == 0x40
                        {
                            return Ok((
                                regs[0] == 3,
                                format!("LD B,B at {:04X}  {:02X?}  frame {frame}", c.pc, regs),
                            ));
                        }
                    }
                    m.step();
                }
            }
            "blargg" => {
                m.run_until(frame * FRAME);
                let serial = String::from_utf8_lossy(&m.bus.serial_out);
                if serial.contains("Passed") || serial.contains("Failed") {
                    return Ok((
                        serial.contains("Passed"),
                        format!("{}  frame {frame}", serial.trim().replace('\n', " ")),
                    ));
                }
                let ram = &m.bus.cart.ram;
                let has_signature = ram.len() > 4 && ram[1..4] == [0xde, 0xb0, 0x61];
                if has_signature && ram[0] < 0x80 {
                    let end = ram[4..]
                        .iter()
                        .position(|v| *v == 0)
                        .unwrap_or(ram.len() - 4);
                    let msg = String::from_utf8_lossy(&ram[4..4 + end]);
                    return Ok((
                        ram[0] == 0,
                        format!(
                            "RAM status {}  {}  frame {frame}",
                            ram[0],
                            msg.trim().replace('\n', " ")
                        ),
                    ));
                }
                if !has_signature && serial.is_empty() {
                    let result = console_result(&m);
                    if let Some(ok) = result {
                        if last_console == result {
                            let word = if ok { "Passed" } else { "Failed" };
                            return Ok((ok, format!("LCD tilemap {word}  frame {frame}")));
                        }
                    }
                    last_console = result;
                }
            }
            "acid" | "bench" | "screen" => m.run_until(frame * FRAME),
            _ => return Err(format!("Unknown mode {mode}")),
        }
        m.bus.apu.samples.clear();
    }
    let elapsed = t.elapsed().as_secs_f64();
    match mode {
        "acid" => {
            let n = compare(reference.ok_or("Missing reference")?, &m)?;
            Ok((
                n == 0,
                format!("{n} of 23040 pixels differ at frame {frames}"),
            ))
        }
        "bench" => Ok((
            !m.cpu.locked,
            format!(
                "{} clocks in {elapsed:.4}s, {:.2} frames/s, {:.2}x native, {} LCD frames",
                m.bus.ticks,
                frames as f64 / elapsed,
                frames as f64 / elapsed / FPS,
                m.bus.ppu.frames
            ),
        )),
        "screen" => {
            png_write(reference.ok_or("Missing output path")?, &m);
            Ok((!m.cpu.locked, format!("frame {frames}")))
        }
        _ => Ok((
            false,
            format!(
                "timeout after {frames} frames  PC={:04X}  serial={:?}",
                m.cpu.pc,
                String::from_utf8_lossy(&m.bus.serial_out)
            ),
        )),
    }
}
fn files(p: &Path, list: &mut Vec<PathBuf>) {
    if p.is_dir() {
        for f in fs::read_dir(p).unwrap() {
            files(&f.unwrap().path(), list)
        }
    } else if p.extension().is_some_and(|s| s == "gb") {
        list.push(p.to_owned())
    }
}
fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    if args.len() < 2 {
        eprintln!("verify suite|raster DIR [filter] | verify signature|blargg|acid|bench|screen ROM [frames] [PNG]");
        std::process::exit(2)
    }
    let base = Path::new(&args[1]);
    let mut jobs = vec![];
    if args[0] == "raster" {
        // The archive also contains CGB-only tests. Enumerate the DMG
        // references so a missing .gb file is reported as a failed test.
        let refs = base.join("expected/DMG-blob");
        let mut images = fs::read_dir(&refs)
            .unwrap_or_else(|e| panic!("{}: {e}", refs.display()))
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|s| s == "png"))
            .collect::<Vec<_>>();
        images.sort();
        for image in images {
            let rom = base.join(image.file_name().unwrap()).with_extension("gb");
            if args
                .get(2)
                .is_some_and(|s| !rom.file_name().unwrap().to_string_lossy().contains(s))
            {
                continue;
            }
            jobs.push((rom, "raster", 240, Some(image)));
        }
    } else if args[0] == "suite" {
        let mut paths = Vec::new();
        for dir in [
            "mts-20260714-0944-31510e1/acceptance",
            "mts-20260714-0944-31510e1/emulator-only",
            "gb-test-roms/cpu_instrs/individual",
            "gb-test-roms/instr_timing/instr_timing.gb",
            "gb-test-roms/mem_timing/individual",
            "gb-test-roms/mem_timing-2/rom_singles",
            "gb-test-roms/dmg_sound/rom_singles",
            "gb-test-roms/oam_bug/rom_singles",
            "gb-test-roms/oam_bug/oam_bug.gb",
            "gb-test-roms/halt_bug.gb",
            "dmg-acid2/dmg-acid2.gb",
            "SameSuite/apu/div_write_trigger.gb",
            "SameSuite/apu/div_write_trigger_10.gb",
            "SameSuite/interrupt/ei_delay_halt.gb",
        ] {
            let path = base.join(dir);
            assert!(path.exists(), "missing {}", path.display());
            files(&path, &mut paths);
        }
        paths.sort();
        for p in paths {
            let name = p
                .strip_prefix(base)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            if ["-dmg0.", "-S.", "-mgb.", "-sgb.", "-sgb2."]
                .iter()
                .any(|s| name.contains(s))
            {
                continue;
            }
            if args.get(2).is_some_and(|s| !name.contains(s)) {
                continue;
            }
            let (mode, n, reference) = if name.starts_with("gb-test-roms") {
                ("blargg", 3000, None)
            } else if name.starts_with("dmg-acid2") {
                (
                    "acid",
                    60,
                    Some(base.join("dmg-acid2/img/reference-dmg.png")),
                )
            } else {
                ("signature", 900, None)
            };
            jobs.push((p, mode, n, reference));
        }
    } else {
        jobs.push((
            base.to_owned(),
            args[0].as_str(),
            args.get(2).map(|s| s.parse().unwrap()).unwrap_or(600),
            args.get(3).map(PathBuf::from),
        ));
    }
    assert!(!jobs.is_empty(), "no matches");
    let mut passed = 0;
    for (path, mode, n, reference) in &jobs {
        let (ok, msg) = run(path, mode, *n, reference.as_deref()).unwrap_or_else(|e| (false, e));
        passed += ok as usize;
        let name = if matches!(args[0].as_str(), "suite" | "raster") {
            path.strip_prefix(base).unwrap()
        } else {
            path
        };
        println!(
            "{}\t{}\t{}",
            if ok { "PASS" } else { "FAIL" },
            name.display(),
            msg
        );
    }
    println!("Passed {passed}/{}", jobs.len());
    if passed != jobs.len() {
        std::process::exit(1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packed_gray_reference_compares_every_pixel_without_tolerance() {
        let mut bytes = vec![];
        {
            let mut enc = png::Encoder::new(&mut bytes, 160, 144);
            enc.set_depth(png::BitDepth::Two);
            enc.set_color(png::ColorType::Grayscale);
            enc.write_header()
                .unwrap()
                .write_image_data(&[0b11_10_01_00; 160 * 144 / 4])
                .unwrap();
        }
        let mut m = Machine::default();
        for (i, px) in m.bus.ppu.frame.iter_mut().enumerate() {
            *px = (i % 4) as u8;
        }
        assert_eq!(compare_png(bytes.as_slice(), &m), Ok(0));
        m.bus.ppu.frame[160 * 144 - 1] = 2;
        assert_eq!(compare_png(bytes.as_slice(), &m), Ok(1));
        assert!(compare_png(&bytes[..12], &m).is_err());
    }
    #[test]
    fn console_result_respects_map_selection_scrolling_and_visibility() {
        let mut m = Machine::default();
        m.bus.poke(0xff40, 0x99);
        m.bus.poke(0xff42, 0xf8);
        m.bus.poke(0xff43, 0xf8);
        let row = |m: &mut Machine, y: u16, text: &[u8; 20]| {
            for (x, &v) in text.iter().enumerate() {
                m.bus.poke(0x9c00 + y * 32 + ((31 + x as u16) & 31), v);
            }
        };
        row(&mut m, 23, b"Passed              "); // outside the viewport
        row(&mut m, 31, b"Passed?             ");
        assert_eq!(console_result(&m), None);
        row(&mut m, 0, b"Passed              ");
        assert_eq!(console_result(&m), Some(true));
        row(&mut m, 1, b"Failed #2           ");
        assert_eq!(console_result(&m), Some(false));
        m.bus.poke(0xff40, 0x91); // other BG map
        assert_eq!(console_result(&m), None);
        m.bus.poke(0xff40, 0x19); // LCD off
        assert_eq!(console_result(&m), None);
    }
}
