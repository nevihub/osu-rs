# osu-pp

**Owns.** Headless osu!standard star rating and performance points: difficulty preprocessing,
skills and evaluators, the mod matrix that changes calculators, live pp/state after N objects, and
legacy (score v1) to standardised score conversion. Sources are under
[`crates/osu-pp/src`](../../crates/osu-pp/src).

**Dependencies.** May depend on `osu-core` (dev: `serde_json`).

**Invariants.**
- Headless: reads `.osu` bytes and mods, no window, sound, files, or network.
- Preserve lazer's math, float precision, skill weighting and evaluation order. Do not "simplify"
  expressions even when mathematically equivalent.
- Every osu!standard mod is representable in `Mods`; mods that do not affect a calculator are still
  read correctly. The known shortcut for Wind Up/Wind Down/Adaptive Speed takes their time-0 rate.
- The "too suspicious" map check follows rosu-pp's osu!standard `check_suspicion` limits.
- Ported file/class splits stay intact with `// lazer:` marks (ADR 0001).

**Upstream files.** `reference/upstream/osu/osu.Game.Rulesets.Osu/Difficulty/OsuDifficultyCalculator.cs`,
`OsuPerformanceCalculator.cs`, `OsuLegacyScoreMissCalculator.cs`, `OsuLegacyScoreSimulator.cs`,
`Difficulty/Preprocessing/OsuDifficultyHitObject.cs`, `Difficulty/Skills/{Aim,Speed,Reading,Flashlight}.cs`,
`osu.Game/Rulesets/Difficulty/Skills/{Skill,StrainSkill,VariableLengthStrainSkill,HarmonicSkill}.cs`,
`Difficulty/Utils/DiffUtils.cs`, `Utils/Interpolation.cs`, `Evaluators/Aim/*`,
`osu.Game/Scoring/Legacy/StandardisedScoreMigrationTools.cs` (`UpdateFromLegacy`), and
`osu.Game.Rulesets.Osu/Scoring/OsuScoreMultiplierCalculatorV2.cs`.

**Tests.** `tests/stars_golden.rs`, `tests/perf_golden.rs`, `tests/pp_mods_golden.rs` (167 mod sets on
ten maps), `tests/pp_state_golden.rs`, `tests/legacy_score_golden.rs` (333 cases), plus inline unit
tests. All golden tests read `reference/golden/` (>private data; see
`tools/ci/needs-reference-data.txt`).

**Pitfalls.**
- Tolerances are relative: difficulty to 1e-16, performance to 1e-13; tiny changes to `f32`/`f64`
  casts or summation order break them.
- Classic scores with a legacy total score need the miss estimate path; do not use the normal pp path.
- Rate mods change both map rate and mod settings; check `ModDoubleTime`/`HalfTime`/`Nightcore`/
  `Daycore` and custom rates together.
- Do not add file/UI helpers or depend on rendering/audio; keep this crate usable from CLI/app tests.
