# osu-practice

**Owns.** Headless practice data: replay analysis, replay stats choices, section accuracy, replay
folder watcher, local replay report, API mod conversion and replay setup helpers. Reads replay files
and beatmap bytes and returns plain data; no window, sound, or GPU. Sources are under
[`crates/osu-practice/src`](../../crates/osu-practice/src).

**Dependencies.** May depend on `osu-core`, `osu-judge`, `osu-replay`, `osu-pp`, `osu-library`,
`serde_json` (actual manifest uses `osu-core`, `osu-judge`, `osu-library`, `osu-replay`).

**Invariants.**
- Rejudge recorded frames through `osu-judge`; never duplicate judging logic here.
- Pure data out: analysis, stats, reports and watcher events are plain types; the app owns UI state
  and drawing (app-side holder tests stay in `osu-app`).
- Watcher tests use unique temp folders and fake clock/lookup; no environment mutation.
- Mod setup follows lazer: `APIMod` parsing, `Difficulty Adjust` extended limits, DT/HT pitch
  (`AdjustPitch`) and frequency/tempo, Sudden Death on slider tails, `ModClassic` for stable replays,
  score multipliers including Traceable.
- Keep practice extras separated from lazer gameplay; they must not alter ordinary replay frames.

**Upstream files.** `reference/upstream/osu/osu.Game/Rulesets/Scoring/HitEventExtensions.cs`
(`CalculateUnstableRate`, `AffectsUnstableRate`), `OsuModRelax.ApplyToPlayer`,
`OsuModSuddenDeath.FailOnSliderTail`, `OsuModDoubleTime`/`OsuModHalfTime` `AdjustPitch`,
`OsuModDifficultyAdjust.ExtendedLimits`, `OsuScoreMultiplierCalculatorV2`,
`LegacyScoreDecoder.Parse` (mod conversion), and `APIMod` serialization. The practice tools
themselves are osu-rs additions; lazer's replay analysis overlay is the reference where applicable.

**Tests.** `tests/replay_analysis.rs`, `tests/replay_stats.rs`, `tests/practice_report.rs`,
`tests/replay_watch.rs`, plus inline units. Expectations are hand-worked (no lazer oracle); the
end-to-end report test uses known input files. App-side integration tests live in `osu-app`.

**Pitfalls.**
- Unstable rate excludes ticks, repeats and misses; Relax/Autopilot and mods change which hits count.
- Watcher thread lifecycle/polling must not leak threads or block; never mutate the user's library or
  lazer data (read-only).
- Keep API mod conversions exact; wrong mod settings change scores and analysis.
- Do not pull rendering/sound/window dependencies into this crate.
