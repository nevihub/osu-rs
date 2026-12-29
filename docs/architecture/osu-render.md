# osu-render

**Owns.** Drawing a `Scene` (flat list of shapes/UI commands/paths) with wgpu: GPU pipelines and
shaders, sprite/glyph atlas, font loading, text building, slider mesh cache, masking/composite/buffered
containers, rounded shapes, offscreen targets, GPU memory/timing stats. Knows no game rules,
beatmaps, or time. Sources are under [`crates/osu-render/src`](../../crates/osu-render/src).

**Dependencies.** May depend on `wgpu`, `winit`, `bytemuck`, `fontdue`, `image`, `pollster`; no
workspace crate.

**Invariants.**
- The renderer consumes a `Scene` and knows nothing about gameplay/time; game state stays in callers.
- Colours blend in gamma space (non-sRGB framebuffer), matching lazer; linear conversions follow
  `Color4Extensions` gamma 2.4.
- Atlas rules match `TextureAtlas`: 1024 px pages, 24 px padding (mip levels × smoothness), white
  pixel, registration order; pictures over 976 px on a side get their own full-size texture.
- UI commands are in window pixels and draw in order; UI and legacy shapes can mix in one scene.
- Slider meshes are cached per id until `RenderConfig::mesh_budget_mib`; a seek back is free.
- Offscreen/software rendering works for CI (`OSU_RENDER_ADAPTER=cpu` on Windows/Linux; `apple` on
  macOS) without requiring a hardware GPU.
- Ported formulas/behaviour keep `// lazer:` markers and shape (ADR 0001).

**Upstream files.** `reference/upstream/osu-framework/osu.Framework/Graphics/Rendering/Renderer.cs`,
`Graphics/Textures/TextureAtlas.cs`, `Graphics/Sprites/SpriteText.DrawNode.cs`,
`Graphics/Containers/CompositeDrawable.DrawNode.cs`, `Graphics/Rendering/MaskingInfo.cs`,
`Graphics/Effects/EdgeEffectParameters.cs`, `Graphics/Primitives/Quad.cs`,
`Graphics/Colour/SRGBColour.cs`, `Extensions/Color4Extensions/Color4Extensions.cs`,
`osu.Game/Rulesets/Osu/Skinning/Legacy/LegacySliderBody.cs`,
`osu.Game.Rulesets.Osu/UI/OsuPlayfieldAdjustmentContainer.cs`,
`osu.Game/Graphics/Containers/ScalingContainer.cs`, and lazer shader files (`sh_ArgonBarPath.fs`,
`sh_CircularFlashlight.fs`, `sh_TriangleBorder.fs`, etc.).

**Tests.** `tests/it` (`offscreen.rs`, `images.rs`, `ui.rs`, `ui_text.rs`, `ui_gpu_tests.rs`,
`buffered.rs`, `mesh_life.rs`, `prewarm.rs`, `rect_edges.rs`, `rounded_view.rs`, `view_rect.rs`,
`sprite_run.rs`, `stats_and_images.rs`), `tests/it/common.rs` helpers, plus inline unit tests. They
run with offscreen/software backends in CI; no private data needed for most.

**Pitfalls.**
- Never add game rules, beatmap knowledge, or wall-clock timing here.
- Keep gamma-space blending and linear-light colour multiplication exact; switching to sRGB
  framebuffers changes many pixels.
- Atlas insertion order is process-wide; callers/tests that render offscreen must take
  `pixel_lock()` (in `osu-lazer`/`osu-app`) to avoid cross-test atlas drift.
- Do not break the offscreen CPU adapter path; CI has no hardware GPU on Linux/Windows.
- Mesh caches must respect the byte budget and id lifetime; leaking meshes breaks memory/speed
  budgets.
