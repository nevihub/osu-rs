# Handoff — current state only

Updated 2026-12-04 (night). Rules: `AGENTS.md`. Versions: `reference/upstream.lock`.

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

- Speed (busy-PC numbers): first menu frame ~0.63 s; menu pick to first gameplay frame 66-103 ms (streaming song load, one sound engine per session); options open ~5 ms; built with `target-cpu=native` (golden tests unchanged).
- `osu-rs.exe` in the repo root: no console on double-click (attaches to a terminal's), own icon, error box on failure. Skin WAVs in GSM/MS ADPCM/odd headers decode (892 skin WAVs: 0 rejected).

Start: `play.cmd` (menu) or `play.cmd <song words>`; `--auto`, `--mute`, `--windowed`.

## Running / next, in order
1. Helper running: options panel restyled to match stable (`.assets/stable-options/options-*.jpg`, taken with stable's F12 because stable runs exclusive fullscreen and screen capture sees black).
2. On a quiet PC with the screen on: three-way recording (ours / stable / lazer on a copy of its data): start-up, map load, frame times, sound sync, look. PresentMon for Vulkan-only on Auto (start-up ~294 ms vs ~620 ms) and borderless vs exclusive.
3. Small: stable's offset step size (5 ms is a `shortcut:`), results curve scale (needs a stable played screenshot), oracle `preview_time_ms` in library-index, compare GSM/ADPCM skin sounds to BASS.

## Known open points
- `--offset` now uses lazer's sign (positive = notes earlier). The settings offset is the global offset (rate-scaled); `--offset` adds per run.
- osu-stretch detector constants tuned on one song.
- Speed numbers so far were taken with other builds running (rough).

## Local setup that is not in git
`.tools/dotnet` (.NET 10), `reference/upstream`, `reference/maps`, `reference/golden/*.json`, `reference/library/*.json`, `.assets` (lazer and stable fonts and art, stable screenshots and videos), build output on `V:/cargo-target/`. Agent worktrees in `.claude/worktrees/` (gitignored).
