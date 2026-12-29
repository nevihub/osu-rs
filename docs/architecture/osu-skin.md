# osu-skin

**Owns.** Reading a lazer skin: file store/index, `skin.ini` parsing and `SkinConfig`, texture/sample
lookup chains and animations, legacy element lookups for osu!standard, image decoding to RGBA8, and
the public ppy resource/NuGet extraction helpers (download itself is behind an injected
`Downloader`; no HTTP client here). Sources are under
[`crates/osu-skin/src`](../../crates/osu-skin/src).

**Dependencies.** May depend on `image`, `zip`, `serde_json`, `sha2`; no workspace crate.

**Invariants.**
- No window, GPU, drawing, or audio decoding. Sounds are lookup metadata/file names only.
- Images are decoded to **straight (not premultiplied)** RGBA8. Textures keep lazer's `@2x` scale,
  `DisplayWidth/Height`, and 8192 max-dimension resize rule.
- Skin files are read-only; file names are standardised (`\` -> `/`, case-insensitive invariant
  lookup) and the skin stack tries the user's skin then fallback in lazer's layer order.
- `skin.ini` parsing matches `LegacyDecoder`: comments only after index 0, `key:value` splits on the
  first colon, sections parsed like lazer, malformed lines dropped, version 1.0 template defaults and
  `SkinConfiguration` clamping/colors.
- ppy resources are never bundled: `nuget.rs` pins package versions and whole-file SHA-256 and checks
  before using a byte; extraction from an existing lazer install and from the NuGet dlls runs the same
  extraction code.
- Keep `// lazer:` markers and shaped ported code (ADR 0001).

**Upstream files.** `reference/upstream/osu/osu.Game/Skinning/LegacySkin.cs`,
`Skin.cs`, `SkinManager.cs`, `SkinConfiguration.cs`, `LegacySkinExtensions.cs`,
`osu.Game/Beatmaps/Formats/LegacySkinDecoder.cs`, `LegacyDecoder.cs`,
`osu.Game.Rulesets.Osu/Skinning/Legacy/OsuLegacySkinTransformer.cs`,
`osu.Game.Resources.csproj` / `osu.Game.csproj` (resource package versions),
`osu-framework` `SampleStore`, `RealmBackedResourceStore`, `TextureLoaderStore` /
`MaxDimensionLimitedTextureLoaderStore`, and `LegacyFont`/`LegacyGlyphStore`.

**Tests.** `tests/synthetic.rs` builds tiny skins in-test with no local data; `tests/real.rs`,
`tests/lazer_resources_real.rs`, `tests/nuget_real.rs` need a real lazer install/resources and are
listed in `tools/ci/needs-reference-data.txt`; plus inline unit tests.

**Pitfalls.**
- Straight alpha is required by the renderer/UI stack; premultiplying here changes colours/edges.
- Preserve lookup/fallback order and case-insensitive duplicate handling; screenshot/tree tests catch
  order drift.
- Never write into the lazer skin folder or ship ppy assets; verify pinned NuGet SHA-256.
- Watch `skin.ini` edge cases (comments, missing values, combo colour limits, legacy version defaults)
  and the max texture size resize.
