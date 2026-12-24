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

/// `DelayedLoadWrapper` with a cached local texture. The scheduler adds its content
/// on the update after the visible time exceeds the threshold.
pub struct DelayedLoad {
    pub wrapper: NodeId,
    delay: f64,
    time_visible: f64,
    complete: bool,
    scheduled: bool,
}

impl DelayedLoad {
    pub fn new(tree: &mut Tree, parent: NodeId, type_name: &'static str, delay: f64) -> DelayedLoad {
        let wrapper = class(tree, parent, type_name);
        tree.set_relative_size_axes(wrapper, Axes::BOTH);
        DelayedLoad { wrapper, delay, time_visible: 0.0, complete: false, scheduled: false }
    }

    pub fn is_complete(&self) -> bool {
        self.complete
    }

    // framework: DelayedLoadWrapper.cs DelayedLoadWrapper.Update / EndDelayedLoad.
    pub fn update(&mut self, tree: &mut Tree, elapsed: f64) -> Delayed {
        if self.complete {
            return Delayed::Waiting;
        }
        if !self.scheduled {
            // Time.Elapsed includes the frame that created the wrapper.
            self.time_visible += elapsed;
            self.scheduled = self.time_visible > self.delay;
            return Delayed::Waiting;
        }
        // framework: ModelBackedDrawable.cs ModelBackedDrawable.finishLoad. Finish the
        // hide before starting the common cover / avatar 1000 ms fade.
        self.complete = true;
        tree.apply_op(self.wrapper, Op::FadeInFromZero { duration: 1000.0, easing: Easing::OutQuint });
        Delayed::Complete
    }
}

/// lazer: DifficultyIcon.cs DifficultyIcon.load. Both panel sizes construct the icon from
/// BeatmapInfo, independently of the modded StarRatingDisplay beside it.
pub fn difficulty_icon(tree: &mut Tree, parent: NodeId, circulars: &super::accuracy::Fixups, textures: &ResultsTextures, size: f32, colour: Color4) -> NodeId {
    let root = class(tree, parent, "DifficultyIcon");
    tree.set_auto_size_axes(root, Axes::BOTH);
    let icon_container = container(tree, root);
    tree.set_size(icon_container, v2(size, size));
    // `DifficultyIcon.load` adds `iconContainer` to its own children: it is loaded before the icon's first update (osu-ui: LoadState)
    tree.load_now(icon_container);
    let circle = class(tree, icon_container, "CircularContainer");
    circulars.add_on_draw(circle);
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
pub fn mod_display(tree: &mut Tree, parent: NodeId) -> (NodeId, NodeId) {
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
    (root, f)
}

/// lazer: ModDisplay.cs ModDisplay.LoadComplete binds Current, calling updateDisplay.
pub fn load_mod_display(tree: &mut Tree, f: NodeId, textures: &ResultsTextures, score: &super::data::ResultsScore) {
    // lazer: ModDisplay.cs ModDisplay.updateDisplay adds Mods.AsOrdered(). The reversed
    // draw order affects overlapping icons, while FillFlow lays them out by ChildID.
    let codes: Vec<_> = score.mods.iter().map(String::as_str).collect();
    for (index, acronym) in crate::hud::mods::as_ordered(&codes).into_iter().enumerate() {
        let icon = mod_icon(tree, f, textures, acronym, score.configured_mod(acronym));
        let scale = crate::hud::mods::MOD_ICON_SCALE;
        tree.set_scale(icon, v2(scale, scale));
        tree.change_child_depth(icon, index as f32);
    }
}

/// `new ModIcon(mod)`, loaded: the extended content (extender sprite and `ExtendedIconInformation` text) behind the
/// 80 x 80 main content (`mod-icon` background, glyph or acronym, adjustment marker); the caller scales it.
// lazer: ModIcon.load, ModIcon.updateMod, ModIcon.updateExtendedInformation, ModIcon.updateColour
pub fn mod_icon(tree: &mut Tree, parent: NodeId, textures: &ResultsTextures, acronym: &str, configured: Option<&crate::mod_select::model::Mod>) -> NodeId {
    let info = configured.map(crate::song_select::footer_mods::extended_information).unwrap_or_default();
    let colour = colour_for_mod_type(mod_type(acronym));
    let icon = class(tree, parent, "ModIcon");

    // extended content: shown when `ExtendedIconInformation` is not empty
    let extended = container(tree, icon);
    tree.set_name(extended, "extended content");
    anchor_origin(tree, extended, Anchor::CENTRE_LEFT);
    tree.set_size(extended, v2(116.0, 80.0));
    tree.set_x(extended, 80.0 - 22.0);
    let extended_bg = tree.add(extended, Kind::Sprite);
    rel_both(tree, extended_bg);
    tree.set_fill_mode(extended_bg, FillMode::Fit);
    tree.set_texture(extended_bg, textures.mod_extender.clone());
    centre(tree, extended_bg);
    // `extendedBackground.Colour = Selected ? backgroundColour.Darken(2.4f) : backgroundColour.Darken(2.8f)` (not selected)
    tree.set_colour(extended_bg, col(crate::colour::darken(colour, 2.8)));
    let extended_text = text(tree, extended, &info, torus(34.0, FontWeight::Bold));
    tree.set_use_full_glyph_height(extended_text, false);
    tree.set_x(extended_text, 6.0);
    centre(tree, extended_text);
    tree.set_colour(extended_text, col(colour));
    tree.set_alpha(extended, if info.is_empty() { 0.0 } else { 1.0 });

    let main = class(tree, icon, "Container");
    tree.set_name(main, "main content");
    anchor_origin(tree, main, Anchor::CENTRE_LEFT);
    let bg = tree.add(main, Kind::Sprite);
    tree.set_relative_size_axes(bg, Axes::BOTH);
    tree.set_fill_mode(bg, FillMode::Fit);
    tree.set_texture(bg, textures.mod_icon.clone());
    centre(tree, bg);
    tree.set_colour(bg, col(colour));
    // `modAcronym.Colour = modIcon.Colour = Interpolation.ValueAt<Colour4>(0.1f, Colour4.Black, backgroundColour, 0, 1)`
    let dark = col(osu_ui::colour::lerp_color4(0.1, Color4::BLACK, colour, 0.0, 1.0, |x| x));
    // modAcronym shows only for a mod with no icon (every osu! mod has one); both nodes always exist
    let has_glyph = textures.mod_glyph(acronym).is_some();
    let acronym_text = text(tree, main, acronym, torus(22.0, FontWeight::Black));
    tree.set_use_full_glyph_height(acronym_text, false);
    centre(tree, acronym_text);
    tree.set_alpha(acronym_text, if has_glyph { 0.0 } else { 1.0 });
    tree.set_colour(acronym_text, dark);
    // modIcon: SpriteIcon, RelativeSizeAxes = Both, Width = 131 / 135f, Height = 92 / 135f
    let glyph = osu_ui::icons::add_sprite_icon(tree, main, textures.mod_glyph(acronym));
    centre(tree, glyph);
    tree.set_relative_size_axes(glyph, Axes::BOTH);
    tree.set_size(glyph, v2(131.0 / 135.0, 92.0 / 135.0));
    tree.set_alpha(glyph, if has_glyph { 1.0 } else { 0.0 });
    tree.set_colour(glyph, dark);
    // adjustmentMarker: shown when the mod has non-default settings (`HasNonDefaultSettings`)
    let marker = container(tree, main);
    tree.set_size(marker, v2(20.0, 20.0));
    tree.set_origin(marker, Anchor::CENTRE);
    tree.set_position(marker, v2(64.0, 14.0));
    let cog_bg = osu_ui::icons::add_sprite_icon(tree, marker, textures.circle.clone());
    centre(tree, cog_bg);
    tree.set_relative_size_axes(cog_bg, Axes::BOTH);
    tree.set_size(cog_bg, v2(1.0, 1.0));
    tree.set_colour(cog_bg, dark);
    let cog = osu_ui::icons::add_sprite_icon(tree, marker, textures.cog.clone());
    centre(tree, cog);
    tree.set_relative_size_axes(cog, Axes::BOTH);
    tree.set_size(cog, v2(0.6, 0.6));
    tree.set_colour(cog, col(colour));
    tree.set_alpha(marker, if configured.is_some_and(|m| !m.uses_default_configuration()) { 1.0 } else { 0.0 });

    tree.set_size(main, v2(80.0, 80.0));
    tree.set_auto_size_axes(icon, Axes::X);
    tree.set_height(icon, 80.0);
    icon
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expanded_mods_follow_the_hud_order_even_for_an_imported_replay() {
        let mut tree = Tree::new();
        let root = tree.root();
        let (_, flow) = mod_display(&mut tree, root);
        let score = crate::results::data::ResultsScore { mods: vec!["CL".into(), "DT".into(), "HD".into()], configured_mods: Vec::new(), ..crate::results::slice::oracle_score() };
        load_mod_display(&mut tree, flow, &ResultsTextures::default(), &score);
        let mut icons = tree.node(flow).children.clone();
        let acronym = |id| {
            let main = tree.node(id).children[1];
            let label = tree.node(main).children[1];
            tree.node(label).text.as_ref().unwrap().text.as_str()
        };
        // ReverseChildIDFillFlowContainer reverses drawing, not left-to-right layout.
        assert_eq!(icons.iter().copied().map(acronym).collect::<Vec<_>>(), ["CL", "HD", "DT"]);
        icons.sort_by_key(|&id| tree.node(id).child_id);
        assert_eq!(icons.into_iter().map(acronym).collect::<Vec<_>>(), ["DT", "HD", "CL"]);
    }
}
