//! Run SingleStepTests/sm83 v1 JSON traces, supplied separately.
//!
//! cargo run -p afterglow-core --release --example cpu_vectors -- /path/to/sm83/v1
//!
//! These vectors require a flat 64 KiB address space with no I/O. Compile the
//! same CPU code against that bus while recording every machine cycle. The
//! upstream README excludes IME and IE from the comparison. IRQ behavior is
//! tested against the real machine bus in tests/cpu.rs.

#[path = "../src/cpu.rs"]
mod cpu;

use cpu::Cpu;
use serde::Deserialize;
use std::{env, fs, path::PathBuf, process::ExitCode};

#[derive(Deserialize)]
struct State {
    pc: u16,
    sp: u16,
    a: u8,
    f: u8,
    b: u8,
    c: u8,
    d: u8,
    e: u8,
    h: u8,
    l: u8,
    ram: Vec<(u16, u8)>,
}

impl State {
    fn install(&self, bus: &mut Bus) -> Cpu {
        let mut cpu = Cpu::default();
        cpu.pc = self.pc;
        cpu.sp = self.sp;
        cpu.a = self.a;
        cpu.f = self.f;
        cpu.b = self.b;
        cpu.c = self.c;
        cpu.d = self.d;
        cpu.e = self.e;
        cpu.h = self.h;
        cpu.l = self.l;
        for &(addr, data) in &self.ram {
            bus.mem[addr as usize] = data;
        }
        cpu
    }

    fn equals(&self, cpu: &Cpu, bus: &Bus) -> bool {
        cpu.pc == self.pc
            && cpu.sp == self.sp
            && [cpu.a, cpu.f, cpu.b, cpu.c, cpu.d, cpu.e, cpu.h, cpu.l]
                == [
                    self.a, self.f, self.b, self.c, self.d, self.e, self.h, self.l,
                ]
            && self.ram.iter().all(|&(addr, data)| bus.peek(addr) == data)
    }
}

#[derive(Deserialize)]
struct Vector {
    name: String,
    initial: State,
    #[serde(rename = "final")]
    expected: State,
    cycles: Vec<(Option<u16>, Option<u8>, String)>,
}

#[derive(Debug)]
struct Bus {
    mem: Vec<u8>,
    iflag: u8,
    cycles: Vec<(u16, u8, &'static str)>,
}

impl Bus {
    fn peek(&self, addr: u16) -> u8 {
        self.mem[addr as usize]
    }

    // Color-only hooks; the flat test bus has neither.
    fn run_vram_dma(&mut self) {}
    fn switch_speed(&mut self) -> bool {
        false
    }

    // IDU bus contention only matters in OAM on an actual DMG.
    fn read_idu(&mut self, addr: u16) -> u8 {
        self.read(addr)
    }
    fn idle_idu(&mut self, _addr: u16) {
        self.idle();
    }

    fn read(&mut self, addr: u16) -> u8 {
        let value = self.peek(addr);
        self.cycles.push((addr, value, "r-m"));
        value
    }

    fn write(&mut self, addr: u16, value: u8) {
        self.mem[addr as usize] = value;
        self.cycles.push((addr, value, "-wm"));
    }

    fn idle(&mut self) {
        self.cycles.push((0, 0, "---"));
    }
    fn stopped_idle(&mut self) {
        self.idle();
    }
    fn pending(&self) -> u8 {
        self.iflag
    }
    fn stop_wake(&self) -> bool {
        false
    }
    fn stop(&mut self) {} // No divider in the flat memory model.

    fn matches(&self, vector: &Vector) -> bool {
        self.cycles.len() == vector.cycles.len()
            && self
                .cycles
                .iter()
                .zip(&vector.cycles)
                .all(|(&(addr, data, kind), (a, d, k))| {
                    kind == k
                        && (kind == "---"
                            || (a.unwrap_or(addr) == addr && d.unwrap_or(data) == data))
                })
    }
}

fn main() -> Result<ExitCode, Box<dyn std::error::Error>> {
    let dir = env::args_os().nth(1).ok_or("Pass the sm83/v1 directory")?;
    let mut files: Vec<PathBuf> = fs::read_dir(dir)?
        .map(|r| r.map(|e| e.path()))
        .collect::<Result<_, _>>()?;
    files.retain(|p| p.extension().is_some_and(|s| s == "json"));
    files.sort();
    if files.is_empty() {
        return Err("No JSON files found".into());
    }
    let mut bus = Bus {
        mem: vec![0; 65536],
        iflag: 0,
        cycles: Vec::with_capacity(8),
    };
    let mut total = 0;
    let mut failed = 0;
    for file in files {
        let traces: Vec<Vector> = serde_json::from_slice(&fs::read(&file)?)?;
        let mut bad = 0;
        for trace in traces {
            total += 1;
            bus.cycles.clear();
            let mut cpu = trace.initial.install(&mut bus);
            cpu.step(&mut bus);
            // The test generator records suspended cycles after low-power entry.
            while (cpu.halted || cpu.stopped) && bus.cycles.len() < trace.cycles.len() {
                cpu.step(&mut bus);
            }
            if !cpu.valid() || !trace.expected.equals(&cpu, &bus) || !bus.matches(&trace) {
                if bad == 0 {
                    let op = cpu::disassemble(&bus, trace.initial.pc).0;
                    eprintln!(
                        "{} ({op}), expected PC {:04X} cycles {:?}, got {cpu:?} cycles {:?}",
                        trace.name, trace.expected.pc, trace.cycles, bus.cycles
                    );
                }
                bad += 1;
            }
        }
        if bad > 0 {
            eprintln!("{} failed {bad} cases", file.display());
        }
        failed += bad;
    }
    println!("{} / {total} passed, {failed} failed", total - failed);
    Ok(if failed == 0 && total > 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
