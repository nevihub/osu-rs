//! `HoldForMenuButton` of the HUD's bottom-right corner.
//!
//! lazer: osu.Game/Screens/Play/HUD/HoldForMenuButton.cs HoldForMenuButton, HoldForMenuButton.HoldButton,
//! osu.Game/Screens/Play/HUDOverlay.cs HUDOverlay.CreateHoldForMenuButton
//!
//! Shortcuts: no pointer or key input reaches the HUD yet, so the button never shows (`HoldForMenuButton.Update` ends in `Alpha = 0`
//! when nothing is hovered, held or animating and `AlwaysShowHoldForMenuButton` is off, its default), the hold-to-confirm logic
//! (`Progress`, `Confirm`, the shake and the overlay-circle animation) is not modelled, the hint text (`UserInterfaceStrings.HoldForMenu`,
//! hidden) is a placeholder node, and the `CircularProgress` is a plain node at progress 0 (it is a shader quad in lazer; osu-render
//! has no such shader, see the report's proposals). Upgrade with input and the shader.

use super::util::*;
use osu_ui::*;

/// `HoldForMenuButton` with its `HoldButton`.
pub struct HoldForMenuButton {
    pub root: NodeId,
    pub button: NodeId,
}

/// `OsuColour.Gray1`
fn gray1() -> Color4 {
    hex("111111")
}

impl HoldForMenuButton {
    /// `HUDOverlay.CreateHoldForMenuButton()`, loaded, in `parent` (`BottomRightElements`).
    pub fn add(tree: &mut Tree, parent: NodeId, circulars: &mut Vec<NodeId>) -> HoldForMenuButton {
        let root = tree.add(parent, Kind::FillFlow);
        tree.set_type_name(root, "HoldForMenuButton");
        tree.set_anchor(root, Anchor::BOTTOM_RIGHT);
        tree.set_origin(root, Anchor::BOTTOM_RIGHT);
        // text = new OsuSpriteText { Anchor/Origin = CentreLeft }; Alpha = 0 in LoadComplete (no touch input)
        let text = composite(tree, root, "OsuSpriteText");
        tree.set_anchor(text, Anchor::CENTRE_LEFT);
        tree.set_origin(text, Anchor::CENTRE_LEFT);
        tree.set_alpha(text, 0.0);

        // button = new HoldButton(isDangerousAction) { Size = new Vector2(60) }
        let button = composite(tree, root, "HoldButton");
        let outer = composite(tree, button, "CircularContainer");
        tree.set_masking(outer, true);
        fill_parent(tree, outer);
        circulars.push(outer);
        let back = box_node(tree, outer);
        fill_parent(tree, back);
        tree.set_colour(back, col(gray1()));
        tree.set_alpha(back, 0.5);
        // circularProgress = new CircularProgress { RelativeSizeAxes = Both, InnerRadius = 1 }
        let progress = box_node(tree, outer);
        tree.set_type_name(progress, "CircularProgress");
        fill_parent(tree, progress);
        let overlay = circle(tree, outer, circulars);
        tree.set_anchor(overlay, Anchor::CENTRE);
        tree.set_origin(overlay, Anchor::CENTRE);
        fill_parent(tree, overlay);
        tree.set_colour(overlay, col(gray1()));
        tree.set_size(overlay, v2(0.9, 0.9));
        let icon = sprite_icon(tree, outer, 15.0, Icon::Times);
        tree.set_anchor(icon, Anchor::CENTRE);
        tree.set_origin(icon, Anchor::CENTRE);
        tree.set_size(button, v2(60.0, 60.0));

        // HoldForMenuButton: Direction = Horizontal, Spacing = (20, 0), Margin = 10, AlwaysPresent; AutoSizeAxes = Both (after the children)
        tree.set_direction(root, FillDirection::Horizontal);
        tree.set_spacing(root, v2(20.0, 0.0));
        tree.set_margin(root, MarginPadding::all(10.0));
        tree.set_always_present(root, true);
        tree.set_auto_size_axes(root, Axes::BOTH);
        // LoadComplete without touch input: `Alpha = 0`
        tree.set_alpha(root, 0.0);
        HoldForMenuButton { root, button }
    }
}
