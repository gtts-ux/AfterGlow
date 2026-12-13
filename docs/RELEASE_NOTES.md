Afterglow 0.4.4 adds **L and R shoulder buttons** for Game Boy Advance games.

## Download

- **Windows (64-bit):** `Afterglow-Windows-x64.zip`. Extract it and run `Afterglow.exe`. The app is unsigned: if Windows warns you, choose **More info**, then **Run anyway**.
- **Intel Mac:** `Afterglow-macOS-Intel.zip`. Extract it and open `Afterglow.app`. The app has no Apple notarization, so the first time you may need to right-click it and choose **Open**.

## New in 0.4.4

- **L and R** default to **A** and **S** on the keyboard, and to **LB/LT** and **RB/RT** on a controller.
- **Controls** lists both while a GBA game is loaded, so you can change them. Game Boy and Game Boy Color games have no L or R, so the rows are hidden for them.

## Limitations

- Game Boy Advance support is early: only a handful of games have been tried, and part of its sound is missing.
- Clean at 4× takes about 7 ms per GBA frame on the Intel Mac used for testing.
- Tested by hand on an Intel Mac only. The Windows build passes the automated tests but has not been tried by hand.
- L and R have not been tried with a physical controller.

Checksums are in `SHA256SUMS.txt`.
