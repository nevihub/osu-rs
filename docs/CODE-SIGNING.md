# Code signing policy

The Windows installer and portable executable for Pure `2026.1227.1-beta` are unsigned. Windows may show an unknown publisher warning. This exception applies only to this beta. Other release tags still require [SignPath](https://about.signpath.io).

## What is signed

The [release workflow](../.github/workflows/release.yml) builds from the tagged source. When SignPath is enabled it signs the Windows `osu-pure.exe` inside both downloads and `osu-pure-setup.exe`. The Linux zip has no signing step. On macOS, `tools/make-pack.py` ad-hoc signs `osu-pure.app` and verifies the bundle before archiving it. This checks the bundle's integrity but provides no Apple Developer ID or notarization. Pure disables automatic updates. Its download names are separate from those used by the practice updater.

Releases contain only code from this repository and its open-source Rust dependencies (listed in `Cargo.lock`). They contain none of osu!'s game files: those are read from the player's osu!lazer install or downloaded on first launch (see below).

## Team roles

- Committers and reviewers: [nevihub](https://github.com/nevihub)
- Approvers: [nevihub](https://github.com/nevihub)

Every signing request is approved by hand in SignPath before the file is signed.

## Privacy

osu-rs makes these network requests, and no others. Each one sends only the User-Agent `osu-rs/<version>`: no account, no score, no file from the PC and nothing that identifies the player.

| Request | When | How to switch it off |
|---|---|---|
| ppy's public resource packages from nuget.org | Once, on first launch, only when osu!lazer is not installed | Install osu!lazer, or set `OSU_RS_LAZER_DIR` |
| GitHub release checks (practice edition only) | At launch | Pure disables automatic checks |
| Beatmap search and downloads from a beatmap mirror (catboy.best by default), and the maps' pictures from osu!'s public image server `assets.ppy.sh` | Only while the beatmap listing is open | Off until "Online beatmap downloads" is switched on |

osu-rs has no login and sends no scores. The map pictures are the only thing it fetches from an osu! server.
