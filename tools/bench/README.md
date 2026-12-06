# Benchmark: osu-rs, osu!lazer, osu! stable

`run_bench.py` plays the same map with autoplay in each client and measures a fixed window of gameplay. Windows only,
Python 3 standard library only.

## Rerun

```
python tools/bench/run_bench.py --runs 5 --seconds 60 --out D:/bench-out
```

Default clients: `osu-rs,lazer,stable` (`--clients osu-rs,stable` picks some). `--out` defaults to a new temp folder; it
must not be inside the repo. One JSON per run is written (`<client>-run<N>.json`, plus the raw PresentMon CSV in
`<client>-run<N>/`), and `summary.json` holds the per-client median over the runs. A client that cannot be driven is
skipped with a reason in `summary.json` under `skipped`; every wait has a timeout.

Before a real run:

1. Quiet PC: close everything else, no other osu process running (lazer allows one instance, and the script refuses to
   start while an `osu!.exe` is running; it only ever stops processes it started, by PID).
2. PresentMon needs ETW access: run the shell as administrator, or be in the "Performance Log Users" group.
   `.tools/presentmon/PresentMon.exe` (2.6.1) is the default; `--presentmon` overrides.
3. osu-rs: a release build at the repo root `osu-rs.exe` (or `--osu-rs path`).
4. Do not touch the keyboard while a client plays: keys go to the client window and the script stops if it loses the
   focus. `--shots` saves screenshots of the key steps into the run folder (debug aid; they hold game art, so keep them
   out of git).

## Map

Toby Fox - Megalovania (Camellia Remix) [Gaster Blaster] mapped by Twiggykun (beatmap set 1049699, 8.21 stars in lazer,
998 circles, 719 sliders). The script searches for `gaster blaster` in every client (`--map-search` changes it; for
osu-rs `--osu-rs-pick N` picks the Nth match). All three libraries must hold it.

## What is measured

Per run, over `--seconds` (default 60) of gameplay, starting `--settle` (5) seconds after play begins:

- From PresentMon, filtered by the client's process id: avg, p50, p99, p99.9 and max of `MsBetweenPresents`; avg and p99
  of `MsUntilDisplayed` (only frames PresentMon could follow to the display have it, so it has fewer samples). The
  present modes seen in the window are listed too.
- Peak and average working set and average CPU percent of one core (above 100 means more than one core), sampled once a
  second with Win32 calls through ctypes (`GetProcessMemoryInfo`, `GetProcessTimes`).
- Launch time: process creation to the first present PresentMon saw (PresentMon runs from launch on).
- Click-to-photon: needs a hardware sensor, reported as `not measured`.

Same resolution and mode: all clients run at the desktop resolution. Autoplay in all three. Frame rate unlimited.

## What each client needs

- osu-rs: started with `<search words> --pick N --auto --skin argon`, with `OSU_RS_SETTINGS` pointing at a temp file
  (borderless, unlimited frame rate, volumes as lazer's). Your `%APPDATA%\osu-rs\settings.json` is not touched. No
  `--exit-after` (that flag forces a window); the script stops osu-rs by PID.
- lazer: only the portable copy `--lazer-dir` (default `V:/lazer-bench/pkg/lib/app`). It keeps all its data in that
  folder because a `framework.ini` sits next to `osu!.exe` (osu-framework `DesktopGameHost`), so `%APPDATA%\osu` is never
  opened. The script sets `WindowMode = Borderless` and `FrameSync = Unlimited` in that folder's `framework.ini` for the
  run and restores the file afterwards (the old values are in the result under `notes`). Driving: P (logo), P (Play),
  P (Solo), type the search words, Ctrl+Enter (lazer's "start with autoplay"). Not signed in, lazer opens the account
  panel once; the script looks at pixels before every key, closes the panel with Escape, and sends no key while the
  panel is open (so nothing is ever typed into the sign-in field).
- stable: `C:\Games\osu!\osu!.exe` (`--stable`). Its `osu!.<user>.cfg` is never changed; only a few non-secret keys are
  read and recorded under `notes`. If its frame limiter is not Unlimited or it is not in Borderless/Fullscreen the result
  has an instruction (`stable_instruction`, `stable_window_mode_instruction`): set it yourself in Options > Graphics
  and rerun. Driving: Escape closes the Options/sign-in panel that stable opens when nobody is signed in (only while
  seen open), then P, P, P to song select, search words, Ctrl+Enter (autoplay), with the same pixel guard.

Timing knobs (`--lazer-startup-wait`, `--stable-startup-wait`, `--lazer-play-wait`, `--stable-play-wait`,
`--osu-rs-load`, `--settle`) exist because the menus have no hook to wait on; raise them on a slow disk.

## Known limits

- The window starts a fixed time after play begins, not at the same map time in every client (osu-rs has no seek used
  here either); the first minute of one map is compared, with a few seconds of start-up difference at most.
- Pixel guards assume a 1920x1080-style layout with UI scale 100 %; on another setup they may refuse to type (safe) and
  the client is skipped.
- Numbers from a busy PC mean little. Run on a quiet machine.

# Paired A/B rig: osu-rs build A against build B

`run_bench.py --ab` (and `--workload`) is the rig that decides performance experiments. It runs only osu-rs, always
with `--mute`, always with PresentMon on the game's process, and compares two builds pair by pair. The code is in
`bench_ab.py`; the lazer and stable comparison above is unchanged.

```
python tools/bench/run_bench.py --ab A/osu-app.exe B/osu-app.exe --workload play-dense --runs 10 --seconds 30
python tools/bench/run_bench.py --workload menu-idle --exe B/osu-app.exe --runs 5      # one build, no comparison
```

Output: `<out>\session-<time>-<workload>.json` (every run, per-metric comparison, environment, order of runs) and a
`.txt` with the same table that is printed. `--out` defaults to `%TEMP%\osu-rs-bench`; per-run folders (PresentMon CSV,
the game's stdout, its diagnostics file, the temp settings) are next to them in `<time>-<workload>\runN-A|B`. The
user's `settings.json` is never used (`OSU_RS_SETTINGS` points at a temp file: borderless, `--frame-limit unlimited`).

## Pairs, interval, verdict

`--runs N` makes N pairs; `--order alternate` (default: A B, B A, A B ...) or `--order random --seed S` decides which
build goes first in a pair. For each metric the table shows both medians, the median of B minus A over the pairs, and a
95 % interval of the paired differences: a t-interval of their mean (`--ci t`, default, good for 3 to 10 pairs) or a
percentile bootstrap of their median (`--ci bootstrap`, about 8 pairs or more). The verdict:

- "B better" or "B worse": the interval excludes zero **and** the median difference is at least the metric's threshold
  (the larger of a relative and an absolute step, table `METRICS` in `bench_ab.py`: 3 % for frame times, 2 % for memory,
  5 % for startup, and so on).
- "no clear difference": anything else.
- "(more runs needed)": the interval still reaches past the threshold on a side the verdict did not settle. With 3 pairs
  this shows often; that is the honest answer, raise `--runs`.

## Workloads (`--workload`)

| name | what it does | window |
|---|---|---|
| `menu-idle` | the main menu, no input | `--seconds` after the "interactive main menu" line plus `--settle` |
| `song-browse` | `--menu-script`: `solo` (song select), then a fixed seeded mix of down/up/pgdn/pgup/left/right every `--step-ms` (60 ms; the game's own step is 400 ms, `OSU_RS_MENU_SCRIPT_MS` shortens it) | `--seconds` after the first menu frame plus `--settle` |
| `play-dense` | `--auto` on a dense map picked by words from the lazer library: `--map long_hard` (default, 2457 objects), `stacks` (953, stacked sliders) or `gaster` | `--seconds` after the first gameplay frame plus `--settle` |
| `cold-start` | process start to the first menu frame / interactive menu; the run ends 1.5 s after | none |
| `warm-start` | the same, files already in the OS cache | none |
| `map-switch` | `solo,pgdn,pgup,enter` at the game's 400 ms step: time from the pick in song select to the first gameplay frame (at a 60 ms step the pick races the sound loader and `osu-audio` panics, see below) | none |

Cold start: emptying the Windows file cache (standby list) needs admin rights, so `cold-start` runs **warm** unless you
pass `--cold-cmd "<command>"` (run before every run in a shell that is elevated, e.g. a RAMMap `-Et` call). The result
says which one it was (`cache`). `play-dense` and `map-switch` need the lazer library (as the rest of osu-rs does);
`reference/maps` holds the same maps as files but `--osu` plays no audio. The skin is `--osu-rs-skin` (argon).

## Metrics

- PresentMon, from the displayed intervals (`MsBetweenDisplayChange`): frames shown for 2 or more refreshes (interval
  above 1.5 refresh periods, refresh read from Windows; the count and the % of displayed frames), p95, p99, p99.9; and
  present-to-display (`MsUntilDisplayed`, only frames PresentMon followed to the display). Frames presented per second
  from `MsBetweenPresents`. In unlimited frame-rate runs at a high refresh rate most frames are not displayed, so
  compare builds with the same `--frame-limit`; `vsync` (or a number) gives the "missed refresh" count its usual meaning.
- CPU % of one core and of the whole machine; private bytes (`PagefileUsage`) and working set, average and peak,
  sampled once a second in the window.
- Page faults of the process in the window (soft and hard together; Windows has no per-process hard-fault counter
  without an admin ETW kernel trace) and hard page reads, system-wide, from `typeperf \Memory\Page Reads/sec` summed over
  the window. English Windows counter names only; the column is n/a otherwise.
- Startup: `first menu frame`, `interactive main menu` (the intro finished) and `launch to first present` (PresentMon),
  all from process start; `first gameplay frame` on the run clock; `pick to first frame` after a menu pick.
  "First note" is not logged by the game: the first gameplay frame stands in for it (the first object comes a lead-in
  later, the same in A and B).
- Audio: `max callback gap` from the game's run summary (printed only after a play, so n/a for menu workloads). **Glitch
  count is n/a**: `osu-audio` has no underrun counter (`AudioStats` has `callback_count` and `max_callback_gap_ms` only).
  Proposal for crates/osu-audio: an `underruns: u64` in `AudioStats`, incremented where the callback finds the mixer
  starved, and one line `audio: underruns N` in the run summary; the rig already parses that line.
- The environment is in the JSON: CPU, GPU and driver (WMI, which can report an old refresh rate; the measured
  `refresh_hz` comes from Windows' device caps), OS, power plan, desktop size and refresh rate, requested backend, and per
  run the backend, adapter and present mode the game printed.

## Low-spec proxies

- `--cpus N`: the game process gets the first N physical cores (all their hardware threads) as its affinity, set on the
  child only (the script's own mask is put back right after the spawn). On a hybrid CPU "first" are the first cores in
  Windows order.
- `--cpu-cap PCT`: the active plan's "maximum processor state" via `powercfg /setacvalueindex` (AC and DC), restored when
  the session ends (also by `atexit`). The script first writes the current value back to find out whether powercfg is
  allowed without admin; if it refuses the cap is skipped and the table says so. If the script is killed hard, run
  `powercfg /q SCHEME_CURRENT SUB_PROCESSOR PROCTHROTTLEMAX` and put the old value back.
- `--backend auto|dx12|vulkan` and `--size WxH` go to osu-rs (`--size` adds `--windowed`; the game currently opens a fixed
  1280x720 or 1280x960 window, so the window size in the result shows what you got).

## Notes from the self-check

The window opens `--settle` (5 s) after the start marker, so a menu window starts about 9 s after launch and the first run of
a session can still see the library scan (CPU 77 % against 25 to 35 % in later runs; page faults 0 to 30,000). Use
`--settle 15` for `menu-idle`, and drop run 1 when the CPU or fault numbers of the first pair stand out.
`--cpu-cap` was tested with 99 and 100: powercfg wrote and restored the value without admin rights here.

## Cannot be done here

Physical input-to-photon latency needs a light sensor; audio loopback (a real glitch count from the sound card) needs
a loopback recorder or the missing underrun counter. A cold OS file cache needs admin rights. Per-process hard page
faults need an admin ETW kernel trace. Numbers from a PC with other builds running are only a check that the rig works.

## Game bug found while building the rig

`map-switch` with `OSU_RS_MENU_SCRIPT_MS=60` (a fast pick) crashes osu-rs most times (exit 0xC0000409):
`thread 'osu-audio-wasapi' panicked at crates\osu-audio\src\mixer.rs:751:50: range start index 90368 out of range for slice of length 90000`
(a voice position past the end of its sample, probably a sample slot replaced while a voice still points into it).
Proposal for `crates/osu-audio`: clamp `pos` against `sample.samples.len() / 2` there. The rig uses the 400 ms step, where
three runs in a row were fine.
