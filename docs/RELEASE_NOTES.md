Afterglow now runs **Game Boy Advance** games on its own emulator core, and there is a **Windows** download.

## Download

- **Windows (64-bit):** `Afterglow-Windows-x64.zip`. Extract it and run `Afterglow.exe`. The app is unsigned: if Windows warns you, choose **More info**, then **Run anyway**.
- **Intel Mac:** `Afterglow-macOS-Intel.zip`. Extract it and open `Afterglow.app`. The app has no Apple notarization, so the first time you may need to right-click it and choose **Open**.

## New in 0.3.0

- Game Boy Advance cartridges (`.gba`), with no BIOS file needed. **S** and **A** are L and R.
- GBA battery saves and save states.
- A first Windows build.
- The library stays responsive with thousands of games.

## Limitations

- GBA support is early. Only a handful of games have been tried and timing is approximate.
- GBA sound covers the two DirectSound channels; the four Game Boy style channels are silent.
- No GBA cartridge clock, controller L and R buttons or GBA debugger.
- The Windows app passes the automated tests but has not been tried by hand.

Checksums are in `SHA256SUMS.txt`.
