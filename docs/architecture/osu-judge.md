# osu-judge

**Owns.** Headless judging for osu!standard: the `Judge` state machine, hit-result windows/policy,
judgement ordering, combo/accuracy/total score/health, fail conditions, input-assist mods (Relax,
Autopilot, etc.), hit events, and replay playback helpers (`ReferenceClock`, `ReplayStepper`,
`ReplayPasses`). Sources are under [`crates/osu-judge/src`](../../crates/osu-judge/src).

**Dependencies.** May depend on `osu-core`, `serde_json`.

**Invariants.**
- This is the only place results are decided. Drawables only animate the result they receive.
- Match lazer's judging files and ordering. `Judge::update` handles ordinary frames; a game loop whose
  frames can exceed lazer's frame-stability limit calls `Judge::update_stepped`, which runs lazer's
  catch-up passes; `set_rate` follows speed changes.
- Use `f64` map milliseconds and lazer's exact score/health formulas and fail conditions.
- `run_replay` / replay steppers feed recorded timing through the same updates; never special-case
  outcomes for playback.
- Keep every ported piece marked `// lazer:` and shaped like its lazer counterpart (ADR 0001).

**Upstream files.** `reference/upstream/osu/osu.Game/Rulesets/UI/FrameStabilityContainer.cs`,
`DecouplingFramedClock.cs`, `osu.Game/Rulesets/Scoring/HitResult.cs`, `HitEvent.cs`,
`ScoreProcessor.ApplyResult`, `HealthProcessor.cs`, `DrainingHealthProcessor.cs`,
`osu.Game.Rulesets.Osu/Scoring/OsuScoreMultiplierCalculatorV2.cs`,
`osu.Game.Rulesets.Osu/Scoring/OsuHitWindows.cs` (windows come from `osu-core`),
`OsuFramedReplayInputHandler`, `SliderInputManager`, `DrawableHitObject.CheckForResult`,
`HitEventExtensions.cs`, `ModEasyWithExtraLives`, `OsuModRelax`, `OsuModAutopilot`, `ModNoFail`.

**Tests.** `tests/it` (`golden_judge.rs` compares every `reference/golden/*.judge.json` judgement,
combo, score and health; `rules.rs`, `score_health.rs`, `replay_passes.rs`, `all_judged.rs`,
`differential.rs`), `tests/robustness.rs`, and inline unit tests. Golden tests need private reference
data; see `tools/ci/needs-reference-data.txt`.

**Pitfalls.**
- Do not add a result decision to a painter or app path. The `CheckForResult` copies in painters only
  trigger shake animations.
- Frame catch-up and platform offset order matter; `update_stepped` must match lazer's passes under
  stalls and rate changes.
- Golden judging compares judgement order/result exactly, times within 1e-6 ms, accuracy within 1e-9.
- Keep ported classes and method structure intact; oracle tests catch reordered math.
