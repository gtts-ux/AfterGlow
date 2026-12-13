# Afterglow 0.4 · Settings and PXS

**13 December 2026**

Open **Settings** from the top bar or press **⌘,**. The game pauses while you make changes. Press **Escape** to return to the player. A game you paused yourself stays paused.

![Midnight, Sky icon, 240 FPS cap and 2× PXS](screenshots/Settings.png)

## Appearance and frame limit

Pick Graphite, Midnight, [Ember](screenshots/Ember.png) or [Paper](screenshots/Paper.png). The game palette is independent. Choose Lime, Mint, Sky, Iris, Rose, Coral or Honey for the header and the running app’s Dock icon. The signed Finder icon stays lime.

Drag the slider to select a whole number from 30 to 240 or click a preset. **Maximum FPS** caps how often the player redraws. **Emulation speed** still controls the speed of the game. With normal speed selected, Starfall produces about 59.73 frames per second. A lower cap skips some displayed frames. A higher cap can draw the same frame more than once. Actual redraw rates depend on the machine, window size and graphics system.

Settings save locally in `library.json`. **Restore defaults** resets these four choices to Graphite, Lime, 60 FPS and PXS Off. It keeps existing controls, saves, library entries and game display preferences.

## Pixel Expansion System

Select **2×** or **4×**, then hold the dog preview to see the [original](screenshots/Compare.png). Release to compare. The game keeps the same size on screen, so fixed display scale and PXS can be used together. For the clearest comparison use **Fit** or fullscreen.

| Image | Off | 2× | 4× |
| --- | --- | --- | --- |
| Preview | 16 × 16 | 32 × 32 | 64 × 64 |
| Game Boy and Game Boy Color | 160 × 144 | 320 × 288 | 640 × 576 |
| Game Boy Advance | 240 × 160 | 480 × 320 | 960 × 640 |

Each [2× pass](../desktop/src/pxs.rs) keeps the original pixels and fills horizontal and vertical gaps with the average of each pair of neighbors. At a four-way gap, it follows the diagonal with less color contrast if there is a clear difference. Nearby pixels help resolve checkerboard patterns. Otherwise the two diagonals share equal weight. The last row and column repeat their edge colors. A second pass gives 4×. The filter operates on the displayed frame only, after any LCD persistence and before the pixel grid.

[Starfall with 2× PXS](screenshots/PXS2.png) · [Starfall with 4× PXS](screenshots/PXS4.png) · [Compact window](screenshots/Compact.png)

## Edge style (0.4.1)

With 2× or 4× selected, choose **Smooth** (the blend above) or **Crisp**. Crisp keeps thin lines, lettering and single-pixel details sharper while still smoothing diagonals.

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
