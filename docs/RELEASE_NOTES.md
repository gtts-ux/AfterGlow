Afterglow 0.4.5 makes **PXS Clean** edges clearer.

## Download

- **Windows (64-bit):** `Afterglow-Windows-x64.zip`. Extract it and run `Afterglow.exe`. The app is unsigned: if Windows warns you, choose **More info**, then **Run anyway**.
- **Intel Mac:** `Afterglow-macOS-Intel.zip`. Extract it and open `Afterglow.app`. The app has no Apple notarization, so the first time you may need to right-click it and choose **Open**.

## New in 0.4.5

The **Clean** edge style has new rules, based on MMPX by Morgan McGuire and Mara Gagiu:

- Sloped lines step evenly and square corners stay square.
- Palette colors that look alike no longer blur into each other on Game Boy screens.
- Soft color shading is blended evenly instead of leaning to one side.

Smooth and Crisp are unchanged.

## Limitations

- Game Boy Advance support is early: only a handful of games have been tried, and part of its sound is missing.
- Clean at 4× takes about 6 ms per GBA frame on the 4-core Intel Mac used for testing, and longer on slower machines.
- Tested by hand on an Intel Mac only. The Windows build passes the automated tests but has not been tried by hand.
- L and R have not been tried with a physical controller.

Checksums are in `SHA256SUMS.txt`.
