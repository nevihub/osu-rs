# Native macOS gameplay checks

Run from the repository root on a Mac with a graphical session. Use Python 3.9 or later. This opens a real game window with muted autoplay. It sends no keystrokes. There is no need for administrator or accessibility privileges.

```sh
python3 -BI tools/bench/macos/run_macos_bench.py --dry-run
python3 -BI tools/bench/macos/run_macos_bench.py --exe ~/Applications/osu-rs.app \
  --display-mode windowed --size 960x540 --seconds 6 --runs 1
python3 -BI tools/bench/macos/run_macos_bench.py --exe target/release/osu-app \
  --display-mode fullscreen --fullscreen-size 1920x1080 --seconds 60 --runs 8
```

The default executable is the release build under `CARGO_TARGET_DIR` or `target`. A bundle path selects its executable directly. The default display is borderless at the current display size with a 1,000 FPS cap. Pass `--frame-limit unlimited`, `--frame-limit vsync` or a number to change it. Use `--gpu-timing` for a separate instrumented run. This enables GPU queries without the stats overlay and rejects the run if no samples were available.

The default map is the Hard difficulty in the pinned osu! test archive `241526 Soleily - Renatus.osz`. Its MD5 must match the expected map. Use `--osz PATH --pick N` for a different archive. The first successful run pins its map hash unless `--map-md5` supplies it. Use `--assets PATH` to point to the extracted lazer resources if they are outside `.assets/lazer`. The directory should contain `Textures.Cursor.menu-cursor.png`.

Each run has a fresh home, songs directory, settings and diagnostics; both editions' settings files are seeded under that home (Pure's at `HOME/Library/Application Support/osu-rs-pure`). The archive is imported there. Library discovery is disabled. The existing read-only lazer data, app and extracted resources are linked into the isolated home so they stay readable without touching the player's profile. A new temporary output directory is the default. To keep the results elsewhere, pass `--out` with a new or empty directory outside the repository. Keep raw logs private as they may contain local paths or device names.

## Reading the results

`macos-bench-results.json` contains the executable and archive hashes, requests, per-run measurements, failures and summary. A matching text file contains the table. Exit code 0 requires every run to finish and validate. Code 1 indicates a refused plan. Code 2 indicates an incomplete scenario. Check the individual `runNN/stdout.txt` and `runNN/diag` files for details.

The game must report Metal, the requested display mode and frame limit, the selected map, a full run ending at `--exit-after`, and nonzero CPU time, resident memory and physical footprint. The requested window or fullscreen size must match when supplied. Memory peaks are sampled once per second and include endpoints. Physical footprint and resident memory measure different things. CPU usage is expressed as a percentage of one core.

Frame intervals are measured between frame starts. Present returns are CPU timestamps. Neither measures when the display showed a frame. Autoplay does not establish physical input or speaker latency. See the [diagnostic summaries](../README.md#inspect-saved-diagnostics-on-windows-linux-or-macos) for investigating the slowest frames. Match map, display mode and resolution, cap, instrumentation and duration across builds. Keep short checks separate from sustained runs on an idle machine.

Run the parser and subprocess tests without launching the game with `python3 -BI -m unittest discover tools/bench/macos`.

## Gameplay timer on Apple M4

On December 13, 2026 we ran two builds on the same Mac mini in A–B–B–A order. A used winit's ordinary deadline timer. B also scheduled a strict one-shot on the main dispatch queue. Both let the event loop accept input up to the deadline. The extra timer runs only in visible gameplay with a cap of at least 1,000 FPS.

| 30 s run | Frame starts/s | Interval p99 | Interval p99.9 | CPU, one core | Intervals over 16.7 ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| A1 | 657.2 | 6.655 ms | 7.935 ms | 61.9% | 6 |
| B1 | 973.0 | 2.303 ms | 5.375 ms | 42.9% | 7 |
| B2 | 948.7 | 3.455 ms | 9.215 ms | 38.9% | 9 |
| A2 | 651.2 | 6.655 ms | 7.935 ms | 60.3% | 8 |

All four runs reported zero audio underruns. The new timer improved throughput, CPU and p99 in both pairs. The longest stalls varied. Waiting for a Metal surface was the largest component of all 64 longest CPU present-return gaps in each B run. One B run had a worse p99.9 than either A run. This small sample covers a 960 × 540 window on a 60 Hz monitor with muted autoplay.

The [results file](../../../docs/bench/macos-1000.json) records both builds, commands, map hash and all four runs. Reproduce it with the same release flags and a fresh output directory for each invocation. Keep the map archive and cap at their defaults.

```sh
python3 -BI tools/bench/macos/run_macos_bench.py --exe "$build" \
  --display-mode windowed --size 960x540 --runs 1 --seconds 30 --out "$out" --startup-timeout 24
```
