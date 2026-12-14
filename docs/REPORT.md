# Afterglow 0.1.0 verification report

**12 December 2026 · Intel Mac · Release build**

Afterglow plays its included homebrew at the target rate on the tested host. The app, debugger, Rust sources, build scripts and test runners are usable. **Full hardware accuracy and production readiness remain open.** One diagnostic timed out, eight additional mid-scanline graphics tests differ and the STOP instruction disagrees with a separate vector corpus. Hardware controller tests and builds on other operating systems remain outstanding.

## What shipped

* The [core](../core/src/lib.rs) implements SM83 instructions including the CB page, interrupts, HALT and STOP, the memory map, MBC1/2/3/5, RAM and clock persistence, timers, OAM DMA, serial and joypad registers. The LCD renders background, window and objects. Audio uses two pulse channels, wave playback and noise.
* The [desktop](../desktop/src/main.rs) provides a searchable local library, drag-and-drop, favorites, battery filtering, six palettes, fullscreen and scaling, pixel grid, LCD persistence, configurable keyboard and controller input, volume, speed, reset, pause, fast-forward, nine save slots and performance statistics.
* The [debugger](../desktop/src/debugger.rs) includes CPU registers and flags, live disassembly, stepping, PC breakpoints, history, a memory editor, tile and sprite inspectors, a background viewer, timer and interrupt state, serial registers and four channel level meters.
* The [engineering plan and implementation notes](ARCHITECTURE.md) describe the acceptance criteria, timing and persistence boundaries. The [build guide](../README.md) includes controls and installation instructions. The cartridges distributed are the original MIT-licensed Starfall and, from 0.9.0, Bahia Drive. No proprietary boot image or third-party emulator core is present.

## Results

The groups below use different units and overlap in coverage. For example, the combined OAM ROM repeats individual checks. These numbers measure the listed inputs only. They are unsuitable for estimating the percentage of games that will run.

| Check | Measured result | Evidence |
| --- | ---: | --- |
| Release Rust tests | **72 / 72** | [7 desktop, 44 core, 16 CPU, 3 gameplay, 2 verifier](results/rust-tests.txt) |
| [Blargg](https://github.com/retrio/gb-test-roms/tree/c240dd7d700e5c0b00a7bbba52b53e4ee67b5f15) | 39 / 40 | CPU, instruction timing, both memory timing sets, HALT, DMG audio and OAM |
| [Mooneye](https://github.com/Gekkio/mooneye-test-suite/tree/31510e12eea6286d36eea060a6adde755e1067aa) | 94 / 94 | 66 DMG acceptance tests, including 12 PPU cases, and 28 emulator-only mapper cases |
| [SameSuite](https://github.com/LIJI32/SameSuite/tree/f15645fb049a47ea235f6d2c9a033e72d8087901/apu) | 3 / 3 | Both DIV write trigger tests and EI delay with HALT |
| [dmg-acid2](https://github.com/mattcurrie/dmg-acid2) | 1 / 1 | All 23,040 grayscale pixels matched the DMG reference at interval 60 |
| Main ROM run | **137 / 138** | [Per-cartridge messages and frame counts](results/roms.tsv) |
| RTC3Test v004 | **23 / 23** | [Timing analysis](RTC.md) and [decoded output](results/rtc.txt) |
| Additional Mealybug DMG-blob graphics comparisons | **16 / 24** | [Method](RASTER.md) and [per-image results](results/raster.tsv) |
| SingleStepTests SM83 v1 | **499,000 / 500,000** | [Failure example and totals](results/cpu-vectors.txt) |
| Independent homebrew | **Passed** | [Unbricked gameplay and collision replay](HOMEBREW.md) |
| Native app | **Passed scripted checks** | [Packaged executable log](results/native.txt) |

The release workspace also passed formatting and Clippy with warnings treated as errors. Zero Rust tests were ignored. The main ROM, raster and CPU vector commands return failure status when run on the full sets above.

### Main ROM protocols

[The fetch script](../verify/fetch.sh) pins source revisions and verifies separately downloaded binaries and assets. [The runner](../verify/src/main.rs) uses a fresh machine for every file. One budget interval is 70,224 oscillator ticks, even when the LCD is disabled.

* Blargg receives 3,000 intervals. Results come from serial text, the cartridge RAM signature and result byte, or a stable console message in two successive observations when neither of the first two channels is available. The HALT test used that last path.
* Mooneye and SameSuite receive 900 intervals. The runner checks the six result registers at the software breakpoint. The selection targets DMG revisions A/B/C. Revision-specific tests for other models, manual tests and development experiments are outside this run. [SameSuite’s APU notes](https://github.com/LIJI32/SameSuite/blob/f15645fb049a47ea235f6d2c9a033e72d8087901/apu/README.md) identify two tests that work on pre-Color hardware. Other tests rely on Color PCM registers.
* Image comparisons use raw LCD shades before host palette selection or display effects. Every differing pixel counts.

### Unresolved results

**Blargg OAM timing.** The standalone `oam_bug/rom_singles/7-timing_effect.gb` timed out at PC $C45A. The combined `oam_bug.gb` completed all eight subtests at interval 1,186. The standalone ROM's [output routine](https://github.com/retrio/gb-test-roms/blob/c240dd7d700e5c0b00a7bbba52b53e4ee67b5f15/oam_bug/source/common/shell.s#L206-L225) appends text starting at $A004. A [diagnostic trace](results/oam-trace.txt) captured the pointer reaching $C000 after $BFFF. The code at $C3F2 overwrote $C000 with a terminator, then $C3FE wrote an ASCII space there. This is consistent with verbose output spilling into code in work RAM. The trace alone cannot establish that this is the only cause. The unmodified standalone ROM remains a failure.

**Mid-line LCD changes.** Separating the fetch stage from the final palette lookup, allowing the last pixels to drain after STAT and changing the tile and window fetch order improved exact matches from 1 to 16 in 24 checks. The palette regression now covers both the earlier dot 99 write and a change coincident with the fifth displayed pixel under fine scrolling. New checks cover a scroll write between bitplane reads and disabling the window while pixels remain queued. Eight [comparisons](results/raster.tsv) still fail, with 2 to 148 pixels differing per image. They involve changing LCD background enable, object enable and size, and window X or enable during a scanline. Correctness for arbitrary raster effects remains unverified.

**STOP.** All 1,000 failing [SM83 vectors](https://github.com/SingleStepTests/sm83/tree/f9c30210245dd691661db39f5ace022c465ecc2f/v1) belong to opcode $10. The vectors advance PC by one. In the harness with no pending interrupt, Afterglow consumes the padding byte and advances by two. This follows the ordinary two-byte interpretation described in [Pan Docs](https://github.com/gbdev/pandocs/blob/master/src/Reducing_Power_Consumption.md) and the [STOP behavior analysis](https://gist.github.com/SonoSooS/c0055300670d678b5ae8433e20bea595). Pending interrupt and wake-line branches have their own tests. The discrepancy remains recorded pending direct hardware confirmation. The vector harness checks registers, listed RAM bytes and machine-cycle bus operations on a flat 64 KiB bus. As specified by the [corpus documentation](https://github.com/SingleStepTests/sm83/blob/f9c30210245dd691661db39f5ace022c465ecc2f/README.MD), this comparison omits IME and IE. Interrupt behavior is exercised on the full bus elsewhere.

## Gameplay and desktop checks

[Starfall tests](../core/tests/gameplay.rs) verify the title frame checksum, start, steering, OAM movement, sound, score changes, lost lives, return to title and restart. A mid-note restore reproduces the same frame, audio samples and machine bytes. Rebuilding the game with RGBDS v0.8.0 produced byte-identical output. Its SHA-256 is `9d24548c7264cc01ac4b8330d1cd3577daf30d41d48710c7abb14015516c7411`.

I also built the independently authored [Unbricked tutorial game](HOMEBREW.md) and tested it with joypad input. The paddle moved to each edge and a brick disappeared. From the same machine state, holding Right returned the ball, while releasing all controls let it pass the paddle. The [replay log](results/homebrew.txt) records sprite positions, brick counts and frame checksums for both outcomes.

The [native driver](../desktop/src/capture.rs) runs the actual app in an isolated folder. It injects egui keyboard and dropped-file events, checks the game state, compares the written save file with the snapshot, steps, restores and verifies exact equality. After loading a file it sets a breakpoint at a predicted next PC and verifies execution stopped there. Page selection and palette changes are scripted directly. This checks the running app and rendered views without testing every mouse gesture, OS file dialog or physical input device.

| Player | Inspectors | Configuration |
| --- | --- | --- |
| [Title](screenshots/Player.png) | [CPU](screenshots/Debugger.png) · [Memory](screenshots/Memory.png) | [Library](screenshots/Library.png) |
| [Gameplay](screenshots/Gameplay.png) | [Tiles](screenshots/Video.png) · [Background](screenshots/Background.png) · [Sprites](screenshots/Sprites.png) | [Mappings](screenshots/Controls.png) |
| | [History](screenshots/History.png) · [Interrupts and sound](screenshots/Devices.png) | |

## Performance

Measurements used an Intel Core i5-6500 at 3.20 GHz, macOS 14.8.2 and Rust 1.100.1 in release mode. The nominal rate is 4,194,304 / 70,224 ≈ 59.7275 frames per second.

**Packaged app.** The [desktop run](results/native.txt) counted 478 LCD frames in 8.0028 seconds, **59.729 FPS**. The latest one-second interval showed 1.158 ms of core work per LCD frame. Audio was open with 41.98 ms queued at the sample point. This short measurement covers the Starfall title after startup. The visible counter uses a separate one-second window and can dip during transitions that switch the LCD off. No long-duration latency or speaker quality measurement was performed.

The [public release build](results/native-release.txt) repeated the desktop check after the compiler paths were remapped. Its executable hash and signing checks are in the [package log](results/package.txt).

**Unthrottled core.** Each [timing trial](results/performance.txt) executed 1,800 nominal intervals with audio generation and no rendering frontend. Runs alternated between cartridges. The count of completed LCD frames is slightly lower because software disables the LCD during initialization.

| Cartridge | Three runs in nominal frames/s | Median | Multiple of real time |
| --- | --- | ---: | ---: |
| Starfall | 868.44, 868.82, 883.24 | 868.82 | 14.55× |
| dmg-acid2 | 840.67, 882.97, 754.38 | 840.67 | 14.08× |

**Profiling and optimization.** A separate macOS [sample profile](results/profile.txt) collected 219 stacks with a requested 5 ms interval over two seconds. Pixel transfer led with 67 top-of-stack samples, followed by bus cycling with 54 and PPU dot advancement with 44. Compiled functions can include inlined work. Timings above exclude the sampled run.

A development comparison of six alternating pairs of 600-interval Starfall gameplay runs showed median throughput increasing from 708.19 to 811.63 frames/s after grouping audio ticks without oscillator transitions. Each pair ended with identical snapshots. The [paired measurements](results/optimization-gameplay.txt) are noisy and used an earlier graphics revision. [Isolated audio measurements](results/optimization-audio.txt) showed the trade-off. The four-channel case fell from 23.22 to 9.23 ns per machine cycle. A synthetic case with two wave transitions per machine cycle rose from 48.33 to 52.63 ns. The desktop also reuses audio buffers, skips identical LCD uploads when persistence is off and omits decoration hidden behind the screen.

## Reproduce

Run these commands from the source root. The [build guide](../README.md) covers prerequisites and native capture. The ROM fetcher needs Git, curl, tar, Make and a SHA-256 utility. Provide RGBDS v0.8.0 in PATH, or have a C++ toolchain and recent Bison available to build the pinned assembler. On Windows use a suitable POSIX environment for this shell script.

```sh
cargo test --locked --release --workspace
sh verify/fetch.sh target/roms
cargo run --locked --release -p verify -- suite target/roms > roms.tsv
```

Run the following separately to isolate the main failure or repeat the timing measurements.

```sh
cargo run --locked --release -p verify -- suite target/roms 7-timing_effect
cargo run --locked --release -p verify -- bench homebrew/Starfall.gb 1800
cargo run --locked --release -p verify -- bench target/roms/dmg-acid2/dmg-acid2.gb 1800
```

Follow [RTC3Test](RTC.md) and [Mealybug](RASTER.md) for the other ROM sets. For the separate vector corpus use a new checkout.

```sh
git clone https://github.com/SingleStepTests/sm83.git target/sm83
git -C target/sm83 checkout --detach f9c30210245dd691661db39f5ace022c465ecc2f
cargo run --locked --release -p afterglow-core --example cpu_vectors -- target/sm83/v1
```

Test inputs remain external. Mooneye, dmg-acid2, SameSuite, Mealybug, RTC3Test and SingleStepTests retain their upstream license terms. The public Blargg mirror provides diagnostic ROMs and source, but I did not find an explicit redistribution license there. I used the diagnostics locally and excluded all of their binaries and source from the deliverables.

## Remaining release checks

The supplied app is an x86_64 Mach-O bundle, locally ad hoc signed. Info.plist validation, strict code signature verification and the system-library dependency check passed. It lacks Apple notarization and an Apple Silicon binary. Windows and Linux builds, physical controller hot-plug and rumble, an actual link peer and long-duration audio drift have not been verified. Serial bit exchange is available in the core. The desktop has no cable or network peer interface.

The model targets monochrome DMG hardware. Analog output and rare timing interactions can differ from a physical console. Battery clock catch-up depends on the save's modification time and whole elapsed seconds. The tests do not establish commercial game compatibility, bitwise determinism across different CPU architectures or compatibility with other emulators' state formats.

## 0.2.0: Game Boy Color

The sections above describe 0.1.0 on original Game Boy hardware. For 0.2.0, all 77 Rust tests passed, including five new Color tests, and the native smoke check passed. In Color mode, Blargg `cpu_instrs`, `instr_timing`, `mem_timing-2` and `interrupt_time` passed. `cgb_sound` passed 7 of 12 tests; tests 8 to 12 failed. Two Color-enhanced commercial games were checked through their introductions only. The external ROM suites, CPU vectors and graphics checks reported above were not rerun.
