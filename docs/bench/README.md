# Gameplay benchmarks

[Back to osu-rs](../../README.md) · [1,000 FPS](#1000-fps) · [macOS](#macos-gameplay)

[Fresh Pure vs lazer comparison and all eight rounds](#matched-borderless-runs)

## Pure playtest

On December 25, 2026, [Pure f10e239e](https://github.com/nevihub/osu-rs/commit/f10e239eb2) logged **21,017 frames in 21.030 seconds** across six short plays on Windows (RTX 2060, DX12 Immediate, 280 Hz monitor). That works out to **999.4 FPS** and **44.4% of one logical core** across active play. The highest sampled working set was **274.0 MiB**.

<picture>
  <source media="(max-width: 700px) and (prefers-color-scheme: dark)" srcset="pure-dark-narrow.svg">
  <source media="(max-width: 700px)" srcset="pure-light-narrow.svg">
  <source media="(prefers-color-scheme: dark)" srcset="pure-dark.svg">
  <img src="pure-light.svg" alt="Pure averaged 999.4 FPS and 44.4% of one core. Peak working set was 274 MiB. P99 frame intervals ranged from 1.151 to 1.343 ms." width="100%">
</picture>

| Play | Seconds | Frames | P99 interval (ms) | Peak working set (MiB) |
| --- | ---: | ---: | ---: | ---: |
| 1 | 3.225 | 3,221 | 1.343 | 255.0 |
| 2 | 5.827 | 5,825 | 1.151 | 272.1 |
| 3 | 2.026 | 2,022 | 1.215 | 274.0 |
| 4 | 1.267 | 1,266 | 1.279 | 262.5 |
| 5 | 3.178 | 3,178 | 1.279 | 270.2 |
| 6 | 5.506 | 5,505 | 1.279 | 272.2 |

[Download the six samples](pure-20261225.json). Divide total frames and total CPU milliseconds by total wall milliseconds, then multiply by 1,000 for FPS or 100 for CPU percent. Intervals come from the game’s frame loop. This short session has no lazer control and cannot establish sustained performance or input latency.

## Windows

For the closest comparison, start with the [matched 1,000 FPS runs](#matched-borderless-runs). The uncapped and limiter sweep results predate Pure.

We played *Gaster Blaster* on autoplay at 1920×1080 on a 280 Hz display. The PC ran Windows 11 with a Ryzen 5 5600X and a GeForce RTX 2060.

### Uncapped gameplay · December 14, 2026

osu-rs submitted more frames in all eight rounds. **The fullscreen modes differed.** osu-rs used exclusive fullscreen with Vulkan. Windows composited osu!lazer. For a comparison with the same display mode, see the [borderless results](#matched-borderless-runs).

<p align="center">
  <picture>
    <source media="(max-width: 700px) and (prefers-color-scheme: dark)" srcset="bench-dark-narrow.svg">
    <source media="(max-width: 700px)" srcset="bench-light-narrow.svg">
    <source media="(prefers-color-scheme: dark)" srcset="bench-dark.svg">
    <img alt="Windows at 1080p with both frame caps lifted. osu-rs ran in exclusive fullscreen and Windows composited lazer. The table below gives the measurements." src="bench-light.svg" width="100%">
  </picture>
</p>

Each client ran for 60 seconds per round. We alternated which went first. These are the medians of the eight runs per client.

| Measurement | osu-rs | osu!lazer |
| --- | ---: | ---: |
| Average FPS | 2,756 | 2,140 |
| 1% low FPS | 1,684 | 694 |
| Frame gap (P99) | 0.520 ms | 1.294 ms |
| Frame gap (P99.9) | 0.702 ms | 1.578 ms |
| CPU use (one logical core = 100%) | 100.4% | 231.3% |
| Peak memory (working set) | 209 MiB | 898 MiB |

FPS counts frames submitted to Windows. The monitor still refreshed at 280 Hz. Neither test measured the delay from a tap to a pixel or a hitsound.

<details>
<summary>How we lifted the cap and checked the numbers</summary>

A test launcher ran osu!lazer 2026.1204.0-tachyon with the framework’s `AllowBenchmarkUnlimitedFrames` switch enabled. We checked that both the draw and update limits were lifted in each run. Normal gameplay has a 1,000 FPS ceiling. The osu-rs build tested the Vulkan change merged in [1f36bc6b](https://github.com/nevihub/osu-rs/commit/1f36bc6ba40b81e164a56d0f0424f5aa097d4f3b). It used MathiTuna. We couldn’t verify lazer’s skin.

We checked 2,329,937 frame records against the measured processes and time windows. PresentMon reported one presentation mode per client and no lost events. It gave a zero swap-chain address for osu-rs, so we could not verify the swap chain’s identity. CPU use and memory came from process samples taken once a second.

For each run, we calculated 1% low FPS by averaging the longest 1% of frame gaps, rounding the number of gaps up, then dividing 1,000 by that average in milliseconds. The single longest gap across all eight runs was 3.37 ms for osu-rs and 16.83 ms for lazer.

[All 16 uncapped runs](windows-unlimited.json) · [Rebuild the charts](../../tools/bench/README.md#rebuild-the-readme-graphics)

</details>

### 1,000 FPS

**December 14** · We tried the new Windows frame limiter in two short DX12 borderless runs. The comparison stopped when lazer launched, so we have results for osu-rs alone.

| osu-rs | Average FPS | CPU use | P99 gap | P99.9 gap |
| --- | ---: | ---: | ---: | ---: |
| 15 seconds | 992.9 | 38.6% | 1.611 ms | 2.246 ms |
| 25 seconds | 992.5 | 41.6% | 1.617 ms | 2.162 ms |

Both used the new default of zero microseconds of busy waiting. The [six recorded osu-rs runs](windows-1000-sweep.csv) also include Vulkan and two other wait times. CPU percentages use one logical core as 100%.

### Matched borderless runs

**December 25, 2026** · Pure and lazer alternated starting order over eight rounds of 60 seconds each. PresentMon recorded Hardware Composed: Independent Flip throughout all 16 measured windows. Each table value is the median of eight runs. Both clients ran close to the 1,000 FPS cap, so this test cannot tell us how fast either client could run uncapped.

<p align="center">
  <picture>
    <source media="(max-width: 700px) and (prefers-color-scheme: dark)" srcset="bench-1000-dark-narrow.svg">
    <source media="(max-width: 700px)" srcset="bench-1000-light-narrow.svg">
    <source media="(prefers-color-scheme: dark)" srcset="bench-1000-dark.svg">
    <img alt="Frame timing, CPU use and memory for Pure and osu!lazer. The table below gives the measurements." src="bench-1000-light.svg" width="100%">
  </picture>
</p>

| Measurement | osu-pure | osu!lazer |
| --- | ---: | ---: |
| Average FPS | 1,000.0 | 994.9 |
| Present → display (P99) | 0.72 ms | 1.61 ms |
| Frame submission interval (P99) | 1.13 ms | 1.44 ms |
| Tail frame interval (P99.9) | 1.38 ms | 1.98 ms |
| Worst 0.1% frame gap (mean) | 1.47 ms | 2.41 ms |
| CPU consumption (% of one logical core) | 42.6% | 168.3% |
| Memory consumption (working set) | 185.5 MiB | 886.8 MiB |

Pure had a shorter P99 frame gap in all eight rounds. PresentMon measures presentation timing. These results do not measure tap-to-pixel or hitsound latency.

<details>
<summary>Test setup and limits</summary>

- These results cover one map on one PC. The harness requested DX12 for Pure. PresentMon confirmed the presentation mode but couldn't identify the Direct3D version independently.
- Pure requested Argon in temporary settings and opened the map directly. Lazer went through its menus, and the test didn't verify its skin. This can affect memory use.
- The clients handled muting differently, and the measured sections of the map could differ by a few seconds.

We used PresentMon 2.6.1, [Pure f10e239e](https://github.com/nevihub/osu-rs/commit/f10e239eb2) and portable osu!lazer 2026.1204.0-tachyon. The Pure executable SHA-256 was `de74cfaf481794710e7717d32759dce1c088f1f759fa46a619516ad97b019871`. The public JSON uses the harness key `osu-rs` for Pure. [All 16 capped runs](windows-1000.json) · [Run the same benchmark](../../tools/bench/README.md#match-the-presentation-path).

The [earlier fullscreen runs](windows-exclusive-1000.json) used different presentation modes. osu-rs got exclusive fullscreen while Windows composited lazer. We kept those results separate.

</details>

## macOS gameplay

On an Apple M4 in a 960 × 540 window, two 30-second muted plays at the 1,000 FPS cap averaged 949 and 973 frame starts per second. These are in-app timings from a 60 Hz desktop. See the [Mac timer comparison and remaining stalls](../../tools/bench/macos/README.md#gameplay-timer-on-apple-m4) and the [Linux benchmark instructions](../../tools/bench/linux/README.md).

## Linux laptop stress test

On December 25, 2026, osu-rs `f10e239e` ran the `long_hard` fixture on an i5-8350U with Intel UHD 620 graphics (Ubuntu, Vulkan, 1080p fullscreen). The test used `--mute --auto`, a 1,000 FPS cap and a 60-second start offset.

| Scenario | FPS | P99 frame interval |
| --- | ---: | ---: |
| No mods, two 40-second runs | 253 | 14.3–14.8 ms |
| HR + DT, two 40-second runs | 289 | 8.7 ms |
| HR + DT, four minutes | 305 | 7.7 ms |

The Argon spinner fell to about **45 FPS for two seconds**. The display was asleep, the test used substitute audio and a generated background, and there was no paired lazer run. These are stress-test results for the standard build, separate from the Pure playtest.
