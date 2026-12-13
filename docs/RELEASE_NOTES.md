Afterglow 0.4.3 adds a **Settings** page, the **Pixel Expansion System (PXS)** and a faster player.

## Download

- **Windows (64-bit):** `Afterglow-Windows-x64.zip`. Extract it and run `Afterglow.exe`. The app is unsigned: if Windows warns you, choose **More info**, then **Run anyway**.
- **Intel Mac:** `Afterglow-macOS-Intel.zip`. Extract it and open `Afterglow.app`. The app has no Apple notarization, so the first time you may need to right-click it and choose **Open**.

## New since 0.3.0

- **Settings** (⌘, on Mac): Maximum FPS from 30 to 240, four interface styles and seven icon colors.
- **Pixel Expansion System:** draws the game at 2× or 4× its resolution by filling the gaps between pixels. Three edge styles:
  - **Smooth** blends neighboring colors.
  - **Crisp** keeps fine lines and lettering sharper.
  - **Clean** keeps outlines solid with no blurred ring and rounds corners evenly. Only soft shading is blended.
- **Faster player:** the screen no longer draws hidden layers behind the game, so large windows keep up with high frame-rate limits.

## Limitations

- Game Boy Advance support is early: only a handful of games have been tried, and part of its sound is missing.
- Clean at 4× takes about 7 ms per GBA frame on the Intel Mac used for testing.
- Tested by hand on an Intel Mac only. The Windows build passes the automated tests but has not been tried by hand.
- A saved Crisp choice from a 0.4 test build resets to Smooth once.

Checksums are in `SHA256SUMS.txt`.
