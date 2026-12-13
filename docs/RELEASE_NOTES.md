Afterglow 0.5.0 adds **Detail** and **Adaptive Clarity** to the Pixel Expansion System, plus **rewind** and optional **run-ahead**.

## Downloads

- **Windows x64** — Extract `Afterglow-Windows-x64.zip` and open `Afterglow.exe`. The executable is unsigned.
- **Intel Mac** — Extract `Afterglow-macOS-Intel.zip` and open `Afterglow.app`. The bundle is ad hoc signed and has no Apple notarization.

Quit any older copy before opening this version. The archives include Starfall, an original Game Boy game. You can verify both downloads with `SHA256SUMS.txt`.

## Graphics

- Choose **Detail** in **Settings → Display → Edge style** to keep fine textures and thin strokes while smoothing diagonal edges at 2× or 4×. Try **Clean** for rounder sprite outlines.
- Choose **Adaptive** under **Clarity** to bring out faint shapes while limiting the effect on busy textures, highlights and shadows in Game Boy Color and Advance games.
- Clean now shares calculations across neighboring output pixels. Existing edge styles and saved choices stay in place.

## Gameplay

- Hold **R** to rewind. Choose 10, 30 or 60 seconds of history under **Settings → Gameplay**. Rewind restores game progress including battery saves. Choosing **Resume** in the Library keeps the current history.
- Enable **Run-ahead** to show the result of a button press up to two frames sooner when the game has input delay. It starts off. Input checks back off when a game shows no response. Pausing and debugging show the actual frame.
- The player limits catch-up work on slower computers to keep the picture updating.

## Library and save protection

- Afterglow leaves unreadable libraries untouched and uses temporary settings for the session. Libraries up to 32 MiB are supported.
- Failed cartridge loads keep the current game open. Afterglow rejects GBA battery files of unexpected length before loading them.

## Known limitations

GBA support remains experimental, with approximate timing and partial audio. Rewind is keyboard-only. Run-ahead uses extra CPU time and its effect on end-to-end input latency has not been measured. Manual checks were performed on an Intel Mac.

[Settings and PXS guide](https://github.com/gtts-ux/AfterGlow/blob/v0.5.0/docs/SETTINGS.md)
