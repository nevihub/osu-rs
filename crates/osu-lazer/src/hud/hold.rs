//! `HoldForMenuButton` of the HUD's bottom-right corner.
//!
//! lazer: osu.Game/Screens/Play/HUD/HoldForMenuButton.cs HoldForMenuButton, HoldForMenuButton.HoldButton,
//! osu.Game/Screens/Play/HUDOverlay.cs HUDOverlay.CreateHoldForMenuButton
//!
//! Shortcuts: the confirm animation (`HoldButton.Confirm`: the overlay circle shrinks and comes back over 600 ms while the progress ring
//! fades) is not modelled, the pause overlay opens at once over it; `IsDangerousAction` (a red tint and a shake) is not modelled, the gameplay
//! HUD's button is not dangerous; `touchActive` (touch input) is never on, so the button shows only for a hold, a hover (with
//! `AlwaysShowHoldForMenuButton`) or the always-show fade by the pointer's distance. The hold itself (`HoldToConfirmContainer.Progress`,
//! `BeginConfirm`, `AbortConfirm`) is the host's: it feeds the progress and the pointer each frame (`HoldFrame`).

use super::util::*;
use osu_ui::*;
use std::time::Instant;

/// `HoldForMenuButton` with its `HoldButton`.
pub struct HoldForMenuButton {
    pub root: NodeId,
    pub button: NodeId,
    text: NodeId,
    ring: NodeId,
    icon: NodeId,
    /// the text's fade (`text.FadeIn/FadeOut(500, OutQuint)`): from, to, start
    text_fade: Option<(f32, f32, Instant)>,
    hovered: bool,
    /// `positionalAdjust`: the pointer's distance from the button over 100 units (1 until the pointer moved)
    positional_adjust: f32,
    last: Option<Instant>,
}

/// What the host tells the button each frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct HoldFrame {
    /// `HoldToConfirmContainer.Progress`: 0 (no hold) to 1 (confirmed), as `BeginConfirm` and `AbortConfirm` move it
    pub progress: f64,
    /// the pointer in the tree's own space (window pixels), once it moved over the window
    pub pointer: Option<Vec2>,
    /// `OsuSetting.AlwaysShowHoldForMenuButton`
    pub always_show: bool,
    /// `OsuSetting.UIHoldActivationDelay` (the text says "hold" above 0, "press" at 0)
    pub hold_delay: f64,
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
        // text = new OsuSpriteText { Font = OsuFont.GetFont(weight: Bold), Anchor/Origin = CentreLeft }; Alpha = 0 in LoadComplete (no touch input)
        let text = osu_text(tree, root, "hold for menu", OsuFont::get_font(Typeface::Torus, 16.0, FontWeight::Bold, false, false));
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
        let ring = tree.add(outer, Kind::CircularProgress);
        fill_parent(tree, ring);
        tree.set_inner_radius(ring, 1.0);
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
        HoldForMenuButton { root, button, text, ring, icon, text_fade: None, hovered: false, positional_adjust: 1.0, last: None }
    }

    /// The button's rectangle in the tree's space (window pixels): x, y, width, height.
    pub fn rect(&self, tree: &Tree) -> [f32; 4] {
        let r = tree.screen_space_draw_quad(self.button).aabb_float();
        [r.x, r.y, r.w, r.h]
    }

    /// Whether `p` is on the button while it takes the pointer: `PropagatePositionalInputSubTree => alwaysShow.Value || touchActive.Value`.
    pub fn hit(&self, tree: &Tree, p: Vec2, always_show: bool) -> bool {
        let r = self.rect(tree);
        always_show && p.x >= r[0] && p.x < r[0] + r[2] && p.y >= r[1] && p.y < r[1] + r[3]
    }

    /// `HoldForMenuButton.Update` and the `HoldButton`'s progress, icon and hover.
    // lazer: osu.Game/Screens/Play/HUD/HoldForMenuButton.cs HoldForMenuButton.Update, OnMouseMove, HoldButton.Update, HoldButton.bind,
    // HoldButton.OnHover, HoldButton.OnHoverLost
    pub fn update(&mut self, tree: &mut Tree, f: &HoldFrame, now: Instant) {
        let elapsed_ms = self.last.map_or(0.0, |t| now.duration_since(t).as_secs_f64() * 1000.0);
        self.last = Some(now);
        // OnMouseMove: the distance in the parent's space (HUD units) over 100
        if let Some(p) = f.pointer {
            let r = self.rect(tree);
            let scale = r[2] / 60.0;
            let c = v2(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
            self.positional_adjust = p.distance(c) / scale.max(1e-6) / 100.0;
        }
        // OnHover / OnHoverLost (only while the button takes the pointer)
        let over = f.pointer.is_some_and(|p| self.hit(tree, p, f.always_show));
        if over != self.hovered {
            self.hovered = over;
            self.text_fade = Some((tree.node(self.text).alpha, if over { 1.0 } else { 0.0 }, now));
        }
        // HoldForMenuButton.LoadComplete: the text by the activation delay
        let want = if f.hold_delay > 0.0 { "hold for menu" } else { "press for menu" };
        if tree.node(self.text).text.as_ref().is_none_or(|t| t.text != want) {
            tree.set_text(self.text, want);
        }
        if let Some((from, to, t0)) = self.text_fade {
            let p = (now.duration_since(t0).as_secs_f64() * 1000.0 / 500.0).min(1.0);
            tree.set_alpha(self.text, from + (to - from) * Easing::OutQuint.apply(p) as f32);
            if p >= 1.0 {
                self.text_fade = None;
            }
        }
        // HoldButton.bind: `icon.Scale = 1 + progress * 0.2`; Update: `circularProgress.Progress = Progress.Value`
        let k = 1.0 + f.progress as f32 * 0.2;
        tree.set_scale(self.icon, v2(k, k));
        tree.set_progress(self.ring, f.progress);
        // Update: fully visible while the text shows, a hold is going or the button is hovered; else by the always-show fade
        let alpha = tree.node(self.root).alpha;
        let target = if tree.node(self.text).alpha > 0.0 || f.progress > 0.0 || self.hovered {
            1.0
        } else if f.always_show {
            let goal = (1.0 - self.positional_adjust).clamp(0.0, 1.0);
            alpha + (goal - alpha) * Easing::OutQuint.apply(elapsed_ms.clamp(0.0, 200.0) / 200.0) as f32
        } else {
            0.0
        };
        if target != alpha {
            tree.set_alpha(self.root, target);
        }
    }
}
