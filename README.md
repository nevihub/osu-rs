<p align="center">
  <img src="docs/brand/logo.png" width="84" height="84" alt="" />
</p>

<h1 align="center">osu-rs</h1>

<p align="center">
  An offline osu!standard practice client built in Rust.<br />
  Slow down a map, loop the part you keep missing, or practise a miss from your replay.
</p>

<p align="center">
  <a href="../../releases"><img src="https://img.shields.io/badge/release-2026.1215.1--beta-e8649f" alt="Release 2026.1215.1-beta" /></a>
</p>

<p align="center">
  <a href="https://github.com/nevihub/osu-rs/releases/latest"><strong>Download the latest beta</strong></a> ·
  <a href="docs/PLAYER-GUIDE.md">Player guide</a> ·
  <a href="https://nevihub.github.io/osu-rs/">Website</a>
</p>

<p align="center">
  <picture>
    <source media="(max-width: 700px) and (prefers-color-scheme: dark)" srcset="docs/bench/bench-dark-narrow.svg">
    <source media="(max-width: 700px)" srcset="docs/bench/bench-light-narrow.svg">
    <source media="(prefers-color-scheme: dark)" srcset="docs/bench/bench-dark.svg">
    <img alt="Uncapped 1080p gameplay on Windows (8 paired 60 s runs on Gaster Blaster). Median worst stutter spike: 2.16 ms for osu-rs in exclusive fullscreen vs 15.03 ms for osu!lazer (cap lifted, composited). 1% low FPS: 1,684 vs 694; P99.9 frame time: 0.70 vs 1.58 ms; P99 frame time: 0.52 vs 1.29 ms; peak memory: 209 vs 898 MiB." src="docs/bench/bench-light.svg" width="100%">
  </picture>
</p>

<p align="center">
  <a href="docs/bench/README.md#1000-fps">1,000 FPS results</a> ·
  <a href="docs/bench/README.md">Test setup and all runs</a>
</p>

## Install

| System | Download | Start playing |
| --- | --- | --- |
| Windows x64 | [Installer](https://github.com/nevihub/osu-rs/releases/latest/download/osu-rs-setup.exe) or [portable zip](https://github.com/nevihub/osu-rs/releases/latest/download/osu-rs-portable.zip) | Run the installer, or unzip and open `osu-rs.exe`. |
| macOS · Apple Silicon | [Mac zip](https://github.com/nevihub/osu-rs/releases/latest/download/osu-rs-macos.zip) | Unzip and move `osu-rs.app` to Applications. |
| Linux x86-64 | [Linux zip](https://github.com/nevihub/osu-rs/releases/latest/download/osu-rs-linux.zip) | Unzip and run `./osu-rs`. |

osu-rs reads your lazer maps and skins and looks for stable’s Songs folder. It leaves both libraries untouched. You can also drop a beatmap (`.osz`) or skin (`.osk`) onto the window.

If you don’t have lazer installed, the first launch downloads about 120 MB of game resources. You don’t need an osu! account. Scores stay on your computer.

## Practise a section

Pause with `Esc` and click **−** or **+** to change speed, approach rate or circle size. Resume from the same spot. Changing these values makes the run practice only.

Press `I` just before the tricky part and `O` just after it. By default, each repeat starts 1.5 seconds before your first mark. Press `P` to clear the loop and keep playing.

| During play | Keys |
| --- | --- |
| Slow down or speed up by 0.05× | `[` or `]` |
| Jump back or forward 5 seconds | `←` or `→` |
| Jump to the previous or next bookmark | `Alt` + `←` or `Alt` + `→` |
| Change approach rate (AR) | `↑` or `↓` |
| Change circle size (CS) | `Page Up` or `Page Down` |

**Watching a replay?** Press `F8` or `F9` to jump between misses. Press `F6` to take over and practise that section.

<details>
<summary>See song select, mods and gameplay</summary>

![Song select](https://github.com/nevihub/osu-rs/releases/download/readme-media/02-song-select.png)
![Choosing mods](https://github.com/nevihub/osu-rs/releases/download/readme-media/03-mod-select.png)
![Practising a map at 1.25× speed](https://github.com/nevihub/osu-rs/releases/download/readme-media/05-practice-speed-1.25x.png)

</details>

<details>
<summary>Build from source</summary>

## Building

Use stable Rust with the MSVC toolchain on Windows or the Xcode Command Line Tools on macOS. On Ubuntu, install `libasound2-dev libwayland-dev libvulkan-dev libxkbcommon-dev libxkbcommon-x11-dev pkg-config` first.

```sh
cargo build --locked --release -p osu-app
```

The executable is `target/release/osu-app` (`osu-app.exe` on Windows). For a portable package, run `python3 tools/make-pack.py <new-output-folder>`. Use `python` on Windows.

[Architecture](docs/ARCHITECTURE.md) · [How we test against lazer](docs/LAZER-PORT.md) · [Contributing](AGENTS.md)

</details>

---

[MIT license](LICENSE) · [Credits](docs/ARCHITECTURE.md#credits) · [Privacy and code signing](docs/CODE-SIGNING.md)

osu-rs is an unofficial project with no affiliation to ppy Pty Ltd, owner of the “osu!” trademark. [osu! game resources](https://github.com/ppy/osu-resources/blob/master/LICENCE.md) are licensed separately under CC BY-NC 4.0.
