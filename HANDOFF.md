# Handoff — current state only

Updated 2026-12-03 (late). Rules: `AGENTS.md`. Versions: `reference/upstream.lock`.

## Decisions (user)
- Personal practice client, osu!standard only, like McOsu. Follow lazer's rules.
- Fable orchestrates. Helpers run on Sonnet 5.5 (never Fable). Gemini 4 Neon only for audits and a little speed-critical building.
- The look should copy lazer (user, after seeing the renderer test card). The user's lazer uses a custom skin (id `d5dc7a89-…` in `game.ini`), not a built-in one.

## Done and re-checked by the orchestrator (committed locally)
| Part | Folder | Proof |
|---|---|---|
| Map → lazer-exact objects | `crates/osu-core` | 60/60 golden files, 2.9M numbers, worst diff 5.8e-11 ms |
| Lazer answers as JSON | `tools/lazer-oracle` | objects, autoplay, library-index, judge (lazer's real player, headless) |
| Sound + clock (Neon) | `crates/osu-audio` | 10 tests; drift < 0.13 ms / 10 s; output delay ~32 ms |
| Drawing | `crates/osu-render` | 9 tests; proof image looked at; 148 µs per busy frame (rough) |
| Speed change, pitch kept | `crates/osu-stretch` | 9 tests; not yet wired into osu-audio; nobody has listened |
| Map finder | `crates/osu-library` | 3 tests incl. real 14226-difficulty index; load 41 ms |

## Also done and re-checked (committed locally)
- `crates/osu-app`: watch-mode window. Plays a lazer library map with music. Real 12 s run: ~2,400 fps, 0.42 ms average frame, 8.7 ms worst, clock never backwards. Start it with `play.cmd <song words>` (release exe on `V:/cargo-target/osu-rs/release`).
- `crates/osu-judge`: work in progress, 28 of 40 lazer judge files match (auto, aim, notelock, sliders all pass; timing 2/5, spinners 2/4, mixed 0/7). Its golden test fails on purpose. It range-checks (+-40 ms) clock-dependent offsets; make that exact once `passes` exist.

## Running now (Sonnet 5.5)
- `tools/lazer-oracle`: remaking all 40 judge files with a fixed-step host, writing `step_ms` and `passes` (SCHEMA updated). Must prove two runs are byte-identical.
- `crates/osu-render` + `crates/osu-app`: port lazer's default (Argon) look and HUD.
- `crates/osu-audio`: plug `osu-stretch` in as `SpeedMode::PreservePitch`.

## Next, in order
1. Check the three reports. Re-lock golden files (`reference/golden.lock`) after reading what the oracle worker changed.
2. Send the judging worker back in with the `passes` files until 40 of 40 match; then plug judging into the app (the `Judging` trait in `crates/osu-app/src/input.rs`).
3. The user's own lazer skin: new oracle `skin-index` command, then skin textures in the renderer.
4. Neon: direct WASAPI output (fast shared mode + exclusive switch) to cut the ~32 ms delay; then one Neon audit.
5. Measure lazer on this PC for a fair comparison (frame times, memory, start-up).

## Known open points
- cpal 0.18 has no fast shared mode or exclusive mode (checked in its source).
- MP3 start-gap offset versus lazer is unmeasured (possible ~12 ms on some files).
- Renderer: a few stray dark pixels on slider bodies in the proof image; skin sprites not public yet.
- osu-core: HR+EZ together and overrides with HR/EZ return an error.

## Local setup that is not in git
`.tools/dotnet` (.NET 10), `reference/upstream` (sources), `reference/maps` (10 test maps), `reference/golden/*.json` (hash-locked in `reference/golden.lock`), `reference/library/index.json`, build output on `V:/cargo-target/`.
