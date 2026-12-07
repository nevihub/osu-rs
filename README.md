# osu-rs

[![Built with Rust](https://img.shields.io/badge/Built%20with-Rust-2ea44f?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Platform: Windows](https://img.shields.io/badge/Platform-Windows-0078D6?logo=windows&logoColor=white)](../../releases)
[![Licence: MIT](https://img.shields.io/badge/Licence-MIT-blue)](LICENSE)
[![Release: 2026.1206.2-beta](https://img.shields.io/badge/Release-2026.1206.2--beta-orange)](../../releases)

osu!lazer's gameplay, rewritten in Rust for steadier frames and lower latency.

osu-rs is an unofficial practice client for osu!standard. It plays osu!standard maps with lazer's rules and look, and it adds practice tools. It needs no osu! login and never sends scores, replays or account data to osu! servers. Beatmap downloads are off until you turn them on in the settings: then the beatmap listing searches a third-party beatmap mirror (catboy.best by default), shows the maps' pictures from osu!'s public image server, and saves the maps you pick.

## Performance

<picture>
  <source media="(max-width: 700px) and (prefers-color-scheme: dark)" srcset="docs/bench/bench-dark-narrow.svg">
  <source media="(max-width: 700px)" srcset="docs/bench/bench-light-narrow.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/bench/bench-dark.svg">
  <img alt="Latency and stability of osu-rs, osu! stable and osu!lazer: delay to screen, audio latency, worst 1% frame time, memory, CPU, launch time, install size (osu-rs 128 MB, stable 95 MB, lazer 296 MB)" src="docs/bench/bench-light.svg">
</picture>

| Same map, same PC | osu-rs | lazer |
|---|---|---|
| Worst 1 % of frames | 0.69 ms | 2.30 ms |
| Frame to display | 0.27 ms | ~9 ms |
| Key to hit sound | 3.9 ms¹ | not measured |
| Memory in play | 305 MB | 842 MB |
| CPU in play | 41 %² | 111 % |

<sub><i>¹ With exclusive audio; 8.1 ms shared. ² Of one core.</i></sub>

<sub><i>Beta numbers, not yet verified: one PC, daytime runs, and lazer ran composed by Windows while osu-rs ran in exclusive fullscreen, so the frame-to-display row is not a like-for-like comparison. A fair rerun on a quiet PC, with a script you can run yourself, comes before the 1.0 release.</i></sub>

## Practice tools

Lazer already has speed mods, quick retry, Difficulty Adjust and offsets, and osu-rs keeps them as lazer has them. What osu-rs adds works during a play, without going back to the menu:

| Tool | Keys |
|---|---|
| Speed down, up | `[` `]` |
| Pitch kept or not | `T` |
| Seek back, forward | `←` `→` |
| Loop: set A, set B, clear | `I` `O` `P` |
| AR down, up | `↓` `↑` |
| CS down, up | `PgDn` `PgUp` |

Other additions:

- Exclusive audio during play: 3.9 ms key to sound, against 8.1 ms shared
- The Ctrl+F11 overlay also shows input and audio latency, which lazer's does not

## Download

Get `osu-rs-setup.exe` or `osu-rs-portable.zip` from [Releases](../../releases). The installer needs no admin rights.

osu!lazer doesn't need to be installed. If it is, osu-rs reads your lazer maps and skins and copies lazer's fonts, pictures and sounds from your install. If it isn't, the first launch downloads ppy's public resource packages once from nuget.org (about 120 MB) and checks them against a pinned SHA-256. Either way they go to `%LOCALAPPDATA%\osu-rs`, and none of lazer's files are in the download. osu-rs also finds osu! stable's Songs folder, and you can drop `.osz` maps and `.osk` skins on the window to import them. If lazer is somewhere else, set `OSU_RS_LAZER_DIR` to the folder that holds `osu.Game.Resources.dll`.

The download runs on any 64 bit Windows PC from about 2010 on.

## Can I get banned?

osu-rs has no login and sends no scores. The only osu! server it contacts is the public image server, for map pictures in the beatmap listing. It doesn't touch or inject into osu! or osu!lazer. It only reads your lazer maps and skins, and never writes to them.

Every network request osu-rs makes is listed in [`docs/CODE-SIGNING.md`](docs/CODE-SIGNING.md#privacy).

osu-rs checks GitHub for a newer release when it starts and downloads it in the background. It installs on the next restart, or when you click the notification. That check sends only `osu-rs/<version>`. Switch it off under Settings > General > Updates. With it off, and with lazer installed, osu-rs makes no network request.

## How we know it matches lazer

osu-rs doesn't copy lazer's behaviour by eye. [`tools/lazer-oracle`](tools/lazer-oracle) is a C# program that loads lazer's own DLLs, runs them on a test case and writes down every answer as JSON. The Rust tests then check osu-rs against those files:

| What is checked | Test cases | Allowed difference |
|---|---|---|
| Hit object positions, times and slider paths, with each mod and mod setting | 11 maps, 19 mod sets each | 0.001 osu! pixels, 0.000001 ms |
| Hit sounds: which sample plays, when, how loud | 6 maps built to test edge cases | exact names, 0.000001 ms |
| Judgements, combo, accuracy, score and health | 290 input runs: autoplay, and scripts that hit early or late, miss, notelock and break sliders on purpose | none: every judgement must match |
| Star rating and difficulty | each map under rate, HR, EZ, HD, FL and Difficulty Adjust | 0.000000000001 stars |
| Every drawable on screen: position, size, colour, alpha, text and draw order, at fixed time steps | menu, song select, mod select, loader, player, pause, fail, results, settings, toolbar | 0.5 px, 1/255 colour |
| Rendered frames, compared with lazer's own screenshots | the same screens | 2/255 mean per region |

An answer is accepted only when two fresh runs of the oracle agree. The answer files are never edited by hand: when a test fails, the Rust code changes. More than 1,100 tests run on every merge.

The oracle and every test are in this repo to read. The test maps and the answer files are not, because they hold beatmaps and lazer's own content, which aren't ours to share. [`tools/lazer-oracle/make-golden.ps1`](tools/lazer-oracle/make-golden.ps1) shows each oracle run, and [`reference/golden/SCHEMA.md`](reference/golden/SCHEMA.md) lists every field and its allowed difference.

Known limits: the screenshot compares only hold on the GPU and driver that made the screenshots, and a few settings pages are checked by drawable but not yet by screenshot.

<sub><i>osu-rs is written with AI coding agents and directed by the maintainer. Code only merges when it matches lazer's output.</i></sub>

## Roadmap

<picture>
  <source media="(max-width: 700px) and (prefers-color-scheme: dark)" srcset="docs/roadmap/roadmap-dark-narrow.svg">
  <source media="(max-width: 700px)" srcset="docs/roadmap/roadmap-light-narrow.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/roadmap/roadmap-dark.svg">
  <img alt="Roadmap. Done: lazer's gameplay, HUD and screens from intros to results, plus settings and screen scaling; every mod except the Fun ones, with lazer's pp and stars for every mod, and the practice tools; replays, accuracy heatmap, collections, mod presets, screenshots and notifications; runs without lazer installed, auto-update and beatmap downloads (off by default); legacy skins and beatmap skins, the offset graph and music ducking. Now: a 273-row checklist of everything lazer shows, 27% proven against lazer and the rest being checked; the Fun mods, cursor ripples and the last screen differences; speed work to undo the cost of new features, frame pacing and vsync; a play-test checklist before each release and code signing. Next: beta testers on different PCs; a quiet-PC benchmark against lazer and stable with audio latency; osu-rs extras that are off by default and more speed work. Later: a stable look and rules switch, the 1.0 release once every tester report is fixed." src="docs/roadmap/roadmap-light.svg">
</picture>

osu-rs is Windows only and osu!standard only. It isn't a replacement for lazer: you keep playing ranked in osu!, and practise here.

<details>
<summary>Building and project layout</summary>

Needs Windows and stable Rust. Lazer's fonts, textures and sounds are extracted from the `ppy.osu.Game.Resources` package (from a lazer install or nuget.org) into `.assets/`, which is not in this repo.

Also not in this repo, because they hold other people's content or are made per PC: `.tools/dotnet` (.NET 10, for the oracle), `reference/upstream` (lazer and osu-framework source, versions in `reference/upstream.lock`), `reference/maps` (test maps) and `reference/golden/*.json` (the oracle's answers).

```sh
cargo build --release -p osu-app
```

That build is tuned for your own processor (`target-cpu=native` in `.cargo/config.toml`), so its exe may not run on another PC. To make an exe you can share, run `python tools/make-pack.py <folder>`. It builds for any x86-64 PC from about 2010 on and packs the exe with the licences, without `.assets`, `reference` or any of lazer's files.

| Crate | Job |
|---|---|
| `osu-core` | Game rules |
| `osu-judge` | Hit judging, combo and accuracy |
| `osu-audio` | Sound output and the game clock |
| `osu-stretch` | Speed change that keeps pitch |
| `osu-render` | wgpu renderer |
| `osu-ui` | Port of osu-framework's drawables, layout, transforms and input |
| `osu-lazer` | Lazer's screens and gameplay drawables |
| `osu-library`, `osu-skin` | Reading the lazer library, `.osz` files and skins |
| `osu-menu` | The older song picker |
| `osu-app` | The window that joins everything |

How the code maps onto lazer and osu-framework: [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md), with every ported lazer file in [`docs/LAZER-INDEX.md`](docs/LAZER-INDEX.md). Contributor rules are in `AGENTS.md`. The lazer answer tool is `tools/lazer-oracle`.

</details>

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org) (pending: releases stay unsigned until SignPath approves the project). Who builds, reviews and approves releases, and every network request osu-rs makes: [`docs/CODE-SIGNING.md`](docs/CODE-SIGNING.md).

## Licence

osu-rs is MIT licensed. It ports MIT code from [osu!lazer](https://github.com/ppy/osu) and [osu-framework](https://github.com/ppy/osu-framework) by ppy Pty Ltd, [taiko-rs](https://github.com/Lynerrr/taiko-rs) and [rosu-map](https://github.com/MaxOhn/rosu-map).

<sub><i>Their notices are in <code>LICENSES/</code>, and ported code is marked with <code>// lazer:</code> comments.</i></sub>

<sub><i>Lazer's game resources are under [CC BY-NC 4.0](https://github.com/ppy/osu-resources/blob/master/LICENCE.md) and are not in this repo.</i></sub>

<sub><i>osu-rs is not affiliated with or endorsed by ppy Pty Ltd. "osu!" is a trademark of ppy Pty Ltd.</i></sub>
