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

## README chart (asked for on 2026-12-06)

The chart in `docs/bench/` still has the 2026-12-05 timing numbers; only the install size (128 MB) and download size (8 MB) are new.
Re-run with `tools/bench/run_bench.py` for osu-rs (now with lazer's menus and the legacy-skin playfield), lazer on `V:/lazer-bench`,
and stable: delay to screen, worst 1 % frame time, memory, CPU, launch to first content, key to hit sound. The four SVGs were hand-made
with no script in the repo: write `tools/readme/bench_chart.py` (wide and narrow, light and dark, like `roadmap.py`) and redraw them.

## Release numbers

The public benchmark against lazer and stable (`docs/LAUNCH-AUDIT.md`): frames shown late, the slowest 1 % and 0.1 % of frames,
click to photon, key to hit sound, memory and CPU, on the same maps and settings.
