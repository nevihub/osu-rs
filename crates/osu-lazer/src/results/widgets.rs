//! Small drawables the results screen shares: delayed load wrappers, hover containers, the difficulty icon, the mod display, the
//! clickable metadata.
//!
//! lazer: osu.Framework/Graphics/Containers/DelayedLoadWrapper.cs, osu.Game/Graphics/Containers/OsuHoverContainer.cs,
//! osu.Game/Beatmaps/Drawables/DifficultyIcon.cs, osu.Game/Graphics/Containers/ConstrainedIconContainer.cs,
//! osu.Game/Rulesets/UI/ModIcon.cs, osu.Game/Screens/Play/HUD/ModDisplay.cs, osu.Game/Screens/Ranking/Expanded/ExpandedPanelMiddleContent.cs
//! ClickableMetadata

use super::textures::ResultsTextures;
use super::util::*;
use crate::hover::{add_hover_sounds, HoverSampleSet, LastHoverPlayback};
use crate::hud::mods::{colour_for_mod_type, mod_type};
use osu_ui::*;
use std::cell::Cell;
use std::rc::Rc;

/// `FinishTransforms(true)`: every transform of the node and of all its descendants jumps to its end.
pub fn finish_tree(tree: &mut Tree, node: NodeId) {
    tree.finish_transforms(node, None);
    let kids: Vec<NodeId> = tree.node(node).children.clone();
    for c in kids {
        finish_tree(tree, c);
    }
}

/// `new OsuHoverContainer { AutoSizeAxes = Both }`: the container, its `HoverClickSounds` and the content container the children go in.
pub fn hover_container(tree: &mut Tree, input: &mut InputManager, hover: &LastHoverPlayback, parent: NodeId, type_name: &'static str) -> (NodeId, NodeId) {
    let root = class(tree, parent, type_name);
    tree.set_auto_size_axes(root, Axes::BOTH);
    add_hover_sounds(tree, input, root, HoverSampleSet::Default, true, hover.clone(), Rc::new(Cell::new(true)));
    let content = container(tree, root);
    tree.set_auto_size_axes(content, Axes::BOTH);
    (root, content)
}

/// What a [`DelayedLoad`] does this frame.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Delayed {
    Waiting,
    /// the content finished loading this frame: add it to the wrapper
    Complete,
}

/// `DelayedLoadWrapper`: the content is loaded once the wrapper has been visible longer than `delay`; the load takes a frame.
pub struct DelayedLoad {
    pub wrapper: NodeId,
    delay: f64,
    time_visible: f64,
    stage: u8,
    last: Option<f64>,
}

impl DelayedLoad {
    pub fn new(tree: &mut Tree, parent: NodeId, type_name: &'static str, delay: f64) -> DelayedLoad {
        let wrapper = class(tree, parent, type_name);
        tree.set_relative_size_axes(wrapper, Axes::BOTH);
        DelayedLoad { wrapper, delay, time_visible: 0.0, stage: 0, last: None }
    }

    pub fn is_complete(&self) -> bool {
        self.stage >= 2
    }

    /// One frame at `now`: `DelayedLoadWrapper.Update` adds the elapsed frame time while the wrapper is on screen.
    pub fn update(&mut self, tree: &Tree, now: f64) -> Delayed {
        let elapsed = self.last.map(|l| now - l).unwrap_or(0.0);
        self.last = Some(now);
        match self.stage {
            0 => {
                if tree.node(self.wrapper).loaded() {
                    self.time_visible += elapsed;
                    if self.time_visible > self.delay {
                        self.stage = 1;
                    }
                }
                Delayed::Waiting
            }
            1 => {
                self.stage = 2;
                Delayed::Complete
            }
            _ => Delayed::Waiting,
        }
    }
}

/// `new DifficultyIcon(beatmap, ruleset) { Size = (size, size) }`: the icon in a circle coloured by the star rating.
pub fn difficulty_icon(tree: &mut Tree, parent: NodeId, circulars: &super::accuracy::Fixups, textures: &ResultsTextures, size: f32, colour: Color4) -> NodeId {
    let root = class(tree, parent, "DifficultyIcon");
    tree.set_auto_size_axes(root, Axes::BOTH);
    let icon_container = container(tree, root);
    tree.set_size(icon_container, v2(size, size));
    // `DifficultyIcon.load` adds `iconContainer` to its own children: it is loaded before the icon's first update (osu-ui: LoadState)
    tree.load_now(icon_container);
    let circle = class(tree, icon_container, "CircularContainer");
    circulars.add(circle);
    centre(tree, circle);
    tree.set_relative_size_axes(circle, Axes::BOTH);
    tree.set_masking(circle, true);
    tree.set_edge_effect(circle, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 3.0, colour: Color4::new(0.0, 0.0, 0.0, 0.06), ..EdgeEffect::default() });
    let bg = fill_box(tree, circle);
    let constrained = class(tree, icon_container, "ConstrainedIconContainer");
    circulars.add_constrained(constrained);
    centre(tree, constrained);
    tree.set_relative_size_axes(constrained, Axes::BOTH);
    let icon = osu_ui::icons::add_sprite_icon(tree, constrained, textures.ruleset_osu.clone());
    // `DifficultyIcon.load` sets the colour and `ConstrainedIconContainer.Update` centres and scales the icon: both wait for the first update
    circulars.on_first_update(constrained, move |tree| {
        tree.set_colour(bg, col(colour));
        centre(tree, icon);
    });
    root
}

/// `ConstrainedIconContainer.Update` for the icon in `container`.
pub fn constrain_icon(tree: &mut Tree, container: NodeId) {
    let Some(&icon) = tree.node(container).children.first() else { return };
    let ds = tree.draw_size(icon);
    if ds.x > 0.0 {
        let c = tree.draw_size(container);
        let fit = (c.x / ds.x).min(c.y / ds.y);
        tree.set_scale(icon, v2(fit, fit));
    }
}

/// `new ModDisplay { ExpansionMode = AlwaysExpanded, Scale = 0.5 }` with `Current.Value = mods`.
///
/// lazer: ModIcon (`SpriteIcon` of `OsuIcon.Mod*`; the acronym text is shown only when the glyph file is missing); an expanded
/// `ModDisplay` lays the icons out with a 5 px gap (`ExpansionMode.AlwaysExpanded`).
pub fn mod_display(tree: &mut Tree, parent: NodeId, textures: &ResultsTextures, mods: &[String]) -> NodeId {
    let root = class(tree, parent, "ModDisplay");
    anchor_origin(tree, root, Anchor::CENTRE_LEFT);
    tree.set_scale(root, v2(0.5, 0.5));
    tree.set_auto_size_axes(root, Axes::BOTH);
    let f = tree.add(root, Kind::FillFlow);
    tree.set_type_name(f, "ReverseChildIDFillFlowContainer");
    tree.set_direction(f, FillDirection::Horizontal);
    tree.set_auto_size_axes(f, Axes::BOTH);
    // `ModDisplay.updateExpansionMode(0)` -> `expand(0)`: SpacingTo(5, -10)
    tree.apply_op(f, Op::SpacingTo { spacing: v2(5.0, -10.0), duration: 0.0, easing: Easing::OutQuint });
    for acronym in mods.iter().rev() {
        let icon = mod_icon(tree, f, textures, acronym);
        tree.set_scale(icon, v2(0.6, 0.6));
    }
    root
}

/// `new ModIcon(mod)`, loaded: an 80 x 80 icon (`OsuIcon.Mod*` glyph on the `mod-icon` background); the caller scales it.
// lazer: ModIcon.ModIcon
pub fn mod_icon(tree: &mut Tree, parent: NodeId, textures: &ResultsTextures, acronym: &str) -> NodeId {
    {
        let colour = colour_for_mod_type(mod_type(acronym));
        let icon = class(tree, parent, "ModIcon");
        let main = class(tree, icon, "Container");
        tree.set_name(main, "main content");
        anchor_origin(tree, main, Anchor::CENTRE_LEFT);
        let bg = tree.add(main, Kind::Sprite);
        tree.set_relative_size_axes(bg, Axes::BOTH);
        tree.set_fill_mode(bg, FillMode::Fit);
        tree.set_texture(bg, textures.mod_icon.clone());
        centre(tree, bg);
        tree.set_colour(bg, col(colour));
        let dark = col(crate::colour::multiply(colour, 0.1));
        if let Some(g) = textures.mod_glyph(acronym) {
            // modIcon: SpriteIcon, RelativeSizeAxes = Both, Width = 131 / 135f, Height = 92 / 135f
            let glyph = osu_ui::icons::add_sprite_icon(tree, main, Some(g));
            centre(tree, glyph);
            tree.set_relative_size_axes(glyph, Axes::BOTH);
            tree.set_size(glyph, v2(131.0 / 135.0, 92.0 / 135.0));
            tree.set_colour(glyph, dark);
        } else {
            // shortcut: a mod without a glyph file shows its acronym (lazer: `modAcronym`, for a mod with no `Icon`), upgrade never needed for the osu! table
            let t = text(tree, main, acronym, torus(30.0, FontWeight::Bold));
            centre(tree, t);
            tree.set_colour(t, dark);
        }
        tree.set_size(main, v2(80.0, 80.0));
        tree.set_auto_size_axes(icon, Axes::X);
        tree.set_height(icon, 80.0);
        icon
    }
}
