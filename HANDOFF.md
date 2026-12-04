# Handoff — current state only

Updated 2026-12-04 (late). Rules: `AGENTS.md`. Versions: `reference/upstream.lock`.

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

## Also done since (committed locally)
- Play mode (mouse, Z/X), lazer hit sounds per note (16/16 samples files), user's skin drawn, score and health (40/40 judge files, exact), section loop, AR/CS/OD/HP overrides, Hidden, --fail. Sound delay ~9 ms (WASAPI).

## Running now / paused
- Neon, `crates/osu-audio` + `crates/osu-stretch`: fixing review findings 1-6, 10 and real-time 1-2 (clock on re-open/seek, stretch rate re-anchor and 192 kHz underflow, loop handle race, full command queue, denormals, garbage queue).
- `crates/osu-menu`: built but NOT committed. 2 failing tests (`colour::ends_and_midpoints`, `filter::length_forms`: `length<2m` vs 119000 ms) and 10 clippy errors. Sonnet helper stopped at the usage limit; resume or fix, then wire into osu-app.

## Next, in order
1. Finish osu-menu, then osu-app opens the menu at start (Enter plays, Esc back to menu).
2. osu-judge review findings: big frame stall (window drag) skips objects with no miss and never shows results (judge.rs ~596, step updates in <=50 ms); live rate not used for spinner rotation (judge.rs ~1114); score multiplier negative below 0.4x (result.rs ~350); notelock with two notes at the same time (judge.rs ~469); `alive` capacity 256 can allocate (judge.rs ~263).
3. Speed from the review: input timing waits behind frame pacing (app.rs ~533, use WaitUntil + raw input thread); slider mesh eviction every 0.6 s (slider.rs ~271); texture fetch outside `kind == 5` (shapes.wgsl ~83); frame_latency 2 -> 1; `-C target-cpu=native` measured -5..-14%.
4. Measure lazer on this PC for a fair comparison.

## Known open points
- Live frame time on a busy part of a map is still unmeasured (the old 2,400 fps number was on an empty screen).
- "Clock went backwards" was printed once in a real run outside a seek; the play-mode worker is asked to find out why.
- MP3 start-gap offset versus lazer is unmeasured (possible ~12 ms on some files).
- osu-stretch: detector constants tuned on one song; sustained sound still wanders a few ms.
- osu-core: HR+EZ together and overrides with HR/EZ return an error.
- Argon look is ported from source and judged by eye (STRONG, not PROVEN): no lazer screenshots here.

## Local setup that is not in git
`.tools/dotnet` (.NET 10), `reference/upstream` (sources), `reference/maps` (test maps), `reference/golden/*.json` (hash-locked in `reference/golden.lock`), `reference/library/index.json` and `skins.json`, `.assets/lazer` (fonts and textures taken from lazer's resources), build output on `V:/cargo-target/`.
