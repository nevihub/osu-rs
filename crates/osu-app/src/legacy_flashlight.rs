//! The Flashlight mod on the legacy painter (file skins, Presentation Stable): the same `OsuFlashlight` state as lazer's playfield
//! (`osu_lazer::playfield::flashlight`), drawn with the same shader over what the legacy painter draws, under the cursor.
//!
//! lazer: osu.Game/Rulesets/Mods/ModFlashlight.cs, osu.Game.Rulesets.Osu/Mods/OsuModFlashlight.cs
//!
//! The slider dim (`OnSliderUpdate`: 0.8 while a slider is tracked) takes the sliders the painter lists
//! (`Playfield::live_sliders`).
//!
//! // shortcut: the light's size is in the legacy layout's scale (what the painter's circles use), not lazer's playfield scale.

use osu_lazer::playfield::flashlight::{self, Flashlight, FlashlightSettings, LiveSlider};
use osu_render::{Layout, Scene};
use osu_ui::{v2, EmitOptions, Emitter, NodeId, Tree};

pub struct LegacyFlashlight {
    light: Flashlight,
    tree: Tree,
    emitter: Emitter,
    node: NodeId,
    /// Reused each frame: the sliders the light looks at.
    live: Vec<LiveSlider>,
}

impl LegacyFlashlight {
    pub fn new(settings: FlashlightSettings) -> LegacyFlashlight {
        let mut tree = Tree::new();
        let root = tree.root();
        let node = flashlight::add_node(&mut tree, root);
        LegacyFlashlight { light: Flashlight::new(settings), tree, emitter: Emitter::new(), node, live: Vec::new() }
    }

    /// The buffer for the live sliders of the frame (give it back with [`LegacyFlashlight::put_live`]).
    pub fn take_live(&mut self) -> Vec<LiveSlider> {
        std::mem::take(&mut self.live)
    }

    pub fn put_live(&mut self, live: Vec<LiveSlider>) {
        self.live = live;
    }

    pub fn light(&self) -> &Flashlight {
        &self.light
    }

    /// One frame at map time `t`: the cursor is at `cursor` (osu! pixels), `combo` is the score's, `in_break` is `Player.IsBreakTime`.
    /// `sliders`: the sliders on the playfield, later objects first (lazer's update order).
    pub fn update(&mut self, t: f64, cursor: [f32; 2], combo: u32, in_break: bool, window: [f32; 2], sliders: &[LiveSlider]) {
        let layout = Layout::for_window(window[0], window[1]);
        let root = self.tree.root();
        self.tree.set_size(root, v2(window[0], window[1]));
        let at = layout.to_screen(cursor);
        self.light.update(t, at, combo as i32, in_break, sliders);
        self.light.apply(&mut self.emitter.shaders, self.node, layout.scale);
        self.tree.update();
    }

    /// The light over what is drawn so far, in window pixels.
    pub fn draw(&mut self, scene: &mut Scene) {
        scene.set_window_space(true);
        self.emitter.emit(&self.tree, scene, EmitOptions::default());
        scene.set_window_space(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_legacy_light_grows_in_a_break_and_draws() {
        let mut fl = LegacyFlashlight::new(FlashlightSettings::default());
        let window = [1280.0, 720.0];
        fl.update(0.0, [256.0, 192.0], 0, false, window, &[]);
        assert_eq!(fl.light().size(), 125.0);
        fl.update(10.0, [256.0, 192.0], 0, true, window, &[]);
        fl.update(5000.0, [256.0, 192.0], 0, true, window, &[]);
        assert_eq!(fl.light().size(), 312.5, "a break: 2.5 times");
        let mut scene = Scene::new();
        fl.draw(&mut scene);
        assert!(!scene.is_empty(), "the light is a quad over the window");
    }

    #[test]
    fn a_tracked_slider_dims_the_legacy_light() {
        let mut fl = LegacyFlashlight::new(FlashlightSettings::default());
        let window = [1280.0, 720.0];
        let s = LiveSlider { index: 1, start_time: 1000.0, tracking: true };
        fl.update(1100.0, [256.0, 192.0], 0, false, window, &[s]);
        assert_eq!(fl.light().dim(), 0.8);
        fl.update(1200.0, [256.0, 192.0], 0, false, window, &[LiveSlider { tracking: false, ..s }]);
        assert_eq!(fl.light().dim(), 0.0);
    }
}
