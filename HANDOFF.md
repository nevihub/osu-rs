# Handoff — current state only

Updated 2026-12-04 (night). Rules: `AGENTS.md`. Versions: `reference/upstream.lock`.

## Decisions (user)
- Personal practice client, osu!standard only, like McOsu. Lazer is the truth for every rule and for timing.
- The look copies osu! **stable** one-to-one (the user's choice; personal build, not redistributed). Stable fonts and art are read from the user's stable install into `.assets/` (gitignored), never committed.
- The top-model session orchestrates. Helpers run on Sonnet 5.5 (never Fable). Gemini 4 Neon only for audits and a little speed work.
- HR+EZ together is refused, as in lazer (user confirmed).
- Opens borderless fullscreen like the real game; `--windowed` for tests.
- Break background fade follows lazer (800 ms OutQuint, -0.3 dim, ends 140 ms early), not stable's slower curve (user, 2026-12-04).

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
- Stats overlay (Ctrl+F11), options panel (Ctrl+O, `%APPDATA%\osu-rs\settings.json`, seeded read-only from lazer), Plus/Minus per-map offset (5 ms, Alt: 1 ms, as stable) (`%APPDATA%\osu-rs\beatmap-offsets.json`), fullscreen default with Alt+Enter.
- Rust Anything trial: works on Windows, found nothing new on DifficultyRange and PathApproximator (~80k cases). Use only for new pure static functions.

- Speed (busy-PC numbers): first menu frame ~0.63 s; menu pick to first gameplay frame 66-103 ms (streaming song load, one sound engine per session); options open ~5 ms; built with `target-cpu=native` (golden tests unchanged).
- `osu-rs.exe` in the repo root: no console on double-click (attaches to a terminal's), own icon, error box on failure. Skin WAVs in GSM/MS ADPCM/odd headers decode (892 skin WAVs: 0 rejected).

Start: `play.cmd` (menu) or `play.cmd <song words>`; `--auto`, `--mute`, `--windowed`.

- Local scores, spinner SPM and bonus, hit lighting setting, legacy HUD in lazer units, laptop pack (`tools/make-pack.py`, x86-64-v3 build, `Documents/osu-rs-laptop.zip`).
- Head-to-head 2026-12-04, Auto, Megalovania [Gaster Blaster], 1080p, quiet-ish PC, no PresentMon: first content ours ~0.3 s vs lazer ~2.5 s; gameplay working set 314 MB vs 875 MB; CPU 45% vs 104% of a core (lazer uncapped ~876 fps; our cap not matched). Harness: scratch `h2h.ps1` (lazer copy at V:/lazer-bench, sign-in removed).
- Offset keys as stable (Plus/Minus 5 ms, Alt 1 ms); library-index has lazer's PreviewTime; Argon HUD in lazer UI units.
- Stable side by side (repeat_sliders map, Aristia(Edit)+trail, `--skin <folder>`): cursor and trail now playfield-scaled like lazer (match stable); lighten during breaks added.

## Running / next, in order
1. Slider ball over the head at the hit moment (tinted `sliderb`, full alpha) looks unlike stable's frame; lazer-faithful today (LEAD).
2. Private memory: ~490 MB is NVIDIA driver heap from wgpu's default `MemoryHints::Performance`. `MemoryUsage` (patch `.tools/memory-hint.patch`, osu-render) cut private bytes 724->493 MB with the same average frame time, but worst frames were 8.6/43 ms vs 4.9/4.3 ms in 2 rounds: A/B more rounds (or PresentMon) before adopting.
3. Frame times / input delay vs lazer, Vulkan vs DX12: PresentMon 2.6.1 is in `.tools/presentmon`. The user is in Performance Log Users, but the desktop session (signed in 2026-11-28) predates it: needs a real sign-out, or an elevated task.
4. Results curve scale: open one of the user's replays from `C:\Games\osu!\Data\r` in stable (copy to scratch, `osu!.exe <file.osr>`) and F12 the results screen. Needs a connected session (sound device).

5. Council 2 (2026-12-04, Fable 8/10, Sol 7, Neon 7): items 1-4 fixed (image page binding, restart after speed change, skin change lost + skin image leak, Hidden flash on hit with legacy skins). Still open, all STRONG unless marked:
   - same-name .osz import deletes the existing set (`osu-library/import.rs:70`); fail and results in one frame (`app.rs` results block lacks a fail check); Hit Lighting toggle needs a restart (cached skin); cursor size read from lazer, not settings, at play start; OS cursor stays visible after closing Options in the menu; malformed slider path panics (`osu-core/legacy.rs:766`, lazer skips the line); zero-length slider NaN can panic `slider.rs point_at` (reach LEAD); imported .osz length_ms 0; AudioLeadIn ignored (lazer `MasterGameplayClockContainer.findEarliestStartTime`).
   - nits: menu audio recover; preview keyed by set not audio file; first key before any mouse move judged at [0,0]; music gate refuses negative time while streaming; damaged offsets file overwritten silently; options change drops --fps-cap; offset keys / options sliders / score log do sync disk work on the game thread (LEAD cost); results summary built every frame unread; end_ms() scans; 255-instance stencil wrap; make-pack warns on missing blobs.
   - shortcut: a swapped-out skin's images are freed at the next play start, not at the swap.

## Known open points
- `--offset` now uses lazer's sign (positive = notes earlier). The settings offset is the global offset (rate-scaled); `--offset` adds per run.
- osu-stretch detector constants tuned on one song.
- Speed numbers so far were taken with other builds running (rough).

## Local setup that is not in git
`.tools/dotnet` (.NET 10), `reference/upstream`, `reference/maps`, `reference/golden/*.json`, `reference/library/*.json`, `.assets` (lazer and stable fonts and art, stable screenshots and videos), build output on `V:/cargo-target/`. Agent worktrees in `.claude/worktrees/` (gitignored).
