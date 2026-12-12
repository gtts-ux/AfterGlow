# Afterglow

A native Rust emulator for the Game Boy, Game Boy Color and (early) Game Boy Advance. It opens directly into **Starfall**, an original 32 KiB game with source included. No ROM download or boot image is needed.

[Download for Intel Mac](https://github.com/gtts-ux/AfterGlow/releases/download/v0.3.0/Afterglow-macOS-Intel.zip) · [Download for Windows](https://github.com/gtts-ux/AfterGlow/releases/download/v0.3.0/Afterglow-Windows-x64.zip) · [Release notes and checksums](https://github.com/gtts-ux/AfterGlow/releases/tag/v0.3.0)

![Afterglow running Starfall](docs/screenshots/Player.png)

[Verification report](docs/REPORT.md) · [Architecture and acceptance criteria](docs/ARCHITECTURE.md) · [Game source](homebrew/starfall.asm) · [License notices](THIRD_PARTY.txt)

## Game Boy Advance (early)

Open a `.gba` cartridge to run it on Afterglow's own GBA core. No BIOS file is needed. **S** and **A** are the L and R shoulder buttons. Battery saves and save states work; only the two DirectSound channels are audible (the four Game Boy style channels are silent), there is no cartridge clock, and the debugger does not cover GBA games. Timing is approximate and only a handful of games have been tried.

## Play

On 64-bit Windows, extract **Afterglow-Windows-x64.zip** and run **Afterglow.exe**. It is unsigned, so Windows may ask you to confirm. On an Intel Mac, extract **Afterglow-macOS-Intel.zip** and open **Afterglow.app**. The app is self-contained and can also be copied into Applications. The bundle is ad hoc signed locally and has no Apple notarization. If your system requires a different build, use the source instructions below.

Press **Enter** or **X**. Use **Left** and **Right** to steer the boat under the falling stars. Each catch scores a point. Three misses return you to the title. The game runs on the same emulated CPU, LCD, audio circuit and joypad used for external cartridges.

Use **Open ROM** or drag a local file into the window. The library stores file paths and lets you search names, mark favorites and filter by battery support. Removing an entry leaves the file and saves intact. Library and Controls suspend play. Returning to Player or Debugger continues from the current state unless you paused it.

The file picker accepts uncompressed `.gb`, `.gbc`, `.gba` and `.bin` files. Use cartridges you have permission to run. Cartridges that declare Color support run in color; the rest run as on the original Game Boy. Color support is new: its sound follows original Game Boy behavior, the debugger’s graphics views stay monochrome, and the fast serial clock and infrared port are not emulated. Supported controllers include ROM only, fixed RAM, MBC1, MBC2, MBC3 with optional clock, and MBC5 with optional rumble. Unsupported mapper and size codes produce an error.

| Action | Default |
| --- | --- |
| Direction | Arrow keys or D-pad |
| A and B | X and Z |
| Start and Select | Enter and Backspace |
| Open and reset | Command–O and Command–R on macOS, Ctrl–O and Ctrl–R elsewhere |
| Pause or resume | Space |
| Fast-forward | Hold Tab for 4× or toggle the double arrow |
| Save and restore state | F5 and F8, using the slot on the bottom bar |
| Step | F10 |
| Fullscreen | F11 or double-click the game image |
| Exit fullscreen, cancel a binding or return to Player | Escape |

Use **Controls** to reassign keys, buttons, sticks and triggers. Choosing a key already in use swaps the two bindings. The first compatible SDL game controller is used. On Macs with media keys, the function shortcuts may require Fn.

**Fit** fills the available stage while keeping the LCD aspect ratio. Fixed 1× to 4× scales are capped by the available space. Fullscreen always fits. Pixel grid appears from 2× and LCD persistence blends the previous displayed image. Choose a palette, speed or sound level independently. FPS counts emulated LCD frames. The adjacent time is host CPU work per LCD frame, averaged over the latest measurement interval.

## Inspect a running game

Open **Debugger**. Pause with Space or use **Step**. Each step executes one instruction, interrupt service or idle cycle if the processor is asleep. Select a disassembly line to toggle a breakpoint or enter a hexadecimal PC and click **Add**. A blank field selects the current PC. Breakpoints apply across banks. Resume steps past the current stop before checking for another hit.

* **Memory** shows 256 bytes per page. Select a byte or enter an address and value in hex. **Write byte** pauses execution. Writes to cartridge control addresses switch banks. I/O writes can change device state.
* **Video** shows all 384 tiles, the selected 256 × 256 background map and the 40 OAM objects. Hover for tile and map addresses. Select a sprite for its flags and coordinates.
* **I/O** shows interrupt lines, timer, serial and DMA registers, audio levels, queue length and performance counters.
* **History** retains the last 256 instructions recorded while the debugger is open, a breakpoint is installed or you step. It captures the bytes at execution time.

![Afterglow debugger](docs/screenshots/Debugger.png)

## Build from source

Run commands in this folder. Install a recent stable Rust toolchain with Cargo, CMake and a native C/C++ toolchain. The verified build used Rust 1.100.1, x86_64 macOS 14.8.2 and the locked dependencies. Cargo builds SDL2 from source. Building for the first time requires access to the dependency registry.

| Target | Build environment |
| --- | --- |
| macOS | Xcode Command Line Tools, CMake. The packaging script also uses iconutil, plutil, otool and codesign. |
| Windows | Rust MSVC toolchain, Visual Studio Build Tools with Desktop development with C++, Windows SDK and CMake in PATH. Use a developer terminal. |
| Linux | C/C++ compiler, CMake, pkg-config, X11 or Wayland, OpenGL, audio and input development libraries. On Debian family systems, common packages include build-essential, cmake, pkg-config, libx11-dev, libxi-dev, libxrandr-dev, libxcursor-dev, libxinerama-dev, libxkbcommon-dev, libwayland-dev, libgl1-mesa-dev, libasound2-dev and libudev-dev. A desktop file portal is used by the file picker. |

```sh
cargo build --release --locked --workspace
cargo run --release --locked -p afterglow
cargo run --release --locked -p afterglow -- homebrew/Starfall.gb
```

The executable is `target/release/afterglow` or `target\release\afterglow.exe` with the default Cargo target directory. GitHub Actions tests and builds on Windows; the Windows app has not been tried by hand. The Linux build has not been verified. To build a macOS application for your host architecture, run the following in a fresh destination.

```sh
scripts/package-macos.sh dist/Afterglow.app
open dist/Afterglow.app
```

For the public build, Rust’s `--remap-path-prefix` flag replaces local paths to the Cargo registry and build folder in compiler diagnostics, and the C compiler’s `-ffile-prefix-map` option does the same for the bundled SDL sources. The [package checks](docs/results/package.txt) include the executable’s SHA-256. The release’s `SHA256SUMS.txt` covers the two downloadable ZIP files.

For the core alone use `cargo test --locked --release -p afterglow-core`. Regenerating the included game is optional. With RGBDS v0.8.0 in PATH, `sh homebrew/build.sh` compiles the original Rust tile generator and assembles the cartridge. The homebrew deliberately omits proprietary logo data and targets direct entry at address $0100.

## Storage

| Platform | Default folder |
| --- | --- |
| macOS | `~/Library/Application Support/io.Afterglow.Afterglow` |
| Windows | `%LOCALAPPDATA%\Afterglow\Afterglow\data` |
| Linux | `$XDG_DATA_HOME/afterglow` or `~/.local/share/afterglow` |

Set `AFTERGLOW_HOME` to choose another folder. Back up this folder before moving between versions. The app stores the library and preferences in `library.json`. Saves are keyed by ROM CRC32. Battery data goes to `<crc>.sav` every five seconds, when switching cartridges and at normal shutdown. MBC3 clock data adds a 13-byte extension. Elapsed offline seconds come from the file modification time. Clock progression during play follows emulated time, including pause and speed controls.

Each cartridge has nine `<crc>-<slot>.ags` snapshots. Restoring one also rewinds cartridge RAM and clock state. Subsequent automatic saves will persist that RAM. Snapshot compatibility is specific to this build. No cloud synchronization is performed.

## Verify

```sh
cargo fmt --all -- --check
cargo clippy --locked --release --workspace --all-targets -- -D warnings
cargo test --locked --release --workspace
cargo run --locked --release -p verify -- bench homebrew/Starfall.gb 1800
cargo run --locked --release -p verify -- screen homebrew/Starfall.gb 60 title.png
cargo run --locked --release -p afterglow -- --smoke target/native-run
```

Use a new empty smoke directory on a graphical desktop. The smoke run drives keyboard and file-drop events, saves and reloads a state, checks a breakpoint, captures window images and exits. It uses its own settings folder. [Full ROM suite instructions and actual failures](docs/REPORT.md) include external diagnostics, CPU vectors and additional graphics checks. None of those third-party ROMs is included.
