# Gameplay benchmarks

[Back to osu-rs](../../README.md) · [Run the benchmark](../../tools/bench/README.md#match-the-presentation-path)

## Windows

We ran muted autoplay on *Gaster Blaster* at 1920×1080 borderless with a 1,000 FPS cap, alternating which client went first. Each run lasted 60 seconds. The table shows the median of each client's eight runs (lower is better). The monitor refreshed at 280 Hz.

<p align="center">
  <picture>
    <source media="(max-width: 700px) and (prefers-color-scheme: dark)" srcset="bench-dark-narrow.svg">
    <source media="(max-width: 700px)" srcset="bench-light-narrow.svg">
    <source media="(prefers-color-scheme: dark)" srcset="bench-dark.svg">
    <img alt="Frame timing, CPU use and memory for osu-rs and osu!lazer. The table below gives the measurements." src="bench-light.svg" width="100%">
  </picture>
</p>

| During gameplay (lower is better) | osu-rs | osu!lazer |
| --- | ---: | ---: |
| Present → display (P99) | 8.81 ms | 8.90 ms |
| Frame submission interval (P99) | 1.69 ms | 1.52 ms |
| Tail frame interval (P99.9) | 2.08 ms | 1.98 ms |
| Worst 0.1% frame gap (mean) | 2.42 ms | 2.41 ms |
| CPU consumption (% of one logical core) | 55.5% | 170.0% |
| Memory consumption (working set) | 194.4 MiB | 882.5 MiB |

In a typical run, 99.9% of frames arrived within 2.08 ms of the previous submission for osu-rs and 1.98 ms for lazer, with zero late frames (> 1.5 refreshes) on either client. The test didn't measure how long it took a keypress to appear on screen or produce a hitsound.

### Limits of the comparison

- These results cover one map on one PC. The harness requested DX12 for osu-rs. PresentMon confirmed the presentation mode but couldn't identify the Direct3D version independently.
- osu-rs opened the map directly with the Argon skin. Lazer went through its menus, and the test didn't verify its skin. This can affect memory use.
- The clients handled muting differently, and the measured sections of the map could differ by a few seconds.

Tested December 13, 2026 on Windows 11 with a Ryzen 5 5600X, GeForce RTX 2060, PresentMon 2.6.1, [osu-rs build revision](https://github.com/nevihub/osu-rs/commit/4e4c0c19d74b0f3e6045420389f5c1a40b7d12c2), [benchmark harness](https://github.com/nevihub/osu-rs/commit/1caf166134917c8f93a18e0b603f83690569fa5f) and osu!lazer 2026.1204.0-tachyon. [All 16 runs](windows-1000.json) · [Run the same benchmark](../../tools/bench/README.md#match-the-presentation-path).

The [earlier fullscreen runs](windows-exclusive-1000.json) used different presentation modes. osu-rs got exclusive fullscreen while Windows composited lazer. We kept those results separate.

## macOS gameplay

On an Apple M4 in a 960 × 540 window, two 30-second muted plays at the 1,000 FPS cap averaged 949 and 973 frame starts per second. These are in-app timings from a 60 Hz desktop. See the [Mac timer comparison and remaining stalls](../../tools/bench/macos/README.md#gameplay-timer-on-apple-m4) and the [Linux benchmark instructions](../../tools/bench/linux/README.md).
