# Benchmark: osu-rs, osu!lazer, osu! stable

`run_bench.py` plays the same map with autoplay in each client, measures a fixed window of gameplay, and measures launch
separately. Windows only, Python 3 standard library only. The code that does not touch Windows (round order, statistics,
PresentMon CSV analysis, completeness) is in `bench_core.py`; `python -m unittest discover tools/bench` tests it and the
chart script without starting a game.

Use the [Linux runner](linux/README.md) for Wayland or X11 and the [macOS runner](macos/README.md) for Metal. Both support muted autoplay from a local archive with isolated data.

## Inspect saved diagnostics on Windows, Linux or macOS

Run `python3 -BI tools/bench/diag_summary.py path/to/run.json` or give it a directory of
`run-YYYYMMDD-HHMMSS.json` files. Multiple paths are allowed. Add `--json` for quartiles and the
individual measurements of the worst interval. This reads existing logs offline without a game or admin session.
Exit code 2 means the input was incomplete or invalid. The report still includes valid completed plays.

Each group shares the recorded build, map hash, renderer, display path, resolution, frame cap, rate and
configuration. The configuration hash includes settings, device information and the launch scenario when present.
Missing build or map identities keep plays separate. Check the actual start position, duration and background
load before comparing runs, especially for older logs. Each row is a summary across plays with that measurement.
An absent measurement has no sample. Memory peaks are in MiB. macOS physical footprint, Windows private bytes
and Linux's private estimate have different definitions.

Frame intervals measure frame starts inside the application. Present return intervals measure gaps between CPU
returns from rendering consecutive presented frames. Only an external presentation capture can tell when the
user saw a frame. The report counts the largest component of each of the 64 longest retained gaps per play
(all gaps on shorter plays). The four components in microseconds are time outside the frame, swap-chain
acquisition, other work before the frame clock sample, and work from that sample until render returns.
The latter includes field, HUD, composition and render time. Build, upload, encode, submit and present are
parts of rendering. These nested measurements overlap their parent. Read them on the same frame to diagnose
a hitch. Independent p99s can come from different frames.

## Muted 1080p comparison at a 1,000 FPS cap

Use a quiet Windows desktop already set to 1920×1080, the portable test copy of lazer and the
PresentMon setup below. Point `--osu-rs` at the release binary you built.

```powershell
python tools/bench/run_bench.py --scenario exclusive --cap 1000 --clients osu-rs,lazer --rounds 8 --osu-rs V:/cargo-target/osu-rs-orch/release/osu-app.exe
```

The two-client preset requests 1920×1080 fullscreen in both clients. It passes `--mute` to osu-rs
and temporarily sets the portable framework's master volume to zero. osu-rs gets a numeric frame
limit. In the pinned osu-framework source, `GameHost.updateFrameSyncMode` clamps Unlimited to
`GameThread.DEFAULT_ACTIVE_HZ` (1,000) in normal gameplay. This is a ceiling. Report the actual
PresentMon rate separately. A run fails if the rate is missing or averages over 1,010 FPS, allowing
1% for timing variation. Once per second and at the end the harness checks foreground ownership,
window and desktop sizes, and refresh rate. A size check uses the Win32 window rectangle and
cannot establish internal render resolution. The usual lazer composed-mode caveat below still applies.
This preset measures gameplay only. It does not measure speaker latency or replace the three-client chart.

### Match the presentation path

The [matched borderless comparison](../../docs/bench/README.md#matched-borderless-runs) used this command with the desktop and portable client setup described above.

```powershell
python tools/bench/run_bench.py --scenario borderless --backend dx12 --cap 1000 --clients osu-rs,lazer --rounds 8 --osu-rs "$PWD/osu-pure.exe" --out D:/bench-pure-new
```

For `osu-pure.exe`, the harness uses the first search match, sets Argon in temporary settings and requests DX12 via `WGPU_BACKEND`. Pure rejects the practice-only CLI flags. Choose a fresh output directory.

Both clients request borderless mode at the same cap. PresentMon must report one identical presentation
mode for both clients throughout all measured windows. A mismatch marks the scenario incomplete.
The harness stops after the first mismatched round and retains the measurements for diagnosis.
The `--backend dx12` option sets the graphics backend only for the osu-rs process. PresentMon still has to confirm the
same presentation mode for both games. Keep each backend in a separate output directory.
For either preset the harness rejects multiple swap chains or a different process in the capture.
Use `--scenario borderless-1000` when drawing this second chart. Matching presentation alone does
not verify identical skins, audio workload or map timestamps.

### Rebuild the README graphics

The README separates [uncapped throughput](../../docs/bench/windows-unlimited.json)
from [efficiency near 1,000 FPS](../../docs/bench/windows-1000.json). Both comparisons use
per-client medians. The separate [six Pure plays](../../docs/bench/pure-20261225.json) show each play’s P99 interval.
Regenerate both sizes and themes, then copy the 12 SVGs to the root of the gh-pages checkout.

```sh
python -I tools/readme/bench_chart.py docs/bench/pure-20261225.json
python -I tools/readme/bench_chart.py docs/bench/windows-unlimited.json
python -I tools/readme/bench_chart.py docs/bench/windows-1000.json
python -I -m unittest discover tools/bench -p test_paired_chart.py
```

### Uncapped Pure vs lazer

Build Pure with `cargo build --locked --release -p osu-app --bin osu-pure`.
The harness passes `--benchmark-uncapped` to bypass the frame limiter for this session.
This replaces the manual removal of the 1,000 FPS guard in the original `63f55bb9` test.
Windows DX12 and Vulkan request two frames in flight for uncapped Immediate presentation
to overlap CPU and GPU work. Set `OSU_RS_SHORT_QUEUE=1` to compare with one frame in flight.
Normal Pure launches keep the existing limiter and queue depth. An uncapped run can use
more CPU and GPU and the deeper queue may add latency on other machines.

For the portable copy of lazer 2026.1204.0-tachyon, use the [PaceBench entry point](PaceBench.cs)
compiled against the portable osu.Framework and osu.Game assemblies with a Windows .NET apphost
named `PaceBench.exe` loading `PaceBench.dll` beside `osu!.dll`. This launcher requires a muted
portable framework.ini. It enables `AllowBenchmarkUnlimitedFrames` and logs the actual draw and
update limits for its PID. The stock launcher keeps its ceiling even with `FrameSync=Unlimited`.

With the desktop and map prepared as above, run from the main checkout in PowerShell.
Replace the two example paths with your isolated builds.

```powershell
python -B tools/bench/run_bench.py --uncapped-pair --cap unlimited --scenario borderless --clients osu-rs,lazer --backend dx12 --rounds 8 --seconds 60 --start-attempts 1 --osu-rs D:/test/osu-pure.exe --lazer-dir V:/lazer-bench/pkg/lib/app --out D:/test/results
python -I tools/bench/export_uncapped.py D:/test/results/borderless-unlimited
```

Check the run log and gameplay selection before saving the exported JSON. This preset targets PCs
where **both** builds exceed 1,010 FPS in every run, so it can catch a stock build left in place.
It cannot validate uncapping on slower hardware. Each capture targets a PID. The exporter accepts
the specific PresentMon warning about process-name lookup for those PID captures and rejects
other warnings, lost events, mismatched PIDs and changes in presentation mode.
The source hash covers the SHA-256 digests of each run’s `run.json` and PresentMon CSV, in play order.
The public export omits process IDs and local paths.

### Capped pair

To check a fresh **capped** capture, use an output directory outside the checkout.
The export needs at least eight complete rounds in alternating order. It rejects missing metrics,
changes in presentation mode for either client and inconsistent refresh rates. The chart shows each
client's presentation mode separately. Review the map, settings, hardware and README text before publishing.

```powershell
python -I tools/readme/bench_chart.py D:/bench-out-borderless-dx12-1000/bench-results.json --scenario borderless-1000 --out D:/bench-chart
```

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
  result records what it saw and the chart footer prints it. A run that misses the mode does not count. One exception,
  recorded rather than hidden: lazer in `WindowMode=Fullscreen` with `Renderer=Automatic` cannot reach exclusive flip at
  all — Automatic resolves to Direct3D 11 on Windows (osu-framework `GameHost.GetPreferredRenderersForCurrentPlatform`),
  whose Veldrid swapchain is a windowed Win32 swapchain and nothing in the framework calls DXGI `SetFullscreenState`, so
  SDL's exclusive display-mode switch leaves its presents `Composed: Flip` (2026-12-11: present-to-display 8.2 ms, the
  same as its borderless runs). Such rounds ran fine, so they are kept, the scenario is not failed for them, and both say
  "lazer: no exclusive mode on this renderer" (`window_mode_notes` in the results, printed by the chart and the summary).
  `SizeFullscreen=9999x9999` is framework's own default sentinel for native size, not a harness error. Whether
  `Renderer=OpenGL` (the legacy GL renderer, the only one with exclusive-capability detection in the framework) reaches a
  flip on this PC is unproven — and forcing it could blind the GDI pixel guards used to drive lazer in a true exclusive
  surface — so the harness does not force it; try it by hand in `framework.ini` for one short exclusive run to find out.
- **Nothing hides a gap.** A client that is skipped or fails in some round, or runs in the wrong mode (other than the
  lazer exclusive limitation above), makes the scenario `incomplete` (exit code 2, reasons in `incomplete_reasons`, stated
  under the chart legend and in its footer). A client with two failures and no good run is not tried again that scenario.
  There is no summary file that leaves it out.
- **Median and spread.** Every metric is the median over the rounds with p25, p75, min and max and the round count.

## Run the benchmark

One command, from an administrator terminal (Start, type `powershell`, right-click, "Run as administrator"), before you leave the PC:

```
cd C:\Users\nevi\Documents\osu-rs
powershell -NoProfile -ExecutionPolicy Bypass -File tools\bench\run-all.ps1
```

It takes about 3 hours and needs nothing from you until the summary. The script is elevated, so the harness starts PresentMon
(`.tools\presentmon\PresentMon.exe`) itself: there is no scheduled task, job queue or second privilege level. A harness that is
not elevated refuses with "run this from an administrator terminal" before it starts anything (`--presentmon-mode off` still
runs everything except PresentMon, to test the automation; the scenario is then marked incomplete and holds no frame numbers).

`run-all.ps1`:

1. checks that it is elevated, that PresentMon, the osu-rs exe, portable lazer and stable exist, and that no `osu!`, `osu-rs` or
   `osu-app` process runs (it ends only what it started, through a job object per client);
2. removes the old background task `osu-rs-bench` and the folder `C:\ProgramData\osu-rs-bench` if they are there (a link is
   removed with `rmdir` as the link, never followed);
3. runs the scenarios into `D:/bench-out` (change with `-Out`; `-Rounds 9`): exclusive, borderless, warm launch, and cold launch
   only when `RAMMap64.exe` is found (`-RamMap <path>`; start RAMMap once by hand to accept its licence; the cold command is
   `RAMMap64.exe -Et`);
4. ends with `python tools/readme/bench_chart.py D:/bench-out/bench-results.json --out D:/bench-out/svg` and prints a one-screen
   summary with every INCOMPLETE scenario named and why (also in `D:/bench-out/run-all-summary.txt`; the whole log is
   `run-all.log`). Exit code 0: all complete; 2: some incomplete or failed.

**Stable is never changed.** The script never edits stable's cfg and reads only its window layout (`run_bench.py
--print-stable-layout`: exclusive, borderless, windowed or unknown). Stable is run in the scenarios that layout fits (exclusive
for an exclusive layout; borderless, warm launch and cold launch for a borderless one), and those scenarios are run first. In the
others the scenario runs with osu-rs and lazer only, and the summary says "stable skipped". Set stable's layout in Options >
Graphics (frame limiter Unlimited) before starting, to the layout you want the stable column from; `-StableLayout exclusive|borderless`
overrides the reading, `-PlanOnly` prints the plan and exits (no elevation needed, nothing started).

The single scenarios, by hand from an administrator terminal (same `--out` for all, so they land in one `bench-results.json`):

```
python tools/bench/run_bench.py --scenario exclusive  --rounds 9 --out D:/bench-out      # gameplay, exclusive fullscreen
python tools/bench/run_bench.py --scenario borderless --rounds 9 --out D:/bench-out      # gameplay, borderless
python tools/bench/run_bench.py --scenario launch --start warm --rounds 9 --out D:/bench-out
python tools/bench/run_bench.py --scenario launch --start cold --cold-cmd "<empty the file cache>" --rounds 9 --out D:/bench-out
python tools/readme/bench_chart.py D:/bench-out/bench-results.json --assets assets.json
```

`--out` defaults to a new temp folder (`--ab`/`--workload`: `%TEMP%\osu-rs-bench`), may be on any drive, and must not be inside the repo (one resolver, `run_bench.resolve_out`, for every entry point). Invocations with the same `--out` add their
scenario to one `bench-results.json` (a rerun of a scenario replaces it); per-run folders hold the PresentMon CSV and
`run.json`. The file's top-level `date` is recomputed on every merge from the dates of the scenarios in it (each scenario
is stamped with its invocation's date; legacy scenarios without one count as the old file's date), so a folder reused days
later no longer prints the first run's date — it prints the span, e.g. `2026-12-08 to 2026-12-11`, or the single new date
once every scenario has been rerun. `--cap vsync` runs the same scenarios with every client on vsync (the late-frame counts mean most there: with
an unlimited cap most frames are never displayed); `run-all.ps1` does not run it (stable's frame limiter would need a manual change).
`--clients osu-rs,stable` runs a subset, which is then not the three-client comparison. `--pm-check` records 3 s of PresentMon on
a muted osu-rs by pid and by name. The sequence and its background are in `QUIET-PC-QUEUE.md`.

Before a real run (`run-all.ps1` checks what it can):

1. Quiet PC: close everything else, no other osu process running (lazer allows one instance, and the script refuses to
   start a client while an `osu!.exe` is running; it ends only what it started, through a job object per client). Keyboard and mouse
   stay untouched: keys go to the client window and the script stops a run if it loses the focus.
2. PresentMon needs administrator rights (ETW tracing; a normal shell in "Performance Log Users" recorded nothing on 2026-12-07), so
   the harness runs from an administrator terminal and starts `.tools/presentmon/PresentMon.exe` (2.6.1) itself. `--presentmon`
   overrides the path.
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
| lazer, stable | They have no hook. Only while the client's own window (or a window of a process it started) is on top and about the size of the desktop, the screen is sampled about every 50 ms; the milestone is the first of three consecutive samples in which at least 80 % of a 12x12 point grid is not near black, after one dark sample (their intros are mostly black, their menus draw a background over the whole screen). A pixel milestone is up to one sample late and reads the first drawn menu, not a signed-in one. Checked on 2026-12-08 with `--shots` against real launches of both: the screenshot taken at the milestone shows the main menu (lazer 7.5 to 16.5 s, stable 12 to 26 s on a busy PC). The first version sampled the whole desktop from process creation, so the user's own desktop counted as "lit": every lazer and stable launch read 0.007 to 0.014 s. `--shots` adds `shot-launch-menu.png` to each launch folder. |

Order of a launch: PresentMon starts first (by exe name, before the client exists), then the client is created suspended inside its job, then the stdout reader (osu-rs) is armed, and only then the client is resumed; the pixel sampler starts in the next statement. The launch clock starts at the resume, so a fast launch is not timed late by the harness's own set-up (the earlier version resumed the client first and read stdout and sampled pixels only after the capture was acknowledged).

If the pixel milestone never fires, the log now says why once a second (`<client> launch: ...` lines: foreground pid/exe/title/rect, desktop size, the client's windows — which half of "on top and covering the desktop" failed), the timeout reason carries the last such line, and the harness brings the client window to the foreground the same way gameplay driving does (the launch path previously never focused the window at all, while `window_covers_desktop` requires the client to be foreground; found 2026-12-11, lazer warm launch 0 of 9 while the same borderless gameplay runs worked).

`launch_to_first_present_s` (the resume to the first present PresentMon saw) is stored next to it for reference.
Launch runs in borderless only: GDI cannot read an exclusive fullscreen surface. **Cold** needs `--cold-cmd`, a command
that empties the Windows file cache (needs admin, e.g. RAMMap `-Et`), which runs before every launch; without it the script
refuses `--start cold` instead of measuring a warm start. **Warm** runs one unmeasured launch per client first so its files
are in the cache.

## What each client needs

- osu-rs: started with `<search words> --pick N --auto --skin argon`, with `OSU_RS_SETTINGS` pointing at a temp file
  (window mode and cap of the scenario, volumes as lazer's). `APPDATA`/`LOCALAPPDATA`/`HOME`/XDG roots are redirected
  into the run folder and both `osu-rs` and `osu-rs-pure` profile files are seeded there, so neither edition reads or
  writes your real profile; the real read-only lazer data and install are linked in. No `--exit-after` (that flag
  forces a window); the script ends osu-rs through its job object.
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
  in (only while seen open; if the panel opens again a moment later, the next key first closes it again, three tries, and
  no key is sent while it stays open), then P, P, P to song select, search words, Ctrl+Enter (autoplay), with the same pixel guard.
  The `osu!.exe` that the script starts is stable's updater ("osu! updater" window): after its update check it starts the
  real game as a child and exits. See "Process lineage" for what that means for stopping it.

Timing knobs (`--lazer-startup-wait`, `--stable-startup-wait`, `--lazer-play-wait`, `--stable-play-wait`,
`--osu-rs-load`, `--settle`) exist because the menus have no hook to wait on; raise them on a slow disk.

## Process lineage and crashes at start (unattended runs)

Found on 2026-12-08 (borderless run, 02:00; reproduced with `proctree.py`): the `osu!.exe` the script starts for stable is an
updater that starts the real game as a child (pid 15964 below a started pid 14276) and exits. A kill of the started pid with
`taskkill /T` follows parent links that exist at that moment, so once the updater has exited the game is an orphan and
survives. In the 02:00 run that orphan (PID 17016, not a pid the script had started) held the single-instance slot: stable
rounds 4 and 5 found "no window" (the started pid had only the updater's window, then none), and every later stable and lazer
round refused with "another osu process is running". Every client the script starts now lives in its own Windows Job Object (`proctree.Job`): the process is created suspended, put
into the job, and only then resumed, so nothing it starts can escape, and every child, grandchild and updater hand-off joins the
job by itself. Windows, focus and the measured pid come from the job's members; the end of a run (and any crash of a round)
terminates the job, which ends exactly those processes. A reused pid is not a member of anything, so it can never be touched, and
nothing is matched by parent link or by name (the first version, a 50 ms process-table watch, could adopt the child of an
unrelated new process that reused a dead member's pid). The job is set to kill its members when its last handle closes, so a driver
that is killed takes its clients with it. Every member is also appended to `<out>\started-processes.jsonl`, but that file is a
diagnostic record only: it is writable by anyone, so it is never a reason to end a process. At start the script reports what the
file lists as still running and **refuses to start while any `osu!.exe`, `osu-rs.exe`, `osu-app.exe` or `osu-pure.exe` is alive** (it ends only what it
started; close those yourself). Each `run.json` has the members (`lineage`) and what was still running at cleanup
(`ended_at_cleanup`). PresentMon follows lazer and stable by exe name (`osu!.exe`), osu-rs by pid (in a launch run by exe name too, because PresentMon is started before the client exists).

osu! stable also fails at start now and then with a stack overflow (exit code 0xC00000FD in `clr.dll`, Windows Application log
event 1000; on 2026-12-08 at 01:12, 02:00, 09:46, 10:01 and in about every other start of the tests for this change). Its
`update.log` of such a start ends at "Requesting update information..." without a result, so the cause is in stable's update check, not
in the script. A round whose client dies before it can be driven is started again, up to `--start-attempts` (3) times; the
crashes are kept in the run (`start_crashes`) and a crashed start is never measured. A client that crashes in all attempts fails
the round (the scenario is incomplete).

## Input latency without PresentMon (`input_latency.py`)

`run_bench.py` compares clients. `input_latency.py` compares two osu-rs builds on what a player feels: it plays a map muted, sends
cursor reports at a fixed rate and Z presses with SendInput, and reads the game's own diagnostics.

```text
python tools/bench/input_latency.py --exe before.exe --exe after.exe --osz map.osz --out DIR --devices mouse:1000,mouse:125,tablet:133 --cap 1000
```

- `motion_to_present`: from the raw stamp of the oldest cursor report a frame shows to the return of its present call. Neither the
  display's scan-out nor the device's own delay is in it.
- `present_return_interval` p99 belongs next to it: a pacing change that shows input sooner but draws unevenly is no win.
- It needs the focus and an unlocked desktop. A run that lost the focus says so in `away`.
- Above 1000 reports a second the injector itself takes a core: compare builds, not absolute numbers.

## Known limits

- The window starts a fixed time after play begins, not at the same map time in every client (osu-rs has no seek used
  here either); the first minute of one map is compared, with a few seconds of start-up difference at most.
- Pixel guards assume a 1920x1080-style layout with UI scale 100 %; on another setup they may refuse to type (safe) and
  the client is skipped, which makes the scenario incomplete.
- The key driving and the pixel launch milestone for lazer and stable have not been run in exclusive fullscreen yet.
- Numbers from a busy PC mean little. Run on a quiet machine.

# Paired A/B rig: osu-rs build A against build B

`run_bench.py --ab` (and `--workload`) is the rig that decides performance experiments. It requires Practice builds. Use `--scenario` for Pure. It runs only osu-rs, always
with `--mute`, always with PresentMon on the game's process, and compares two builds pair by pair. The code is in
`bench_ab.py`; the lazer and stable comparison above is unchanged.

```
python tools/bench/run_bench.py --ab A/osu-app.exe B/osu-app.exe --workload play-dense --runs 10 --seconds 30
python tools/bench/run_bench.py --workload menu-idle --exe B/osu-app.exe --runs 5      # one build, no comparison
```

Output: `<out>\session-<time>-<workload>.json` (every run, per-metric comparison, environment, order of runs) and a
`.txt` with the same table that is printed. `--out` defaults to `%TEMP%\osu-rs-bench`; per-run folders (PresentMon CSV,
the game's stdout, its diagnostics file, the temp settings) are next to them in `<time>-<workload>\runN-A|B`. The
user's `settings.json` is never used: `OSU_RS_SETTINGS` and both editions' files under the run's isolated app-data roots
hold the temp profile (borderless, `--frame-limit unlimited`). The real read-only lazer data and install stay reachable.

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

