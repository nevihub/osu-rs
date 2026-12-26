<p align="center">
  <img src="docs/brand/logo.png" width="84" height="84" alt="" />
</p>

<h1 align="center">osu-rs</h1>

<p align="center">
  <strong>Pure brings osu!standard to Rust.</strong><br>
  The goal is a one-to-one match for osu!lazer’s offline solo play with less CPU and memory use.
</p>

<p align="center">
  <a href="https://github.com/nevihub/osu-rs/releases/tag/2026.1215.1-beta"><img src="https://img.shields.io/badge/release-earlier%20practice%20beta%20%C2%B7%202026.1215.1--beta-e8649f" alt="Earlier practice beta 2026.1215.1-beta" /></a>
</p>

<p align="center">
  <a href="#play-pure">Play Pure</a> · <a href="docs/bench/README.md">Benchmarks</a> ·
  <a href="https://nevihub.github.io/osu-rs/">Website</a> · <a href="https://github.com/nevihub/osu-rs/issues">Report a difference</a>
</p>

![An autoplay run with the Argon skin in osu-rs](https://github.com/nevihub/osu-rs/releases/download/readme-media/04-gameplay-argon-autoplay.png)

## What’s in Pure?

Pick a map from your library, choose your mods and play for a local score. Pure focuses on the parts you notice on every map, from the way a slider follows your cursor to when you hear a hitsound. It reads your installed maps and skins without changing the originals.

**Parity is a work in progress.** We’re testing timing, skins and the offline interface against lazer before adding extras. There’s no login, ranked submission, multiplayer, editor or support for other rulesets. [See what we test](docs/LAZER-PORT.md) and [what’s still missing](docs/PORT-CHECKLIST.md).

## Uncapped gameplay

With both caps lifted, Pure averaged 2,915 FPS and lazer averaged 1,852 FPS. The 1% lows were 1,592 FPS for Pure and 704 FPS for lazer.

<picture>
  <source media="(max-width: 700px) and (prefers-color-scheme: dark)" srcset="docs/bench/bench-dark-narrow.svg">
  <source media="(max-width: 700px)" srcset="docs/bench/bench-light-narrow.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/bench/bench-dark.svg">
  <img src="docs/bench/bench-light.svg" alt="With both caps lifted, Pure averaged 2,915 FPS and lazer averaged 1,852 FPS. The 1% lows were 1,592 FPS for Pure and 704 FPS for lazer." width="100%">
</picture>

December 25, 2026 · Medians of eight 60-second runs per client on one PC. Both clients bypassed the normal 1,000 FPS limit for this test. [See the test setup and all 16 runs](docs/bench/README.md#uncapped-gameplay).

## CPU and memory at 1,000 FPS

Both clients ran close to the 1,000 FPS cap. On this PC, Pure used **75% less CPU and 79% less memory** than osu!lazer.

Pure also had a shorter P99 frame gap in all eight rounds. The median was 1.13 ms for Pure and 1.44 ms for lazer.

<picture>
  <source media="(max-width: 700px) and (prefers-color-scheme: dark)" srcset="docs/bench/bench-1000-dark-narrow.svg">
  <source media="(max-width: 700px)" srcset="docs/bench/bench-1000-light-narrow.svg">
  <source media="(prefers-color-scheme: dark)" srcset="docs/bench/bench-1000-dark.svg">
  <img src="docs/bench/bench-1000-light.svg" alt="Pure used 185.5 MiB and 42.6% of one core versus 886.8 MiB and 168.3% for lazer. Median P99 frame gaps were 1.13 and 1.44 ms." width="100%">
</picture>

December 25, 2026 · *Gaster Blaster* on autoplay · eight 60-second runs per client · 1080p borderless at 280 Hz · Ryzen 5 5600X and RTX 2060. Pure `f10e239e` and lazer `2026.1204.0-tachyon` used the same presentation mode. Skin and startup paths could differ. [Setup and all 16 runs](docs/bench/README.md#matched-borderless-runs)

## Play Pure

Check [GitHub Releases](https://github.com/nevihub/osu-rs/releases) for a build marked **Pure**. Version `2026.1215.1-beta` is the older practice edition. To try Pure from source now, use stable Rust and run

```sh
cargo build --locked --release -p osu-app --bin osu-pure
```

Open `target/release/osu-pure.exe` on Windows or `target/release/osu-pure` on macOS and Linux. Use MSVC on Windows or Xcode Command Line Tools on macOS. On Ubuntu install `libasound2-dev libwayland-dev libvulkan-dev libxkbcommon-dev libxkbcommon-x11-dev pkg-config` before building.

On first launch, osu-rs looks for lazer’s resources. If they’re missing, it downloads about 120 MB. Pure keeps settings and scores in its own `osu-rs-pure` folder. Check GitHub manually for updates.

## Help us match lazer

Try a map you know well with the same skin and mods in both clients. If a slider looks wrong, a sound lands late or a menu behaves differently, [open an issue](https://github.com/nevihub/osu-rs/issues/new) with the build, OS, map difficulty, timestamp and what you expected. Remove personal paths before sharing logs.

[Architecture](docs/ARCHITECTURE.md) · [Contributing](AGENTS.md) · [Player guide for the earlier practice edition](docs/PLAYER-GUIDE.md)

---

[MIT license](LICENSE) · [Credits](docs/ARCHITECTURE.md#credits) · [Privacy and code signing](docs/CODE-SIGNING.md)

osu-rs is an unofficial project with no affiliation to ppy Pty Ltd, owner of the “osu!” trademark. [osu! game resources](https://github.com/ppy/osu-resources/blob/master/LICENCE.md) are licensed separately under CC BY-NC 4.0.
