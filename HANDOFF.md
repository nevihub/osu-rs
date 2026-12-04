# Handoff — current state only

Updated 2026-12-04 (late). Rules: `AGENTS.md`. Versions: `reference/upstream.lock`.

## Decisions (user)
- Personal practice client, osu!standard only, like McOsu. Follow lazer's rules.
- The top-model session orchestrates. Helpers run on Sonnet 5.5 (never Fable). Gemini 4 Neon only for audits and a little speed-critical building.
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

Start: `play.cmd <song words>` (`--auto` to watch, `--mute` for silent test runs).

## Also done since (committed locally)
- Play mode (mouse, Z/X), lazer hit sounds per note (16/16 samples files), user's skin drawn, score and health (40/40 judge files, exact), section loop, AR/CS/OD/HP overrides, Hidden, --fail. Sound delay ~9 ms (WASAPI).

## Latest (committed locally)
- Song menu with lazer search rules; opens when `play.cmd` gets no song words.
- Stable-style song select, mods overlay (F1), pause (Esc), fail and results, laid out after stable screenshots taken on this PC: `.assets/stable-ref/` (local only). F2/F11 speed. Test-only flags `--menu-script`, `--play-keys`.
- Review fixes done: audio/stretch (9), judge (5, still 40/40), render speed (draw calls 121 -> 61, GPU ~2.4 -> ~1.45 ms).

## Next, in order
1. Input timing: stamp key presses when they arrive, not when the frame handles them (App::pace sleeps in the redraw handler; use WaitUntil + raw input thread). Presses during a stall are lost today.
2. Stable-look gaps: no Group dropdown, panels do not animate, stars drawn not skinned, system cursor in menus, geki/katu shown as text.
3. `-C target-cpu=native` (measured -5..-14% on sound and judging), then re-measure everything once on a quiet PC.
4. Measure lazer on this PC for a fair comparison (frame times, memory, start-up).
5. Default library path is baked in at build time (CARGO_MANIFEST_DIR): make it relative to the exe or working folder.

## Known open points
- Live busy-section runs: ~0.2-0.45 ms average frame, worst 3-8 ms (rough, others building). Not yet re-measured on a quiet PC.
- MP3 start-gap offset versus lazer is unmeasured (possible ~12 ms on some files).
- osu-stretch: detector constants tuned on one song; sustained sound still wanders a few ms.
- osu-core: HR+EZ together is refused, as in lazer (user confirmed). Overrides combined with HR/EZ also return an error; check lazer before changing.
- Argon look is ported from source and judged by eye (STRONG, not PROVEN): no lazer screenshots here.

## Local setup that is not in git
`.tools/dotnet` (.NET 10), `reference/upstream` (sources), `reference/maps` (test maps), `reference/golden/*.json` (hash-locked in `reference/golden.lock`), `reference/library/index.json` and `skins.json`, `.assets/lazer` (fonts and textures taken from lazer's resources), build output on `V:/cargo-target/`.
