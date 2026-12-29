# osu-core

**Owns.** Headless osu!standard game rules: `.osu` decoding, timing/difficulty/effect control points,
playable objects after mods, slider path approximation/position math, stacking, hit windows, hit
sample lookup, beat sync, storyboard start time, `.NET` seeded random and UCRT trig parity, and the
shared song-row types. Sources are under [`crates/osu-core/src`](../../crates/osu-core/src).

**Dependencies.** May depend on `rosu-map`, `md5`, `serde_json`; no workspace crate. Since
`osu-library` uses its `SongSet`/`SongRow`/`Md5` types, that edge is declared in
`tools/check/architecture.py` until the owners table names it.

**Invariants.**
- Headless: no window, sound, GPU, or file writes. Everything takes map bytes/mods in and returns data.
- Keep lazer's float types and operation order: positions/sizes are `f32`, times are `f64` ms;
  `ucrt_trig` reproduces Windows UCRT bits off Windows so generated positions match golden files.
- Control points and hit object parsing follow lazer's legacy decoder order (same-time control point
  precedence, old-version 24 ms shift, clamps); slider paths compute once and `position_at` does not
  allocate.
- `.NET` seeded `System.Random` behaviours only (`DotNetRandom`); seeds must be explicit.
- Every ported item carries `// lazer: <file> <Class.Method>`; do not reshape it (ADR 0001).

**Upstream files.** `reference/upstream/osu/osu.Game/Beatmaps/Formats/LegacyBeatmapDecoder.cs`,
`LegacyDecoder.cs`, `osu.Game/Rulesets/Objects/Legacy/ConvertHitObjectParser.cs`,
`osu.Game/Rulesets/Objects/SliderPath.cs`, `Beatmaps/ControlPoints/*`, `osu.Game/Rulesets/Osu/Objects/*`,
`osu.Game/Rulesets/Osu/Beatmaps/OsuBeatmapProcessor.cs`, `osu.Game/Rulesets/Osu/Mods/OsuModMirror.cs`,
`OsuModRandom.cs`, `OsuModTargetPractice.cs`, `osu.Game/Rulesets/Scoring/HitWindows.cs`, and
`reference/upstream/osu-framework/osu.Framework/Utils/PathApproximator.cs`. `rosu-map` covers only the
sections it parses faithfully; timing points and hit objects are ported locally because its details
differ (old time offset, clamping/truncation, spinner end, control point value/order).

**Tests.** `tests/it` (`golden.rs`, `golden_samples.rs`, `mod_goldens.rs`, `samples_rules.rs`,
`storyboard_start.rs`), `tests/path_no_alloc.rs`, and inline unit tests. Golden tests read
`reference/golden/` and are listed in `tools/ci/needs-reference-data.txt` for clean checkouts.

**Pitfalls.**
- Do not replace the local legacy parser with `rosu-map` wholesale; the differences change numbers.
- Do not change float operation order or use f64 positions; golden tolerances are 1e-6 ms and 1e-3 px.
- Do not add result/judging or drawing logic here; results live in `osu-judge`.
- Never regenerate golden files by hand; only the oracle does that.
