Afterglow 0.4.6 makes **PXS Clean** round curves while keeping straight shapes square.

## Download

- **Windows (64-bit):** `Afterglow-Windows-x64.zip`. Extract it and run `Afterglow.exe`. The app is unsigned: if Windows warns you, choose **More info**, then **Run anyway**.
- **Intel Mac:** `Afterglow-macOS-Intel.zip`. Extract it and open `Afterglow.app`. The app has no Apple notarization, so the first time you may need to right-click it and choose **Open**.

## New in 0.4.6

The **Clean** edge style now chooses when to round a corner:

- Small dots, curves and uneven slopes are rounded again.
- Letters, boxes, bars and other straight edges stay square.

Smooth and Crisp are unchanged.

## Limitations

- Game Boy Advance support is early: only a handful of games have been tried, and part of its sound is missing.
- Clean at 4× takes about 6 ms per GBA frame on the 4-core Intel Mac used for testing, and longer on slower machines.
- Tested by hand on an Intel Mac only. The Windows build passes the automated tests but has not been tried by hand.
- L and R have not been tried with a physical controller.

Checksums are in `SHA256SUMS.txt`.
