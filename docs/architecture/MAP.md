# Generated dependency and test map

Generated from the workspace manifests and each crate's `tests/` folder by
`python3 -I tools/check/architecture.py --map` (`--write-map` rewrites this file). Do not edit by hand.

16 crates, 34 internal dependency declarations. Allowed internal edges are
checked by `python3 -I tools/check/architecture.py` against the owners table in
[ARCHITECTURE.md](../ARCHITECTURE.md#layout-and-owners); see the [architecture README](README.md) for the guide index.

| Crate | Internal dependencies | Dev / build | Test binaries | Guide |
|---|---|---|---|---|
| `osu-app` | `osu-audio`, `osu-core`, `osu-judge`, `osu-lazer`, `osu-library`, `osu-menu`, `osu-mirror`, `osu-pp`, `osu-practice`, `osu-render`, `osu-replay`, `osu-skin`, `osu-ui`, `osu-update` | — | `it`, `no_alloc` | [osu-app.md](osu-app.md) |
| `osu-audio` | `osu-stretch` | — | `no_alloc`, `transport` | [osu-audio.md](osu-audio.md) |
| `osu-core` | — | — | `it`, `path_no_alloc` | [osu-core.md](osu-core.md) |
| `osu-judge` | `osu-core` | — | `it`, `robustness` | [osu-judge.md](osu-judge.md) |
| `osu-lazer` | `osu-core`, `osu-judge`, `osu-render`, `osu-ui` | — | `it`, `no_alloc` | [osu-lazer.md](osu-lazer.md) |
| `osu-library` | `osu-core`, `osu-pp` | — | `library`, `stable`, `stable_collections` | [osu-library.md](osu-library.md) |
| `osu-menu` | `osu-library`, `osu-render` | — | `groups`, `menu`, `search_scan` | [osu-menu.md](osu-menu.md) |
| `osu-mirror` | `osu-update` | — | — | [osu-mirror.md](osu-mirror.md) |
| `osu-pp` | `osu-core` | — | `legacy_score_golden`, `perf_golden`, `pp_mods_golden`, `pp_state_golden`, `stars_golden` | [osu-pp.md](osu-pp.md) |
| `osu-practice` | `osu-core`, `osu-judge`, `osu-library`, `osu-replay` | — | `practice_report`, `replay_analysis`, `replay_stats`, `replay_watch` | [osu-practice.md](osu-practice.md) |
| `osu-render` | — | — | `it` | [osu-render.md](osu-render.md) |
| `osu-replay` | `osu-judge` | dev: `osu-core`, `osu-library` | `lazer_osr`, `lazer_store`, `malformed_osr` | [osu-replay.md](osu-replay.md) |
| `osu-skin` | — | — | `lazer_resources_real`, `malformed_config`, `nuget_real`, `real`, `synthetic` | [osu-skin.md](osu-skin.md) |
| `osu-stretch` | — | — | — | [osu-stretch.md](osu-stretch.md) |
| `osu-ui` | `osu-render` | — | `it`, `no_alloc` | [osu-ui.md](osu-ui.md) |
| `osu-update` | — | — | `it` | [osu-update.md](osu-update.md) |

Only workspace-internal edges are listed; `Cargo.toml` remains the source for third-party crates.
Test binaries are the integration targets under `tests/` (and any `[[test]]` target). Unit tests live in `src/`.
