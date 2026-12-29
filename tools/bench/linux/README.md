# Linux gameplay benchmark

Use this runner to check the native game on a Linux desktop. It runs muted autoplay and records frame intervals, CPU, memory and audio callback statistics for each play. Python 3.9 or newer is enough.

Build the release following the [project instructions](../../../README.md#building). Run from the repository root in the desktop session you want to test. Use a chart from the local library with enough time left for the full run.

```sh
python3 tools/bench/linux/run_linux_bench.py --dry-run
python3 tools/bench/linux/run_linux_bench.py --exe target/release/osu-app --runs 1 --seconds 10
python3 tools/bench/linux/run_linux_bench.py --session wayland --backend vulkan --runs 8 --seconds 60
python3 tools/bench/linux/run_linux_bench.py --session x11 --frame-limit 480 --start-at 60000 --runs 8 --seconds 60
```

The default plan uses the first result for `gaster blaster`, Vulkan, borderless mode and a 1,000 FPS cap. Set `--map-words "search terms"` and `--pick N` to choose another difficulty. The first successful run pins the chart's MD5 for subsequent runs. Pass `--map-md5 HASH` to require a specific chart from the start.

- `--session auto` uses winit's usual preference for Wayland when both displays exist. An explicit choice leaves only that display available to the child. The runner checks the environment and graphics backend. It cannot verify compositor behaviour.
- `--display-mode windowed --size 1280x720` checks the actual window size. An exclusive fullscreen run that falls back to borderless fails validation.
- `--dry-run` shows the plan without launching a game. The runner writes settings, stdout, diagnostics and a JSON and text report to a fresh temporary folder. Use `--out DIR` to choose a new or empty directory outside the repository.
- Exit code 0 means all runs passed, 1 means the plan was refused and 2 means the series was incomplete. A crash, early exit, missing diagnostic record, wrong chart or mismatched graphics setting invalidates the run. The report includes the reasons.

## Reading the results

The summary gives the median, quartiles, range and sample count for each metric. Use at least eight runs on a quiet desktop for comparisons and keep settings, monitor, driver, chart, start position and game version in the report. The game records the time between frame starts, the work done before returning from present, and the time to first gameplay frame. The measurement includes lead-in unless you set `--start-at` in map milliseconds.

A process sampler checks resident memory and CPU time twice per second via `/proc`. Its window includes startup. The game's own CPU and memory numbers cover play. CPU is a percentage of one core. Private memory on Linux is an estimate from resident minus shared pages. Muting leaves device callbacks enabled, so underruns and callback gaps still measure scheduling.

The table also includes CPU present return gaps, acquire waits, submit and present calls, GPU timing and input and audio samples when available. Autoplay may have no keyed hits. A missing metric appears as `n/a`. Use the [offline diagnostics reader](../README.md#inspect-saved-diagnostics-on-windows-linux-or-macos) on the run directory to see which work contributed to individual long gaps.

**The in-app p99 cannot be compared to a Windows PresentMon p99.** It includes frame pacing and says nothing about scan-out or dropped frames. For comparisons to lazer, collect present timings with the same external Vulkan tool in both clients and use the same presentation path. Keep those timings separate from the game's own measurements.

Each run gets its own home directory and songs folder, with both editions' settings files seeded there (Pure's at `$XDG_DATA_HOME/osu-rs-pure`) and the player's real lazer data, install and extracted resources linked read-only into that tree so local-library runs and assets work without touching the real profile. To repeat the [macOS workload](../macos/README.md) without a local library, use the same pinned archive and a directory of extracted assets. The default assets path is `.assets/lazer`. Use `--assets` for another location. The runner verifies the Hard difficulty by MD5 for this archive at pick 1.

```sh
python3 -BI tools/bench/linux/run_linux_bench.py --session wayland --backend vulkan \
  --osz 'reference/upstream/osu/osu.Game.Tests/Resources/Archives/241526 Soleily - Renatus.osz' \
  --display-mode windowed --size 960x540 --seconds 6 --runs 1
```

Use `--gpu-timing` for a separate run with GPU timestamp queries. The runner reports an incomplete scenario if the driver cannot supply those samples.

Run the parser and driver tests without a display or game with `python3 -B -I -m unittest discover tools/bench/linux`.
