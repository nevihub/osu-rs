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

- Local scores, spinner SPM and bonus, hit lighting setting, legacy HUD in lazer units, laptop pack (`tools/make-pack.py`, x86-64-v3 build, `Documents/osu-rs-laptop.zip`).
- Head-to-head 2026-12-04, Auto, Megalovania [Gaster Blaster], 1080p, quiet-ish PC, no PresentMon: first content ours ~0.3 s vs lazer ~2.5 s; gameplay working set 314 MB vs 875 MB; CPU 45% vs 104% of a core (lazer uncapped ~876 fps; our cap not matched). Harness: scratch `h2h.ps1` (lazer copy at V:/lazer-bench, sign-in removed).
- Stable side by side (repeat_sliders map, Aristia(Edit)+trail, `--skin <folder>`): cursor and trail now playfield-scaled like lazer (match stable); lighten during breaks added.

## Running / next, in order
1. Break dim curve: stable fades over ~1.2 s in / ~1 s out from the exact break edges and is a bit brighter; ours is lazer's 800 ms OutQuint ending 140 ms early. Decide which to follow.
2. Slider ball over the head at the hit moment (tinted `sliderb`, full alpha) looks unlike stable's frame; lazer-faithful today (LEAD).
3. Our private memory in play is 803 MB vs 314 MB working set: find what reserves it.
4. Frame times / input delay vs lazer and Vulkan vs DX12 need PresentMon (admin or Performance Log Users).
5. Small: stable's offset step size, results curve scale (stable results screen captured is an Auto play), oracle `preview_time_ms`, Argon HUD unscaled.

## Known open points
- `--offset` now uses lazer's sign (positive = notes earlier). The settings offset is the global offset (rate-scaled); `--offset` adds per run.
- osu-stretch detector constants tuned on one song.
- Speed numbers so far were taken with other builds running (rough).

## Local setup that is not in git
`.tools/dotnet` (.NET 10), `reference/upstream`, `reference/maps`, `reference/golden/*.json`, `reference/library/*.json`, `.assets` (lazer and stable fonts and art, stable screenshots and videos), build output on `V:/cargo-target/`. Agent worktrees in `.claude/worktrees/` (gitignored).
