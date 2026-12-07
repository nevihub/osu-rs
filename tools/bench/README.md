# Benchmark: osu-rs, osu!lazer, osu! stable

`run_bench.py` plays the same map with autoplay in each client, measures a fixed window of gameplay, and measures launch
separately. Windows only, Python 3 standard library only. The code that does not touch Windows (round order, statistics,
PresentMon CSV analysis, completeness) is in `bench_core.py`; `python -m unittest discover tools/bench` tests it and the
chart script without starting a game.

## How the comparison is kept fair

- **Interleaved rounds.** One invocation is one scenario. A round runs every client once; the order rotates each round
  (round 1 osu-rs, lazer, stable; round 2 lazer, stable, osu-rs; round 3 stable, osu-rs, lazer; ...). `--rounds` defaults
  to 9 (a multiple of 3 puts each client first, middle and last equally often) and the script refuses fewer than 8 unless
  `--allow-few-rounds` (a check of the script, not a result). Drift from a warming PC, a background task or the file
  cache then hits all clients alike instead of the client that ran last.
- **Same map, window mode and cap.** All clients play the `--map-search` words; the scenario sets one window mode and one
  frame cap and the script applies it to each client (osu-rs: temp settings file; lazer: `WindowMode` and `FrameSync` in the
  portable `framework.ini`, restored after each run; stable: its own options, which the script never edits, so a mismatch
  of frame limiter or fullscreen setting stops the run with the instruction). Exclusive fullscreen and borderless are
  separate scenarios, run separately (`--scenario exclusive`, `--scenario borderless`).
- **What each run records** (`setup` in `bench-results.json`): the present mode PresentMon reports (dominant in the window,
  all modes kept), window and desktop resolution, refresh rate, requested cap and window mode, map search words, skin,
  the client exe's SHA-256 and product version, the GPU and driver. The PC is recorded once: CPU, RAM, OS, power plan.
- **Window mode is checked, not assumed.** Exclusive needs a non-composed present path; borderless needs a window the size
  of the desktop. PresentMon cannot tell exclusive fullscreen from a borderless window that got Independent Flip, so the
  result records what it saw and the chart footer prints it. A run that misses the mode does not count.
- **Nothing hides a gap.** A client that is skipped or fails in some round, or runs in the wrong mode, makes the scenario
  `incomplete` (exit code 2, reasons in `incomplete_reasons`, stated under the chart legend and in its footer). A client
  with two failures and no good run is not tried again that scenario. There is no summary file that leaves it out.
- **Median and spread.** Every metric is the median over the rounds with p25, p75, min and max and the round count.

## Run it

```
python tools/bench/run_bench.py --scenario exclusive  --rounds 9 --out D:/bench-out      # gameplay, exclusive fullscreen
python tools/bench/run_bench.py --scenario borderless --rounds 9 --out D:/bench-out      # gameplay, borderless (set stable to Borderless first)
python tools/bench/run_bench.py --scenario launch --start warm --rounds 9 --out D:/bench-out
python tools/bench/run_bench.py --scenario launch --start cold --cold-cmd "<empty the file cache>" --rounds 9 --out D:/bench-out
python tools/readme/bench_chart.py D:/bench-out/bench-results.json --assets assets.json
```

`--out` defaults to a new temp folder and must not be inside the repo. Invocations with the same `--out` add their
scenario to one `bench-results.json` (a rerun of a scenario replaces it); per-run folders hold the PresentMon CSV and
`run.json`. `--cap vsync` runs the same scenarios with every client on vsync (the late-frame counts mean most there: with
an unlimited cap most frames are never displayed). `--clients osu-rs,stable` runs a subset, which is then not the
three-client comparison. The exact sequence for the quiet-PC session is in `QUIET-PC-QUEUE.md`.

Before a real run:

1. Quiet PC: close everything else, no other osu process running (lazer allows one instance, and the script refuses to
   start a client while an `osu!.exe` is running; it only ever stops processes it started, by PID). Keyboard and mouse
   stay untouched: keys go to the client window and the script stops a run if it loses the focus.
2. PresentMon needs ETW access: an administrator shell, or the "Performance Log Users" group.
   `.tools/presentmon/PresentMon.exe` (2.6.1) is the default; `--presentmon` overrides.
3. osu-rs: a release build at the repo root `osu-rs.exe` (or `--osu-rs path`). osu-rs runs with `--mute` unless `--osu-rs-sound` is
   given. The public run needs sound in all three (lazer and stable play it) and the user's yes, because it makes noise.
4. Stable: in Options > Graphics set the frame limiter to Unlimited (or vsync for `--cap vsync`) and the layout to
   Fullscreen for the exclusive scenario, Borderless for the borderless one. The script reads these keys and refuses to
   start on a mismatch; it never writes the cfg.
5. Same skin everywhere: osu-rs runs `--osu-rs-skin argon`; set lazer (portable copy) to its default Argon skin and stable to
   its default skin. The skin used is in the footer (osu-rs and stable are read, lazer's is not).
6. `assets.json`: `{"install_mb": {"osu-rs": N, "lazer": N, "stable": N}, "download_mb": {...}, "source": "release 0.x assets"}`,
   the sizes of the release assets. The chart prints them as given; no timing run measures them.

`--shots` saves screenshots of the key steps into the run folder (debug aid; they hold game art, so keep them out of git).

## Map

Toby Fox - Megalovania (Camellia Remix) [Gaster Blaster] mapped by Twiggykun (beatmap set 1049699, 8.21 stars in lazer,
998 circles, 719 sliders). The script searches for `gaster blaster` in every client (`--map-search` changes it; for
osu-rs `--osu-rs-pick N` picks the Nth match). All three libraries must hold it. The script cannot read back which map a
client opened; it records the search words, and `--shots` shows the playing screen.

## What is measured

Gameplay scenarios, per run, over `--seconds` (default 60) of gameplay, starting `--settle` (5) seconds after play begins:

- From PresentMon, filtered by the client's process id, from `MsBetweenPresents`: avg, p50, p99, **p99.9 (the 0.1 % low)**,
  the mean of the slowest 0.1 % of frames, max. From `MsUntilDisplayed`: avg and p99 (only frames PresentMon could follow
  to the display have it). The present modes seen in the window.
- **Frames not displayed** (PresentMon's `Dropped` column when it exists, else `MsUntilDisplayed` = NA) and **late
  frames**: displayed frames whose `MsBetweenDisplayChange` is above 1.5 refresh periods (the refresh comes from Windows).
  Both are counts over the window. Uncapped, most frames are never displayed on a high-refresh screen, so the first count
  only says something with `--cap vsync`.
- Peak and average working set and average CPU percent of one core (above 100 means more than one core), sampled once a
  second with Win32 calls through ctypes (`GetProcessMemoryInfo`, `GetProcessTimes`).
- Click-to-photon and key-to-hit-sound need hardware outside the PC; they are `not measured` here and in the chart unless
  an `external` entry is put into the results file by hand.

### Launch (`--scenario launch`)

"Launch" is the time from process creation to the **first frame of the usable main menu**. Cold and warm are separate scenarios.

| Client | How the milestone is detected |
|---|---|
| osu-rs | The game's own stdout line `startup: interactive main menu N ms after process start` (printed when the menu takes input). The script times the moment the line arrives on its own clock; the game's own N is stored as `game_reported_menu_ms`. |
| lazer, stable | They have no hook. The desktop is sampled about every 50 ms and the milestone is the first of three consecutive samples in which at least 80 % of a 12x12 point grid is not near black (their intros are mostly black, their menus draw a background over the whole screen). A pixel milestone is up to one sample late and reads the first drawn menu, not a signed-in one. It has not been checked against a real run yet: look at the first launch of each with a screenshot before trusting the numbers. |

`launch_to_first_present_s` (process creation to the first present PresentMon saw) is stored next to it for reference.
Launch runs in borderless only: GDI cannot read an exclusive fullscreen surface. **Cold** needs `--cold-cmd`, a command
that empties the Windows file cache (needs admin, e.g. RAMMap `-Et`), which runs before every launch; without it the script
refuses `--start cold` instead of measuring a warm start. **Warm** runs one unmeasured launch per client first so its files
are in the cache.

## What each client needs

- osu-rs: started with `<search words> --pick N --auto --skin argon`, with `OSU_RS_SETTINGS` pointing at a temp file
  (window mode and cap of the scenario, volumes as lazer's). Your `%APPDATA%\osu-rs\settings.json` is not touched. No
  `--exit-after` (that flag forces a window); the script stops osu-rs by PID.
- lazer: only the portable copy `--lazer-dir` (default `V:/lazer-bench/pkg/lib/app`). It keeps all its data in that
  folder because a `framework.ini` sits next to `osu!.exe` (osu-framework `DesktopGameHost`), so `%APPDATA%\osu` is never
  opened. The script sets `WindowMode` (Fullscreen or Borderless) and `FrameSync` (Unlimited or VSync) in that folder's
  `framework.ini` for the run and restores the file afterwards (the old values are in the run's `notes`). Driving: P (logo), P (Play),
  P (Solo), type the search words, Ctrl+Enter (lazer's "start with autoplay"). Not signed in, lazer opens the account
  panel once; the script looks at pixels before every key, closes the panel with Escape, and sends no key while the
  panel is open (so nothing is ever typed into the sign-in field). Before any key it also checks that the screen is not
  black: if GDI cannot see the window (possible in exclusive fullscreen) these guards would be blind, so the run is
  skipped and the scenario is incomplete.
- stable: `C:\Games\osu!\osu!.exe` (`--stable`). Its `osu!.<user>.cfg` is never changed; a few non-secret keys are
  read and recorded under `notes`. Driving: Escape closes the Options/sign-in panel that stable opens when nobody is signed
  in (only while seen open), then P, P, P to song select, search words, Ctrl+Enter (autoplay), with the same pixel guard.

Timing knobs (`--lazer-startup-wait`, `--stable-startup-wait`, `--lazer-play-wait`, `--stable-play-wait`,
`--osu-rs-load`, `--settle`) exist because the menus have no hook to wait on; raise them on a slow disk.

## Known limits

- The window starts a fixed time after play begins, not at the same map time in every client (osu-rs has no seek used
  here either); the first minute of one map is compared, with a few seconds of start-up difference at most.
- Pixel guards assume a 1920x1080-style layout with UI scale 100 %; on another setup they may refuse to type (safe) and
  the client is skipped, which makes the scenario incomplete.
- The key driving and the pixel launch milestone for lazer and stable have not been run in exclusive fullscreen yet.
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
  `pick to first music sample` comes from the game's line `timing: first music sample N ms after the menu pick` (the first
  callback that wrote the new music into the device buffer; the device plays it one output delay later).
- Audio: `max callback gap` from the game's run summary (printed only after a play, so n/a for menu workloads). **Glitch count** is the game's line `audio: underruns N (source: ...)`: WASAPI shared reports an empty queue at a
  wake-up (source `backend`); other outputs count callbacks that came more than twice their own duration late (`late callbacks`).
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

# Speed budgets and memory runs

`bash tools/check/speed-budget.sh` is the check that fails when the hot paths get slower or the play grows in memory. It builds
with the `fasttest` profile (override: `SPEED_BUDGET_PROFILE`), runs every measure `--runs` times (default 3), takes the
minimum of the runs (noise only adds time) and compares it with `tools/check/speed-budgets.json`; the table shows each measure
against its budget and the exit code is 1 when one is over (or has no budget, or did not run).

| measure | what runs |
|---|---|
| `playfield_argon_ms`, `playfield_file_skin_ms` | the ignored tests `budget_playfield_*` of `osu-lazer --test no_alloc`: all passes of `repeat_sliders` to 12 s, `begin_frame` + `finish_frame` + `emit` summed (the `STAGE_MS` line); the zero-allocation checks of that run hold too |
| `song_select_scroll_mean_ms`, `song_select_scroll_p99_ms` | the ignored test `budget_song_select_scroll`: 3000 frames of wheel scrolling over the 82k-difficulty library, each frame timed |
| `pp_nm_*`, `pp_hd_dt_fl_*` | `osu-pp` example `live_pp_bench` on `long_hard.osu`: all `next` calls of the live pp, and making the calculator |
| `frame_off_*`, `frame_scaled_*` | `osu-app --mute --osu long_hard.osu --size 1920x1080` with `OSU_RS_BENCH=1` (the `bench:` line, median of the frames after the first quarter): paint + render + GPU idle, and the render CPU time, with screen scaling Off and Everything (a temp settings file through `OSU_RS_SETTINGS`) |
| `play_peak_working_set_mb`, `play_peak_private_mb` | the same app on a 1280x720 play of `long_hard.osu` (frames 3 to 120 s), peak working set and peak private bytes read from the finished process |

`--only playfield,scroll,pp,renderer,memory` picks groups; `--runs 10 --calibrate` prints min, median and max of every measure
instead of a verdict (this is how a budget is set: the minimum of 10 runs plus a margin that covers the spread, written with the
spread in `speed-budgets.json`). The ignored tests are not part of `cargo test` (`#[ignore]`); run one by hand with
`cargo test --profile fasttest -p osu-lazer --test no_alloc -- --ignored --nocapture budget_song_select_scroll`.

The measures are about the machine they were set on (12 threads, a busy PC while the budgets were set, see the notes in the
JSON): on another PC, run `--calibrate` and change the numbers there, in the same commit as the code that moved them.

`tools/bench/memrun.py [--json] -- <exe> <args>` runs a command and prints its peak working set and peak private bytes (MB,
from the OS peak counters). Offscreen runs only: `osu-app --mute --osu <map> --png-dir <dir> --times ...` plays a map with no
window; `--screen main-menu|song-select|player-loader|results` builds that screen. Neither plays sound, so audio buffers are
not in these numbers. `OSU_RS_BENCH=1` skips writing the pictures. A heap profile by call site: build with
`--features memprof` and set `OSU_RS_MEMPROF=<seconds>,<file>`.

