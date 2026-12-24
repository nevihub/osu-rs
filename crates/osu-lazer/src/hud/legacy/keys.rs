//! `LegacyKeyCounterDisplay` and `LegacyKeyCounter`: the three key squares of a legacy skin's input overlay.
//!
//! lazer: osu.Game/Skinning/{LegacyKeyCounterDisplay, LegacyKeyCounter}.cs, osu.Game/Screens/Play/HUD/{KeyCounterDisplay, KeyCounter}.cs

use super::health::add_pic;
use super::skin::LegacyHudSkin;
use super::text::legacy_sprite_text;
use crate::hud::feed::KeyState;
use crate::hud::util::*;
use osu_ui::*;

const TRANSITION_DURATION: f64 = 160.0;
const TRIGGER_NAMES: [&str; 3] = ["B1", "B2", "B3"];

fn active_colour_top() -> Color4 {
    hex("ffde00")
}

fn active_colour_bottom() -> Color4 {
    hex("f8009e")
}

struct LegacyKeyCounter {
    key_container: NodeId,
    key_sprite: NodeId,
    initial_name: NodeId,
    overlay_text: NodeId,
    active_colour: Color4,
    activated_once: bool,
    shown_count: i32,
    active: bool,
    started: bool,
}

pub struct LegacyKeyCounterDisplay {
    pub root: NodeId,
    counters: Vec<LegacyKeyCounter>,
}

impl LegacyKeyCounterDisplay {
    /// `visible` is `AlwaysVisible || ConfigVisibility` (replay or key overlay).
    // lazer: osu.Game/Skinning/LegacyKeyCounterDisplay.cs LegacyKeyCounterDisplay (the constructor and LoadComplete)
    pub fn add(tree: &mut Tree, parent: NodeId, uprights: &mut Uprights, skin: &LegacyHudSkin, visible: bool) -> LegacyKeyCounterDisplay {
        let root = composite(tree, parent, "LegacyKeyCounterDisplay");
        tree.set_auto_size_axes(root, Axes::BOTH);
        // KeyCounterDisplay.Content: `Alpha = 0, AutoSizeAxes = Both`
        let content = composite(tree, root, "Container");
        tree.set_alpha(content, 0.0);
        tree.set_auto_size_axes(content, Axes::BOTH);

        let background = add_pic(tree, content, skin.key_background.as_ref());
        tree.set_anchor(background, Anchor::TOP_RIGHT);
        tree.set_origin(background, Anchor::TOP_LEFT);
        tree.set_scale(background, v2(1.05, 1.0));
        tree.set_x(background, 1.0);
        tree.set_rotation(background, 90.0);

        let flow = tree.add(content, Kind::FillFlow);
        tree.set_anchor(flow, Anchor::TOP_RIGHT);
        tree.set_origin(flow, Anchor::TOP_RIGHT);
        tree.set_y(flow, 7.35);
        tree.set_spacing(flow, v2(1.2, 1.2));
        tree.set_direction(flow, FillDirection::Vertical);
        tree.set_auto_size_axes(flow, Axes::BOTH);

        let mut counters = Vec::new();
        for (i, name) in TRIGGER_NAMES.iter().enumerate() {
            // LoadComplete: `ActiveColour = i < 2 ? active_colour_top : active_colour_bottom`
            let colour = if i < 2 { active_colour_top() } else { active_colour_bottom() };
            counters.push(add_counter(tree, flow, uprights, skin, name, colour));
        }
        // KeyCounterDisplay.UpdateVisibility
        tree.apply_op(content, Op::FadeTo { alpha: if visible { 1.0 } else { 0.0 }, duration: 100.0, easing: Easing::None });
        tree.set_always_present(content, visible);
        LegacyKeyCounterDisplay { root, counters }
    }

    /// One frame of `InputTrigger` events.
    pub fn update(&mut self, tree: &mut Tree, keys: &[KeyState; 3]) {
        for (c, k) in self.counters.iter_mut().zip(keys) {
            if !c.started {
                // KeyCounter.LoadComplete: `if (Trigger.IsActive) Activate()`
                c.started = true;
                c.shown_count = k.count;
                if k.down {
                    c.activate(tree, k.count);
                }
                continue;
            }
            // each press is an `Activate` with the new `ActivationCount`
            if k.count > c.shown_count {
                c.shown_count = k.count;
                c.activate(tree, k.count);
            }
            if !k.down && c.active {
                c.deactivate(tree);
            } else if k.down && !c.active {
                c.activate(tree, k.count);
            }
        }
    }
}

impl LegacyKeyCounter {
    // lazer: osu.Game/Skinning/LegacyKeyCounter.cs LegacyKeyCounter.Activate
    fn activate(&mut self, tree: &mut Tree, count: i32) {
        self.active = true;
        tree.apply_op(self.key_container, Op::ScaleTo { scale: v2(0.8, 0.8), duration: TRANSITION_DURATION, easing: Easing::Out });
        tree.set_colour(self.key_sprite, col(self.active_colour));
        tree.set_text_fmt(self.overlay_text, format_args!("{count}"));
        if !self.activated_once {
            self.activated_once = true;
            tree.apply_op(self.initial_name, Op::FadeOut { duration: TRANSITION_DURATION, easing: Easing::Out });
            tree.apply_op(self.overlay_text, Op::FadeIn { duration: TRANSITION_DURATION, easing: Easing::Out });
        }
    }

    // lazer: osu.Game/Skinning/LegacyKeyCounter.cs LegacyKeyCounter.Deactivate
    fn deactivate(&mut self, tree: &mut Tree) {
        self.active = false;
        tree.apply_op(self.key_container, Op::ScaleTo { scale: v2(1.0, 1.0), duration: TRANSITION_DURATION, easing: Easing::Out });
        tree.set_colour(self.key_sprite, col(Color4::WHITE));
    }
}

// lazer: osu.Game/Skinning/LegacyKeyCounter.cs LegacyKeyCounter (the constructor and load)
fn add_counter(tree: &mut Tree, parent: NodeId, uprights: &mut Uprights, skin: &LegacyHudSkin, name: &str, active_colour: Color4) -> LegacyKeyCounter {
    let node = composite(tree, parent, "LegacyKeyCounter");
    tree.set_origin(node, Anchor::CENTRE);
    tree.set_anchor(node, Anchor::CENTRE);
    let key_container = composite(tree, node, "Container");
    tree.set_auto_size_axes(key_container, Axes::BOTH);
    tree.set_origin(key_container, Anchor::CENTRE);
    tree.set_anchor(key_container, Anchor::CENTRE);
    let key_sprite = add_pic(tree, key_container, skin.key.as_ref());
    tree.set_anchor(key_sprite, Anchor::CENTRE);
    tree.set_origin(key_sprite, Anchor::CENTRE);
    let upright = uprights.add(tree, key_container, ScaleMode::Vertical, 1.0);
    tree.set_auto_size_axes(upright, Axes::BOTH);
    tree.set_anchor(upright, Anchor::CENTRE);
    tree.set_origin(upright, Anchor::CENTRE);
    // The legacy font doesn't contain all the characters necessary to display placeholders: a normal font for the trigger's name.
    let initial_name = osu_text(tree, upright, name, OsuFont::get_font(Typeface::Torus, 16.0, FontWeight::SemiBold, false, false));
    tree.set_anchor(initial_name, Anchor::CENTRE);
    tree.set_origin(initial_name, Anchor::CENTRE);
    tree.set_colour(initial_name, col(skin.key_text_colour));
    let overlay_text = legacy_sprite_text(tree, upright, &skin.score_entry_font, false);
    tree.set_anchor(overlay_text, Anchor::CENTRE);
    tree.set_origin(overlay_text, Anchor::CENTRE);
    tree.set_alpha(overlay_text, 0.0);
    tree.set_colour(overlay_text, col(skin.key_text_colour));
    // matches longest dimension of default skin asset
    tree.set_size(node, v2(46.0, 46.0));
    LegacyKeyCounter { key_container, key_sprite, initial_name, overlay_text, active_colour, activated_once: false, shown_count: 0, active: false, started: false }
}
