//! `HoldForMenuButton` of the HUD's bottom-right corner.
//!
//! lazer: osu.Game/Screens/Play/HUD/HoldForMenuButton.cs HoldForMenuButton, HoldForMenuButton.HoldButton,
//! osu.Game/Screens/Play/HUDOverlay.cs HUDOverlay.CreateHoldForMenuButton
//!
//! The confirm animation (`HoldButton.Confirm`: the overlay circle shrinks over 100 ms and fades back in over 500 ms, the ring holds, drains
//! and fades, the icon returns to its size) runs from [`HoldFrame::confirm`]; the host raises it when the pause fires.
//!
//! Shortcuts: `IsDangerousAction` (a red tint and a shake) is not modelled, the gameplay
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
    confirm: Option<Confirm>,
    /// `HoldButton`'s `Progress.Value` as the last `update` saw it (the host's, or the drain after a confirm)
    progress: f64,
    overlay: NodeId,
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
    /// `HoldButton.Confirm` ran this frame: `Some(progress)`, 1 when a hold completed (`BeginConfirm`'s transform finished), 0 for a press that
    /// confirms at once (`AlwaysRequireHoldingForPause` off). The button then plays its confirm animation and ignores `progress` meanwhile.
    pub confirm: Option<f64>,
    /// A pause (or fail) overlay is shown over the HUD: `OverlayContainer.OnHover` returns true while it is present, so the button below loses
    /// hover from the next frame (PROVEN: oracle `pause-hud`, the hint text starts its 500 ms fade-out at the frame after `Player.Pause()`).
    pub blocked: bool,
}

/// `HoldButton.Confirm`'s animation: the overlay circle `ScaleTo(0, 100)`, `Then().FadeOut().ScaleTo(1).FadeIn(500)`, then the icon
/// `ScaleTo(1, 100)` and the ring `FadeOut(100)` (bound again after).
const CONFIRM_SHRINK_MS: f64 = 100.0;
const CONFIRM_FADE_IN_MS: f64 = 500.0;
const CONFIRM_END_MS: f64 = 700.0;

/// A confirm that is playing.
#[derive(Clone, Copy)]
struct Confirm {
    start: Instant,
    /// `Progress.Value` when `Confirm` ran: what `AbortConfirm` (inside `Confirm`) holds for 200 ms and drains over 200 ms (`InSine`)
    progress: f64,
    /// the icon's scale then (unbound from the progress)
    icon_scale: f32,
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
        HoldForMenuButton { root, button, text, ring, icon, text_fade: None, hovered: false, positional_adjust: 1.0, last: None, confirm: None, progress: 0.0, overlay }
    }

    /// `HoldButton.pendingAnimation`: a confirm is playing (the button takes no new press meanwhile).
    pub fn pending_animation(&self) -> bool {
        self.confirm.is_some()
    }

    /// The button's rectangle in the tree's space (window pixels): x, y, width, height.
    pub fn rect(&self, tree: &Tree) -> [f32; 4] {
        let r = tree.screen_space_draw_quad(self.button).aabb_float();
        [r.x, r.y, r.w, r.h]
    }

    /// Whether `p` is on the button while it takes the pointer: `PropagatePositionalInputSubTree => alwaysShow.Value || touchActive.Value`.
    pub fn hit(&self, tree: &Tree, p: Vec2, always_show: bool) -> bool {
        always_show && Self::rect_has(self.rect(tree), p)
    }

    fn rect_has(r: [f32; 4], p: Vec2) -> bool {
        p.x >= r[0] && p.x < r[0] + r[2] && p.y >= r[1] && p.y < r[1] + r[3]
    }

    /// `HoldForMenuButton.Update` and the `HoldButton`'s progress, icon and hover.
    // lazer: osu.Game/Screens/Play/HUD/HoldForMenuButton.cs HoldForMenuButton.Update, OnMouseMove, HoldButton.Update, HoldButton.bind,
    // HoldButton.OnHover, HoldButton.OnHoverLost
    pub fn update(&mut self, tree: &mut Tree, f: &HoldFrame, now: Instant) {
        let elapsed_ms = self.last.map_or(0.0, |t| now.duration_since(t).as_secs_f64() * 1000.0);
        self.last = Some(now);
        // OnMouseMove: the distance in the parent's space (HUD units) over 100
        let mut rect = None;
        if let Some(p) = f.pointer {
            let r = self.rect(tree);
            rect = Some(r);
            let scale = r[2] / 60.0;
            let c = v2(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0);
            self.positional_adjust = p.distance(c) / scale.max(1e-6) / 100.0;
        }
        // OnHover / OnHoverLost (only while the button takes the pointer and no overlay blocks it)
        // lazer: osu-framework OverlayContainer.OnHover => BlockPositionalInput; GameplayMenuOverlay.ReceivePositionalInputAt => true
        let over = !f.blocked && f.pointer.is_some_and(|p| f.always_show && Self::rect_has(rect.unwrap_or_else(|| self.rect(tree)), p));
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
        // HoldButton.Confirm (called by the host's `f.confirm`), then its animation
        if let Some(p) = f.confirm.filter(|_| self.confirm.is_none()) {
            let icon_scale = tree.node(self.icon).scale.x;
            self.confirm = Some(Confirm { start: now, progress: p, icon_scale: if p > 0.0 { 1.0 + p as f32 * 0.2 } else { icon_scale } });
        }
        let ms = self.confirm.map(|c| now.duration_since(c.start).as_secs_f64() * 1000.0);
        if ms.is_some_and(|m| m >= CONFIRM_END_MS) {
            // `bind()` again and `circularProgress.FadeIn()`
            self.confirm = None;
            tree.set_alpha(self.ring, 1.0);
            tree.set_alpha(self.overlay, 1.0);
            tree.set_scale(self.overlay, v2(1.0, 1.0));
        }
        match (self.confirm, ms) {
            (Some(c), Some(ms)) => {
                // overlayCircle: ScaleTo(0, 100) (no easing), then FadeOut / ScaleTo(1) / FadeIn(500)
                if ms < CONFIRM_SHRINK_MS {
                    let k = (1.0 - ms / CONFIRM_SHRINK_MS) as f32;
                    tree.set_scale(self.overlay, v2(k, k));
                    tree.set_alpha(self.overlay, 1.0);
                } else {
                    tree.set_scale(self.overlay, v2(1.0, 1.0));
                    tree.set_alpha(self.overlay, ((ms - CONFIRM_SHRINK_MS) / CONFIRM_FADE_IN_MS).min(1.0) as f32);
                }
                // `Progress.UnbindAll()`: the icon stops following the progress; once the overlay is back it `ScaleTo(1, 100)` and the ring `FadeOut(100)`
                let back = ms - (CONFIRM_SHRINK_MS + CONFIRM_FADE_IN_MS);
                let icon = if back > 0.0 { c.icon_scale + (1.0 - c.icon_scale) * (back / 100.0).min(1.0) as f32 } else { c.icon_scale };
                tree.set_scale(self.icon, v2(icon, icon));
                tree.set_alpha(self.ring, if back > 0.0 { (1.0 - back / 100.0).max(0.0) as f32 } else { 1.0 });
                // AbortConfirm inside Confirm: the progress stays 200 ms, then goes to 0 over 200 ms (`InSine`)
                self.progress = if c.progress > 0.0 {
                    let drain = ((ms - 200.0) / 200.0).clamp(0.0, 1.0);
                    c.progress * (1.0 - Easing::InSine.apply(drain))
                } else {
                    0.0
                };
            }
            _ => {
                // HoldButton.bind: `icon.Scale = 1 + progress * 0.2`
                let k = 1.0 + f.progress as f32 * 0.2;
                tree.set_scale(self.icon, v2(k, k));
                self.progress = f.progress;
            }
        }
        // Update: `circularProgress.Progress = Progress.Value`
        tree.set_progress(self.ring, self.progress);
        // Update: fully visible while the text shows, a hold is going or the button is hovered; else by the always-show fade
        let alpha = tree.node(self.root).alpha;
        let target = if tree.node(self.text).alpha > 0.0 || self.progress > 0.0 || self.hovered {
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
