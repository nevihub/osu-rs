//! What `OsuGame` does to the screens when a side overlay (the settings) is open: the screen container is faded to `Gray(0.5)` and the whole screen
//! is moved towards the overlay by `PANEL_WIDTH * 0.05`; the overlays move 1.2 times as far; everything that is not a toolbar is pushed down by the
//! toolbar's height.
//!
//! lazer: osu.Game/OsuGame.cs updateBlockingOverlayFade (`ScreenContainer.FadeColour(Gray(0.5) or White, 500, OutQuint)` when a blocking overlay is
//! shown or hidden; `OsuFocusedOverlayContainer.UpdateState` registers every overlay that blocks the mouse and dims the main content, as the
//! settings do), adjustGlobalScreenOffset (`DampContinuously(horizontalOffsetAdjust, adjust, 100, Time.Elapsed)`, snapped to 0 under 0.2),
//! SIDE_OVERLAY_OFFSET_RATIO = 0.05f, UpdateAfterChildren (`ScreenOffsetContainer.Padding.Top = toolbarOffset`).
//! The oracle's `toolbar` target (tools/lazer-oracle/UiToolbarLayout.cs) does the same on lazer's own containers; the numbers are compared in
//! `tests/it/toolbar_slice.rs`.

use crate::hud::util::{damp_continuously, ScalarTween};
use osu_ui::Easing;

/// lazer: OsuGame.SIDE_OVERLAY_OFFSET_RATIO
pub const SIDE_OVERLAY_OFFSET_RATIO: f32 = 0.05;

pub struct ScreenFx {
    offset: f32,
    gray: f64,
    tween: ScalarTween,
    open: bool,
    started: bool,
}

impl Default for ScreenFx {
    fn default() -> Self {
        ScreenFx { offset: 0.0, gray: 1.0, tween: ScalarTween::default(), open: false, started: false }
    }
}

impl ScreenFx {
    /// The settings overlay was shown or hidden (`State` changed) at game time `now` (ms).
    pub fn set_open(&mut self, now: f64, open: bool) {
        if open != self.open || !self.started {
            self.open = open;
            self.started = true;
            self.tween.start(now, self.gray, if open { 0.5 } else { 1.0 }, 500.0, Easing::OutQuint);
        }
    }

    /// Once a frame: `(horizontal offset in UI units, grey level of the screen)`. `panel_width` is `SettingsPanel.WIDTH`.
    pub fn update(&mut self, now: f64, elapsed: f64, panel_width: f32) -> (f32, f32) {
        if let Some(v) = self.tween.value(now) {
            self.gray = v;
        } else if self.started {
            self.gray = if self.open { 0.5 } else { 1.0 };
        }
        let adjust = if self.open { panel_width * SIDE_OVERLAY_OFFSET_RATIO } else { 0.0 };
        self.offset = damp_continuously(self.offset as f64, adjust as f64, 100.0, elapsed) as f32;
        if adjust == 0.0 && self.offset.abs() < 0.2 {
            self.offset = 0.0;
        }
        (self.offset, self.gray as f32)
    }

}

/// What the toolbar and an open side overlay do to a screen's tree: the screen is pushed down by the toolbar's height (`Padding.Top`), moved
/// sideways (`ScreenOffsetContainer.X`) and dimmed (`ScreenContainer.FadeColour`). The host that owns the toolbar sets it once a frame;
/// every screen tree calls [`apply_layout`] on its scaling content before it updates. The default changes nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenLayout {
    /// `toolbarOffset`, in UI units
    pub top_inset: f32,
    /// `ScreenOffsetContainer.X`, in window pixels
    pub shift_px: f32,
    /// the grey level `ScreenContainer` is faded to (1 = untouched)
    pub grey: f32,
}

impl Default for ScreenLayout {
    fn default() -> Self {
        ScreenLayout { top_inset: 0.0, shift_px: 0.0, grey: 1.0 }
    }
}

thread_local! {
    static LAYOUT: std::cell::Cell<ScreenLayout> = std::cell::Cell::new(ScreenLayout::default());
}

pub fn set_layout(l: ScreenLayout) {
    LAYOUT.with(|c| c.set(l));
}

pub fn layout() -> ScreenLayout {
    LAYOUT.with(|c| c.get())
}

/// Applies the current layout to the scaling content of a screen's tree (`song_select::host::scaling_content`).
pub fn apply_layout(tree: &mut osu_ui::Tree, content: osu_ui::NodeId) {
    use osu_ui::{v2, Color4, ColourInfo, MarginPadding, SrgbColour};
    let l = layout();
    crate::ui_scale::refresh(tree, content);
    // lazer: OsuGame.cs OsuGame.UpdateAfterChildren pads ScreenOffsetContainer *outside*
    // ScreenContainer. DrawSizePreservingFillContainer.Update then fits 1024 x 768 into
    // the remaining area. Our tree flattens the two containers, so convert the toolbar
    // height back to units of the fitted content. The toolbar itself stays at outer scale.
    let window = tree.node(tree.root()).size;
    let outer = crate::song_select::host::ui_scale(window);
    let toolbar = l.top_inset * outer;
    let ui = tree.node(content).parent.map_or(1.0, |p| tree.node(p).scale.y);
    let scale = (window.x / 1024.0).min((window.y - toolbar * ui) / 768.0);
    let scale = if scale > 0.0 { scale } else { outer };
    crate::song_select::host::set_content_scale(tree, content, scale);
    let top = if scale > 0.0 { toolbar / scale } else { 0.0 };
    tree.set_padding(content, MarginPadding { top, ..MarginPadding::ZERO });
    tree.set_position(content, v2(l.shift_px, 0.0));
    tree.set_colour(content, ColourInfo::single(SrgbColour(Color4::new(l.grey, l.grey, l.grey, 1.0))));
}

/// The position a pointer-following node under `content` needs for its top-left to sit at the window position `screen`.
///
/// `Tree::to_local_space(content, ..)` is in the content's own space, but a child's position counts from the content's padded
/// corner (framework: `CompositeDrawable.ChildOffset`), so with the toolbar's `Padding.Top` the cursor was drawn one toolbar
/// height below the pointer while hovering and clicking used the pointer itself.
pub fn child_position_at(tree: &osu_ui::Tree, content: osu_ui::NodeId, screen: osu_ui::Vec2) -> osu_ui::Vec2 {
    tree.to_local_space(content, screen) - tree.child_offset(content)
}
