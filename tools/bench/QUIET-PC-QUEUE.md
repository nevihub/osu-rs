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

Before starting (once, by hand; the script never edits stable's cfg):
1. Quiet PC, an administrator shell (PresentMon ETW needs it: on 2026-12-07 a normal shell in Performance Log Users recorded nothing,
   and `run_bench.py` now refuses to start without elevation; RAMMap for cold start), nothing else open, no `osu!.exe` running, hands off the
   keyboard and mouse while it runs. About 50 minutes per gameplay scenario (9 rounds x 3 clients, ~110 s each).
2. Rebuild osu-rs release and copy it to the repo root `osu-rs.exe` (see the desktop-exe note); same build for all scenarios.
3. Stable: Options > Graphics, frame limiter Unlimited, layout Fullscreen. Lazer's portable copy on its default skin; stable on its default skin.
4. Write `D:/bench-out/assets.json` with the release asset sizes: `{"install_mb": {"osu-rs": N, "lazer": N, "stable": N}, "download_mb": {"osu-rs": N, "lazer": N}, "source": "release 0.x assets"}`.

Sequence (each line is one scenario; same `--out`, so they land in one `bench-results.json`; exit code 2 means incomplete):
```
python tools/bench/run_bench.py --scenario exclusive  --rounds 9 --out D:/bench-out --assets D:/bench-out/assets.json
# switch stable to Borderless in Options > Graphics, then:
python tools/bench/run_bench.py --scenario borderless --rounds 9 --out D:/bench-out
python tools/bench/run_bench.py --scenario launch --start warm --rounds 9 --out D:/bench-out
python tools/bench/run_bench.py --scenario launch --start cold --cold-cmd "<RAMMap64.exe -Et>" --rounds 9 --out D:/bench-out
# optional, the late-frame counts mean most with vsync (stable's frame limiter to vsync first):
python tools/bench/run_bench.py --scenario exclusive --cap vsync --rounds 9 --out D:/bench-out
python tools/readme/bench_chart.py D:/bench-out/bench-results.json --scenario exclusive-unlimited --out D:/bench-out/svg
```
Then look at the SVGs in `D:/bench-out/svg` (INCOMPLETE and "not measured" show on the chart; a scenario that is incomplete is
rerun or its gap stays printed). Only when the chart is right, run `bench_chart.py` again without `--out` to write `docs/bench/`. Keep
`bench-results.json` and the run folders (PresentMon CSVs) as the accepted raw results.

Check on the first round of each scenario, before leaving it alone: that lazer and stable reach gameplay (the log shows
`sending menu keys` then frames), and for launch that the pixel milestone is not early (one `--shots` run). The exclusive scenario
may skip lazer and stable if GDI reads their window as black (the guard refuses to type blind): then the scenario is incomplete and
the exclusive column stays as measured for osu-rs only.

Not measured by this script, so "not measured" in the chart unless filled into `external` of the results by hand: click to photon
and key to hit sound (need a contact and a light sensor or microphone, `docs/LAUNCH-AUDIT.md` gap 4).

## Also queued (2026-12-07)

- **Font lookup A/B.** Commit 9021ef4 (fonts load lazily, about 33 MB less in play) measured 3.6 % slower on the Argon playfield and 5.4 % on a file skin in one busy-PC A/B, and no slower in a second busy-PC run. Settle it: build 9021ef4~1 and HEAD into two build folders, then alternate `python -I tools/check/speed_budget.py --runs 5 --calibrate --skip-build --only playfield,scroll` between them, 3 rounds each, and compare minimums.
- **Speed budgets.** Re-set `tools/check/speed-budgets.json` from `--runs 10 --calibrate` on the quiet PC (they were set while other builds ran).
