# Handoff — current state only

Updated 2026-12-04 (night). Rules: `AGENTS.md`. Versions: `reference/upstream.lock`.

## Decisions (user)
- Personal practice client, osu!standard only, like McOsu. Lazer is the truth for every rule and for timing.
- **Lazer port first** (user, 2026-12-04): a literal one-to-one port of lazer, gameplay and UI, offline practice only; plan, checks and speed limits in `docs/LAZER-PORT.md`. The stable look (copied so far) moves behind a Stable presentation setting and is finished later. Stable fonts and art stay in `.assets/` (gitignored), never committed.
- The top-model session orchestrates. Helpers run on Sonnet 5.5 (never Fable). Gemini 4 Neon only for audits and a little speed work.
- HR+EZ together is refused, as in lazer (user confirmed).
- Opens in exclusive fullscreen like stable (user, 2026-12-05: 0.27 ms vs 7.8 ms present to display); borderless stays an option; `--windowed` for tests.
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

## Lazer port progress (plan: `docs/LAZER-PORT.md`)
- Step 1 contract: done (2f9dd9b).
- Step 2 oracle: `ui-tree` dumps lazer's real screens and gameplay headlessly on a fixed 4 ms clock (3541650); `--pixels` renders the same frames on a hidden D3D11 window, 11/12 targets byte-identical across runs; `tools/ui-compare` tree/png checks proven by planted errors (8a81ec0). Events check (input/sound traces): running.
- Base for step 3: `crates/osu-ui` (osu-framework layout/transforms, 845 oracle snapshots exact, 2k static nodes 14 us, 10 % animating 42 us; 2df9357, bb8ddbb); osu-render lazer drawing (masking, edge effects, gradients, Torus BMFont; 733652a). Running: osu-ui drawing through that API, SpriteText/TextBuilder, input.
- Speed pass 2026-12-05: slider meshes freed between maps, prewarm <= 0.3 ms/frame, one pie shape (dff1915); menu paced, search ~1-2.5 ms on 82k diffs (38d8916); shared-mode audio 8.5 -> 6.0 ms (11750b7). Audit claim "music head 61 ms" was a mislabelled diag stage (real ~4-9 ms); attach (30-80 ms) is the load cost left.
- Step 3 slice (`crates/osu-lazer`, pause overlay + Argon hit circle): tree and event checks pass at 1920x1080 and 1280x720 (69 nodes x 8 times, 63/63 trace entries incl. random sample frequency/balance); Argon circle tree passes, pixel means 0.2-0.4/255. Pixel check of the overlay is `#[ignore]`d: glyph edges differ up to 59/255 (720p info region mean 2.18 > 2) because our UI atlas packs differently from osu-framework's TextureAtlas; un-ignore after the atlas port. The slice harness scripts lazer's surrounding game (overlay load at 252 ms, 10 cursor-smoke RNG draws, skip-overlay triangles) from the oracle, not computed.
- Gameplay vs lazer classic skin: `docs/lazer-port-gameplay-diff.md` (fixture runner `osu-app --fixture`).
- LEAD: osu-render assumes osuTK Matrix3.ExtractScale = row lengths; Torus .bin lists kerning (47,47) twice, later record kept.

## Running / next, in order
1. Slider ball over the head at the hit moment (tinted `sliderb`, full alpha) looks unlike stable's frame; lazer-faithful today (LEAD).
2. Private memory: adopted wgpu `MemoryHints::MemoryUsage` (2026-12-05): private 730 -> 500 MB, PresentMon frame times equal (p99 1.02-1.06 ms vs 1.02-1.03, 2 runs each, Megalovania Auto uncapped).
3. Display delay (PresentMon 2026-12-05, 280 Hz, 1080p, Megalovania Auto uncapped): exclusive fullscreen on Vulkan is 'Hardware: Legacy Flip', 0.27 ms present->display, frames 0.50 ms avg / 0.69 p99 (2 runs); borderless Vulkan is 'Composed: Copy with GPU GDI', 7.8 ms; DX12 stays 'Composed: Flip' ~7.5 ms even in exclusive (and +20 pt CPU); lazer ~9 ms composed; stable exclusive in Auto gameplay (other map): 1000 fps cap, frames 1.00 ms avg / 1.35 p99, 0.29 ms present->display, 104% of a core, 625 MB in use / 558 MB private. The user's setting is already exclusive. Open: make exclusive the default (user decision). Frame cap spin fixed (0.3 ms). Stable driving: a screenshot cannot see stable's exclusive fullscreen (shows an old black frame); the user clicks stable once to give it focus, then menu keys work.
4. Results curve scale: open one of the user's replays from `C:\Games\osu!\Data\r` in stable (copy to scratch, `osu!.exe <file.osr>`) and F12 the results screen. Needs a connected session (sound device).

5. Council 2 (2026-12-04, Fable 8/10, Sol 7, Neon 7): all 13 main findings fixed (image page binding, restart after speed change, skin change + skin image leak, Hidden hit flash, .osz same-name import, fail+results, hit lighting / cursor size at play start, OS cursor after Options, empty slider path segment, NaN slider arc, imported length, AudioLeadIn). Shortcuts: a swapped-out skin's images are freed at the next play start; imported length uses the slider's pixel length as lazer's Path.Distance.
   - Small findings fixed too (menu audio recover, preview per audio file, first key seeds the cursor, lead-in needs no decode, damaged offsets file kept as .bad, --fps-cap kept, offset/slider saves debounced, score log tail read, unread summary removed, end_ms cached, make-pack fails on missing blobs). Left: slider stencil wraps after 255 bodies in one frame (`shortcut:` in renderer.rs). Not yet seen in a real run: menu audio recover, first-key cursor.

6. Stable look audit 2026-12-05 (PADORU [AF's Extreme], Auto, Aristia(Edit)+trail, both recorded at 1080p60; ours = stable - 0.21 s; scratch `strip.py`, `align2.py`). Playfield matches frame by frame at 50 ms steps (circles, approach, sliders, follow points, ball, trail, hit fades). Differences:
   - Results screen: stable's skin ranking panel (ranking-* images, 8-digit score, hit counts with judgement icons, PERFECT, grade, Retry / Watch replay, accuracy graph, header with title/mapper/played by); ours is a different panel. Reference shots: `.assets/stable-shots/results-*.jpg`.
   - To results: stable holds ~2.5 s after the last object (background brightens), fades to black, then results; ours cuts after ~1 s.
   - HUD: no key overlay (stable KeyOverlay = 1), no mod icons under the score, score not padded to 8 digits, hit error bar half stable's size and without the down-arrow marker (ours adds a UR/mean line), no Tab scoreboard.
   - Intro: stable shows the map background brighter during the lead-in and dims as play starts; ours is black from the start.
   - Our window flashes white for one frame when it opens.
   - Not covered (map has none): spinner, breaks, fail, pause menu, combo burst, kiai.

## Known open points
- `--offset` now uses lazer's sign (positive = notes earlier). The settings offset is the global offset (rate-scaled); `--offset` adds per run.
- osu-stretch detector constants tuned on one song.
- Speed numbers so far were taken with other builds running (rough).

## Local setup that is not in git
`.tools/dotnet` (.NET 10), `reference/upstream`, `reference/maps`, `reference/golden/*.json`, `reference/library/*.json`, `.assets` (lazer and stable fonts and art, stable screenshots and videos), build output on `V:/cargo-target/`. Agent worktrees in `.claude/worktrees/` (gitignored).
