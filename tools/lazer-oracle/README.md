# lazer-oracle

Runs osu!lazer's own code (NuGet `ppy.osu.Game` and `ppy.osu.Game.Rulesets.Osu`, pinned to 2026.1203.0) and writes its answers as JSON. Golden file format: `reference/golden/SCHEMA.md`.

## Build and run

```sh
cd tools/lazer-oracle
../../.tools/dotnet/dotnet.exe build -c Release -o bin
export DOTNET_ROOT=<repo>/.tools/dotnet
../../.tools/dotnet/dotnet.exe bin/lazer-oracle.dll <command> ...
```

`make-golden.ps1` (stage `base`) rebuilds objects for six mod sets and autoplay for NM, per map in `reference/maps`; `-Stage judge` makes frames and judge files and never touches the others.

## Commands

- `objects <map.osu> [--mods HR+DT] -o <out.json>`: playable beatmap after conversion, mods, defaults, stacking.
- `autoplay <map.osu> [--mods ...] -o <out.json>`: frames of `OsuAutoGenerator`.
- `perturb <autoplay.json> --profile <timing|aim|sliders|spinners|notelock|mixed> --seed <n> [--map <map.osu>] [--mods ...] -o <frames.json>`: the same play with seeded mistakes (format: SCHEMA.md, "frames and judge"). It only edits input: the cursor path and the button holds are edited separately and written back as frames, so a click moved by 20 ms is a press frame 20 ms away with the cursor on the target (lazer's replay clock stops exactly on frame times). It never predicts a result. The map is found by md5 in `reference/maps` unless `--map` is given. Exit code 3 and no file when the profile has nothing to do on that map (no spinners, say). Same seed, same bytes.
- `judge <map.osu> <frames.json> [--mods ...] -o <out.json>`: plays the frames (autoplay or frames file) through lazer's real `ReplayPlayer` in a headless game host and writes every judgement in SCHEMA.md format, plus `step_ms` and `passes`. Failing is switched off (see below). A run that cannot finish ends with an error and leaves no file. `ORACLE_DEBUG=1` prints progress.
- `make-golden.ps1 -Stage judge` makes the frames and judge files (3 runs at a time, retries).

### How judge is made reproducible

lazer's gameplay depends on real time in several places; judge removes each so that a run depends on the replay only:

- Host: `SteppedHost` moves the game clock by exactly `step_ms` (16 ms, a power of two so all sums are exact) per update frame. HeadlessGameHost's own clock adds real elapsed time when a host thread lags.
- Track: lazer's test track is moved by us on the update thread (in lazer's test scenes the audio thread moves it).
- Gameplay clock: `InterpolatingFramedClock.realtimeClock` (a real stopwatch) is replaced by the step clock; `DebugUtils.RealtimeClock` too.
- Catch-up: `FrameStabilityContainer.UpdateSubTree` stops its pass loop after 10 ms of real time. `LazerPatch` runs judge in a copy of the program folder whose `osu.Game.dll` has that constant changed from 10 to 1e9 (the only change to lazer; nothing in the rules). `CheckCatchUp` still fails the run if any loop ends unfinished.
- Playfield passes: `PassRecorder` (inside the playfield) notes the frame-stable `Time.Current` of every update pass; the list ends at the pass that raised the last judgement.
- Failing: `Player.CheckModsAllowFailure` returns false (same effect as the No Fail mod; the judgements are identical, only the score is halved by the NF multiplier, so the mod is not used). The note "health reached zero at ..." says where lazer would have stopped the play.
- Parallel starts of several runs sometimes hang while loading: judge gives up after 40 s with an error, `make-golden.ps1` runs it again.
- `library-index [--data <lazer folder>] -o <out.json>`: osu!standard maps of the user's lazer library (`reference/library/index.json`).
- `skin-index [--data <lazer folder>] -o <out.json>`: every skin in the user's lazer database plus the gameplay-relevant settings of `game.ini` (`reference/library/skins.json`).

Mods: NM, HR, EZ, DT, HT, HD, joined with `+`.

`judge` works started either as `dotnet bin/lazer-oracle.dll ...` or as `bin/lazer-oracle.exe ...`; the patched copy is relaunched the same way it was started.

## library-index shape

```jsonc
{
  "schema": 1, "lazer_version": "...",
  "files_root": "C:\Users\...\osu\files",   // file with hash h is at files_root/h[0]/h[0..2]/h
  "set_count": 0, "difficulty_count": 0,
  "sets": [{
    "online_id": 123 /* or null */, "title": "", "artist": "", "creator": "",
    "files": { "<file name in set>": "<sha256>" },
    "difficulties": [{                      // osu!standard only
      "difficulty_name": "", "md5": "", "osu_sha256": "<sha256 of the .osu file>",
      "audio_file": "", "background_file": "",   // names, look them up in "files"; background may be ""
      "length_ms": 0.0, "bpm": 0.0, "star_rating": 0.0 /* or null when not stored */
    }]
  }]
}
```

Sets marked delete-pending in lazer are left out. `length_ms` and `bpm` are the values lazer stored (length can be 0 for old imports).

## skin-index shape

```jsonc
{
  "schema": 1, "lazer_version": "...",
  "files_root": "C:\Users\...\osu\files",   // same layout as library-index
  "selected_skin_id": "<guid from game.ini, or null>",
  "selected_skin_found": true,             // false: the id is not in the database (e.g. a built-in skin)
  "settings": { "GameplayCursorSize": 0.69, "BeatmapSkins": false, ... },  // typed values from game.ini
  "skins": [{
    "id": "<guid, lower case>", "name": "", "creator": "",
    "protected": false,                    // true for lazer's built-in skins (they have no files)
    "delete_pending": false, "selected": false,
    "instantiation": "<stored text>",
    "class": "osu.Game.Skinning.LegacySkin",   // the class lazer builds: LegacySkin / DefaultLegacySkin / RetroSkin = image files + skin.ini; ArgonSkin, TrianglesSkin = built in; empty text means LegacySkin
    "files": { "<file name, may contain />": "<sha256>" }
  }]
}
```

`settings` holds only a fixed list of keys from `game.ini` (cursor size and rotation, beatmap skins/colours/hitsounds, combo colour normalisation, dim, blur, hit lighting, HUD, key overlay, score display, hitsound positional level, UI scale). The file also holds a login token; nothing outside the list is read into the output.

## Safety rule

`client.realm` is the user's real game data. The tool copies that one file to a temp folder and opens the copy in Realm's dynamic, read-only mode (no schema declared, no migration). It never opens the original and never opens anything writable. If the read-only open fails, the command stops with an error.
