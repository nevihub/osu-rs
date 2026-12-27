//! Drawing. Takes a [`Scene`] (a list of shapes for one frame) and draws it. Knows nothing about game
//! rules, beatmaps or time. See AGENTS.md.
//!
//! Design in short:
//! - Everything except slider bodies is one instanced pipeline: a quad per shape, drawn by signed-distance
//!   maths in the fragment shader (gradient discs and rings, arcs, rounded boxes, glows, chevrons, rects) or
//!   sampled from one RGBA atlas (text glyphs and uploaded sprites). Shapes can blend normally or
//!   additively. Consecutive shapes become one draw call.
//! - Slider bodies use a cached mesh per id and are shaded once per pixel: a depth pre-pass keeps the
//!   fragment closest to the path centre line, then the colour pass only passes that fragment. Neighbouring
//!   sliders whose bounding boxes do not overlap share their passes (same picture, fewer pipeline switches);
//!   a snaking slider's cap discs are drawn in the same call as its body where the index ranges touch.
//! - Meshes stay cached until a byte budget is passed (`RenderConfig::mesh_budget_mib`), so a seek back is free.
//! - Colours are blended in gamma space (non-sRGB framebuffer), as lazer does.
//!
//! # The UI API (what `osu-ui` targets)
//!
//! A second, lazily created pipeline draws what osu-framework's `IRenderer` draws, in **window pixels**, in the
//! order the commands are added (UI commands and the older shapes can be mixed freely in one `Scene`):
//!
//! | Scene method | framework |
//! |---|---|
//! | `ui_quad(&UiQuad)` | `DrawQuad`: arbitrary (sheared, rotated) quad, four vertex colours, texture rect and coords, inflation, blend range, wrap modes, `Blend::Alpha` (Mixture) or `Blend::Additive` |
//! | `push_masking(&MaskingInfo)`, `pop_masking()` | `PushMaskingInfo` / `PopMaskingInfo`: rounded rectangle with corner radius and exponent, border thickness with per-corner colour, any matrix; nested masks intersect as scissors, the innermost is evaluated per pixel |
//! | `composite_masking_begin(&CompositeMasking)`, `composite_masking_end()` | `CompositeDrawableDrawNode` `ApplyState` + `drawEdgeEffect` + masking: `EdgeEffect` Glow or Shadow with colour, radius, roundness, offset, hollow |
//! | `buffered_begin(&BufferedBegin)`, `buffered_end()` | `BufferedContainer` / `BufferedDrawNode`: the children go to an offscreen frame buffer, `sh_Blur` (a pass per axis) and `sh_Grayscale` run from buffer to buffer, the result is blitted as a quad; a cached container redraws only when its content changes (see `buffered.rs`) |
//! | `ui_sprite_text(parts, colour, shadow, blend)` | `SpriteTextDrawNode`: the glyph quads of a text run, with the optional drop shadow, inside whatever mask is active |
//!
//! Fonts: [`FontStore`] loads lazer's BMFont binaries (`add_font_files(dir, "Fonts.Torus.Torus-Regular")`) and gives the
//! glyph metrics `TextBuilder` uses (advance, kerning, baseline, x/y offset, size) plus a [`UiImage`] per glyph.
//! Textures: [`register_ui_image`] / [`register_ui_image_in`] return a [`UiImage`] (RGBA8) and place it at
//! once in a 1024-pixel atlas page exactly as the framework's `TextureAtlas.Add` does (registration order, white pixel,
//! 24 pixels of padding; [`set_ui_atlas_script`] replays the order of a recorded lazer run); the pixels are written, padded
//! and mipmapped the way lazer's Direct3D11 renderer does it, when a frame first draws the picture. A picture of more than 976 pixels
//! on a side has a texture of its own at full size (no atlas, no padding), as in the framework.
//! Each state change (mask, edge effect, texture page) costs no draw call; a draw call is only added when the blend mode
//! or the atlas page set changes. Filling a `Scene` and rendering it reuse their buffers, so the steady state allocates
//! nothing in this crate.
//!
//! Not ported: the opaque-interior optimisation of
//! `ConservativeScreenSpaceQuad`, non-BMP characters, textures larger than an atlas page (the framework's `LargeTextureStore`).

mod bmfont;
mod buffered;
mod builder;
mod config;
mod fill;
mod font;
mod gpu_mem;
mod gpu_timer;
mod layout;
mod lazer_font;
mod packed_alpha;
mod registry;
mod renderer;
mod scene;
mod slider;
pub mod text;
mod ui;
mod ui_atlas;
mod ui_gpu;
mod ui_place;
mod upload;

pub use bmfont::{BmFont, BmFontData, BmMetrics};
pub use buffered::{frame_buffer_size, BufferedBegin};
pub use config::{BackendPreference, FramePhases, FrameStats, PassKind, PASS_KINDS, PresentPreference, RenderConfig, RenderError};
pub use font::{GlyphSprite, SpriteFont};
pub use gpu_mem::{gpu_memory, GpuMemory};
pub use layout::{current_layout, set_view_state, view_size, view_state, window_to_view, Layout, ViewState, PLAYFIELD_SIZE};
pub use lazer_font::{FontError, FontStore, TextureGlyph, TexturedGlyph, WeakFontStore, rest_font_pages, restore_font_pages};
pub use registry::{capture_ui_registrations, char_advance, font_has, register_font, register_image, read_ui_file, register_ui_image, register_ui_image_file, register_ui_image_in, register_ui_image_large, register_ui_image_leased, register_ui_image_leased_shared, register_ui_image_shared, release_ui_pixels_after_upload, rest_ui_images, ui_image_pixels, ui_image_stands_alone, wake_ui_images, ui_registry_stats, UiImageLease, unregister_image, unregister_ui_image, set_font_fallback, text_width, FontId, LazyImage};
pub use renderer::{Capture, Frame, ImageMemory, Renderer};
#[cfg(windows)]
pub use renderer::FrameWaiter;
pub use slider::{tessellate_slider, SliderMesh};
pub use scene::{rgb8, Align, Blend, Color, Scene, SliderId, SpriteId};
pub use ui_place::{set_ui_atlas_script, ui_places_taken, UiScriptEntry, UiStore};
pub use ui::{CompositeMasking, Corners, EdgeEffect, EdgeEffectKind, MaskingInfo, PictureId, SpriteGeom, SpritePart, SpriteTextPart, UiImage, UiQuad, UiShader, UiSpriteRun, UiTexture, Wrap};
