# Quiet-PC queue

Timing experiments that open the game window again and again. They wait for a session when nobody is using the PC (overnight
is fine), because daytime numbers on this PC swing too much: identical idle-menu runs gave 4 to 97 frames shown for two refreshes.
Run each as interleaved A/B pairs, 8 or more, with `tools/bench/bench_ab.py`.

## Frame pacing (from the 2026-12-06 rounds)

Known so far, from noisy daytime runs:
- The Vulkan swap chain with Immediate or Mailbox presents as "Composed: Copy with GPU GDI"; Fifo, FifoRelaxed and DX12 present as
  "Composed: Flip". Nothing reached "Hardware: Independent Flip" in a window. The present path is fixed when the swap chain is made.
- Flip did not lower missed frames and added about 0.3 ms mean and 1.5 ms p99 to MsUntilDisplayed in play. Kept: Immediate.
- `--frame-limit vsync` renders about 3 frames per refresh (750 to 780 presents/s at 280 Hz). A `DwmFlush` wait made it 1 per
  refresh but missed more frames (it is not a precise vblank), so it was reverted.
- No 50 ms work in the app: the bursts of missed frames on the idle menu were irregular and most likely came from other processes.

To measure:
1. Vsync mode with a `D3DKMTWaitForVerticalBlankEvent` wait before acquiring the image: one present per refresh, missed frames no
   higher, MsUntilDisplayed equal or lower.
2. The idle-menu missed-frame rate on a quiet PC, Vulkan Immediate against DX12, to see whether the 1.7 % is this PC's load.
3. DX12 as the default: its start-up cost (about 0.7 s and 25 MB more) with a pipeline cache and the device made off the main thread.
4. Exclusive fullscreen against windowed, for both backends (only on a quiet PC: it changes the display mode).

## README chart and release numbers (tonight)

The chart in `docs/bench/` still has the 2026-12-05 hand-made numbers. Redo it from one results file, never by hand.
The method is in `tools/bench/README.md` ("How the comparison is kept fair"): interleaved rounds (order rotated each round),
same map, window mode and cap, an incomplete scenario says so. `docs/LAUNCH-AUDIT.md` gaps 3 and 4 and the limits in
`docs/LAZER-PORT.md` ("Speed limits": exclusive fullscreen, 1080p, 280 Hz) are what this answers.

## Run the benchmark

Before leaving the PC (once, by hand; nothing edits stable's cfg):
1. Quiet PC, nothing else open, no `osu!.exe` or `osu-rs.exe` running, hands off the keyboard and mouse while it runs.
2. Rebuild osu-rs release and copy it to the repo root `osu-rs.exe` (`bash tools/install-local.sh`; same build for all scenarios).
3. Stable: Options > Graphics, frame limiter Unlimited, and the layout you want the stable column from (Fullscreen for exclusive,
   Borderless for borderless and launch). Stable runs only in the scenarios its layout fits; the others run without it and the
   summary says so. Lazer's portable copy stays on its default skin; stable on its default skin.
4. Write `D:/bench-out/assets.json` with the release asset sizes: `{"install_mb": {"osu-rs": N, "lazer": N, "stable": N}, "download_mb": {"osu-rs": N, "lazer": N}, "source": "release 0.x assets"}`.

The command, from an administrator PowerShell in the repo root (about 3 hours; the method is in `tools/bench/README.md`, "Run the benchmark"):
```
cd C:\Users\nevi\Documents\osu-rs
powershell -NoProfile -ExecutionPolicy Bypass -File tools\bench\run-all.ps1
```
It runs exclusive, borderless, warm launch and (only when RAMMap64.exe is found; `-RamMap <path>`) cold launch, all into
`D:/bench-out` (one `bench-results.json`; 9 rounds each, about 50 minutes per gameplay scenario), then
`python tools/readme/bench_chart.py ... --out D:/bench-out/svg`, and prints the summary with INCOMPLETE scenarios named. Not run: the
optional vsync scenario (`run_bench.py --scenario exclusive --cap vsync`, after setting stable's frame limiter to vsync by hand).

Then look at the SVGs in `D:/bench-out/svg` (INCOMPLETE and "not measured" show on the chart; a scenario that is incomplete is
rerun or its gap stays printed). Only when the chart is right, run `bench_chart.py` again without `--out` to write `docs/bench/`. Keep
`bench-results.json` and the run folders (PresentMon CSVs) as the accepted raw results.

Check on the first round of each scenario, before leaving it alone: that lazer and stable reach gameplay (the log shows
`sending menu keys` then frames), and for launch that the pixel milestone is not early (one `--shots` run). The exclusive scenario
may skip lazer and stable if GDI reads their window as black (the guard refuses to type blind): then the scenario is incomplete and
the exclusive column stays as measured for osu-rs only.

Not measured by this script, so "not measured" in the chart unless filled into `external` of the results by hand: click to photon
and key to hit sound (need a contact and a light sensor or microphone, `docs/LAUNCH-AUDIT.md` gap 4).

## Done 2026-12-07 (quiet PC, user away)

- **Font lookup A/B:** 9021ef4~1 against HEAD, 3 interleaved rounds of 5 runs, minimums: Argon playfield 146.54 vs 147.69 ms (+0.8 %), file skin 78.04 vs 78.29 ms (+0.3 %), scroll mean +0.2 %, p99 +0.8 %. Within noise: lazy fonts cost no speed.
- **Speed budgets** re-set from 10 quiet runs (`tools/check/speed-budgets.json`).
