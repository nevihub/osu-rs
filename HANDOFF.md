# Handoff — current state only

Updated 2026-12-04 (evening). Rules: `AGENTS.md`. Versions: `reference/upstream.lock`.

## Decisions (user)
- Personal practice client, osu!standard only, like McOsu. Lazer is the truth for every rule and for timing.
- The look copies osu! **stable** one-to-one (the user's choice; personal build, not redistributed). Stable fonts and art are read from the user's stable install into `.assets/` (gitignored), never committed.
- The top-model session orchestrates. Helpers run on Sonnet 5.5 (never Fable). Gemini 4 Neon only for audits and a little speed work.
- HR+EZ together is refused, as in lazer (user confirmed).
- Opens borderless fullscreen like the real game; `--windowed` for tests.

## Proven against lazer (oracle files in `reference/golden`, hash-locked in `reference/golden.lock`, 169 files)
| Part | Proof |
|---|---|
| Map objects | 66/66 |
| Judging, score, health (incl. Easy extra lives via `ORACLE_REAL_FAIL=1`) | 43/43, generated passes 43/43 |
| Hit sounds | 16/16 |
| Watch mode (port of OsuAutoGenerator) | 8/8 maps match lazer's autoplay frames |
| MP3 start gap and seek vs BASS (`decode-head`) | 22 songs, 59/59 seeks, sample-exact |
| Offsets (platform, global, per-map from `offsets.json`, rate scaling) | STRONG from source + app test |

## Done (committed locally, newest last)
- One window for menu, play, pause and results; raw input stamped with QPC (~0.5 ms), presses judged at their own time even through stalls.
- Song preview off-thread (~0.2 s). Song select and mods overlay matched to stable (1080p and 720p, ~1-3 px).
- Council audit (Fable 5.2, GPT-6.2 Sol, Gemini 4 Neon; all scored 7/10): 14 verified findings, all fixed.
- Stats overlay (Ctrl+F11), options panel (Ctrl+O, `%APPDATA%\osu-rs\settings.json`, seeded read-only from lazer), Alt+Plus/Minus per-map offset (`%APPDATA%\osu-rs\beatmap-offsets.json`), fullscreen default with Alt+Enter.
- Rust Anything trial: works on Windows, found nothing new on DifficultyRange and PathApproximator (~80k cases). Use only for new pure static functions.

Start: `play.cmd` (menu) or `play.cmd <song words>`; `--auto`, `--mute`, `--windowed`.

## Running / next, in order
1. Helpers running: app wiring (skin cursor/stars/mod pictures in menu, Auto from mods, results hit-error graph and stable tooltip, stable font on pause/results); render+audio stats (GPU time, live VSync, `rect` spill, freeing skin pictures, voice count); new-style spinner and particle judgements for every library skin; song list groups, collections, recently played, measured list motion.
2. Options panel look is guessed: screenshot stable's options (needs stable open) and copy it.
3. `-C target-cpu=native`, then measure ours and lazer once on a quiet PC (frame times, memory, start-up, input-to-screen).
4. Small: stable's offset step size (5 ms is a `shortcut:`), borderless vs exclusive fullscreen delay.

## Known open points
- `--offset` now uses lazer's sign (positive = notes earlier). The settings offset is the global offset (rate-scaled); `--offset` adds per run.
- osu-stretch detector constants tuned on one song.
- Speed numbers so far were taken with other builds running (rough).

## Local setup that is not in git
`.tools/dotnet` (.NET 10), `reference/upstream`, `reference/maps`, `reference/golden/*.json`, `reference/library/*.json`, `.assets` (lazer and stable fonts and art, stable screenshots and videos), build output on `V:/cargo-target/`. Agent worktrees in `.claude/worktrees/` (gitignored).
