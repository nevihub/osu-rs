//! A small retained UI layer: the part of osu-framework that osu!lazer's UI uses (drawable properties, containers, flow, transforms,
//! easings), with the framework's own float behaviour, so lazer screens can be ported close to line by line.
//!
//! - `math`, `colour`, `easing`: value types and curves.
//! - `node`, `tree`: the scene graph, its properties, per-frame update (lifetime, transforms, flow layout, autosize) and geometry.
//! - `transform`: `TransformSequence` semantics (Delay, Then, Loop, rewinding on backwards clock seeks).
//! - `emit`: tree -> `osu_render::Scene`. `dump`: tree -> the oracle's `ui-tree` JSON lines.

pub mod colour;
pub mod dump;
pub mod easing;
pub mod emit;
pub mod math;
pub mod node;
pub mod transform;
pub mod tree;

pub use colour::{BlendingParameters, Color4, ColourInfo, SrgbColour};
pub use easing::Easing;
pub use emit::{EmitOptions, EmitStats, Emitter};
pub use math::*;
pub use node::*;
pub use transform::{Member, Op, SeqId, Value};
pub use tree::Tree;
