# osu-rs

[![Built with Rust](https://img.shields.io/badge/Built%20with-Rust-2ea44f?logo=rust&logoColor=white)](https://www.rust-lang.org)
[![Platform: Windows](https://img.shields.io/badge/Platform-Windows-0078D6?logo=windows&logoColor=white)](../../releases)
[![Licence: MIT](https://img.shields.io/badge/Licence-MIT-blue)](LICENSE)
[![Release: 2026.1205.0-beta](https://img.shields.io/badge/Release-2026.1205.0--beta-orange)](../../releases)

An unofficial osu!standard practice client written in Rust: a one-to-one port of osu!lazer's gameplay and offline screens (main menu, song select, player loader, play, pause, results), with practice tools (speed, difficulty overrides, seek, section loop, instant restart, offsets) and a focus on low latency and fast frames.

## Benchmarks (rough, beta)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/bench/bench-dark.svg">
  <img alt="Latency and stability, osu-rs vs osu! stable vs osu!lazer: delay to screen, audio latency, stutter (worst 1% frame time), memory, CPU, launch time, install size" src="docs/bench/bench-light.svg">
</picture>

**In numbers** (same map and PC, rough beta measurements; details under the chart):

| | osu-rs | osu!lazer | |
|---|---|---|---|
| Stutter: worst 1 % of frames | 0.69 ms | 2.30 ms | 3.3x steadier |
| Delay from a finished frame to the display | 0.27 ms | ~9 ms | lazer composed by Windows here |
| Key press to hit sound (shared / exclusive audio) | 8.1 / 3.9 ms | not measured | |
| Memory while playing | 305 MB | 842 MB | 2.8x less |
| CPU while playing | 41 % of a core | 111 % | 2.7x less |
| Launch to first screen | ~1.0 s | ~2.5 s | 2.5x faster |
| Install size | 104 MB | 296 MB | 2.8x smaller |

| osu-rs only | Time |
|---|---|
| Pick a map to first gameplay frame (loader off) | 83-89 ms |
| Pick a map to gameplay with the player loader (lazer's own wait) | 2.4 s |
| Main menu frame | 0.33 ms |
| Song select scroll, 99th percentile frame | 0.4 ms |
| Gameplay, 99th percentile frame | ~0.65 ms |

## Download

Get the latest build from [Releases](../../releases): `osu-rs-setup.exe` installs it (no admin needed, adds Start menu and desktop shortcuts), `osu-rs-portable.zip` runs from any folder.

## Needs

- Windows, Rust (stable), a GPU that wgpu supports.
- osu!lazer installed: maps are read from your lazer library (read-only), and lazer's own fonts, textures and sounds are extracted from the `ppy.osu.Game.Resources` package into `.assets/` (not in this repo; see the licence note below).

## Build

```sh
cargo build --release -p osu-app
```

Project rules, layout and checks are in `AGENTS.md` and `docs/LAZER-PORT.md`. Every ported rule is checked against output from lazer's own code (`tools/lazer-oracle`).

## FAQ

**Is it safe? Can I get banned?**
osu-rs never connects to osu! servers: no login, no score submission, nothing online. It runs on its own, does not touch or inject into osu! or osu!lazer, and only reads your lazer library (read-only).

**Does it use my lazer maps and skins?**
Yes. It reads the maps and skins of your installed osu!lazer without changing them. In this beta the map list is still built by a developer tool, so the download works only on the PC it was built on; reading the library on first launch is next.

**How is it different from osu!lazer?**
Same rules and the same look: every ported rule and screen is checked against output from lazer's own code. On top of that it adds practice tools (speed, difficulty overrides, seek, section loop, instant restart, offsets) and runs faster. It is osu!standard only, with no online, multiplayer or editor.

**Why Rust?**
Native code with no garbage collector, so frame times stay flat; the renderer, audio mixer and game loop are built for low latency and no allocations during play.

**Does it look like stable?**
Not yet. It looks like lazer today; a stable look is planned as a separate switch.

## Licence

osu-rs's own code is MIT (`LICENSE`).

It ports code from these MIT-licensed projects, marked in the source with `// lazer:` comments; their notices are in `LICENSES/`:

- [osu!lazer](https://github.com/ppy/osu) and [osu-framework](https://github.com/ppy/osu-framework), (c) ppy Pty Ltd
- [taiko-rs](https://github.com/Lynerrr/taiko-rs) (audio and clock), (c) taiko.rs contributors
- [rosu-map](https://github.com/MaxOhn/rosu-map), (c) MaxOhn

lazer's game resources (fonts, textures, sounds) are under [CC BY-NC 4.0](https://github.com/ppy/osu-resources/blob/master/LICENCE.md) and are not included here; they are extracted locally from your own lazer install.

Not affiliated with or endorsed by ppy Pty Ltd. "osu!" is a trademark of ppy Pty Ltd. No online or multiplayer features.
