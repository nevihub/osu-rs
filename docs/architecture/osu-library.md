# osu-library

**Owns.** Finding maps: reading the user's lazer library (read-only index/realm/INI/stores), importing
`.osz` archives into osu-rs's own songs folder, reading only `.osu` header fields, stable collection
reading, lazer skin list/presets/scores/offsets, and map header/song-row types (`SongSet`,
`SongRow` come from `osu-core`). Sources are under
[`crates/osu-library/src`](../../crates/osu-library/src).

**Dependencies.** May depend on `osu-pp`, `osu-core`, `zip`, `serde_json`, `md5`, `windows-sys`
(Windows); the manifest also uses `serde`/`thiserror`. The `osu-core` edge is declared in
`tools/check/architecture.py` until the owners table names it.

**Invariants.**
- The user's lazer data is read-only. `client.realm` is opened read-only, copied to a fresh unique
  temp folder (`osu-rs-realm-<pid>-<nanos>`), read from that copy and removed without recursive
  deletion. Never write/lock the lazer folder.
- Never parse hit objects here: only the header fields needed for listing. Stars are delegated to
  `osu-pp` (`mod_stars` cache follows lazer's difficulty cache).
- Archive entries and `.osu` header paths go through `safe_path`: refuse absolute/rooted paths, `..`,
  Windows-invalid components (trailing dots/spaces, reserved device names, illegal chars), and
  over-long components on every host.
- `.osz` imports unpack into osu-rs's own songs folder, one subfolder per set; library merge keeps
  lazer sets separate from imported ones; stale import sweep only touches osu-rs data.
- Stable collections are read/merged according to `LegacyCollectionImporter`; all reads use exact
  lazer string/float rules.

**Upstream files.** `reference/upstream/osu/osu.Game/Beatmaps/BeatmapDifficultyCache.cs`,
`Beatmaps/Formats/LegacyBeatmapDecoder.cs`, `Beatmaps/BeatmapMetadata.cs`,
`Beatmaps/BeatmapSetInfo.cs`, `osu.Game/Database/LegacyCollectionImporter.cs`,
`osu.Game/Rulesets/Mods/ModPreset.cs`, `osu.Game/Overlays/Mods/ModPresetColumn.cs`,
`osu.Game/Beatmaps/FramedBeatmapClock.cs` (platform offset), `osu.Game/Configuration/StorageConfigManager.cs`,
`osu.Game/IO/OsuStorage.cs`, `osu.Game/IO/Legacy/SerializationReader.cs`, and the oracle commands
`tools/lazer-oracle/{LibraryIndex,Offsets,SkinIndex}Command.cs` that define the read shapes.

**Tests.** `tests/it/cache_tests.rs`, `tests/library.rs`, `tests/stable.rs`,
`tests/stable_collections.rs`, plus inline unit tests. Tests using a real lazer folder or stable
captures need private data; temp-folder/fake-library tests run on clean checkouts.

**Pitfalls.**
- Never open a lazer database in place for writing or read it without the temp copy; also never follow
  a reparse point/junction when cleaning abandoned copies.
- Keep `safe_path` strict on all platforms; a Windows-only check is not enough.
- Do not parse hit objects or compute stars from scratch; use headers + `osu-pp`.
- Old-format `.osu` timing (`+24 ms`) and header clamps/defaults must match the decoder (AR follows OD
  until named, values clamped to 0..10, etc.).
