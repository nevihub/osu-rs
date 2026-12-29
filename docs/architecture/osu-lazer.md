# osu-lazer

**Owns.** Lazer's game-side UI and gameplay drawables ported onto `osu-ui` and drawn through
`osu-render`: Argon/Triangles playfield pieces, HUD, song select (lazer look), mod select, player
loader, results, settings, main menu, profile overlay, dialogs, notifications, toolbar, pause/fail/
replay overlays, and helpers. Sources are under [`crates/osu-lazer/src`](../../crates/osu-lazer/src).

**Dependencies.** May depend on `osu-ui`, `osu-render`, `osu-core`, `osu-judge`, `image`, `memchr`,
`icu_collator` (dev: `pollster`, `md5`).

**Invariants.**
- Headless: no window or sound; pixel comparisons render offscreen through `osu-render`. Screens
  and drawables emit `osu-ui` trees and `Scene`s that callers (app) present.
- Every ported item carries `// lazer: <file> <Class.Method>` and keeps lazer's split into classes,
  methods and files (ADR 0001). Do not reshape ported code.
- Results are not decided here. `CheckForResult` copies only start/animate the judgement;
  `osu-judge` is authoritative.
- Oracle checks compare tree/layout/state, pixels and event traces; deliberate differences are only
  those recorded in [DECISIONS.md](../DECISIONS.md) and [LAZER-PORT.md](../LAZER-PORT.md) (for
  example no Fun mod column, no star fountains, greyed local score deletion).
- Keep lazer's float math, ordering, text layout and animation timing; frame-rate independent updates.

**Upstream files.** `reference/upstream/osu/osu.Game/Screens/*` (song select, player loader, results,
settings, profile, dialogs), `osu.Game/Overlays/*`, `osu.Game/Graphics/*`,
`osu.Game.Rulesets.Osu/Objects/Drawables/*`, `osu.Game.Rulesets.Osu/Skinning/{Argon,Default,Legacy}/*`,
`osu.Game.Rulesets.Osu/UI/*` (playfield, cursor, replay overlays, resume), `osu.Game/Beatmaps/*`,
`osu.Game/Collections/*`, `osu.Game/Scoring/*` display helpers, `osu-framework` widgets.
`docs/LAZER-INDEX.md` maps individual upstream files to Rust modules.

**Tests.** `tests/it/` is the large oracle/unit suite grouped by area (playfield, HUD, song_select,
mod_select, results, settings, profile, main_menu, player_loader, dialogs, tooltips, toolbar,
notifications, replay, etc.), `tests/no_alloc/` uses a counting global allocator, and
`tests/common/mod.rs` holds helpers. Tests reading `reference/golden` or `.assets` are named in
`tools/ci/needs-reference-data.txt`; clean checkouts skip them through `tools/test-support/skip.rs`.
`check/` contains compare helpers; `examples/` has slice checks.

**Pitfalls.**
- Do not move result logic into drawables or add screen flags that bypass `osu-judge`.
- Offscreen rendering shares the renderer atlas order process-wide; take `pixel_lock()` around any
  test that renders offscreen.
- A new test needing private reference data must be added to `tools/ci/needs-reference-data.txt`
  (never skip to hide failures); read reference files with `reference_file`, not `include_bytes!`.
- Run pixel/timing tests with `--profile fasttest`; plain debug tests are too slow/inaccurate.
- Preserve `// lazer:` markers and class/file shape; new modules should mirror lazer's file layout.
- Keep the deliberate differences (no Fun column, no star fountains, etc.) rather than "fixing" them
  toward lazer.
