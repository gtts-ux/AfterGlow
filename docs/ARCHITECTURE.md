# Afterglow engineering plan

The workspace has an emulator library with no host input, display, or audio dependencies and a desktop shell. A separate command-line runner drives the same library for validation. The SM83 drives the bus one machine cycle at a time. Reads, writes and internal cycles advance DIV/TIMA, serial, DMA, PPU and APU on a common 4,194,304 Hz clock. The cartridge contains its controller, RAM and RTC. The host supplies elapsed offline time, button transitions, persistence and pacing. Save states serialize machine state separately from the immutable ROM. Debugger inspection must use side-effect-free reads.

## Acceptance criteria set before implementation

* All 256 primary and 256 CB byte values decoded, with illegal instructions handled explicitly. Verify arithmetic, flag preservation, branch timings, interrupts, HALT and STOP.
* Exercise every requested bank controller, persistence, tick boundaries, DMA, serial and joypad edges. Check graphics modes, sprites, window, palettes and audio channels. Require deterministic replay after state restore.
* Run release builds and all automated tests. Run external ROMs with bounded execution, known result protocols or pixel comparisons. Report each failure, timeout, untested case and source. No game-specific core paths.
* Measure throughput against 4,194,304 ticks per second and 70,224 ticks per frame (59.7275 Hz). Measure host pacing independently where possible.
* Inspect the running native application with an original or permissively licensed ROM. Exercise loading, input, state management, debugger, visual settings and playback. Ship build instructions and state which platforms were actually exercised.
* Release readiness requires successful verification of required features. Record known gaps even when the automated suite passes.

## Implementation

```text
   Desktop (egui + OpenGL)             Verification CLI
   input, pacing, persistence          clock budgets, CPU oracles, PNG
              |                                  |
              +-------------- Machine -----------+
                               |
                           SM83 CPU
                      read / write / idle
                               |
                         shared DMG bus
                    /     /    |     \      \
               timers   DMA   LCD    APU    cartridge
               serial         VRAM   wave   banks, SRAM
               joypad         OAM    RAM    clock
```

[Machine](../core/src/lib.rs) owns a CPU and bus. Only the desktop and verification programs read a host clock or file. The core has three runtime dependencies, for serialization and CRC32. All emulated hardware is implemented here. A fresh machine starts at $0100 with DMG post-boot registers and divider phase. The PPU reconstructs the tile banner from the cartridge's own header. This bypasses boot animation and boot ROM validation.

### CPU, interrupts and bus

[The interpreter](../core/src/cpu.rs) decomposes opcode fields into register indices, conditions and operation groups. CB operations handle register operands and the extra bus cycles of (HL) separately. The eleven unassigned primary bytes lock the CPU until reset. EI schedules an enable after the next instruction. Interrupt entry resolves the vector between stack writes so that a write to IE can affect entry. A pending interrupt can wake HALT with IME clear. The HALT bug suppresses the next opcode fetch increment. STOP tests the selected joypad lines and pending interrupts, resets DIV on deep stop, and leaves the cartridge clock running.

One call to `step` retires an instruction, services an interrupt or advances an idle machine cycle. [Bus](../core/src/bus.rs) advances four oscillator ticks per machine cycle. The timer evaluates gated divider falling edges and distinguishes the cancellable overflow cycle from the reload cycle. A TAC write samples the prior divider level. A DIV reset can also clock sound and serial. See [timer edge behavior](https://github.com/gbdev/pandocs/blob/master/src/Timer_Obscure_Behaviour.md).

Each DMA cycle transfers a byte into OAM after a startup delay, with source-page mirroring and bus conflicts. The CPU's 16-bit incrementer can cause OAM corruption during a scan. The bus treats the serial shift register as eight successive bit exchanges. The internal master samples a disconnected high input. `Bus::serial_clock` accepts a bit from an external clock master and returns the outgoing bit. Completed outgoing bytes are available in `serial_out`. A host must periodically drain output buffers. See [DMA timing](https://github.com/gbdev/pandocs/blob/master/src/OAM_DMA_Transfer.md).

| CPU range | Owner |
| --- | --- |
| 0000–7FFF | Cartridge ROM windows and mapper controls |
| 8000–9FFF | LCD VRAM |
| A000–BFFF | Cartridge RAM or selected clock register |
| C000–DFFF and E000–FDFF | 8 KiB work RAM and partial echo |
| FE00–FE9F, FEA0–FEFF | Sprite attributes and unusable area |
| FF00–FF7F | I/O registers |
| FF80–FFFE, FFFF | High RAM and interrupt enable |

### Video

[PPU](../core/src/ppu.rs) advances one dot at a time. A frame spans 154 lines of 456 dots, of which 144 lines generate 160 visible pixels each. The physical line, readable LY, mode, coincidence test and combined STAT interrupt line are distinct signals. At VBlank the completed drawing buffer becomes the display buffer.

OAM scan admits the first ten intersecting objects. Background and window fetching uses a tile index and two bitplane reads, with separate sampling of vertical scroll. An eight-pixel row drains while the next is fetched. Objects stall the fetcher and merge into a separate eight-pixel ring. Object priority resolves before comparison to the raw background index. The final palette lookup happens as the pixel reaches the LCD. The timing model allows a palette change to affect a pixel during the last few dots after HBlank has been signaled. A window disable takes effect at the next tile-map read while previously queued pixels remain available. [Raster tests](RASTER.md) measure the limits of these rules.

### Desktop display

The [display pipeline](../desktop/src/video.rs) accepts palette indices or RGB555 colors. It caches the last native frame, its dimensions, the LCD blanking state and the selected options. This lets a change in PXS update a paused frame and avoids reprocessing identical images at high refresh rates. A cartridge switch, reset or state load invalidates the cache.

LCD persistence blends the two latest distinct native images and settles on the next unchanged frame. [PXS](../desktop/src/pxs.rs) interpolates these colors. The optional pixel grid follows the original LCD spacing. The renderer uses nearest-neighbor sampling and preserves the original aspect ratio. The debugger, save states and the verification tool read the unfiltered data.

The [presentation clock](../desktop/src/pacing.rs) schedules window updates independently of emulated hardware. Short scheduling delays preserve the next deadline. Longer stalls start a new interval. The interface measures redraws independently of completed LCD frames. See the [display guide](SETTINGS.md) for measurements and examples.

### Audio and device output

[APU](../core/src/apu.rs) implements two pulse generators, channel 1 frequency sweep, the 32-sample wave channel and a configurable noise shift register. Divider edges drive length, sweep and envelope clocks. DAC enable, stereo routing and master gains set a piecewise constant signal. The integrator uses the ratio 375 / 32,768 for 48 kHz output from 4,194,304 Hz and carries any fractional sample across the boundary. A high-pass stage models output coupling. When no oscillator edge is due, one integration covers four ticks. The reference regression compares those batches to four individual ticks, including serialized state and samples.

[Desktop device code](../desktop/src/devices.rs) owns SDL on one worker thread. A bounded channel exchanges reusable stereo buffers. A 32-tap, 128-phase interpolator handles speed changes and adjusts the output rate by up to 0.5% for device clock drift. The core clock is unaffected. The backend prebuffers 24 ms and clears stale audio on long stalls. It polls the first recognized controller, applies axis hysteresis, maps inputs to a joypad mask and forwards the MBC5 rumble line on supported devices.

### Cartridges and persistence

[Cartridge](../core/src/cartridge.rs) validates bank sizes and caches two ROM offsets on each mapping change. MBC1 supports mode switching and a repeated-header heuristic for multicarts. MBC2 stores 512 four-bit cells. MBC3 separates the live clock, fractional ticks, latched registers and halt/carry flags. Larger MBC3 layouts use MBC30 bank limits. MBC5 uses a nine-bit ROM bank and handles the optional rumble bit separately from RAM selection. See the [clock tests](RTC.md).

[Storage](../desktop/src/storage.rs) writes a temporary file in the same folder, syncs its contents and renames it. A battery save is raw cartridge RAM followed, for clock cartridges, by `RTC1`, five live registers and a little-endian 32-bit fractional tick count. The desktop supplies whole offline seconds on load. The core itself never obtains wall time.

An `.ags` snapshot contains `AGDMG001`, a little-endian ROM CRC32, the serialized machine and a CRC32 over all preceding bytes. Restore checks size, checksums, register ranges, array indices, mapper consistency and oscillator counters before replacing the running machine. The active immutable ROM is reused. Device queues, previously delivered samples and serial output are outside the replay state. CRCs detect accidental corruption and identify cartridges, with a possible collision. Use trusted snapshots from the same build.

### Desktop scheduling and debugging

[The shell](../desktop/src/main.rs) accumulates a fractional clock budget using monotonic elapsed time and the speed multiplier. It carries instruction overshoot into the next update and caps catch-up at 100 ms of host time. This trades time after a host stall for responsiveness. Debug instrumentation is off during ordinary play. [Debugger](../desktop/src/debugger.rs) uses side-effect-free `peek` reads and keeps a bounded history with physical ROM bank, PC, bytes and timestamp. Explicit edits use `poke` with direct VRAM/OAM access and mapped register effects. The [disassembler](../core/src/disasm.rs) also works on captured bytes, so later memory edits cannot change past instructions.

[The verifier](../verify/src/main.rs) owns ROM-specific success protocols and budgets. It steps the same machine as the desktop. [The CPU vector adapter](../core/examples/cpu_vectors.rs) uses the interpreter with a separate flat bus as required by that corpus. No game identifiers or expected diagnostic signatures are used by the emulation core.
