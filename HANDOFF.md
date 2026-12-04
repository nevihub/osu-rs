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

## Running now (Sonnet 5.5)
- `tools/lazer-oracle`: `perturb` command + judge golden files for plays with mistakes.
- `crates/osu-judge`: lazer-exact hit judging, tested against those judge files.
- `crates/osu-app`: watch-mode window (map plays itself with music), PNG proof mode.

## Next, in order
1. Check the three reports (re-run tests, look at app proof pictures, run the window).
2. Re-lock golden files (`reference/golden.lock`) after reading what the perturb worker added.
3. Plug judging into the app; add practice tools (restart, seek, rate are in watch mode already).
4. Look: export the user's lazer skin through the oracle (new `skin-index` command), draw with skin textures, port lazer's default (Argon) look and HUD as fallback.
5. Wire `osu-stretch` into `osu-audio` (replaces the `todo!` for pitch-keeping speed).
6. Neon: direct WASAPI output (fast shared mode + exclusive switch) to cut the ~32 ms delay; then one Neon audit.

## Known open points
- cpal 0.18 has no fast shared mode or exclusive mode (checked in its source).
- MP3 start-gap offset versus lazer is unmeasured (possible ~12 ms on some files).
- Renderer: a few stray dark pixels on slider bodies in the proof image; skin sprites not public yet.
- osu-core: HR+EZ together and overrides with HR/EZ return an error.

## Local setup that is not in git
`.tools/dotnet` (.NET 10), `reference/upstream` (sources), `reference/maps` (10 test maps), `reference/golden/*.json` (hash-locked in `reference/golden.lock`), `reference/library/index.json`, build output on `V:/cargo-target/`.
