# Mid-scanline graphics checks

The optional [Mealybug Tearoom Tests](https://github.com/mattcurrie/mealybug-tearoom-tests/tree/70e88fb90b59d19dfbb9c3ac36c64105202bb1f4) change LCD registers while the display is drawing a line. A one-dot difference in the effect of a register write can change just one pixel. This check is separate from the main ROM suite.

The runner uses all 24 images in `expected/DMG-blob` at the pinned revision. The other seven ROMs in the archive have no DMG reference at that revision. The [upstream instructions](https://github.com/mattcurrie/mealybug-tearoom-tests/blob/70e88fb90b59d19dfbb9c3ac36c64105202bb1f4/README.md#usage) describe these images as captures of the author's emulator. Agreement with them is useful evidence about timing. Hardware photos are available upstream for further investigation.

## Reproduce

From the Afterglow workspace, use a fresh directory for the [MIT-licensed inputs](https://github.com/mattcurrie/mealybug-tearoom-tests/blob/70e88fb90b59d19dfbb9c3ac36c64105202bb1f4/LICENSE). The prebuilt ROM archive is part of the checkout. Its SHA-256 digest in the recorded run was `e2fa6ca96ad48bd64d7297fda042db04c15117a730da3bbd590f139e89b150bd`.

```sh
git clone https://github.com/mattcurrie/mealybug-tearoom-tests.git target/mealybug
git -C target/mealybug checkout --detach 70e88fb90b59d19dfbb9c3ac36c64105202bb1f4
unzip -q target/mealybug/mealybug-tearoom-tests.zip -d target/mealybug
cargo run --release --locked -p verify -- raster target/mealybug > raster.tsv
```

The runner starts each ROM in a fresh machine and stops just before the first `LD B,B` software breakpoint. It maps the four raw LCD shades to 255, 170, 85 and 0, expands the packed grayscale PNG to eight bits per pixel and counts unequal pixels across the entire 160 × 144 image. Display effects and palette preferences have no influence. Each ROM has a budget of 240 intervals of 70,224 clocks. The reported frame is the one-based interval containing the breakpoint.

Inspect the [recorded results](results/raster.tsv) for each file's differing pixel count and breakpoint address. Even a single differing pixel, a missing ROM or a timeout causes a failure and an overall exit status of 1. A filename substring after the directory limits the run, for example `raster target/mealybug m3_bgp_change`.
