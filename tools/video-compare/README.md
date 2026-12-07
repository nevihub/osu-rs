# video-compare

Side-by-side mp4 clips, lazer left and osu-rs right, of the same screen over the same time, so a video model can list
visible differences in motion (fades, easing, pop-ins, flicker, missing pieces). The clips are for finding leads, not for
proof: the checks in `docs/LAZER-PORT.md` stay the proof.

```sh
python tools/video-compare/video_compare.py                      # the default set, 60 fps, 3 s, 1280x720
python tools/video-compare/video_compare.py --clips player --start 5000 --dur 2000 --fps 30 --size 1920x1080
```

Run from the repository root. Output goes to `%TEMP%/osu-rs-video-compare` (`--out` changes it), one `<clip>.mp4`
plus a folder `<clip>/` with both sides' dumps and PNGs. Each clip prints one line: frames, seconds, path, and how long
each side took to capture.

## What it needs

- The built oracle (`ORACLE_EXE`, default `V:/cargo-target/ui-shot-bin/lazer-oracle.exe`) and the project .NET
  (`DOTNET_ROOT`, default `.tools/dotnet`). Build: `.tools/dotnet/dotnet.exe build tools/lazer-oracle -c Release -o V:/cargo-target/ui-shot-bin`.
- A built `osu-app` (`OSU_APP_EXE`, default `V:/cargo-target/osu-rs-w2/fasttest/osu-app.exe`):
  `cargo build --profile fasttest -p osu-app --bin osu-app` with that `CARGO_TARGET_DIR`.
- `ffmpeg` with libass (for the burned-in text) on PATH. The run needs a GPU for the oracle's window (hidden) and ours.
- Every run of our app passes `--mute`.

## How the two sides line up

The player clips use `tools/ui-compare/gameplay_fixture.py`'s clock: the oracle's `time` is `gameplay - lead_in + 256`
on its 4 ms grid. Our side is the real game's offscreen path (`osu-app --mute --auto --png-dir`, lazer's playfield and HUD; the
old `--fixture` painter has neither) on the nominal 1000/fps grid, at most 2 ms from the oracle's frame, so both halves show the same
moment. At 60 fps the frame spacing is 16.67 ms and the oracle's grid is 4 ms, so a frame may be up to 2 ms off its
nominal time on both halves alike; the burned-in `t = ... ms` is the real gameplay time of that frame.
Capture size and skin are passed to both sides. The oracle draws over lazer's background picture and we draw over black,
so the background differs: ignore it.

## Default set

| clip | screen | map | state |
|---|---|---|---|
| `main-menu` | main menu | linear.osu | made (screen time 0-3000 ms) |
| `song-select` | song select, the oracle's 3 `--scores` | linear.osu | made (1700-4700 ms: the oracle loads the score rows in wall time) |
| `player-loader` | player loader | linear.osu | made (0-3000 ms) |
| `player` | player, argon skin, gameplay 5400-8400 ms (first object at 6016) | linear.osu | made |
| `player-spinner` | player, argon skin, 43900-46900 ms (circles, sliders, a spinner) | spinner_heavy.osu | made |
| `results` | results (the oracle's made-up score) | linear.osu | made (0-3000 ms) |

The four menu clips use `osu-app --mute --screen <target> --osu <map> --png-dir <dir> --times <ms,...> [--scores N]`
(`crates/osu-app/src/offscreen_screens.rs`): the window's own `LazerMenu`, `LazerSelect` and `Flow` loader and results screens on a
stepped clock, 4 ms per frame from screen time 0, like the oracle's host. Both sides use the oracle's 4 ms grid, so `t` is the same
moment on both. Setup matched: the map imported from a temp `.osz` and selected, lazer's default background (`bg1`), no intro and no
toolbar in the menu, the made-up results score, `--scores`. Not matched: the menu's beat and music (the oracle plays lazer's menu
track), the score rows' load delay, the loader's play is never answered (the oracle's play becomes ready and the loader shows "Loading
paused..." from about 1.5 s), shared random numbers (triangles) are seeded alike but drawn in another order.
`linear.osu` has its one spinner at 98088 ms; use `--start 97500` on the player clip to see it.
To add a screen: give `capture_<screen>` the same returns as `capture_player`.
