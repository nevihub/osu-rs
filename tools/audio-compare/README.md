# audio-compare

What lazer and osu-rs sound like on the same play, as WAV files lined up on gameplay time, so a model that hears audio (Gemini)
and a numeric script can list the differences: a hit sound late, missing, too loud or quiet, the wrong sample or pitch, a rate mod
that shifts the music, slider and spinner sounds. Like `tools/video-compare` it finds leads; the checks in `docs/LAZER-PORT.md` stay
the proof.

```sh
python tools/audio-compare/audio_compare.py                                   # the default set: hitsounds, dt, ht, misses-spinner
python tools/audio-compare/audio_compare.py --clips hitsounds-edges --start 20000 --dur 8000
python tools/audio-compare/audio_compare.py --reuse --tol 40                  # analyse the captures already made again
python tools/audio-compare/audio_compare.py --determinism hitsounds           # each side twice, samples compared
```

Run from the repository root. Output goes to `%TEMP%/osu-rs-audio-compare` (`--out` changes it), a folder per clip:

| file | what |
|---|---|
| `stereo-mix.wav` | **lazer on the left, osu-rs on the right** (each a mono sum of its music and hit sounds). Hand this to the audio model. |
| `stereo-hits.wav` | the same for the hit sounds alone (no music) |
| `lazer-mix.wav`, `ours-mix.wav` | each side's stereo mix, 16-bit, cut to the clip |
| `lazer-hits.wav`, `ours-hits.wav` | each side's hit sounds alone |
| `report.txt`, `report.json` | the numeric compare (below) |
| `raw/` | the full captures (32-bit float, from the lead-in start) and their `.json` clocks |

Python needs `numpy` and `scipy`. Python is run without `-I` (user site-packages).

## What it needs

- The built oracle (`ORACLE_EXE`, default `V:/cargo-target/audio-compare-bin/lazer-oracle.exe`) and the project .NET (`DOTNET_ROOT`, default
  `.tools/dotnet`). Build: `.tools/dotnet/dotnet.exe build tools/lazer-oracle -c Release -o V:/cargo-target/audio-compare-bin`.
- A built `osu-app` (`OSU_APP_EXE`, default `V:/cargo-target/osu-rs-w5/fasttest/osu-app.exe`):
  `cargo build --profile fasttest -p osu-app --bin osu-app` with that `CARGO_TARGET_DIR`.
- lazer's resources extracted for osu-rs (the hit sound files; `lazer resources: ...` on a first run). No GPU, no window, no sound device.
- `reference/maps/audio-samples/sample.mp3` is the music of every clip (the test maps ship no audio).

Nothing is played: osu-rs runs on the audio engine's fake device (`AudioEngine::new_fake`), and lazer's mixers are made decoding streams
that only move when they are read. Our app run passes `--mute`, the oracle mutes its own audio session as always.

## How each side is captured

Both sides play the same map on a stepped clock (1 ms per update, `STEP_MS`) and write the mixer's output as a 44.1 kHz stereo float WAV
with a `.json` beside it that lists, for every mixer read, its first frame and the gameplay time of the update that started the sounds in it.

- **osu-rs**: `osu-app --mute --osu <map> --audio-wav out.wav --audio-music <mp3> --to <ms> [--mods DT] [--replay frames.json] [--music-volume 0]`
  (`crates/osu-app/src/audio_render.rs`): the game's own auto player (or the replay) through the judge, sound director and sound player
  into the real `AudioEngine` on the fake device, music, speed and pitch mode as in a play. The virtual clock moves only when the mixer is read.
- **lazer**: `lazer-oracle ui-tree player --map <map> --audio-wav out.wav --audio-file <mp3> --step-ms 1 [--mods DT] [--replay frames.json]
  [--audio-music-volume 0]` (`tools/lazer-oracle/UiAudioTap.cs`): lazer's `Player` as in the `ui-tree` player target, with osu-framework's
  `BassAudioMixer`s made decoding BASS streams (a Harmony transpiler on the one `BassMix.CreateMixerStream` call), one more decoding
  mixer as the tap with all of them as sources, read by exactly the host time that passed at each step, the framework in single-thread mode.
  The music is lazer's real `TrackBass` (the stepped silent track of the other targets is replaced), so its clock, the tempo change of DT/HT
  and the mixing are all lazer's own BASS.
- Each clip is captured twice per side: **mix** (music and hit sounds) and **hits** (music volume 0: it plays, so the clock is identical,
  but it is silent). The music alone is mix minus hits.

### Alignment

A clip is `[start, start + dur)` in *gameplay* time. Each side's `.json` maps mixer reads to gameplay time; the tool cuts each WAV at the
frame where its own clock reaches `start` and takes `dur / rate` of sound (a DT clip of 15 s of play is 10 s of sound). Hit sound timing
therefore shows what the player would notice: the sound against the map's time. Two limits come with the stepped clock:
- A hit sound starts at the first update that is at or after the hit's time, so both sides' sound times are quantised to the 1 ms step and the
  two grids have a different phase: **timing differences up to one step (1 ms), and rarely two, are noise**. `--tol` (default 30 ms) is only
  the largest difference at which two onsets are the same sound.
- The two clocks start with a different phase (lazer's gameplay clock is the track's), so a constant offset below the step size is not a finding.

## The compare

For every clip `report.txt` (and `report.json` with every pair) gives:

- **hit sounds** (from the hits-only WAVs): onsets per side (a 6 dB rise in 3 ms of 2 ms energy, above -66 dBFS, layered sounds within 20 ms are
  one), matched pairs with `dt_ms` (osu-rs minus lazer) and level difference (`d_peak_db`, `d_rms_db`, `d_pan`), a spectral distance of the 100 ms
  after the onset (`spec_dist_db`) and the ratio of spectral centroids (`centroid_ratio`, a pitch or wrong-sample clue), the **unmatched
  onsets** on either side, and **sustained level differences** (100 ms windows that differ by 6 dB or more for 300 ms or more: a slider slide or
  spinner loop on one side only, a level error).
- **music** (mix minus hits): the offset by cross-correlation (`offset_ms`, positive = osu-rs is later), its correlation, the level difference,
  and the offset per 2 s window (a drift shows there, e.g. a time stretch that is not exact).

## Comparing music timing across platforms

The comparison passes `--audio-native-offset` to the offline renderer so both sides use the local
lazer default (15 ms on Windows and zero on Mac and Linux). Without that flag the renderer preserves
the Windows offset used for the archived reference tests. Recapture old Mac and Linux files before using
`--reuse`. The tool checks the recorded rate, platform offset, map identity across recordings and the
mix and hits clock sequences before subtracting the hits from the mix.

The report estimates how far the music trails the hits in osu-rs compared with lazer. It subtracts the
median matched hit offset from the music offset and reports both real milliseconds and gameplay
milliseconds (real milliseconds multiplied by rate). Positive values mean later music in osu-rs.
It prefers the loudness envelope because time stretching can change the waveform. If neither correlation
reaches 0.8 or no hits match, the estimate is unavailable. This is a diagnostic heuristic. It cannot
identify which audio engine caused a difference.

## Determinism

`--determinism <clip>` captures each side twice (mix and hits) and prints the largest sample difference, the RMS of the difference, whether the
WAVs are bit-identical and whether the clocks (`gameplay_ms`) are. See the report of the run in the commit that added this tool.

## Clips

| clip | map | what |
|---|---|---|
| `hitsounds` | snd_sets.osu, auto, gameplay 0-10000 ms | whistle, finish, clap, normal/soft sets, timing point volumes, sliders |
| `hitsounds-edges` | snd_edges.osu, auto, 0-10000 ms | sample indices 0-2, slider edge sets (not in the default set) |
| `dt` | snd_sets.osu, DT, 0-15000 ms (10 s of sound) | rate mod, pitch kept |
| `ht` | snd_sets.osu, HT, 0-7500 ms (10 s of sound) | rate mod, pitch kept |
| `misses-spinner` | spinner_heavy.osu, `perturb --profile mixed --seed 7` replay, 40000-50000 ms | misses, combo breaks, a spinner at 43497 ms |

The map files are never printed or copied by the tool. Clips are in `CLIPS`; a clip is a map, mods, a replay kind (`auto` or `mixed`) and a
gameplay start and length.

## What it found, and the proof kept

`crates/osu-app/tests/it/audio_compare.rs` compares osu-rs's render with `reference/golden/audio-compare.json`, which `make_golden.py` writes from
lazer's own sound (each capture run twice, written only when both runs are bit-identical). It fails on the old behaviour (checked).

- The music was 15 ms early: lazer's gameplay clock is the track's time plus the platform offset, `FramedBeatmapClock.WINDOWS_BASE_AUDIO_OFFSET` (15 ms, times
  the rate), so the music is heard that much behind map time. The real game already does this (`Offsets`); only the render did not. It does now
  (`LAZER_PLATFORM_OFFSET_MS` in `audio_render.rs`). Music offset 1x: -14.99 ms before, +0.006 ms after. A decode of the mp3 with ffmpeg (1105 samples skipped)
  matches osu-rs sample for sample; lazer's own is that plus 15 ms: the decoder delay is not a difference.
- The music was 1.94 dB too loud: lazer plays every track at 0.8 (`OsuGameBase.global_track_volume_adjust`). osu-rs's gain was 1.0 against a plain decode,
  lazer's 0.7992. Now `GLOBAL_TRACK_VOLUME_ADJUST` in `osu-audio`'s mixer; the level difference is 0.00 dB at 1x, -0.3 to -0.4 dB with DT/HT.
- The spinner: lazer cuts the spinning loop at the moment the spinner is judged (its hit state clears the children's transforms, so the loop's volume is back to
  0); osu-rs faded it out over 240 ms, a second tone with a falling pitch after the spinner. Now cut (`director.rs`).
- Clipping: float mixes pass 1.0 in lazer too (+3.1 dBFS peak on misses-spinner); osu-rs clamps at 1.0. Samples at or above 1.0 on misses-spinner: osu-rs 7230 before,
  259 after, lazer 263.
- Not fixed, with a rate mod: lazer's BASS_FX tempo stream makes the music sound earlier than the gameplay clock says. With a sound of bursts (1500 Hz, every 800 ms)
  as the music, the burst arrives at map time (ours / lazer) +11.7 / -4.3 ms at 0.75x, +23.2 / +20.6 at 1.5x, +7.8 / -10.5 at 0.5x, +30.4 / +33.7 at 2x, against
  the 15 ms times the rate that both should show; osu-rs is on that ideal at every rate (within 1 ms), lazer's offset is about 29.5 * rate - 25 ms (map time) away from
  1x. Whether a real device behaves the same is not proven: a decision for the player, not a port.
- The energy detector can flag rises in a spinning loop. Check the replay before treating these as bonus sounds.
  For `misses-spinner`, run `lazer-oracle judge` with `ORACLE_STEP_MS=1`, the same mixed seed 7 frames and `--mods NF`.
  At 43497–45438 ms the judge awarded four SmallBonus ticks and marked all five LargeBonus ticks IgnoreMiss.
  Only the latter ticks can trigger the bonus sample. The previously reported 4–28 ms differences between
  energy rises therefore do not establish a judgement or bonus playback error.

## Not matched (so a difference here may not be a finding)

- Output latency: neither side has a device here. Real play adds the device buffer to both.
- lazer's UI sounds before the play (screen change, loader) are in the lazer capture before the clip start; osu-rs has none there. They are outside the cut.
- The hit sound volume and the other volumes are lazer's defaults on both sides (a fresh lazer storage, as every oracle run).
- osu-rs's auto player and lazer's `OsuAutoGenerator` are not the same code: a slider tick or edge can be judged a step apart.
