//! `HotkeyRetryOverlay`: the black fill that follows the held quick-retry key on the results screen.
//!
//! lazer: osu.Game/Screens/Play/HotkeyRetryOverlay.cs HotkeyRetryOverlay, osu.Game/Overlays/HoldToConfirmOverlay.cs HoldToConfirmOverlay
//!
//! The tree part: an always-present container over the whole screen with one black `Box` whose alpha is `Progress * finalFillAlpha` (1).
//! The hold itself (`HoldToConfirmContainer.BeginConfirm` / `AbortConfirm`: the `Easing.Out` rise over `UIHoldActivationDelay`, the 200 ms
//! wait and the 200 ms `InSine` drain after a release) is the host's, as for the HUD's hold button (`hud::hold`): it feeds the progress each
//! frame. The volume `audioVolume = 1 - progress` on the track and samples is the host's too (`track_fx::set_hold_progress`).

use super::util::*;
use osu_ui::*;

pub struct HotkeyRetryOverlay {
    pub root: NodeId,
    overlay: NodeId,
}

impl HotkeyRetryOverlay {
    /// `AddInternal(new HotkeyRetryOverlay { Action = ... })` and its `load`.
    pub fn add(tree: &mut Tree, parent: NodeId) -> HotkeyRetryOverlay {
        let root = class(tree, parent, "HotkeyRetryOverlay");
        rel_both(tree, root);
        tree.set_always_present(root, true);
        let overlay = fill_box(tree, root);
        tree.set_colour(overlay, col(hex("000000")));
        tree.set_alpha(overlay, 0.0);
        HotkeyRetryOverlay { root, overlay }
    }

    /// `Progress.ValueChanged`: `overlay.Alpha = progress * finalFillAlpha`.
    pub fn set_progress(&self, tree: &mut Tree, progress: f64) {
        let a = progress as f32;
        if tree.node(self.overlay).alpha != a {
            tree.set_alpha(self.overlay, a);
        }
    }
}
