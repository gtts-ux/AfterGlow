# MBC3 clock verification

The independent RTC3Test v004 ROM reported **23 of 23 passing** on the Intel macOS host with the release build on 12 December 2026. These results are separate from the main compatibility suite.

## Reproduce

Download `rtc3test.gb` from the [v004 release](https://github.com/aaaaaa123456789/rtc3test/releases/tag/v004). The author publishes the [test source and license](https://github.com/aaaaaa123456789/rtc3test/tree/v004) under the Unlicense. The ROM stays outside the project. Its size is 32,768 bytes and its SHA-256 is `a271013fb37ea1d927b854798401320b220d57abb3ca77f3d318ceb8a9def30d`.

From the workspace root, run the following command with the path to the downloaded release.

```sh
cargo run --release --locked -p afterglow-core --example rtc -- /path/to/rtc3test.gb
```

The [runner](../core/examples/rtc.rs) checks the ROM revision, cold-starts each menu, waits 45 frame intervals, presses Down zero, one or two times, then presses A for five frame intervals. Each Down press lasts four frame intervals followed by four released. The runner gives each menu 2,200 more intervals at 70,224 clocks each. The only input to game code is joypad state.

The ROM writes its own results in the background tilemap. The runner reads the active map, decodes its character and color codes, and prints each screen. It requires the expected heading, a completed menu, all expected green results, zero red results and an unlocked CPU. A failed menu causes a nonzero exit after all menus run. The [test descriptions](https://github.com/aaaaaa123456789/rtc3test/blob/v004/tests.md) define the expected behavior and tolerances.

## Recorded outcomes

| Menu | Green results | Observations |
| --- | ---: | --- |
| Basic tests | 8/8 | Measured tick 1,000.0 ms. Clock enable, halt, register writes, increment, rollover, overflow and sticky carry passed. |
| Range tests | 7/7 | Bit masks, invalid values and binary wrap without carry passed. |
| Sub-second writes | 8/8 | All timing checks fell inside the ROM's tolerances. |

| Sub-second case | Displayed time |
| --- | ---: |
| RTCS/500 | 1,000.0 ms |
| RTCS/900 | 1,000.0 ms |
| RTCM/50 | 50.0 ms |
| RTCM/600 | 600.0 ms |
| RTCH/200 | 200.0 ms |
| RTCDL/800 | 800.0 ms |
| RTCDH/300 | 300.0 ms |
| RTC off/400 | 400.0 ms |

The measurements compare the cartridge clock against the simulated console timer. They establish the in-session counter behavior exercised by the ROM. They do not measure host clock drift, battery retention across a physical power cycle or elapsed time while the desktop application is closed.
