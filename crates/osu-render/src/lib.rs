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

mod bmfont;
mod builder;
mod config;
mod font;
mod gpu_timer;
mod layout;
mod registry;
mod renderer;
mod scene;
mod slider;
mod text;

pub use bmfont::{BmFont, BmFontData, BmMetrics};
pub use config::{BackendPreference, FrameStats, PresentPreference, RenderConfig, RenderError};
pub use font::{GlyphSprite, SpriteFont};
pub use layout::{Layout, PLAYFIELD_SIZE};
pub use registry::{char_advance, font_has, font_metrics, register_font, register_image, unregister_image, set_font_fallback, text_width, FontId, LazyImage};
pub use renderer::{Capture, Frame, ImageMemory, Renderer};
pub use slider::{tessellate_slider, SliderMesh};
pub use scene::{rgb8, Align, Blend, Color, Scene, SliderId, SpriteId};
