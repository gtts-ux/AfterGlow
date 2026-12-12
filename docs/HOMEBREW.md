# Independent gameplay check

The [Unbricked bricks chapter](https://github.com/gbdev/gb-asm-tutorial/tree/702fe91e997a1a1defd5d1ab0333f4cb300add85/unbricked/bricks) from the GB ASM tutorial passed an input-driven run on the Intel Mac on 12 December 2026. Its [MIT license](https://github.com/gbdev/gb-asm-tutorial/blob/702fe91e997a1a1defd5d1ab0333f4cb300add85/LICENSE) covers the tutorial. The [hardware include](https://github.com/gbdev/gb-asm-tutorial/blob/702fe91e997a1a1defd5d1ab0333f4cb300add85/unbricked/bricks/hardware.inc) carries a CC0 dedication. The third-party game and ROM remain outside the distribution.

The [runner](../core/examples/homebrew.rs) supplies only joypad inputs. Its checks follow the [game's movement and collision logic](https://github.com/gbdev/gb-asm-tutorial/blob/702fe91e997a1a1defd5d1ab0333f4cb300add85/unbricked/bricks/main.asm). Each interval is 70,224 clocks. Coordinates are raw sprite attributes in OAM.

* After 12 intervals the paddle started at X 24. Holding Right for 16 moved it to 40. Holding Left for 37 stopped it at the left boundary of 16. The background map lost two brick tiles, equivalent to one whole brick.
* At interval 65 the runner cloned the machine. At interval 120 the branch holding Right had returned the ball, with ball Y 142 and upward momentum. The branch with no buttons held had missed, with ball Y 146 and downward momentum. Both reported ball X 64. The LCD buffers differed.
* Continuing Right until interval 160 stopped the paddle at X 104. The CPU stayed unlocked. The [recorded output](results/homebrew.txt) includes the observed frame hashes. They serve as diagnostics and are not an independent hardware reference.

## Reproduce

From the workspace root with RGBDS v0.8.0 in PATH, use a fresh checkout. The unmodified upstream build produced a 32,768-byte ROM with SHA-256 `c235cb25c228259c80d2c2930cdefc2c22abd48a1e9affeedeabc5e3e570fb85`.

```sh
git clone https://github.com/gbdev/gb-asm-tutorial.git target/gb-asm-tutorial
git -C target/gb-asm-tutorial checkout --detach 702fe91e997a1a1defd5d1ab0333f4cb300add85
(cd target/gb-asm-tutorial/unbricked/bricks && sh build.sh)
cargo run --release --locked -p afterglow-core --example homebrew -- target/gb-asm-tutorial/unbricked/bricks/unbricked.gb
```
