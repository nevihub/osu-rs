# osu-ui

**Owns.** A small retained UI layer copied from the parts of osu-framework that lazer's UI needs:
`Node` kinds and arena tree, geometry, layout/flow/grid, transforms/easing and rewinding, input and
hit testing, cache invalidation, `Scene` emit and oracle tree dump, text/textflow, masking/proxy,
pooling, segmented graphs, triangles/icons, textures/fonts handles. Sources are under
[`crates/osu-ui/src`](../../crates/osu-ui/src).

**Dependencies.** May depend on `osu-render`, `image`; `serde_json` is a dev-dependency.

**Invariants.**
- Keep framework semantics, not merely similar layout: one `Node` struct with a `Kind` enum, `NodeId`
  arenas instead of references, `LoadState` + `settle_loaded` instead of `BackgroundDependencyLoader`.
- `Tree::update` order: load queued nodes, update transforms, `PrepareForUse`, lifetimes, layout,
  then children. There is no `UpdateAfterChildren` override; screens call their after-children step
  themselves. `Tree::update` ends with `Tree::refresh`.
- Cache invalidation flags and work counts let idle subtrees be skipped; frame cost is proportional
  to what changed. Public geometry accessors compute on demand and are not hot-loop APIs.
- Transforms follow `TransformSequence` semantics (Delay, Then, Loop) including rewinding on
  backwards clock seeks; float math follows lazer's framework source.
- Emitted draw commands follow `osu-render`'s UI API; ported behaviour marked `// lazer:` stays in
  lazer's structure (ADR 0001).

**Upstream files.** `reference/upstream/osu-framework/osu.Framework/Graphics/*` (`Drawable`,
`CompositeDrawable`, `Container`, `FillFlowContainer`, `GridContainer`, `Transform`,
`TransformSequence`, `Easing`, `SpriteText.DrawNode`, `TextureAtlas`, `Pooling`, `Input`),
`osu.Game/Graphics/OsuFont.cs`, `osu.Game/Graphics/Backgrounds/Triangles.cs` / `TrianglesV2.cs`,
`osu.Game/Graphics/Containers/OsuTextFlowContainer.cs`,
`osu.Game/Graphics/Cursor/OsuTooltipContainer.cs`, `OsuGame/Graphics/OsuColour` helpers.

**Tests.** `tests/it` (`framework_fixtures.rs` against framework fixture JSON, `invalidation_fuzz.rs`,
`invalidation_units.rs`, `path_and_lifetime.rs`, `proxy.rs`, `snapshot.rs`, `text_input_units.rs`,
`units.rs`), `tests/no_alloc.rs`, and inline units. Fixtures live under `tests/fixtures/`; some oracle
fixtures may need reference data. Run with the `fasttest` profile for heavy pixel/fuzz tests.

**Pitfalls.**
- Do not reshape ported framework code; keep file/class/method mapping (ADR 0001).
- Cache invalidation is subtle: a missing invalidate leaves stale layout/draw data; the fuzz test
  catches many, but change flags carefully.
- Do not add per-frame heap allocation in hot paths; `no_alloc` guards.
- Public geometry getters compute live values; do not call them in hot loops instead of cached draw
  info.
- Keep `Scene` emission and oracle `dump` deterministic; node order and float values are compared.
