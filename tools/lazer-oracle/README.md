# lazer-oracle

Runs osu!lazer's own code (NuGet `ppy.osu.Game` and `ppy.osu.Game.Rulesets.Osu`, pinned to 2026.1203.0) and writes its answers as JSON. Golden file format: `reference/golden/SCHEMA.md`.

## Silent operation

Rebuild before use. Run `dotnet path/to/lazer-oracle.dll --check-silence` to test device selection with simulated devices only. Stop if this fails. The framework can fall back to the speakers even when configured for "No sound". The oracle therefore blocks physical and default output devices before starting any command, including captures and child processes. Only the BASS silent mixer is allowed. The guard must install successfully on every run.

The Python capture scripts pass `--require-silent-audio` so older builds reject the command before capture. If that option is unknown, rebuild the oracle. Keep the option in place.

## Build and run

```sh
cd tools/lazer-oracle
../../.tools/dotnet/dotnet.exe build -c Release -o bin
export DOTNET_ROOT=<repo>/.tools/dotnet
../../.tools/dotnet/dotnet.exe bin/lazer-oracle.dll <command> ...
```

`make-golden.ps1` (stage `base`) rebuilds objects for six mod sets and autoplay for NM, per map in `reference/maps`; `-Stage judge` makes frames and judge files (auto on every map that has an autoplay file) and never touches the others; `-Stage samples` makes the `samples` file (NM) of every map and nothing else.

## Checking an older local capture

Rebuild the oracle first. Run these commands in Git Bash at the repo root on the capture PC. Both comparisons keep their original tolerances.

If the Classic HUD test shows scrolling replay text across the mod icon, recapture just Classic. This hides the replay message and replaces the HUD images and atlas only after the capture finishes.

```sh
bash crates/osu-lazer/check/capture_hud_only.sh "$DOTNET_ROOT" classic
cargo nextest run --cargo-profile fasttest -p osu-lazer -j 2 classic_hud_regions_match_oracle_when_settled
```

If the library comparison reports missing `title_unicode` or `artist_unicode`, generate a private index from the same library. The oracle opens a temporary copy of the database. The commands below leave the existing index alone.

```sh
(
  set -e
  scratch=$(mktemp -d)
  trap 'rm -rf -- "$scratch"' EXIT
  export OSU_REALM_ORACLE_INDEX="$(cygpath -m "$scratch/index.json")"
  tools/lazer-oracle/bin/lazer-oracle.exe library-index -o "$OSU_REALM_ORACLE_INDEX"
  cargo nextest run --cargo-profile fasttest -p osu-library -j 2 matches_the_oracle_index_field_by_field
)
```

## Commands

- `objects <map.osu> [--mods HR+DT] -o <out.json>`: playable beatmap after conversion, mods, defaults, stacking.
- `samples <map.osu> [--mods ...] -o <out.json>`: every hit sound of every object and nested object (see "samples" below).
- `autoplay <map.osu> [--mods ...] -o <out.json>`: frames of `OsuAutoGenerator`.
- `perturb <autoplay.json> --profile <timing|aim|sliders|spinners|notelock|mixed> --seed <n> [--map <map.osu>] [--mods ...] -o <frames.json>`: the same play with seeded mistakes (format: SCHEMA.md, "frames and judge"). It only edits input: the cursor path and the button holds are edited separately and written back as frames, so a click moved by 20 ms is a press frame 20 ms away with the cursor on the target (lazer's replay clock stops exactly on frame times). It never predicts a result. The map is found by md5 in `reference/maps` unless `--map` is given. Exit code 3 and no file when the profile has nothing to do on that map (no spinners, say). Same seed, same bytes.
- `judge <map.osu> <frames.json> [--mods ...] -o <out.json>`: plays the frames (autoplay or frames file) through lazer's real `ReplayPlayer` in a headless game host and writes every judgement in SCHEMA.md format, plus `step_ms`, `passes`, and what the score and health processors held: per judgement the total score, combo and health after it and the health change it applied; the health after every pass (`pass_health`); the setups of both processors (`score_setup`, `health_setup`: multiplier, maxima, drain rate, breaks, no-drain periods); and the first moment health reached the fail condition (`would_fail`). Failing is switched off (see below). A run that cannot finish ends with an error and leaves no file. `ORACLE_DEBUG=1` prints progress.
- `make-golden.ps1 -Stage judge` makes the frames and judge files (3 runs at a time, retries).

### Live Relax failure

The replay judge normally keeps playing after health reaches zero. To check whether a live play actually ends, capture the same missed notes in a live `TestPlayer` with and without No Fail. From the repository root after building the oracle, run this in Bash with `ORACLE` pointing to the executable.

```sh
mkdir -p reference/golden/relax-fail
for mods in RX RX+NF; do
  "$ORACLE" ui-tree fail --only-present --max-depth 6 --mods "$mods" --step-ms 4 \
    --skin argon --size 1920x1080 --map reference/maps/linear.osu --times 7100,13000 \
    -o "reference/golden/relax-fail/$mods.json"
done
```

`hud_score_health.rs` compares the Rust play with the two snapshots. Both plays reach zero health. Only RX alone shows the fail overlay.

### How judge is made reproducible

lazer's gameplay depends on real time in several places; judge removes each so that a run depends on the replay only:

- Host: `SteppedHost` moves the game clock by exactly `step_ms` (16 ms, a power of two so all sums are exact) per update frame. HeadlessGameHost's own clock adds real elapsed time when a host thread lags.
- Track: lazer's test track is moved by us on the update thread (in lazer's test scenes the audio thread moves it).
- Gameplay clock: `InterpolatingFramedClock.realtimeClock` (a real stopwatch) is replaced by the step clock; `DebugUtils.RealtimeClock` too.
- Catch-up: `FrameStabilityContainer.UpdateSubTree` stops its pass loop after 10 ms of real time. `LazerPatch` runs judge in a copy of the program folder whose `osu.Game.dll` has that constant changed from 10 to 1e9 (the only change to lazer; nothing in the rules). `CheckCatchUp` still fails the run if any loop ends unfinished.
- Playfield passes: `PassRecorder` (inside the playfield) notes the frame-stable `Time.Current` of every update pass; the list ends at the pass that raised the last judgement.
- Failing: `Player.CheckModsAllowFailure` returns false (same effect as the No Fail mod; the judgements are identical, only the score is halved by the NF multiplier, so the mod is not used). The note "health reached zero at ..." says where lazer would have stopped the play; `would_fail` in the file records the judgement and time. Health keeps running after that point (the Easy mod's extra lives are not spent: the oracle's override does not call the mod).
- Health and score: both processors are lazer's own (`OsuHealthProcessor`, `OsuScoreProcessor`) running inside the player. The pass recorder is the last child of the playfield, so it runs after the health processor (a frame-stable component, updated first in a pass) and after every judgement of the pass; `pass_health` is the health after the pass. Setup values that lazer keeps private (`targetMinimumHealth`, `maximumComboPortion`, the no-drain periods, ...) are read by reflection (`JudgeSetup.cs`); the health increases the drain-rate search ran over, which lazer clears, come from a probe subclass of `OsuHealthProcessor` that copies them in `ComputeDrainRate`.
- Parallel starts of several runs sometimes hang while loading: judge gives up after 40 s with an error, `make-golden.ps1` runs it again.
- `decode-sample <audio file>... -o <out folder>`: loads each file the way osu-framework loads a sample (`SampleBassFactory.loadSample`: `Bass.SampleLoad` with `Default | SampleOverrideLongestPlaying`, no float/mono flag) and writes `<file name>.sample.json`: `loaded`, BASS error, rate, channels, frame count, `original_resolution`, and every sample as the integer BASS stores (PROVEN, an oracle output). A file BASS cannot load has `"loaded": false` and the error name (lazer then plays nothing). Used by the `bass_golden` tests of `osu-audio` (skin WAVs symphonia rejects: GSM, MS ADPCM, odd `fmt ` chunks, cut-off files).
- `metadata-language -o reference/golden/metadata-language/metadata-language.json` records the title and artist shown by the framework when ShowUnicode is switched off, on and off again. The command uses synthetic metadata and a temporary configuration.
- `library-index [--data <lazer folder>] -o <out.json>`: osu!standard maps of the user's lazer library (`reference/library/index.json`).
- `skin-index [--data <lazer folder>] -o <out.json>`: every skin in the user's lazer database plus the gameplay-relevant settings of `game.ini` (`reference/library/skins.json`).

Mods: NM, HR, EZ, DT, HT, HD, joined with `+`.

`judge` works started either as `dotnet bin/lazer-oracle.dll ...` or as `bin/lazer-oracle.exe ...`; the patched copy is relaunched the same way it was started.

## samples

Built from the same playable beatmap as `objects` (`GetPlayableBeatmap`), so `index` lines up. Format: `reference/golden/SCHEMA.md`, section `samples`.

What is read from lazer's objects at run time (PROVEN, an oracle output): each object's `Samples`, a slider's `NodeSamples`, `TailSamples` and `CreateSlidingSamples()`, each nested object's `Samples` (heads, ticks and repeats take them from the slider, ticks and spinner bonus ticks are made by lazer's `UpdateNestedSamples` / `CreateNestedHitObjects`), a spinner's `CreateSpinningSamples()`, the `SpinnerBonusMaxSampleInfo` lazer's drawable builds, and for every sample its name, bank, suffix, volume, `LookupNames` (in lazer's order, as lazer writes them), the class (`LegacyHitSampleInfo`, `FileHitSampleInfo` or plain), `CustomSampleBank`, `IsLayered`, `BankSpecified`, `EditorAutoBank`, `UseBeatmapSamples`, `Filename`. `minimum_volume` is `DrawableHitObject.MINIMUM_SAMPLE_VOLUME`.

What is not read at run time (STRONG, read in the source and ported as words): the `plays` field. lazer keeps "when does this sound play" in its drawables, which this headless tool does not run for samples, so the words come from `DrawableHitObject.UpdateState` / `PlaySamples`, `DrawableSlider.Update` / `PlaySamples` / `LoadSamples`, `DrawableSliderTail.PlaySamples`, `SliderInputManager.TryJudgeNestedObject`, `DrawableSpinner.updateSpinningSample` / `updateBonusScore` and `DrawableSpinnerTick.TriggerResult`. The meaning of each word is in SCHEMA.md. A drawable's own volume floor (`MinimumSampleVolume`) is given once as `minimum_volume`.

Mods do not change any sound. PROVEN for the 16 maps with HR+DT, EZ+HT and HD: only the number of spinner ticks differs (it follows OD). The committed files are made with NM.

Coverage: `reference/maps` holds ten maps chosen for object shapes and six chosen for sounds (`snd_*`, copied from the user's library; the folder is not in git). The `snd_*` maps add per-object file names (on circles and a spinner; a file name on a slider is ignored by lazer: it reads that field for banks only), a General sample set of Drum, the sample set changing mid-slider, a slider with fewer edge sounds than nodes, a timing volume above 100, and a v3 map with short timing lines. Their `objects` file (NM) is in `reference/golden` too, so the indexes line up.

## library-index shape

```jsonc
{
  "schema": 1, "lazer_version": "...",
  "files_root": "C:\Users\...\osu\files",   // file with hash h is at files_root/h[0]/h[0..2]/h
  "set_count": 0, "difficulty_count": 0,
  "collections": [{ "name": "", "md5s": ["<difficulty md5>"] }],   // BeatmapCollection, in lazer's order (may be empty)
  "sets": [{
    "online_id": 123 /* or null */, "title": "", "artist": "", "creator": "",
    "title_unicode": "", "artist_unicode": "",  // original-language fields, empty when absent
    "date_added_ms": 0,                      // BeatmapSetInfo.DateAdded, ms since 1970
    "files": { "<file name in set>": "<sha256>" },
    "difficulties": [{                      // osu!standard only
      "difficulty_name": "", "md5": "", "osu_sha256": "<sha256 of the .osu file>",
      "audio_file": "", "background_file": "",   // names, look them up in "files"; background may be ""
      "length_ms": 0.0, "bpm": 0.0, "star_rating": 0.0 /* or null when not stored */,
      "approach_rate": 0.0, "circle_size": 0.0, "overall_difficulty": 0.0, "drain_rate": 0.0,   // BeatmapInfo.Difficulty (floats)
      "last_played_ms": 0                    // BeatmapInfo.LastPlayed, ms since 1970; the key is missing when never played
    }]
  }]
}
```

`collections`, `date_added_ms`, `last_played_ms` and the four difficulty settings were added without changing `schema`: osu-library reads older files without them. Sets marked delete-pending in lazer are left out. `length_ms` and `bpm` are the values lazer stored (length can be 0 for old imports).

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

## offsets shape

```jsonc
{
  "schema": 1, "lazer_version": "...",
  "global_audio_offset_ms": 0,                 // game.ini AudioOffset (OsuSetting.AudioOffset; default 0, range -500..500)
  "global_audio_offset_source": "game.ini AudioOffset",   // or "default (key not in game.ini)"
  "adjust_beatmap_offset_automatically": false,// game.ini AutomaticallyAdjustBeatmapOffset
  "audio_use_experimental_wasapi": true,       // framework.ini AudioUseExperimentalWasapi (lazer's own default is true, OsuGame.cs:1061)
  "platform_offset_ms_windows": -10,           // FramedBeatmapClock.updatePlatformOffset: 15, plus -25 with experimental WASAPI
  "beatmap_count": 0, "beatmaps_with_user_settings": 0,   // every ruleset, not only osu!standard
  "online_offset_available": false,            // false: this client.realm has no BeatmapSetInfo.OnlineOffset yet (realm schema < 53)
  "beatmap_user_offsets_ms": { "<difficulty md5>": 12.1 },   // BeatmapInfo.UserSettings.Offset, non-zero only; md5 = library-index "md5"
  "set_online_offsets_ms": { "<difficulty md5>": 0 }         // BeatmapSetInfo.OnlineOffset of the difficulty's set, non-zero only
}
```

`game.ini` and `framework.ini` are only read, and only the three keys above are looked at (`game.ini` also holds a login token). How lazer applies them: `osu.Game/Beatmaps/FramedBeatmapClock.cs` (chain built in the constructor, lines 85-96; values bound in `LoadComplete`, 113-131; platform offset 146-173; `TotalAppliedOffset` 185-199; `Seek` 234) and `osu.Game/Screens/Play/OffsetCorrectionClock.cs` (global, online and platform offsets are multiplied by the track rate). A positive value moves the gameplay clock forward: hit objects appear earlier relative to the audio.

## decode-head shape

`decode-head` creates the stream the way `TrackBass` does: `Bass.CreateStream` with `Decode | Prescan` (16-bit, no float flag), then `BassFx.TempoCreate(Decode | FxFreeSource)` with TrackBass's tempo attributes, then `BassFx.ReverseCreate(5, Default | FxFreeSource | Decode)` with direction forward (TrackBass sets it in `setDirection`; the reverse stream starts out reversed). `--chain full` (default) reads that last stream, the one TrackBass plays; `--chain raw` reads the plain decode stream. The two differ by 1 to 14 steps of 16 bits on a few samples (the tempo stream's float round trip) and never in timing (PROVEN, 22 files). The "no sound" device is used (`Bass.Init(0)`): nothing is played. `--seek-ms T` does what `TrackBass.seekInternal` does (`ChannelSeconds2Bytes`, `ChannelSetPosition`) before reading; BASS lands on `round(T * rate / 1000)` frames (PROVEN, 3 positions). Differences from TrackBass: the file is read from memory instead of through file callbacks, and BASS's mixer (resampling to the mixer's rate) is not in the chain.

```jsonc
{ "schema": 1, "file": "", "bass_version": "2.4.18.3", "flags": "", "chain": "full",
  "sample_rate": 44100, "channels": 2, "bitrate_kbps": 0,
  "length_bytes": 0, "length_frames": 0, "length_ms": 0.0,   // BASS's length of the whole file (with its own gapless trimming)
  "seek_ms": 700, "seek_frame": 30870,                        // only with --seek-ms
  "frames": 4000, "first_nonzero_frame": 392,                 // -1: none in the frames read
  "samples": [ 0, 0, ... ] }                                  // 16-bit, interleaved, frames * channels values
```

## ui-tree (spike)

`ui-tree <target> [--map <map.osu>] [--size 1920x1080] [--times 0,100,500,2000] [--step-ms 4] [--max-depth N] [--only-present] [--skin argon|argon-pro|triangles|classic|retro] [--pixels [--renderer d3d11|vulkan|gl] [--window hidden|visible]] -o <out.json>`: hosts one lazer component or screen in a headless game host and writes its drawable tree at each time. With `--pixels` the same run happens on a real GPU window and one PNG per snapshot is saved next to the JSON (see "Pixels" below). Format: `reference/golden/SCHEMA.md`, section `ui-tree`.

Targets (all need no window, sound device or network): `argon-accuracy`, `argon-combo` (a counter changed at t=0), `hud` (Player.HUDOverlay of an autoplay run, default skin Argon), `player` (the whole Player screen incl. the playfield with hit circles, sliders, spinners, approach circles, judgements, cursor; use `--only-present` and times like 3000,6000,10000, gameplay time is in `gameplay_time`), `pause` (PauseOverlay after `Player.Pause()` at t=0), `pause-menu` (see below), `player-loader`, `results` (`SoloResultsScreen` with a made-up ScoreInfo), `song-select` (`SoloSongSelect`, the map imported from a temp `.osz`), `fail` (a normal `TestPlayer`, no input, no mods: health drains to zero and lazer's own fail sequence and `FailOverlay` appear after about 8.6 s of game time on `linear.osu`), `main-menu` (lazer's `MainMenu` screen with a logo container and notification overlay and music controller as `OsuGame` provides them; first state, the logo alone), `main-menu-top` (the same with `ButtonSystem.State = TopLevel` at t=0, as after a click on the logo). The `main-menu*` targets apply `--setting` (2026-12-14): `--setting MenuTips=off` hosts the menu with the tip panel faded out and empty, golden `reference/golden/ui/mm-a/main-menu-tips-off.json` (test `main_menu_slice.rs` `tree_main_menu_tips_off_1080p`). The map targets need `--map`; use `reference/maps/linear.osu` (a spinner is in `reference/maps/spinner_heavy.osu`, `DrawableSpinner` from about 43.7 s of game time; capture with `--times 43900,44600,45300`).

How it is made reproducible: the host is lazer's own `OsuGameBase` in a `HeadlessGameHost` (a copy of the `judge` stepped host) with its window size set from the `WindowedSize` setting, inside `ScalingContainer(ScalingMode.Everything)` as in `OsuGame` (UI scale 1, so 1080p shows 1365x768 UI units). The game clock is frozen while the target loads (its async loads run in real time on thread-pool threads), is let go when the tree has not changed in size for one second of wall time (`ORACLE_SETTLE_MS`), and then moves `--step-ms` per update frame; snapshots are taken after the frame's layout. The gameplay clock's real-time stopwatch is replaced as in `judge`. Storage and realm live in a temp folder that is deleted at the end; the user's lazer data is not touched. `ORACLE_DEBUG=1` prints lazer's log, `ORACLE_TIMEOUT_S` (default 120) the wall-time limit.

### Scripted input and event trace (`--script`, `--trace`, `--import-maps`)

`ui-tree <target> ... --script <input.json> [--trace] [--import-maps a.osu+b.osu,c.osu,...]` drives the target with timestamped input and records an ordered trace of what lazer does with it (samples played with name, store, volume, balance, frequency; key bindings as resolved; hover and click handlers; screen push/exit; overlay show/hide; state probes). `--script` implies `--trace`; `--trace` alone records without input. Both formats are in `reference/golden/SCHEMA.md`, "Events: scripted input and the trace".

Files: `UiInput.cs` (script parser, `ScriptedInputHandler`: an `InputHandler` in the root input manager that the host feeds), `UiTrace.cs` (Harmony hooks, read-only, `Lib.Harmony 2.4.3`; trace writer), `UiGameTrace.cs` (script injection per update frame, probes, determinism pins). Scripts: `scripts/pause-events.json`, `main-menu-events.json`, `main-menu-quit.json`, `song-select-events.json`; capture with `tools/ui-compare/capture-events.sh <folder>`, compare with `ui_compare.py trace` and `dirs`, prove with `tools/ui-compare/prove-trace.sh`.

Debug switches (environment, off by default; they change nothing in a normal run): `ORACLE_ISOLATE=1` makes the PNG of a snapshot show the dump root's subtree alone (every other child on the way down from the game gets a transparent `Colour` for the captured frame only; the tree dump and the trace are untouched), so a pixel check of one overlay does not depend on the game behind it (goldens in `reference/golden/ui/events-iso` and `events720-iso`; the edge pixels of some glyphs differ between two oracle runs by up to 24/255, which is the atlas packing order of the whole game). `ORACLE_RNG_LOG=<file>` writes every draw from `osu.Framework.Utils.RNG` with the time, the calling methods and, for each `TrianglesV2.Reset`, the draw index, width and parents: it showed that the `pause-menu` target draws 10 numbers for the cursor smoke before anything and that the `SkipOverlay` button's triangles reset 4 ms after the overlay's.

New target `pause-menu`: a live `TestPlayer` (not a replay) paused at t=0, dump root `PauseOverlay`. The older `pause` target never shows its overlay (the replay refuses `Pause()`).

`ORACLE_DIALOG=clear-scores` with the `dialog` target pushes a `BeatmapClearScoresDialog` over a fixed beatmap (Artist / Title / Author / Hard) instead of the `ConfirmExitDialog`; script `scripts/dialog-clear.json`, golden `reference/golden/dialog-events/clear-scores.json`, test `overlays_oracle_dialog.rs` `clear_scores_dialog_matches_lazer`.

New target `collections-dialog` (`CollectionsDialogTarget.cs`): lazers `ManageCollectionsDialog` shown at t=0 in a holder with a `MusicController` and a `DialogOverlay` (the dump root, so a delete confirmation is in the dump), over a scratch realm seeded with three collections with fixed IDs (`00000000-0000-0000-0000-00000000000<i>`: Favourites with 2 beatmap hashes, Practice with 0, To farm with 1). Script `scripts/collections-dialog.json` creates a collection through the new-collection entry, renames one in place, filters with the search box, deletes the empty one at once and the other after holding the `DeleteCollectionDialog` button; golden `reference/golden/collections-dialog/manage-collections.json`, test `collections_dialog_oracle.rs`. Capture with `ORACLE_SETTLE_MS=3000` (the list items load async): two runs agree apart from the scrollbar at 600 ms and float layout values within 0.15 px, traces identical. With `--import-collection-db <file>` the three seeds are replaced by the `stable-collections` seeds (`Favourites` with one md5 shared with the file and one not, `Other`, GUIDs `11111111-...`/`22222222-...`) and lazers real `LegacyCollectionImporter.Import` runs over the file before the dialog loads; captured without a script, the merged names and counts are the whole point (file-created collections' random GUIDs and `LastModified` never reach the dump: no collection IDs or dates are in it). Command (from the repo root, after building as above): `ui-tree collections-dialog --import-collection-db reference/oracle-inputs/stable-import/collection-normal.db --times 600,1200 -o reference/golden/collections-dialog/manage-collections-stable-import.json` with `ORACLE_SETTLE_MS=3000`; test `collections_dialog_stable_import.rs` (in `crates/osu-app/tests/it/`). In this mode the stepped clock stands still from the dialog's first present frame until one list item per collection exists, so two runs are identical apart from `wall_ms` (captured twice on 2026-12-14; without the hold they differed by up to 1 px at 600 ms). The `song-select` target also caches a `ManageCollectionsDialog` and a `DialogOverlay` beside the screen stack (as `OsuGame` does), so the panel menu's Collections sub menu ends with "Manage..." (golden `ui/events/song-select-panel-menu.json` recaptured).

New target `profile` (`ProfileTarget.cs`): lazers `UserProfileOverlay` shown at t=0 (`ShowUser` for user 424242 "Test Player") with `DummyAPIAccess.HandleRequest` answering from fixed data: `ProfileOrder = ["top_ranks", "historical"]` (so only those sections' requests arrive), statistics PP 12346 / accuracy 98.7654 / play count 123456, a rank history of 88 fixed values, monthly play counts Jan 2026 = 10, Mar 2026 = 30, Apr 2026 = 5 (February filled with 0 by lazer), no achievements, best scores count 60 of which the first five are fixed (`Best Song 0`..4 by Some Artist, Insane, pp 1000/990/980/970/960, ranks X/X/S/S/A, mods [HD,DT]/[HR]/[]/[HD,DT]/[HR], ended at fixed dates in 2026) plus the one probe item the container's limit+1 request asks for; pinned, firsts, recent and most-played answer empty. The window is 1200x2400 because lazer loads the Best rows only while their section is on screen (at 1920x1080 the header hides it and they never come). The Best request is answered at 2000 ms of game time and the stepped clock stands still until the five rows and the avatar exist, so the snapshots at 300 and 6000 ms are the same in every run (captured twice, identical, 2026-12-14). Golden `reference/golden/profile/overlay.json`, test `crates/osu-lazer/tests/it/profile_overlay_oracle.rs`. Capture (build once, as at the top of this file; run from the repo root):

```sh
export DOTNET_ROOT=<repo>/.tools/dotnet
.tools/dotnet/dotnet.exe tools/lazer-oracle/bin/lazer-oracle.dll ui-tree profile --only-present --size 1200x2400 --step-ms 4 --times 300,6000 -o reference/golden/profile/overlay-a.json
.tools/dotnet/dotnet.exe tools/lazer-oracle/bin/lazer-oracle.dll ui-tree profile --only-present --size 1200x2400 --step-ms 4 --times 300,6000 -o reference/golden/profile/overlay-b.json
python -I tools/ui-compare/ui_compare.py tree reference/golden/profile/overlay-a.json reference/golden/profile/overlay-b.json
```

The third command is the same-dump check: two fresh runs must PASS at both snapshots (only `wall_ms` differs, which the tree compare ignores); then `overlay-a.json` becomes `reference/golden/profile/overlay.json`. The row dates are `DrawableDate` humanisations against the wall clock, so they are cut by the test, not by the capture.

`--import-maps`: with `song-select`, imports more beatmap sets into the temp library so the carousel has several (comma separated sets, `+` joins the difficulties of one set). The set of `--map` is the first.
`--collections N`: with `song-select`, writes N (up to 18) made-up collections into the scratch realm (names from a fixed list: "Favourites", "Practice", "To farm", ...; collection i holds every third imported difficulty by MD5, starting at i % 3; collection i has the fixed ID `00000000-0000-0000-0000-00000000000<i+1:zero-padded>`, so `--setting SongSelectCollectionFilter=<id>` presets the saved filter a reopened game restores - goldens `ui/events/song-select-collection-{restore,fallback}.json`, test `song_select_collection_restore.rs`). The collection dropdown lists them. Script: `scripts/song-select-dropdown.json` (open the dropdown over 14 rows, wheel, typed search, Down/Up/PageDown/Home/End, Escape, Enter); golden `reference/golden/ui/events/song-select-dropdown.json`, checked by `crates/osu-lazer/tests/it/song_select_dropdown.rs`. Findings of its trace: typing filters the rows (each space separated word must be in the row's text, ignoring case) and preselects the first match; Up and Down are `GlobalAction.SelectPrevious/SelectNext` handled by the menu; PageUp and PageDown scroll the menu a page and Home and End scroll it to its start and end (the menu's scroll container takes them before the menu does); Enter commits the preselection and closes the menu (`UI/dropdown-close`, then `Keyboard/key-confirm` as the song select's search box takes the focus back); Escape clears the search term first, then closes the menu; opening the menu scrolls it to the start; two oracle runs agree on the rows, the menu and the set count (the loading layer after a filter finishes in wall time, so the rest of a dump differs).
`--scores N`: with `song-select`, writes up to 3 local scores for the selected difficulty into the scratch realm (the Ranking tab lists them): "oracle" (S, 1,234,567, HD+DT, 3.5 days old), "Second Player" (A, 987,654, no mods, 2.5 hours old), "Third" (B, 654,321, HD+HR+DT+FL, 200 days old). Scripts: `scripts/song-select-scores.json` (hover two rows), `scripts/song-select-score-menu.json` (right click a row: the context menu opens), `scripts/song-select-details.json` (the Details tab). Row loads are async: keep snapshots 1700 ms or later (the trace of the sample plays is wall-time dependent, compare trees only).

Panel background pictures (2026-12-11, `ORACLE_PANEL_BG`): with `song-select`, env `ORACLE_PANEL_BG=<picture file>` packs that picture (under its file name) into every imported set's `.osz`, for captures of `PanelSetBackground`'s picture on sets whose `.osu` files name it (test sets in `reference/test-sets/panel-bg/`: generated gradient `panel-bg.png` and two copies of `linear.osu` naming it). `--setting SongSelectSortingMode=Difficulty` presets the saved sort, so standalone panels are built during the load (deterministic stepped timing) instead of after the async filter a sort script change lands in wall time. Goldens `reference/golden/ui/panel-bg/{set,standalone}.json` (each captured twice, trees and PNGs identical): `ui-tree song-select --map reference/test-sets/panel-bg/normal.osu --times 0,20,40,60,80,100,120,160,200,300,400,500,600,1000 --pixels` for the set panel; the same times with `--map reference/maps/snd_vol.osu --import-maps "reference/test-sets/panel-bg/normal.osu+reference/test-sets/panel-bg/hard.osu" --setting SongSelectSortingMode=Difficulty` for the two standalone panels of the panel-bg set (the `snd_vol` standalone never gets a sprite). Both runs were made with `ORACLE_PANEL_BG` set to the test-set picture. Test: `crates/osu-lazer/tests/it/song_select_panel_bg.rs` (fade starts in the goldens: set panel 72 ms; standalones 56 ms and 72 ms, each its own centre-out trigger).

Text box mouse (2026-12-11): script `scripts/text-box-mouse.json` on the `song-select` target (one set) types "hello world" into the search box, sleeps so the carousel's async filter lands, then clicks in the right half of 'r', shift-clicks in the left half of the first 'l', drags from 'h' to 'w', double-clicks "world", double-clicks and drags to 'e' (word-wise), and triple-clicks (select all); snapshots after each stage (`4000,4900,5500,6300,7000,8000,8800`). Golden `reference/golden/text-box-mouse/events/text-box-mouse.json`; test `crates/osu-lazer/tests/it/text_box_mouse_oracle.rs` compares the text box's text, caret and selection (from the caret node's position/width) and the `Keyboard/` samples. Two fresh runs agree on those fields; the whole dump does not repeat (the wall-time filter's placeholder/loading-layer animations, as with `song-select-search-keys`).

Text box IME (2026-12-11): script events `ime_composition` (`text`, `sel_start`, `sel_length`; empty text is a cancel) and `ime_result` (`text`) drive the focused box through `TextInputSource.TriggerImeComposition`/`TriggerImeResult` (the framework's own test hook, as in `ManualTextInputSource`). Script `scripts/text-box-ime.json` on the `song-select` target (one set) composes にほんご kana by kana with a moving IME selection then a kanji result, a candidate changing only the middle, a composition over a select-all, a cancel by empty composition, Left/Backspace/Ctrl+A while composing and after, a click inside and a click outside (focus loss) mid-composition, a result with no composition, and a composition at the 1000 length limit; snapshots after each step (`1000,1500,1900,2300,2700,3500,3900,4300,4700,5700,6000,6400,6800,7900,8300,8700,9400,9800,10152,10400,11000,11400,11752,12700,13300,13800,15200,16500,17200,17800`). Golden `reference/golden/text-box-ime/events/text-box-ime.json`; test `crates/osu-lazer/tests/it/text_box_ime_oracle.rs` replays the IME steps as winit events through the translator and text box and compares text, caret and selection, character positions and alphas (composing 0.6, finalized 1), the search text and the `Keyboard/` samples. Two fresh runs are identical in those fields.

Pins that make traces repeat: the host clock is frozen while a pushed screen loads; the beatmap clock's real-time stopwatch is replaced by the step clock; every beatmap's track is stepped; the mouse is "in the window" and the game "active". Limit: async loads after a beatmap change (song-select details wedge) finish in wall time, so keep snapshots 650 ms or more after one.

### Menu backgrounds

`capture_port.py --only backgrounds` runs `menu-backgrounds`. The probe supplies local picture access, a built-in skin, a custom skin, a test beatmap and preloaded seasonal lists to lazer's own `BackgroundScreenDefault` and `SeasonalBackgroundLoader`. It records the actual scheduled delay, type and texture of the queued drawable and passes it to `displayNext` without running the asynchronous texture load. The fade and lifetime come from that drawable. No API provider, account, wall-clock download or storyboard is involved. Offline osu-rs always allows local picture sources.

### Beatmap hitsounds

`capture_port.py --only hitsounds` imports `scripts/beatmap-hitsounds.osu` and five tiny silent WAVs into a scratch Realm. The real Classic player autoplays the seven circles with map samples on, off, and on with map skins and colours disabled. `UiTrace` identifies a sample from the working beatmap's own store by object identity. Each trace contains every channel the player starts, including layered hits, a missing filename and a numbered bank fallback. The script tries up to four runs and saves the first complete trace reproduced by a second run. The first hit at 2256 ms can report full health as 1 or 0.9999999993982326. When checking a saved pair, `--verify` treats the health and failing-layer readings as full if both agree within one billionth of 1 at that instant. It compares every audio event exactly.

### Menu music navigation

`capture_port.py --only music` runs `ui-tree song-select --music-navigation` in a scratch Realm with one, three and five sets. The probe records the controller's playlist order, seeds the framework RNG and steps the real next and previous commands. It stops the virtual track before seeking to 4999, 5000 and 5001 ms, so the restart decision uses the requested time. It also follows history across changes to the random algorithm and attempts both directions with controls disabled. The probe runs the controller scheduler in isolation so animations do not consume random draws during navigation.

### Deleting an imported set

`capture_port.py --only deletion` runs `ui-tree song-select --set-deletion` on three sets imported into a scratch Realm. The script right-clicks a different set from the one selected, opens Delete, releases the first hold early, then holds to confirm. The snapshots capture the dialog overlay, selected difficulty hash, usable sets from the beatmap manager and visible set panels. The final snapshot gives the carousel time to process the Realm notification.

### Converted beatmaps, Windows-key blocker, high-precision mouse

`converted-filter <maps folder>`: runs lazer's real `BeatmapCarouselFilterMatching.CheckCriteriaMatch` with only `Ruleset` and `AllowConvertedBeatmaps` set, over every `.osu` in the folder (decoded by lazer's `Decoder`) plus synthetic taiko/catch/mania entries, for every selected ruleset; golden `converted-filter/converted-filter.json`, test `converted_filter_oracle.rs` (osu!standard selected: both settings show the same maps).

`win-key-blocker`: drives lazer's real `GameplayWinKeyBlocker.updateBlocking` through a one-bindable-at-a-time sequence of playing state, window focus and the `GameplayDisableWinKey` setting. The class lives in the `osu.Desktop` exe assembly, which no NuGet package publishes, so the csproj compiles that one file verbatim from the pinned upstream source (`reference/upstream.lock`, the same tag as `ppy.osu.Game`); its `WindowsKey` hook is a recording stub and no hook is installed. Golden `win-key-blocker/win-key-blocker.json`, test `win_key_oracle.rs`.

`high-precision-mouse`: initialises lazer's real framework `MouseHandler` on a fake ISDLWindow (as `settings-a` does) and drives `UseRelativeMode` live: relative deltas scaled at 1.00x/2.00x/0.50x, the unconfined exit with its host-cursor handoff, absolute reports unscaled while off. Golden `high-precision-mouse/high-precision-mouse.json`, test `high_precision_mouse_oracle.rs`. UserInputManager's confinement clamp is not exercised.

### `filter-query` and the `sleep` event

`filter-query <queries.txt>`: for each line runs lazer's `FilterQueryParser.ApplyQueries` (by reflection) and writes the ranges, text filters, status set and tags it made as JSON (`tools/lazer-oracle/scripts/filter-queries.txt`, golden `filter-query/filter-query.json`). Relative `last_played` dates are written as `min_age_s` / `max_age_s`, so the output does not depend on the clock.

Script event `sleep` (`ms` > 0): waits in wall time while the stepped clock stands still. The carousel filter runs on a background task whose result lands in wall time; sleep at least 400 ms after the action, then snapshot.

### Pixels (`--pixels`)

`UiShotHost.cs` runs a single-threaded osu-framework `DesktopGameHost` with a stepped clock, no hardware input and the "No sound" device. The SDL3 window uses Veldrid with Direct3D 11 on Windows, Veldrid with Metal on macOS, and OpenGL on Linux. Each draw reads back the swap chain just before presenting. The host fails the run if a second update intervenes between dumping a tree and reading its pixels. The PNG dimensions match the client area (default 1920×1080). A hidden run suppresses the initial window reveal on macOS and Linux. On Windows it hides the window after its first frame, which can briefly appear. `--window visible` keeps it open. `ORACLE_TIMEOUT_S` defaults to 120 seconds.

Targets added 2026-12-08: `resume` (a live play paused at `--pause-at` (default 600 ms; pause after the first object, or `Player.IsBreakTime` makes lazer resume at once), dump root `DrawableRuleset.ResumeOverlay`, i.e. `OsuResumeOverlay`; each snapshot has a `"cursor"` member with the gameplay cursor's `State`, `LastFrameState`, centre and hover; script `scripts/resume-events.json`, capture `crates/osu-lazer/check/capture_resume.sh`). Hit-key resume is the same target with `scripts/resume-keys.json` (Z off the orange cursor at 6000 ms, X on it at 6800 ms; golden `reference/golden/resume/resume-keys.json`, capture `crates/osu-lazer/check/capture_resume_keys.sh`). The same target with `--mods AP` (or TD) plays with those mods, so the dump root is the ruleset's `DelayedResumeOverlay` instead: the countdown after Continue at 5000 ms, a click at the centre at 6200 ms that changes nothing, samples at 5200/5868/6536/7200 ms (golden `reference/golden/resume/resume-delayed.json`, two runs identical apart from `wall_ms`, script `scripts/resume-delayed-events.json`, capture `crates/osu-lazer/check/capture_resume_delayed.sh`). Added 2026-12-09: `intro-screen -o out.json` (`IntroScreenProbeCommand.cs`: the `IntroScreen` shell's themed hash/file, seeya and welcome samples and delays, the 8 s safety and `StartTrack`'s 2600 from the methods' IL; golden `reference/golden/intro-screen/intro-screen.json`). The `fail` and `resume` snapshots also carry `"player"` (health, the failing layer's frame time and `Current`; `check/capture_failing_layer.sh`). `results --hit-events` is captured for the statistics panel by `check/capture_results_stats.sh` (its whole file differs between runs in the avatar's alpha and the spinner's trace times; `check/type_subset.py` cuts the `StatisticsPanel` subtree, which is identical).

Results, added 2026-12-09 (`ResultsOracle.cs`, capture `crates/osu-lazer/check/capture_results_oracle.sh`): `ORACLE_RESULTS_IMPORT=1` imports the map into the scratch realm (as `ORACLE_MOD_IMPORT=1` does for mod-select, with the same per-frame wait for the difficulty cache) and the made-up score points at the realm beatmap, so `PerformanceBreakdownChart` computes a real breakdown; each snapshot then carries `"pp_chart"` (the chart's texts in tree order and every `Bar.Length`). `ORACLE_RESULTS_LOCAL=1` also writes a realm `ScoreInfo` sharing the made-up score's `Hash`, so `ScoreDownloadTracker` reports the replay `LocallyAvailable`. `ORACLE_RESULTS_SECOND=1` shows an `OracleResultsScreen` whose `FetchScores` returns one more made-up score ("second", B, position 2), so a contracted panel can be clicked to expand it. Goldens: `reference/golden/results-pp/results.json` (import + hit-events, Enter at 1500 ms, 1900/2400/5000 ms; tests `results_oracle_pp.rs`), `results-local/results.json` (local, flair, click the `DownloadButton` at 1500 ms, 500–3000 ms; `results_oracle_replay.rs`), `results-second/results.json` (second score, flair, click the second `ScorePanel` at 1500 ms, 0–3000 ms; `results_oracle_panel.rs`, compared at 3000 ms). The `player-loader` snapshots now also carry `"track"` (the loader's `volumeAdjustment` value and both audio filters' cutoffs, by reflection); golden `reference/golden/ui/player-loader/track/player-loader.json` (test `loader_oracle_track.rs`).

Mod select, added 2026-12-08: `mod-text -o out.json` writes `Mod.SettingDescription` (label, value pairs) of every osu!standard mod with each setting changed alone and all together (the oracle picks the values and writes them out), plus `ModUtils.CalculateRateWithMods` of a dozen sets of mods (golden `reference/golden/mod-select-text/text.json`, test `mod_select_text.rs`; the text is `LocalisableString.ToString()`, so percents come out in the invariant culture, "90.3 %"). The `mod-select` target reads two environment variables for the two mod select settings: `ORACLE_MOD_HOTKEYS=classic` and `ORACLE_MOD_SEARCH_FOCUS=off`. Scripts `mod-select-panels.json` (Sequential hotkeys, incompatibility dimming, the customisation panel and the rate slider, footer counters), `mod-select-hotkeys-classic.json` (with `ORACLE_MOD_HOTKEYS=classic`), `mod-select-no-focus.json` (with `ORACLE_MOD_SEARCH_FOCUS=off`) give `reference/golden/mod-select-panels/{panels,classic,no-focus}.json`, checked by `mod_select_panels.rs`; each captured twice, identical apart from `wall_ms`. Capture: `ui-tree mod-select --map reference/maps/linear.osu --size 1920x1080 --times <list in the test> --script tools/lazer-oracle/scripts/<script>.json -o <file>`. Added 2026-12-08: `ORACLE_MOD_IMPORT=1` imports the map into the scratch realm (as the song select does) so `BeatmapInfo` has its BPM and `BeatmapDifficultyCache` its star rating; the host then waits each frame until the cache's thread is idle, so a rating arrives in the same frame in every run (without it the star roll differs by 1e-4 px between runs). `ORACLE_MOD_TOOLTIPS=1` puts the overlay under an `OsuTooltipContainer` (no cursor) and dumps from it. Goldens `reference/golden/mod-select-map/stars.json` (`ORACLE_MOD_IMPORT=1`, script `mod-select-panels.json`, the times of `mod_select_panels.rs`) and `tooltip.json` (both switches, same script, times 16300, 17000, 17200, 17400, 17600, 18400, 18600, 18700, 18800, 19000), checked by `mod_select_footer_map.rs`; each captured 2 to 3 times, identical apart from `wall_ms`. With `ORACLE_MOD_PRESETS=1` (use it with `ORACLE_MOD_IMPORT=1` and `ORACLE_MOD_TOOLTIPS=1`) `ui-tree mod-select` writes three `ModPreset`s to the scratch realm, builds the overlay with `ShowPresets = true` and runs `scripts/mod-select-presets.json` (hover a preset, filter by typing, the add popover with a name and description, save, the edit popover through the context menu); golden `reference/golden/mod-select-presets/presets.json`, test `mod_select_preset_oracle.rs`. The snapshot times must reach the script's last event (22500 ms).

Reproducibility pins (all runs): fixed date for made-up scores, seeded `RNG`, `CursorTrail` clock, stepped track in `song-select`, dummy API in the menu targets, screens pushed 5 frames late. Results (3 fresh runs, 11 of 12 targets bit-identical, `song-select` within 1/255): `reference/golden/SCHEMA.md`, "ui-tree". Compare tool and planted-error proof: `tools/ui-compare/` (`ui_compare.py`, `capture-all.sh`, `prove.sh`, `plant.py`, `window-probe.ps1`).

Known limits: PNGs depend on the GPU and driver that drew them; only English text (the oracle runs with `InvariantGlobalization`, so lazer's localisation stores for other languages fail to load: harmless noise in the log); the toolbar, the background stack of `OsuGame` and the overlays it owns are not hosted (the menu shows lazer's default seasonal background by itself, no toolbar); beat-synced drawables follow lazer's audio track, which is not stepped in `song-select`; disposing a half-loaded screen can throw inside lazer (ignored when the snapshots were taken); a dump takes 1.5 to 5 s of wall time.

- `stable-collections <inputs folder> -o <out.json>`: lazers `LegacyCollectionImporter` over the four fixed `collection.db` inputs in `reference/oracle-inputs/stable-import/` (normal: 4 collections incl. a Japanese name and a 130-byte name; truncated mid-second-name; empty; null first name). Prints what the private `readCollections` returns per file (by reflection), then for the normal file seeds a scratch Realm with fixed-GUID collections "Favourites" (one md5 shared with the file, one not) and "Other", runs `Import(stream)` and prints every Realm collection in stored order (`id` is the fixed GUID for seeded collections, `null` for file-created ones, whose GUIDs lazer generates randomly). Golden `reference/golden/stable-import/collections.json`; command: `stable-collections reference/oracle-inputs/stable-import -o reference/golden/stable-import/collections.json`.
- `legacy-score-convert <maps folder> -o <out.json>`: lazers stable-score conversion (`LegacyScoreDecoder.PopulateMaximumStatistics` then `StandardisedScoreMigrationTools.UpdateFromLegacy`, the order a real import makes) for fixed cases. Maps: the reference maps the Rust converter tests use (`linear`, `repeat_sliders`, `snd_spin`, `spinner_heavy`, `long_hard`, `stacks`) plus synthetic circles-only, single-spinner and single-repeat-slider maps. Legacy mod bits None, HD, HR, DT, HD|DT, EZ, HT, NF, SO, FL, ScoreV2, Relax, times full-combo / mid / bad plays, plus a zero case per map. Every case carries its full input (`map_md5`, `legacy_mods`, counts, `max_combo`, `legacy_total_score`); a case where lazer throws prints `"error": "<exception type>"`. Golden `reference/golden/stable-import/legacy-score-convert.json`; command: `legacy-score-convert reference/maps -o reference/golden/stable-import/legacy-score-convert.json`.
- `stable-score-import <map.osu> -o <out.json>`: lazers real stable score import. Seeds the given map in a scratch Realm, builds a temp stable folder `Data/r` holding encoder-written osu! plays of the seeded map and of an unseeded md5 (encoder `TotalScoreVersion` forced below `FIRST_LAZER_VERSION`), a hand-written taiko play (no taiko assembly is referenced; header bytes per `LegacyScoreDecoder.Parse`), a truncated file, an `.OSR` copy, a `.txt` copy and an exact duplicate, prints the file names `LegacyScoreImporter.GetStableImportPaths` yields, imports them through `ScoreManager` with `Batch = true` as `LegacyModelImporter.ImportFromStableAsync` does, and prints every resulting `ScoreInfo` sorted by beatmap md5 then date. Golden `reference/golden/stable-import/score-import.json`; command: `stable-score-import reference/maps/linear.osu -o reference/golden/stable-import/score-import.json`.

- `maintenance <mapA.osu> <mapB.osu> -o <out.json>`: Settings > Maintenance against lazers own managers on a scratch realm seeded with a fixed set (two imported sets, the first with two dummy video files; one skin; two scores; two collections; two mod presets; one hidden difficulty; two non-zero offsets). Runs `BeatmapManager.RestoreAll/DeleteAllVideos/ResetAllOffsets/Delete/UndeleteAll`, `CollectionsSettings.deleteAllCollections`, `ModPresetSettings.deleteAllModPresets`/`undeleteModPresets`, `SkinManager.Delete` and `ScoreManager.Delete` in a fixed order and writes, per action, the changed count, the notification text lazers posted and the seeded items' state (visible/pending sets with difficulties, hidden flags, offsets and video files left; skins; scores; collections; presets), plus every `DeleteConfirmationContentStrings` dialog body. Golden `reference/golden/maintenance/maintenance.json` (two byte-identical runs); format in `reference/golden/SCHEMA.md`, "maintenance"; test `crates/osu-app/tests/it/maintenance_oracle.rs`.

## Safety rule

`client.realm` is the user's real game data. The tool copies that one file to a temp folder and opens the copy in Realm's dynamic, read-only mode (no schema declared, no migration). It never opens the original and never opens anything writable. If the read-only open fails, the command stops with an error.

Target added 2026-12-08: `break-dim` (`BackgroundScreenBeatmap.DimmableBackground`, a `UserDimContainer`, with a white box as content; `ORACLE_DIM` sets `OsuSetting.DimLevel` (default 0.5), `ORACLE_LIGHTEN=off` turns `LightenDuringBreaks` off, `IsBreakTime` becomes true at `--pause-at` (default 1500 ms); the content container's `colour` is the `FadeColour(Gray(1 - DimLevel), 800, OutQuint)`). Golden `reference/golden/break-dim/`: `ui-tree break-dim --only-present --step-ms 4 --size 1920x1080 --pause-at 1500 --times 0,100,400,800,1200,1496,1500,1600,1900,2300,2700,3500`.

Added 2026-12-08: `--setting` also takes an enum member for `ScoreDisplayMode` (`ScoreDisplayMode=Classic`). The `player` and `fail` targets' per-snapshot `"player"` member now carries `score_counter` (the HUD's `GameplayScoreCounter`: `required_digits`, `current`, `displayed`, and for the Argon counter its `text` and `wireframe`). Goldens made with them: `reference/golden/score-display/` (`ui-tree player --max-depth 1 --setting ScoreDisplayMode=...`), `replay-overlay/` (`--setting ReplaySettingsOverlay=on|off`), `require-hold/` (`--setting AlwaysRequireHoldingForPause=on|off` with an Escape script), `combo-break/` (`ui-tree fail --setting AlwaysPlayFirstComboBreak=on|off`, the trace's `combobreak` sample).

## Input and metadata captures

From the repository root, use Python 3.9 or newer to rebuild these private fixtures after building the oracle. Substitute the path of your .NET host with `--dotnet` if needed. The following command also regenerates the audio probes, `settings-b` and the eight settings panel views.

```sh
python3 -BI tools/lazer-oracle/capture_port.py --oracle tools/lazer-oracle/bin/lazer-oracle.dll
```

Use `--only particles` for the two seeded cursor scripts and the real Classic player on `linear.osu`. One script issues three moves in a single step. Both record the spewer slots, including initial and current positions, velocity, rotations and lifetime. The player trace carries the replay clock’s platform offset and live kiai stars.

Use `--output DIR` for a scratch copy, `--verify` to compare without replacing anything, or repeat `--only metadata|random|screenshots|clock|frame-sync|flashlight|blinds|audio|clicks|blur|flow-dim|loader-logo|toast-dismiss|collections|panels|mod-hover|hud-hddt|hud-mod-entry|statistics|scroll|scores|deletion|music|hitsounds|backgrounds|particles|settings` to limit the groups. The script runs the oracle twice for each file. It retries the settings panel up to eight times because focus during startup can vary. By default the full traces must agree, including every event and node. The check ignores elapsed wall time and the host clock timestamps. After every requested probe has a match, the script installs the original output files unchanged.

`--only scores` runs `ui-tree song-select --scores 3 --score-refresh`. At 1500 ms the real Ranking tab refreshes its three local plays from scratch storage. The clock waits for all three replacement rows. The `leaderboard` field records each score, rank, username, position, opacity and lifetime state along with the personal-best bar. The root-only tree keeps unrelated song-select animations out of this probe.

`--only scroll` drags the scrollbar thumbs of vertical and horizontal `OsuScrollContainer` instances at 1.5× scale. Each thumb is grabbed twice, including midway along its track, and pulled beyond both ends. The snapshots contain the containers’ `Current` and `Target` values, all drawable nodes and the drag trace.

`--only statistics` opens the results for `catmull.osu` with Enter at 1500 ms. It records the first visible frame before processing the asynchronous callbacks. The stepped clock waits on the actual statistics and performance spinners until their requests finish. The test checks the complete results tree at 16 times, the visibility event and every sample in the trace. The screen entrance sound precedes tracing and has its own assertion.

`--only loader-logo` enables `ORACLE_LOADER_LOGO` for `ui-tree player-loader`. A visible song-select logo starts in the lower right and the loader moves it to the centre, tracks its slot above the title and dismisses it as play begins. The trace follows the logo in its own layer above the screen stack.

`--only toast-dismiss` right-clicks the screenshot notification at 1000 ms and samples the position, rotation, tray height and alpha through dismissal.

`--only flow-dim` exercises the beatmap background shared by song select, the loader and results. On `ui-tree break-dim`, setting `ORACLE_DIM_WHEN_IGNORED` switches the action at `--pause-at` to restoring `IgnoreUserSettings`. The probe changes from 70% user dim to song select’s 10% dim at 1500 ms and records the inner colour through the 800 ms fade.

`--only mod-hover` moves a pointer across Double Time, Hidden and Customise. It captures tooltip delays and contents, the header flash and the ranked score multiplier through selection and hover changes.

`--only hud-hddt` captures the Classic HUD every 4 ms at player entry and during rolling score changes with Hidden and Double Time. `--only hud-mod-entry` follows the in-game mod display as it appears and contracts.

`--only panels` uses two guest scores and clicks the contracted score at 1500 ms. The headless results host pauses game time while an image the framework has requested is still loading. Schedulers continue to run, so the real guest avatar, cover and their fades reach the dump. The Rust test compares all descendants of both panels in all 21 snapshots.

`--only collections` imports `linear.osu` and three collections into the headless host's temporary Realm. The script opens the results screen’s book button, removes Favourites, adds Practice, dismisses the menu and opens it again. The repeatability check covers the input positions, full visible button and popover trees, and saved membership by collection ID at all six snapshots. Other parts of the results screen load assets asynchronously. The original unfiltered capture stays in `results-collections/results.json`.

`screenshots` calls `ScreenshotManager.TakeScreenshotAsync` with the framework's one-pixel dummy renderer, scratch storage and clipboard copying and notifications disabled. It records the file extension, decoded format, dimensions, pixel and cursor visibility changes for each JPG/PNG and cursor combination. The probe never opens a window. Its source pixel is transparent. A desktop readback in osu-rs is opaque.

`random-selection` exercises `BeatmapCarousel.NextRandom` and `PreviousRandom` on a synthetic library with one or five sets. The real grouping filter supplies the item list, and the carousel resolves the selected item on each layout. It covers grouped sets, individual difficulties, filtering, history across mode changes and a press before the first layout. A fixed seed isolates the sequence of picks. Live sessions use fresh seeds.

The `inactive-volume` command exercises `OsuGame.updateActiveState` with a manual clock through focus loss, regain and interruption. `gameplay-wheel` sends real key and scroll inputs through both the global Alt handler and the player's wheel handler. The script parks the pointer away from the meters. Both probes run silently without accessing the player's settings.

`gameplay-blur` changes `BlurLevel`, the screen's `BlurAmount` and `IgnoreUserSettings` on a real `DimmableBackground`. Each of 36 samples records the current sigma, offscreen scale and scaled sigma before applying that timestamp's next target. It includes an interrupted transition. The host uses an empty picture and a manual screen clock. Run `capture_port.py --only blur` to refresh it.

`gameplay-clicks` drives the real osu!standard input manager with mouse buttons and Z/X. The 25 snapshots record its pressed actions across changes to `MouseDisableButtons`, including disabling while held, enabling while held and overlapping inputs that map to one action. Run `capture_port.py --only clicks` to refresh the trace.

`audio-gains` measures the track and sample stores in the headless game as master, music, effect and hitsound settings change. It loads the gameplay mixer of an empty osu!standard ruleset and lets the framework combine it with the hit sample store. The app tests send known sample values through the fake output device and compare the resulting channel gains at all nine combinations.

`menu-voice` uses the three intro classes' own sample loaders and the offline `IntroScreen.OnResuming` path. Each intro starts with voices on and off, then exits with each value. The probe records which welcome and piano samples loaded, counts calls to the goodbye sample, and reads the fade time and track volume curve. The background stack and virtual track are local to the probe. It never imports a themed beatmap. Run `capture_port.py --only audio` to reproduce it with the other audio probes.

When comparing a fresh pair with a saved settings panel, `--verify` allows differences in the initial focus events before the first mouse move and the random pitches of cursor taps and sidebar sounds. It still checks all scripted inputs, subsequent focus changes, sample names and levels, timestamps within the script, and every node of the panel. These allowances apply only to the comparison with a previous session.

Run the following commands from the repository root with the built oracle on your path. The tests read the JSON exactly as written.

```sh
lazer-oracle metadata-language -o reference/golden/metadata-language/metadata-language.json
lazer-oracle screenshots -o reference/golden/screenshots/screenshots.json
lazer-oracle random-selection -o reference/golden/song-select-probe/random-selection.json
lazer-oracle clock-offsets -o reference/golden/clock-offsets/clock-offsets.json
lazer-oracle confine-mouse -o reference/golden/confine-mouse/confine-mouse.json
lazer-oracle display-settings -o reference/golden/display-settings/display-settings.json
lazer-oracle ui-tree flashlight --size 1920x1080 --step-ms 4 --times 0,4,8,16,32,64,96,100,104,108,116,196,200,204,208,216,296,300,304,400,500,544,548,600,700,704,800,900,996,1000,1004,1100,1200,1300,1804,1900,2000 --script tools/lazer-oracle/scripts/flashlight.json -o reference/golden/ui/flashlight/flashlight.json
```

The clock probe reads `FramedBeatmapClock.TotalAppliedOffset` at three speeds and five global settings. The Windows inputs use the game's base and experimental WASAPI constants. On macOS and Linux the probe also runs the actual non-Windows platform selector from a nonzero initial value. This measures clock arithmetic only. It does not measure latency through a physical device.

The confinement probe builds lazer's real `ConfineMouseTracker` over fresh framework and game config bindables in a temporary storage folder. It runs all 54 combinations of window mode, minimise-on-focus-loss, playing state and the confine setting, and records the framework confine mode the tracker sets. It opens no window and moves no cursor.

The `auto-offset` command records what lazers automatic beatmap offset adjustment does with eight fixed plays: the median hit error and unstable rate from `HitEventExtensions`, the suggested offset from `BeatmapOffsetControl.computeSuggestedOffset` (by reflection), and the applied offset through a `BindableDouble` with `Current`'s range and precision, gated as in `scoreChanged` (50 timed events, the setting on, an already-applied score ignored). Golden `reference/golden/auto-offset/auto-offset.json`; test `auto_offset_oracle.rs` in osu-lazer.
The display-settings probe (`display-settings`) drives the framework/lazer display and audio-device setting logic headless on fixed fake inputs and opens no window: `SDL3Window.setupWindowing`'s WindowMode handler on an uninitialised SDL3 desktop window (supported modes, default, unsupported-mode fallback, mode/states sequence), `getBestFullscreenDisplayMode` against the SDL dummy video driver (`SDL_Init` video with `SDL_VIDEO_DRIVER=dummy`, one 1920x1080 mode), lazer's real `LayoutSettings` load+LoadComplete standalone behind an uninitialised SDL3 window carrying two fake displays (resolution lists, stored picks, windowed clamp), and `AudioDevicesSettings.updateItems` behind an uninitialised `AudioManager` with fixed device-name lists. Two runs are identical.

The metadata command toggles FrameworkSetting.ShowUnicode on real localised bindables. It records eight combinations of original and romanised titles and artists, including empty and null values.

The flashlight target uses the real OsuFlashlight drawable in the headless host. The script drives single and burst input, stationary frames and clock jumps. Each snapshot reports the position in local UI units, size, dim, smoothness, clock and elapsed frame time. The default follow delay is 120 ms. For separate experiments, set `ORACLE_FL_FOLLOW_DELAY_MS`, `ORACLE_FL_SIZE_MULTIPLIER` or `ORACLE_FL_COMBO_BASED_SIZE=off`.


`--only blinds` runs `ui-tree player --mods BL` on `spinner_heavy.osu` at 27 points around its first break. Each snapshot's `player.blinds_health` lists the health changes since the previous snapshot in order, as pairs of drawable clock time in ms and new health. The drawable test uses these as inputs. The app test supplies its own autoplay, judging and health and reads only the times and expected panel geometry.

### Native Classic pixel checks

Build the oracle and prepare the Classic textures, reference maps and autoplay files first. Use Python with Pillow and NumPy. The first command regenerates the local test skins in `.assets/test-skins`.

```sh
python3 -BI crates/osu-lazer/check/make_test_skins.py
python3 -BI tools/lazer-oracle/capture_classic_pixels.py --oracle tools/lazer-oracle/bin/lazer-oracle.dll
cargo nextest run --cargo-profile fasttest -p osu-lazer --test it legacy_pixels
```

Each case runs twice at 4 ms steps. The player hides its replay controls, HUD and background before drawing. The full playfield including the cursor and judgement bursts remains in the comparison. A case is saved only after the two complete trees agree apart from run timing fields and every PNG is byte-identical. Lazer can stop replay catch-up after 10 ms of wall time on a busy machine. The tool discards those runs and retries within a bounded number of attempts. If it fails, run the affected case on a quiet machine with `--only kiai`, for example. Use `--verify` to check an existing capture without replacing it.

The files live under `reference/golden/ui/legacy-native-<os>`. Regenerate on the GPU and driver used for the Rust comparisons. The macOS captures use Metal. A different host needs its own repeatable pair.
