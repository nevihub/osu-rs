# Handoff — current state only

Updated 2026-12-04. Rules: `AGENTS.md`. Versions: `reference/upstream.lock`.

## Decisions (user)
- Personal practice client, osu!standard only, like McOsu. Follow lazer's rules.
- Fable orchestrates. Helpers run on Sonnet 5.5 (never Fable). Gemini 4 Neon only for audits and a little speed-critical building.
- The look should copy lazer. The user's lazer uses a legacy-format skin (selected id is in `reference/library/skins.json`), so the Argon port is the fall-back look and the user's skin is the target.

## Done and re-checked by the orchestrator (committed locally)
| Part | Folder | Proof |
|---|---|---|
| Map → lazer-exact objects | `crates/osu-core` | 60/60 golden files, worst diff 5.8e-11 ms |
| Lazer answers as JSON | `tools/lazer-oracle` | objects, autoplay, perturb, judge (repeatable, records `passes`), library-index, skin-index |
| Hit judging | `crates/osu-judge` | 40/40 judge files, offsets to 1e-6 ms; generates lazer's pass times itself (40/40) |
| Sound + clock | `crates/osu-audio` | 20 tests; click test through the full path |
| Speed change, pitch kept | `crates/osu-stretch` | 16 tests; clicks at 0.5x–2.0x: 0 dropped, 0 doubled, worst 0.13 ms |
| Drawing + Argon look and HUD | `crates/osu-render`, `crates/osu-app` | 32 tests; pictures in `crates/osu-app/proof/after` looked at |
| Map finder | `crates/osu-library` | 3 tests incl. real 14226-difficulty index |

The app is still watch mode only (plays itself). Start: `play.cmd <song words>`.

## Running now
- Sonnet, `crates/osu-app` + `osu-render` + `osu-judge`: play mode (mouse, Z/X), real judging on screen, simple hit sounds from the user's skin, `--start-at`, `--offset`, `--mute`, result panel.
- Sonnet, `crates/osu-skin`: reader for the user's legacy skin (ini, textures, fonts, sounds, fall-back rules table).
- Sonnet, `tools/lazer-oracle` + `crates/osu-core`: new `samples` golden kind and lazer-exact hit samples per note. Adds up to six maps.
- Neon, `crates/osu-audio`: direct WASAPI output (small-period shared mode by default, exclusive opt-in) to cut the ~32 ms delay.

## Next, in order
1. Check each report by re-running tests and looking at pictures; commit. Re-lock `reference/golden.lock` after reading the new `samples` files.
2. osu-audio: use `Stretcher::hop_frames()` and `straight_position()` (proposed by the stretch worker).
3. Draw with the user's skin (osu-skin → osu-render/osu-app), then real per-note hit sounds (osu-core samples + osu-skin lookup).
4. Health bar, song menu, practice tools (section loop, difficulty overrides).
5. One Neon audit for speed and mistakes; measure lazer on this PC for a fair comparison.

## Known open points
- Live frame time on a busy part of a map is still unmeasured (the old 2,400 fps number was on an empty screen).
- "Clock went backwards" was printed once in a real run outside a seek; the play-mode worker is asked to find out why.
- MP3 start-gap offset versus lazer is unmeasured (possible ~12 ms on some files).
- osu-stretch: detector constants tuned on one song; sustained sound still wanders a few ms.
- osu-core: HR+EZ together and overrides with HR/EZ return an error.
- Argon look is ported from source and judged by eye (STRONG, not PROVEN): no lazer screenshots here.

## Local setup that is not in git
`.tools/dotnet` (.NET 10), `reference/upstream` (sources), `reference/maps` (test maps), `reference/golden/*.json` (hash-locked in `reference/golden.lock`), `reference/library/index.json` and `skins.json`, `.assets/lazer` (fonts and textures taken from lazer's resources), build output on `V:/cargo-target/`.
