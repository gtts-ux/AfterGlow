# Afterglow 0.8.0 · Settings and PXS

**13 December 2026**

Open **Settings** from the top bar or press **⌘,**. The game pauses while you make changes. Press **Escape** to return to the player. A game you paused yourself stays paused.

![Midnight, Sky icon, 240 FPS cap and 2× PXS](screenshots/Settings.png)

## Appearance and frame limit

Pick Graphite, Midnight, [Ember](screenshots/Ember.png) or [Paper](screenshots/Paper.png). The game palette is independent. Choose Lime, Mint, Sky, Iris, Rose, Coral or Honey for the header and the running app’s Dock icon. The signed Finder icon stays lime.

Drag the slider to select a whole number from 30 to 240 or click a preset. **Maximum FPS** caps how often the player redraws. **Emulation speed** still controls the speed of the game. With normal speed selected, Starfall produces about 59.73 frames per second. A lower cap skips some displayed frames. A higher cap can draw the same frame more than once. Actual redraw rates depend on the machine, window size and graphics system.

Settings save locally in `library.json`. **Restore defaults** selects Graphite, Lime and 60 FPS. It turns PXS off, selects Smooth, enables Clarity, sets rewind to 30 seconds and turns run-ahead off. It keeps existing controls, saves, library entries and game display preferences.

## Rewind and run-ahead (0.5.0)

Both are under **Gameplay** at the top of Settings.

**Rewind** lets you hold **R** while playing to go backwards at normal speed, and let go to carry on from there. Choose 10, 30 or 60 seconds of history, or Off. The default is 30 seconds. Choosing **Resume** in the Library keeps your rewind history. History stays in memory and starts over when you open a game, reset it or load a save state. Rewinding also takes back anything the game saved in that time. If R is bound to a game button, rewind is unavailable until you choose another key for that button. There is no controller button for rewind yet.

**Run-ahead** can show the result of a button press one or two frames sooner. It starts off. Choose **Up to 1** or **Up to 2** to set the maximum number of frames. Afterglow measures how quickly the game reacts and only skips as much delay as it finds. Games that respond immediately, like Starfall during play, keep their original timing.

If a button has no visible effect, Afterglow waits longer between checks and stops after 12 attempts in total. If the title screen used up the attempts, turn run-ahead off and back on during gameplay to retry. This keeps your rewind history.

Pausing, stepping, opening the debugger or fast-forwarding shows the actual game frame. Run-ahead needs extra CPU time, especially for Game Boy Advance games.

## Pixel Expansion System

Select **2×** or **4×**, then hold the dog preview to see the [original](screenshots/Compare.png). Release to compare. The game keeps the same size on screen, so fixed display scale and PXS can be used together. For the clearest comparison use **Fit** or fullscreen.

| Image | Off | 2× | 4× |
| --- | --- | --- | --- |
| Preview | 16 × 16 | 32 × 32 | 64 × 64 |
| Game Boy and Game Boy Color | 160 × 144 | 320 × 288 | 640 × 576 |
| Game Boy Advance | 240 × 160 | 480 × 320 | 960 × 640 |

Each [2× pass](../desktop/src/pxs.rs) keeps the original pixels and fills horizontal and vertical gaps with the average of each pair of neighbors. At a four-way gap, it follows the diagonal with less color contrast if there is a clear difference. Nearby pixels help resolve checkerboard patterns. Otherwise the two diagonals share equal weight. The last row and column repeat their edge colors. A second pass gives 4×. The filter operates on the displayed frame only, after any LCD persistence and before the pixel grid.

[Starfall with 2× PXS](screenshots/PXS2.png) · [Starfall with 4× PXS](screenshots/PXS4.png) · [Compact window](screenshots/Compact.png)

### Clarity

Under **Settings → Display → Pixel Expansion System**, select 2× or 4×. Clarity works with all three edge styles in Game Boy Color and Game Boy Advance games. The monochrome dog preview shows the edge style. Check Clarity in a color game.

- **Off** keeps the expanded image at its original contrast.
- **On** is the default. It boosts local contrast so distant shapes stand out. Existing settings keep their previous appearance.
- **Adaptive** reduces the boost on busy textures and high-contrast edges. It limits the brightness adjustment using the available range of all three channels, which keeps highlights and shadows from clipping. Try this if grass looks grainy or bright surfaces lose detail. It costs a little more CPU time than On.

Afterglow 0.5.0 speeds up Clean by sharing color calculations across each group of four output pixels and skipping outline rules when all four sides are soft. On x86-64, SSE2 instructions also speed up color differences and standard 4× Clarity. Other architectures use portable code.

## Edge styles

Choose **Detail** under **Settings → Display → Pixel Expansion System** and select 2× or 4×. Try **Adaptive** Clarity for textured color games. Hold the dog preview to compare the enlarged sprite with the original pixels. Smooth, Crisp and Clean keep their previous behavior.

Detail uses a single pass at either scale. It samples the native pixel and its eight neighbors. Similar colors blend gradually. At strong edges, the filter checks for a continuing diagonal before smoothing the corner, keeping isolated dots and straight strokes intact. At 4× the central 2 × 2 pixels retain the native color before Clarity, with one exception. On color screens an alternating low-contrast checkerboard confirmed by all eight neighbors is averaged to soften dithering. Distinct palette indices on the monochrome Game Boy remain separate during that check.

Detail can make textured surfaces and small lettering easier to distinguish. It can also leave more visible steps on curved sprites. Choose Clean for a rounder look.

[See Detail in the player](screenshots/Detail.png) · [See the same frame with Clean](screenshots/Clean.png)

**Smooth** uses the blend described above. **Crisp** keeps thin lines, lettering and single-pixel details sharper while still smoothing diagonals.

0.4.2 adds **Clean**. Smooth and Crisp put an in-between color along every strong edge, which reads as a ring around dark outlines. Clean blends only similar colors and otherwise copies a neighbor.

From 0.4.5 Clean follows the [MMPX](https://casual-effects.com/research/McGuire2021PixelArt/index.html) rules by Morgan McGuire and Mara Gagiu. Compared with the earlier rules it also draws 2:1 slopes, keeps square corners square, reconnects crossing lines and points the tips of small triangles. A rule may recolor part of an original pixel. On Game Boy screens Clean compares the four palette shades themselves, so shades that look alike, such as the DMG palette's two greens, keep a solid edge. Soft color shading on Game Boy Color and Advance is blended evenly around each pixel. Large frames are processed on up to four CPU cores.

From 0.4.6 Clean also rounds small dots, curves and uneven slopes, which MMPX alone leaves square. A corner rounds when both edges leaving it are one or two dots long, or when it is one step of an uneven slope. An edge running straight for three dots or more keeps its corner, so letters, boxes and bars stay sharp.

## Frame rate (0.4.1)

The player no longer draws hidden layers behind the game picture. Measured with Starfall and 4× PXS on the Retina Intel Mac used for development:

| Window (points) | FPS cap | 0.4.0 UI FPS | 0.4.1 UI FPS |
| --- | ---: | ---: | ---: |
| 1160 × 820 | 240 | 92.5 | 240.0 |
| 1760 × 1150 | 240 | 47.7 | 187.1 |
| 1760 × 1150 | 60 | 47.6 | 60.0 |

The figures below are from 0.4.0.

## Measured results

The packaged app ran Starfall at **59.746 game FPS** in the eight-second playback test. The shorter runs below used the same 1160 × 820 window and different PXS modes to exercise the controls. UI updates count application redraws. These figures do not measure physical monitor refresh or isolate the cost of each filter.

| FPS cap | PXS | UI updates/s | Game frames/s | Sample |
| ---: | --- | ---: | ---: | ---: |
| 60 | Off | 60.0 | 59.42 | 1.616 s |
| 240 | 2× | 109.6 | 59.44 | 1.615 s |
| 30 | 4× | 30.0 | 59.47 | 1.631 s |

All 97 Rust tests passed. Formatting and strict Clippy checks passed. The native tests exercised keyboard shortcuts, buttons, the slider, saved preferences, default restoration, pause and resume, file drop, save states and a debugger breakpoint. A pixel comparison checked the original dog while held and the expanded image after release. The player ran Starfall on the original Game Boy path. Paused test cartridges checked Game Boy Color and Advance texture sizes. Those tests cover the renderer only.

The [diagnostic run](results/0.4.0-roms.tsv) passed **132 of 138** checks. Rebuilding the local v0.3.0 tag and running the same tests produced byte-for-byte identical output. All six failures are in the sprite memory corruption suite, including its combined test. Those cartridges set the Color flag, so the current emulator selects Color mode, where it skips the original Game Boy corruption behavior. The [older report](REPORT.md) records the earlier monochrome-only run. These figures describe individual diagnostics and cannot predict commercial game compatibility.

See the [verification log](results/0.4.0.txt) for timings, hashes and signing checks. This build was tested on Intel macOS only. The bundle is ad hoc signed locally and has no Apple notarization. Game Boy Advance support remains experimental. See the [build guide](../README.md) for reproduction steps and platform limitations.

## Library shelf

The library shows your games as disks in a row, with the chosen one large in the middle. Use ← and →, the arrows, the scroll wheel or a click to move along it; Page Up, Page Down, Home and End jump further. Click the large disk or press Space to turn it over and see the console, size, cartridge type, save support and ID, with Play, Favorite and Remove. Enter plays and F marks a favorite. Search and the All, Favorites, GB, GBC, GBA and Battery filters narrow the row.

Cartridge files carry no icon. Each picture is captured by running the game silently from the start for about half a minute of game time, which takes a few seconds, and is kept in the `art` folder beside the library. It is usually the title screen, but some games give a menu or a logo. Delete a picture from that folder to have it made again.

## Wheel and pedals (Windows only)

Open **Controls → Wheel**. Set up the wheel base in the maker's software first (Moza Pit House for Moza), then start Afterglow. For each of Steering, Gas and Brake, press **Set**, move only that control, and press **Done**: press a pedal fully, or turn the wheel right about a quarter turn from center. The bar shows what Afterglow reads.

- **Invert** reverses that control, if it works the wrong way round.
- **Steering lock** is how far the wheel turns from full left to full right in the game, from 90 to 1800 degrees. At 180, a quarter turn each way is full steering.
- **Wheel rotation** must match the rotation set in Pit House (or your wheel's software), so that the lock is measured in real degrees. A lock larger than the rotation cannot reach full steering.

Games on these consoles only know whether a button is pressed. A half-turned wheel or half-pressed pedal therefore holds its button half of the time, in short pulses. Steering presses Left or Right, gas presses A and brake presses B, in every game. There is no force feedback. Wheel buttons are not used; keep the keyboard or a gamepad for Start and Select.
