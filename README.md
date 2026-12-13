<p align="center">
  <img src="docs/brand/logo.png" width="120" height="120" alt="osu-rs logo" />
</p>

<h1 align="center">osu-rs</h1>

<p align="center">
  <strong>osu!lazer's gameplay, native and fast.</strong><br />
  An osu!standard practice client written in Rust.
</p>

<p align="center">
  <a href="../../releases"><img src="https://img.shields.io/badge/release-2026.1212.2--beta-e8649f" alt="Release 2026.1212.2-beta" /></a>
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/built%20with-Rust-e8649f" alt="Built with Rust" /></a>
  <a href="../../releases"><img src="https://img.shields.io/badge/platform-Windows-555" alt="Platform: Windows" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-e8649f" alt="License: MIT" /></a>
</p>

<p align="center">
  <a href="../../releases/latest"><strong>Download</strong></a> ·
  <a href="#what-you-get">Features</a> ·
  <a href="#windows-gameplay-benchmark">Benchmark</a> ·
  <a href="#install">Install</a> ·
  <a href="#how-we-know-it-matches-lazer">How it matches lazer</a> ·
  <a href="#building">Build from source</a>
</p>

<p align="center">
  <picture>
    <source media="(max-width: 700px) and (prefers-color-scheme: dark)" srcset="docs/bench/bench-dark-narrow.svg">
    <source media="(max-width: 700px)" srcset="docs/bench/bench-light-narrow.svg">
    <source media="(prefers-color-scheme: dark)" srcset="docs/bench/bench-dark.svg">
    <img alt="Windows gameplay at 1080p with a 1,000 FPS cap. osu-rs averaged 996.0 FPS and osu!lazer 926.7 FPS. See the benchmark section for frame pacing, memory, CPU and test limitations." src="docs/bench/bench-light.svg" width="100%">
  </picture>
</p>

> **Beta.** Expect bugs and missing pieces. Keep backups of anything you care about.

osu-rs plays osu!standard maps with lazer's rules and lazer's look, and adds tools for practice. It needs no osu! account and sends nothing to osu! servers.

It is an unofficial client, made to sit next to osu!. You keep playing ranked in osu! and practise here.

## What you get

<table>
  <tr>
    <td><img src="https://github.com/nevihub/osu-rs/releases/download/readme-media/02-song-select.png" alt="Song select: lazer's map list, details panel and filters"></td>
    <td><img src="https://github.com/nevihub/osu-rs/releases/download/readme-media/04-gameplay-argon-autoplay.png" alt="A play on lazer's Argon skin with the full HUD"></td>
  </tr>
  <tr>
    <td align="center">Song select, as in lazer</td>
    <td align="center">Playing on lazer's Argon skin</td>
  </tr>
  <tr>
    <td><img src="https://github.com/nevihub/osu-rs/releases/download/readme-media/05-practice-speed-1.25x.png" alt="The same play at 1.25x speed with Hidden, pitch kept"></td>
    <td><img src="https://github.com/nevihub/osu-rs/releases/download/readme-media/03-mod-select.png" alt="Mod select with Hidden and Double Time chosen"></td>
  </tr>
  <tr>
    <td align="center">Practice: 1.25x speed, pitch kept, changed mid-play</td>
    <td align="center">Mod select</td>
  </tr>
</table>

- **Lazer, one to one.** The screens, HUD, mods, scoring, pp and star rating are ported from lazer's source and checked against lazer's own output. See [how we know](#how-we-know-it-matches-lazer).
- **Practice tools during a play.** Change speed with `[` `]`, seek with `←` `→`, loop a section with `I` `O` `P`, and change AR and CS with the arrow and page keys, all without leaving the map.
- **Your maps and skins.** osu-rs reads your lazer library and skins in place, finds osu! stable's Songs folder, and imports `.osz` and `.osk` files you drop on the window.
- **No lazer needed.** Without lazer installed, the first start downloads ppy's public resource packages once from nuget.org (about 120 MB) and checks their SHA-256.
- **Open.** MIT licensed. The checking tool and every test are in this repo.

## Windows gameplay benchmark

With a 1,000 FPS cap on one Windows 11 PC, average FPS ranged from **995.3 to 996.9** for osu-rs and **914.3 to 937.3** for osu!lazer. These are frame submissions to Windows. The monitor refreshed at 280 Hz.

We alternated which client ran first in each round. Each run measured 60 seconds of muted autoplay on *Gaster Blaster* at 1920×1080. The table shows the median of each client's eight runs.

| During gameplay | osu-rs | osu!lazer |
| --- | ---: | ---: |
| Average FPS | 996.0 | 926.7 |
| Gap between submissions (99th percentile) | 1.74 ms | 2.25 ms |
| Average memory in use (process working set) | 193.2 MiB | 896.2 MiB |
| Average CPU use (100% = one core) | 55.0% | 175.4% |

In a typical osu-rs run, 99% of frame submissions came within 1.74 ms of the previous one. The test didn't measure how long it took a keypress to appear on screen or produce a hitsound.

**Limits of the comparison**

- Both clients requested fullscreen. osu-rs got exclusive fullscreen, while Windows composited every lazer run.
- osu-rs opened the map directly with the Argon skin. Lazer went through its menus, and the test didn't verify its skin. This can affect memory use.
- The clients handled muting differently, and the measured sections of the map could differ by a few seconds.

Tested December 12, 2026 on a Ryzen 5 5600X and GeForce RTX 2060 with PresentMon 2.6.1, [osu-rs `f7a70b0`](https://github.com/nevihub/osu-rs/commit/f7a70b01cdcecf8283837384f525b1f8c88181ce) and osu!lazer 2026.1204.0-tachyon. [Results for all 16 runs](docs/bench/windows-1000.json) · [Run the same benchmark](tools/bench/README.md#muted-1080p-comparison-at-a-1000-fps-cap).

## Install

Download `osu-rs-setup.exe` or `osu-rs-portable.zip` from [Releases](../../releases). The installer needs no admin rights.

The installer registers `.osz` and `.osk` for your user, so a downloaded map or skin opens in osu-rs. It becomes the default only when no other program owns the type. The portable zip registers nothing.

If lazer is installed somewhere unusual, set `OSU_RS_LAZER_DIR` to the folder that holds `osu.Game.Resources.dll`.

osu-rs runs on 64 bit Windows PCs from about 2010 on. Linux, macOS and ARM come later.

## "Can I get banned?"

osu-rs has no login and sends no scores. It does not touch or inject into osu! or lazer, and it only reads your lazer maps and skins.

It contacts three places, each listed in [`docs/CODE-SIGNING.md`](docs/CODE-SIGNING.md#privacy):

- GitHub, to check for a new release. The request sends only `osu-rs/<version>`. Turn it off under Settings > General > Updates.
- nuget.org, once, when lazer is not installed.
- A beatmap mirror and osu!'s public image server, only when you turn on beatmap downloads in the settings.

## How we know it matches lazer

[`tools/lazer-oracle`](tools/lazer-oracle) is a C# program that loads lazer's own DLLs, runs them on a test case and writes every answer to a file. The Rust tests compare osu-rs with those answers:

| What is checked | Allowed difference |
|---|---|
| Hit object positions, times and slider paths, under each mod | 0.001 osu! pixels |
| Hit sounds: which sample, when, how loud | exact |
| Judgements, combo, accuracy, score and health over 290 input runs | none |
| Star rating and pp | 0.000000000001 stars |
| Every drawable on screen: position, colour, text, draw order | 0.5 px, 1/255 colour |
| Rendered frames against lazer's own screenshots | 2/255 mean per region |

An answer counts only when two fresh oracle runs agree, and answer files are never edited by hand. When a test fails, the Rust code changes.

[`docs/PORT-CHECKLIST.md`](docs/PORT-CHECKLIST.md) lists everything lazer shows a player, one row each, and which rows are proven this way. The test maps and answer files are not in the repo, because they hold beatmaps and lazer's content.

## Building

Needs Windows and stable Rust.

```sh
cargo build --release -p osu-app
```

That exe is tuned for your own processor. To make one you can share, run `python tools/make-pack.py <folder>`.

[`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) explains how the crates map onto lazer and osu-framework, and [`docs/LAZER-INDEX.md`](docs/LAZER-INDEX.md) lists every ported lazer file. Contributor rules are in [`AGENTS.md`](AGENTS.md).

## License

The source code is MIT licensed. It ports MIT code from [osu!lazer](https://github.com/ppy/osu) and [osu-framework](https://github.com/ppy/osu-framework) by ppy Pty Ltd, [taiko-rs](https://github.com/Lynerrr/taiko-rs) and [rosu-map](https://github.com/MaxOhn/rosu-map). Their notices are in [`LICENSES/`](LICENSES).

Lazer's game resources are under [CC BY-NC 4.0](https://github.com/ppy/osu-resources/blob/master/LICENCE.md) and are not in this repo.

osu-rs is not affiliated with or endorsed by ppy Pty Ltd. "osu!" is a trademark of ppy Pty Ltd.

Releases are unsigned for now. Code signing by [SignPath.io](https://about.signpath.io) is pending approval; who builds and approves releases is in [`docs/CODE-SIGNING.md`](docs/CODE-SIGNING.md).
