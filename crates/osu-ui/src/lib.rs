//! A small retained UI layer: the part of osu-framework that osu!lazer's UI uses (drawable properties, containers, flow, transforms,
//! easings), with the framework's own float behaviour, so lazer screens can be ported close to line by line.
//!
//! - `math`, `colour`, `easing`: value types and curves.
//! - `node`, `tree`, `geometry`: the scene graph, its properties, per-frame update (lifetime, transforms, flow layout, autosize) and geometry.
//! - `transform`: `TransformSequence` semantics (Delay, Then, Loop, rewinding on backwards clock seeks).
//! - `cache`: the invalidation model (flags set by the property setters, caches of `DrawInfo`, `DrawColourInfo` and what each leaf
//!   draws, work counts that let `Tree::update` skip idle subtrees). `Tree::update` ends with `Tree::refresh`.
//! - `emit`: tree -> `osu_render::Scene`, from the caches. `dump`: tree -> the oracle's `ui-tree` JSON lines (from the properties).
//!
//! Frame cost is proportional to what changed. The public geometry accessors
//! (`draw_info`, `draw_size`, `screen_space_draw_quad`, ...) still compute from the properties on demand and are not for hot loops.

#![forbid(unsafe_code)]

pub(crate) mod cache;
pub mod colour;
pub mod dump;
pub mod easing;
pub mod emit;
pub(crate) mod geometry;
pub mod grid;
pub mod icons;
pub mod input;
pub(crate) mod mask;
pub mod math;
pub mod node;
pub mod path;
pub mod pool;
pub mod proxy;
pub mod segmented;
pub mod shader;
pub mod snapshot;
pub mod text;
pub mod texture;
pub mod tooltip;
pub mod textflow;
pub mod transform;
pub mod triangles;
pub mod tree;
mod tree_fonts;

pub use colour::{BlendingParameters, Color4, ColourInfo, SrgbColour};
pub use easing::Easing;
pub use pool::{PoolConfig, PoolCreate, PoolHook, PoolId};
pub use grid::{Dimension, GridSizeMode};
pub use input::*;
pub use textflow::{split_words, TextFlow, TextFlowState};
pub use shader::QuadShaders;
pub use emit::{EmitOptions, EmitStats, Emitter, Sink};
pub use math::*;
pub use node::*;
pub use transform::{Member, Op, SeqId, Value};
pub use text::{FontUsage, FontWeight, OsuFont, TextBuilderGlyph, Typeface};
pub use texture::{Texture, TextureStore};
pub use tooltip::{CreateTooltip, Tooltip, TooltipContent, TooltipProvider, TooltipTracker};
pub use tree::Tree;
