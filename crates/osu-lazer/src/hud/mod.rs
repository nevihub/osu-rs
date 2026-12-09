//! osu!lazer's gameplay HUD on `osu-ui`: `HUDOverlay` with the default layouts of the Argon skin (and the Triangles skin) for the
//! osu! ruleset, the components they hold, the skip overlay and the break overlay.
//!
//! - [`feed`]: what the HUD reads each frame (`HudFrame`, `HudSetup`): score, accuracy, combo, health, judgements, key states.
//! - [`overlay`]: `HUDOverlay` (structure, visibility, the flows in the corners) and the skin layouts (`ArgonSkin` /
//!   `TrianglesSkin` `GetDrawableComponent(GlobalSkinnableContainers.MainHUDComponents)`).
//! - the components: [`counters`], [`health`], [`progress`], [`keys`], [`hit_error`], [`leaderboard`], [`mods`], [`hold`], [`skip`],
//!   [`breaks`]; the Triangles skin's own: [`triangles`], [`default_progress`].
//!
//! Frame protocol (the order lazer's update thread gives them): `Hud::pre_update` applies the frame's values (bindable changes become
//! transforms and text), then the host runs `Tree::update`, then `Hud::post_update` does what `Update` / `UpdateAfterChildren` read
//! the layout for. `Hud::frame` does all three for a host that owns the tree.

pub mod breaks;
pub mod counter_text;
pub mod counters;
pub mod default_progress;
pub mod failing;
pub mod feed;
pub mod fonts;
pub mod health;
pub mod hit_error;
pub mod hold;
pub mod keys;
pub mod leaderboard;
pub mod legacy;
pub mod mods;
pub mod overlay;
pub mod progress;
pub mod skip;
pub mod spectators;
pub mod textures;
pub mod triangles;
pub mod util;

pub use feed::{HudFrame, HudJudgement, HudSetup, HudState, KeyState};
pub use overlay::{Hud, HudSkin, HudVisibilityMode};
pub use textures::HudTextures;
