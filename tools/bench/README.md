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
