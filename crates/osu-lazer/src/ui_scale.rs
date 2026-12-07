//! lazer: `OsuSetting.UIScale` as `ScalingContainer.ScalingDrawSizePreservingFillContainer` applies it: that container has
//! `Scale = CurrentScale` and `Size = 1 / CurrentScale` (relative), and its `DrawSizePreservingFillContainer` content scales on top, so the
//! user's scale multiplies the fill scale.
//!
//! The value is the setting's, set by the host (`set`); a screen reads it when it is built. At 1 nothing is written, so the trees equal the oracle's.
// shortcut: no `TransformTo(CurrentScale, ..., 500 ms OutQuart)` and no live change: a screen built before the change keeps its scale until it is
// rebuilt (the host rebuilds on a window resize); port the transition once screens share one scaling container.

use osu_ui::{v2, NodeId, Tree};
use std::sync::atomic::{AtomicU32, Ordering};

static CURRENT: AtomicU32 = AtomicU32::new(0x3F80_0000);

/// The setting's value now (0.8 to 1.6, 1 by default).
pub fn current() -> f32 {
    f32::from_bits(CURRENT.load(Ordering::Relaxed))
}

/// The host gives the setting's value (lazer: `OsuConfigManager.SetDefault(UIScale, 1f, 0.8f, 1.6f, 0.01f)`).
pub fn set(v: f32) {
    CURRENT.store(v.clamp(0.8, 1.6).to_bits(), Ordering::Relaxed);
}

/// lazer: `ScalingDrawSizePreservingFillContainer.Update`: `Scale = new Vector2(CurrentScale); Size = new Vector2(1 / CurrentScale)`.
pub fn apply(tree: &mut Tree, scaling: NodeId) {
    let cs = current();
    if cs != 1.0 {
        tree.set_scale(scaling, v2(cs, cs));
        tree.set_width(scaling, 1.0 / cs);
        tree.set_height(scaling, 1.0 / cs);
    }
}
