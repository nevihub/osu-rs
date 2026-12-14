<p align="center">
  <img src="docs/brand/logo.png" width="120" height="120" alt="osu-rs logo" />
</p>

<h1 align="center">osu-rs</h1>

<p align="center">
  <strong>osu!lazer's gameplay, native and fast.</strong><br />
  An osu!standard practice client written in Rust.
</p>

<p align="center">
  <a href="../../releases"><img src="https://img.shields.io/badge/release-2026.1214.1--beta-e8649f" alt="Release 2026.1214.1-beta" /></a>
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/built%20with-Rust-e8649f" alt="Built with Rust" /></a>
  <a href="../../releases"><img src="https://img.shields.io/badge/platforms-Windows%20%C2%B7%20Linux%20%C2%B7%20macOS-555" alt="Windows, Linux and macOS" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-e8649f" alt="License: MIT" /></a>
</p>

<p align="center">
  <a href="../../releases/latest"><strong>Download</strong></a> ·
  <a href="https://nevihub.github.io/osu-rs/">Website</a> ·
  <a href="#what-you-get">Features</a> ·
  <a href="#osu-rs-osulazer-and-osu-stable-compared">Compared</a> ·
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
    <img alt="Windows borderless gameplay responsiveness at 1080p with a 1,000 FPS cap (lower is better). osu-rs used 55.5% CPU and 194.4 MiB RAM vs osu!lazer's 170.0% CPU and 882.5 MiB RAM; P99 present-to-display was 8.81 ms vs 8.90 ms, P99 frame interval 1.69 ms vs 1.52 ms, P99.9 2.08 ms vs 1.98 ms, worst 0.1% mean 2.42 ms vs 2.41 ms." src="docs/bench/bench-light.svg" width="100%">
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
- **Volume controls.** Alt+wheel adjusts volume even with the gameplay wheel disabled. The first notch opens the meters. Set **Master (window inactive)** to choose how far the sound fades when you switch windows.
- **Your maps and skins.** osu-rs reads your lazer library and skins in place, finds osu! stable's Songs folder, and imports `.osz` and `.osk` files you drop on the window.
- **Remove an import.** Right-click a set in song select, choose Delete and hold the red button for half a second. This works only in the default osu-rs songs folder. Use Settings → Maintenance → Restore all recently deleted beatmaps to undo it. Your lazer and stable folders stay read-only.
- **No lazer needed.** Without lazer installed, the first start downloads ppy's public resource packages once from nuget.org (about 120 MB) and checks their SHA-256.
- **Open.** MIT licensed. The checking tool and every test are in this repo.

On the main menu, press **F1** for the previous track, **F3** to pause or resume, and **F5** for the next track. After five seconds, Previous restarts the current song. The media keys also work in song select, where F1 and F3 open Mods and Options.

## Practise a section

Press `I` at the start and `O` at the end. Each repeat starts 1.5 seconds of map time before the first point. The HUD shows misses, accuracy, mean hit error and unstable rate for the section. Press `P` to clear it. Use `Alt` + `←` or `→` to jump between the map's existing bookmarks. A jump outside the section clears the loop.

To find a section worth practising, give osu-rs the exact `.osu` file and a local `.osr` replay. Add `--compare` for a second attempt on the same difficulty. These commands use the portable executable name on Linux. On Windows use `osu-rs.exe`, and on macOS use `osu-rs.app/Contents/MacOS/osu-rs`.

```sh
./osu-rs --mute --osu "map.osu" --practice-report "first.osr" --compare "second.osr"
./osu-rs "song title" --pick 1 --loop 11000,21000 --loop-lead-in 400 --no-fail-practice
```

The report runs locally without opening the game window. It verifies the map hash, judges the recorded frames and suggests up to three non-overlapping sections per attempt. Each covers up to 15 seconds with at least 12 basic judgements. Misses and accuracy loss matter most. A positive mean error means late hits. Both attempts are shown for each suggested section. Failed or incomplete recordings exclude the unplayed notes and get no final score. Unsupported mods produce an error.

Use the suggested `--loop` with the same difficulty in your library, as in the second command. Times are map milliseconds. `--loop-lead-in 0` starts at the first point. A note starting exactly at the end belongs to the next section. Press `F1` in play for the rest of the controls.

## osu-rs, osu!lazer and osu! stable compared

osu-rs is for practice. Play ranked in osu! and practise the hard parts here.

| | osu-rs | osu!lazer | osu! stable |
|---|---|---|---|
| Change speed during a play, pitch kept | Yes, `[` `]` | No. Set it before the map with DT/HT (0.5x to 2x) | No. DT/HT only (0.75x, 1.5x) |
| Loop one section of a map | Yes, `I` `O` `P` | No | No |
| Seek forwards and back during a play | Yes, `←` `→` | No | No |
| Change AR and CS during a play | Yes | No. Set it before the map with Difficulty Adjust | No |
| Find your weakest sections from a replay | Yes, `--practice-report` | No | No |
| Gameplay rules, scoring and pp | Lazer's, checked against lazer's own code | Lazer | Stable |
| CPU in play (Windows benchmark below) | 55.5% of one core | 170.0% of one core | Not measured |
| Memory in play (Windows benchmark below) | 194 MiB | 883 MiB | Not measured |
| Ranked play, online scores, multiplayer | No | Yes | Yes |
| Windows, macOS (Apple Silicon), Linux | All three | All three | Windows (others through Wine) |

## Windows gameplay benchmark

In all eight rounds, **osu-rs used ~3.1× less CPU and ~4.5× less memory** than osu!lazer, had slightly lower **P99 present-to-display time** (`8.81 ms` vs `8.90 ms`), and matched lazer's worst 0.1% tail frame gaps (`2.42 ms` vs `2.41 ms`, zero late frames in both). **osu!lazer had a slightly tighter P99 submission interval** (`1.52 ms` vs `1.69 ms`). Both clients already ran near the 1,000 FPS cap (`999.5` vs `973.6`), so the chart focuses on responsiveness and resource use rather than raw FPS. PresentMon recorded the same Windows presentation mode (`Composed: Flip`) for both clients in all 16 runs.

We ran muted autoplay on *Gaster Blaster* at 1920×1080 borderless with a 1,000 FPS cap, alternating which client went first. Each run lasted 60 seconds. The table shows the median of each client's eight runs (lower is better). The monitor refreshed at 280 Hz.

| During gameplay (lower is better) | osu-rs | osu!lazer |
| --- | ---: | ---: |
| Present → display (P99) | 8.81 ms | 8.90 ms |
| Frame submission interval (P99) | 1.69 ms | 1.52 ms |
| Tail frame interval (P99.9) | 2.08 ms | 1.98 ms |
| Worst 0.1% frame gap (mean) | 2.42 ms | 2.41 ms |
| CPU consumption (% of one logical core) | 55.5% | 170.0% |
| Memory consumption (working set) | 194.4 MiB | 882.5 MiB |

In a typical run, 99.9% of frames arrived within 2.08 ms of the previous submission for osu-rs and 1.98 ms for lazer, with zero late frames (> 1.5 refreshes) on either client. The test didn't measure how long it took a keypress to appear on screen or produce a hitsound.

**Limits of the comparison**

- These results cover one map on one PC. The harness requested DX12 for osu-rs. PresentMon confirmed the presentation mode but couldn't identify the Direct3D version independently.
- osu-rs opened the map directly with the Argon skin. Lazer went through its menus, and the test didn't verify its skin. This can affect memory use.
- The clients handled muting differently, and the measured sections of the map could differ by a few seconds.

Tested December 13, 2026 on Windows 11 with a Ryzen 5 5600X, GeForce RTX 2060, PresentMon 2.6.1, [osu-rs build revision](https://github.com/nevihub/osu-rs/commit/4e4c0c19d74b0f3e6045420389f5c1a40b7d12c2), [benchmark harness](https://github.com/nevihub/osu-rs/commit/1caf166134917c8f93a18e0b603f83690569fa5f) and osu!lazer 2026.1204.0-tachyon. [All 16 runs](docs/bench/windows-1000.json) · [Run the same benchmark](tools/bench/README.md#match-the-presentation-path).

The [earlier fullscreen runs](docs/bench/windows-exclusive-1000.json) used different presentation modes. osu-rs got exclusive fullscreen while Windows composited lazer. We kept those results separate.

## macOS gameplay

On an Apple M4 in a 960 × 540 window, two 30-second muted plays at the 1,000 FPS cap averaged 949 and 973 frame starts per second. These are in-app timings from a 60 Hz desktop. See the [Mac timer comparison and remaining stalls](tools/bench/macos/README.md#gameplay-timer-on-apple-m4) and the [Linux benchmark instructions](tools/bench/linux/README.md).

## Install

Choose the file for your system on the [Releases page](../../releases). Available platforms vary by release. For Apple Silicon, you can also build a bundle locally with `python3 tools/make-pack.py out/pack-macos --zip out/osu-rs-macos.zip` after setting up Rust as described below.

| System | Download | First launch |
|---|---|---|
| Windows x64 | `osu-rs-setup.exe` or `osu-rs-portable.zip` | Run the per-user installer without admin rights, or extract the zip and run `osu-rs.exe`. |
| Linux x86-64 | `osu-rs-linux.zip` | Extract the zip and run `./osu-rs`. The included README lists the Vulkan, audio and window libraries. |
| macOS on Apple Silicon | `osu-rs-macos.zip` | Extract `osu-rs.app` and move it into a writable Applications folder. The app is ad-hoc signed without Apple notarization. |

The Windows installer registers `.osz` and `.osk` for your user. It becomes the default only when no other program owns the type. The portable zip registers nothing.

On macOS, osu-rs looks for `osu!.app` in your own and the system Applications folders. For a custom installation, set `OSU_RS_LAZER_DIR` to the folder holding `osu.Game.Resources.dll` or the app bundle. If lazer is absent, the first launch downloads the resources from NuGet.

### Optional local seasonal pictures

Create a `seasonal-backgrounds` folder beside `settings.json`. Place your pictures and an `index.json` file in it. For example, this list runs through the end of 2029 UTC.

```json
{"ends_at": 1893456000, "backgrounds": ["first.jpg", "second.png"]}
```

Restart osu-rs after editing the list. **Sometimes** rotates those pictures until `ends_at` (Unix seconds). **Always** continues after that time and **Never** sticks with your usual background source. Only local file names are accepted. Without a list, the skin or beatmap picture stays in use.

## FAQ

### What is osu-rs?

osu-rs is a free, open-source osu!standard practice client written in Rust. It ports osu!lazer's gameplay and screens from lazer's source, and adds practice tools: speed changes that keep pitch, section loops, seeking, AR and CS changes during a play, and instant restart.

### Is osu-rs a replacement for osu!lazer?

No. osu-rs has no ranked play, online leaderboards or multiplayer. Use osu! for ranked and osu-rs to practise.

### Does osu-rs need osu!lazer installed?

No. With lazer installed, osu-rs reads its maps and skins in place. Without lazer, the first start downloads ppy's public resource packages from nuget.org once (about 120 MB). It also finds osu! stable's Songs and Skins folders, and you can drop `.osz` and `.osk` files on the window.

### How do I practise one part of a map?

Press `I` at the start of the part and `O` at the end. osu-rs replays that section on a loop and shows misses, accuracy and unstable rate for it. Press `P` to stop. See [Practise a section](#practise-a-section).

### Can I slow a map down without changing the pitch?

Yes. Press `[` and `]` during a play. The speed changes right away and the pitch stays the same.

### Which systems does it run on?

Windows x64, macOS on Apple Silicon, and Linux x86-64. See [Install](#install).

### Can I get banned?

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

Use stable Rust. Cargo builds into `target/` by default. To use a scratch drive or compiler cache, set `CARGO_TARGET_DIR` or `RUSTC_WRAPPER` in your own environment. The Windows maintainer scripts use the V: drive and sccache when available.

```sh
cargo build --locked --release -p osu-app
```

On Ubuntu, install `libasound2-dev libwayland-dev libvulkan-dev libxkbcommon-dev libxkbcommon-x11-dev pkg-config` first. On macOS, install Xcode command line tools. On Windows use the MSVC toolchain and set `CARGO_TARGET_DIR` to a writable directory and `RUSTC_WRAPPER` to an empty value if needed.

The development build targets your processor. To build a portable package, run `python3 tools/make-pack.py <new-output-folder>` (use `python` on Windows). Unstamped builds skip the automatic update check.

[`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) explains how the crates map onto lazer and osu-framework, and [`docs/LAZER-INDEX.md`](docs/LAZER-INDEX.md) lists every ported lazer file. Contributor rules are in [`AGENTS.md`](AGENTS.md).

## License

The source code is MIT licensed. It ports MIT code from [osu!lazer](https://github.com/ppy/osu) and [osu-framework](https://github.com/ppy/osu-framework) by ppy Pty Ltd, [taiko-rs](https://github.com/Lynerrr/taiko-rs) and [rosu-map](https://github.com/MaxOhn/rosu-map). Their notices are in [`LICENSES/`](LICENSES).

Lazer's game resources are under [CC BY-NC 4.0](https://github.com/ppy/osu-resources/blob/master/LICENCE.md) and are not in this repo.

osu-rs is not affiliated with or endorsed by ppy Pty Ltd. "osu!" is a trademark of ppy Pty Ltd.

Releases are unsigned for now. Code signing by [SignPath.io](https://about.signpath.io) is pending approval; who builds and approves releases is in [`docs/CODE-SIGNING.md`](docs/CODE-SIGNING.md).
