# osu-replay

**Owns.** Reading and writing lazer `.osr` replay files for osu!standard: legacy score format plus
`LegacyReplaySoloScoreInfo`, mods conversion to API mods/codes, LZMA compressed replay data, and
serialization helpers. Frames are returned as `osu_judge::ReplayFrame`. Sources are under
[`crates/osu-replay/src`](../../crates/osu-replay/src).

**Dependencies.** May depend on `osu-judge`, `lzma-rust2`, `serde_json`. Test-only deps: `osu-core`
(decoding maps for golden tests) and `osu-library` (reading lazer scores), declared as dev edges in
`tools/check/architecture.py` until the owners table names them.

**Invariants.**
- Headless: no window, sound, GPU, or network.
- `Osr::decode_header` and `Osr::decode` share the same header read (`decode_header` does no LZMA or
  frames) so listing and full decode cannot drift.
- Exact compatibility with lazer's reader/writer: string/byte-array encodings, date ticks, float
  parsing limits, frame delta encoding/rounding (ties to even), mod bit conversion, `ModClassic`
  appended when version < `FIRST_LAZER_VERSION`.
- Other rulesets are refused. Older map replays need the caller to pass
  `early_version_offset` (`LegacyBeatmapDecoder.EARLY_VERSION_TIMING_OFFSET`).
- Known shortcuts stay documented: health graph text is kept undecoded, online ID/seed frame are read
  and dropped.

**Upstream files.** `reference/upstream/osu/osu.Game/Scoring/Legacy/LegacyScoreDecoder.cs`,
`LegacyScoreEncoder.cs`, `LegacyReplaySoloScoreInfo.cs`,
`osu.Game/IO/Legacy/SerializationReader.cs`, `SerializationWriter.cs`,
`osu.Game.Rulesets.Osu/Replays/OsuReplayFrame.cs`, `OsuRuleset.ConvertFromLegacyMods`/`ConvertToLegacyMods`,
`LegacyBeatmapDecoder.EARLY_VERSION_TIMING_OFFSET`, and `Parsing.ParseFloat` limits.

**Tests.** `tests/lazer_osr.rs` compares four lazer-written golden replays (decoded frames, judging,
hit events; needs `reference/golden` and `osu-core` dev dep), `tests/lazer_store.rs` reads lazer
scores through the `osu-library` dev dep, plus inline unit tests.

**Pitfalls.**
- Do not skip the early-version timing shift or invent missing fields; unsupported cases must error.
- Keep compression identical to lazer (2 MiB dictionary, header bytes); preserving file round-trips
  matters for tests and replay loading.
- Keep the two dev dependencies test-only; production code depends only on `osu-judge` and external
  crates.
- Golden files and `.osr` fixtures are oracle artifacts; never edit them by hand.
