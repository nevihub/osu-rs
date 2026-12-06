# osu-rs

An unofficial osu!standard practice client written in Rust: a one-to-one port of osu!lazer's gameplay and offline screens (main menu, song select, player loader, play, pause, results), with practice tools (speed, difficulty overrides, seek, section loop, instant restart, offsets) and a focus on low latency and fast frames.

## Benchmarks (rough, beta)

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/bench/bench-dark.svg">
  <img alt="osu-rs vs osu! stable vs osu!lazer: delay to screen, frame times, memory, CPU, launch time" src="docs/bench/bench-light.svg">
</picture>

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

## Licence

osu-rs's own code is MIT (`LICENSE`).

It ports code from these MIT-licensed projects, marked in the source with `// lazer:` comments; their notices are in `LICENSES/`:

- [osu!lazer](https://github.com/ppy/osu) and [osu-framework](https://github.com/ppy/osu-framework), (c) ppy Pty Ltd
- [taiko-rs](https://github.com/Lynerrr/taiko-rs) (audio and clock), (c) taiko.rs contributors
- [rosu-map](https://github.com/MaxOhn/rosu-map), (c) MaxOhn

lazer's game resources (fonts, textures, sounds) are under [CC BY-NC 4.0](https://github.com/ppy/osu-resources/blob/master/LICENCE.md) and are not included here; they are extracted locally from your own lazer install.

Not affiliated with or endorsed by ppy Pty Ltd. "osu!" is a trademark of ppy Pty Ltd. No online or multiplayer features.
