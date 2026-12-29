# Architecture guides

The canonical layout, jobs and allowed dependencies are the `Layout and owners` table in
[ARCHITECTURE.md](../ARCHITECTURE.md#layout-and-owners). Each crate is owned by one worker; a change
needed in another crate goes in the report as a proposal. Settled product choices that constrain the
code are in [DECISIONS.md](../DECISIONS.md), and ported code keeps lazer's shape
([ADR 0001](../adr/0001-ported-code-follows-lazer.md)).

## Checks and generated map

`tools/check/architecture.py` reads the owners table and every workspace manifest with Python's
`tomllib` (no cargo build or network). It resolves renamed (`package = ...`), workspace-inherited
(`workspace = true`), target-specific, dev and build dependencies to real package names and fails
when a crate reaches another workspace crate it is not allowed to depend on, or when the owners table
and workspace members disagree. The few real edges not yet written in the table are declared with
their kinds in `tools/check/architecture.py` (`EXTRA_INTERNAL_EDGES`).

```sh
python3 -I tools/check/architecture.py              # check owners and internal dependency edges
python3 -I tools/check/architecture.py --map        # print the generated dependency/test map
python3 -I tools/check/architecture.py --write-map  # regenerate docs/architecture/MAP.md
python3 -I tools/check/architecture.py --check-map  # fail if MAP.md is stale
python3 -I tools/check/test_architecture.py         # Python tests for the checker
```

CI wiring: add `python3 -I tools/check/architecture.py --check-map` and
`python3 -I tools/check/architecture.py` (and optionally `python3 -I tools/check/test_architecture.py`)
as a step in [checks.yml](../../.github/workflows/checks.yml). The generated
[dependency/test map](MAP.md) lists each crate's internal edges and integration test binaries.

## Subsystem guides

| Subsystem | Guide | Owns in one line |
|---|---|---|
| Rules | [osu-core.md](osu-core.md) | `.osu` decoding, playable objects, timing, mods that change objects, slider paths, samples |
| Judging | [osu-judge.md](osu-judge.md) | hit results, combo/accuracy/score/health, replay runs; the only place results are decided |
| Stars and pp | [osu-pp.md](osu-pp.md) | osu!standard difficulty, performance points and legacy score conversion (headless) |
| Replays | [osu-replay.md](osu-replay.md) | lazer `.osr` reading and writing (headless) |
| Practice data | [osu-practice.md](osu-practice.md) | replay analysis, stats choices, replay watcher/report (headless) |
| Audio | [osu-audio.md](osu-audio.md) | playback engines, mixer, speed stretch, audio clock and filters |
| Time stretch | [osu-stretch.md](osu-stretch.md) | pure pitch-preserving WSOLA stretcher |
| Rendering | [osu-render.md](osu-render.md) | wgpu `Scene` renderer, atlases, fonts, effects; no game rules |
| UI layer | [osu-ui.md](osu-ui.md) | retained osu-framework copy (nodes, transforms, layout, caches, Scene emit) |
| Lazer UI | [osu-lazer.md](osu-lazer.md) | ported lazer screens, gameplay drawables, HUD, song select, mods, results, settings |
| Stable menu | [osu-menu.md](osu-menu.md) | stable-look song menu built as a `Scene` |
| Library | [osu-library.md](osu-library.md) | read-only lazer library, `.osz` import, map headers and stable collections |
| Skins | [osu-skin.md](osu-skin.md) | skin files, `skin.ini`, images, samples metadata, resource lookup chain |
| Updates | [osu-update.md](osu-update.md) | update checks, download verification, install/portable swap, the one TLS setup |
| Mirror | [osu-mirror.md](osu-mirror.md) | beatmap-listing mirror search/cover/download client (no login) |
| App | [osu-app.md](osu-app.md) | window, event loop, input/frame flow, composition root and wiring |

## Changing the architecture

1. Update the `Layout and owners` table in [ARCHITECTURE.md](../ARCHITECTURE.md) (a new internal
   edge belongs in a crate's `May depend on` cell; a new crate needs a row and a guide here).
2. Run `python3 -I tools/check/architecture.py` and fix the manifest or table.
3. Run `python3 -I tools/check/architecture.py --write-map` to refresh [MAP.md](MAP.md).
4. Run `python3 -I tools/check/test_architecture.py`.
