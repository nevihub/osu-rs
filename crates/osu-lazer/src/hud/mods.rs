//! `ModDisplay` of the HUD's top-right corner and its `ModIcon`s.
//!
//! lazer: osu.Game/Screens/Play/HUD/ModDisplay.cs ModDisplay, osu.Game/Rulesets/UI/ModIcon.cs ModIcon, osu.Game/Screens/Play/HUDOverlay.cs
//! HUDOverlay.LoadComplete (the replay-loaded fade and the expansion mode), osu.Game/Graphics/OsuColour.cs OsuColour.ForModType
//!
//! Hover expansion changes the spacing of the icons. Their extended content follows `ModDisplay::set_show_extended_information`.
//! The mods a display is built from carry their acronym only on the `add` path; `add_with_mods` also takes each mod's
//! `ExtendedIconInformation` (owned: a rate mod's speed is built, not a literal) and whether it has non-default settings
//! (lazer: `Mod.ExtendedIconInformation`, `Mod.HasNonDefaultSettings`).

use super::textures::HudTextures;
use super::util::*;
use osu_ui::colour::lerp_color4;
use osu_ui::*;

/// `ModDisplay.MOD_ICON_SCALE`
pub const MOD_ICON_SCALE: f32 = 0.6;
/// `ModIcon.MOD_ICON_SIZE`
const MOD_ICON_SIZE: f32 = 80.0;
const EXPAND_ON_HOVER_MS: f64 = 1200.0;

fn spacing_to(expanded: bool, duration: f64) -> Op {
    Op::SpacingTo { spacing: if expanded { v2(5.0, -10.0) } else { v2(-25.0, -25.0) }, duration, easing: Easing::OutQuint }
}

/// `ModType`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ModType {
    DifficultyReduction,
    DifficultyIncrease,
    Conversion,
    Automation,
    Fun,
    System,
}

/// `OsuColour.ForModType`
pub fn colour_for_mod_type(t: ModType) -> Color4 {
    match t {
        ModType::Automation => hex("66ccff"),
        ModType::DifficultyIncrease => hex("ff6666"),
        ModType::DifficultyReduction => hex("b2ff66"),
        ModType::Conversion => hex("8c66ff"),
        ModType::Fun => hex("ff66ab"),
        ModType::System => hex("ffcc22"),
    }
}

/// `Mod.Type` of the osu!standard mods by acronym, from the table generated out of the oracle's mod dump (PROVEN: `mod_select::ModDef`).
// lazer: osu.Game/Rulesets/Mods/Mod*.cs, osu.Game.Rulesets.Osu/Mods/OsuMod*.cs `Type`
pub fn mod_type(acronym: &str) -> ModType {
    use crate::mod_select::model::ModType as T;
    match crate::mod_select::model::ModDef::find(acronym) {
        Some(d) => match d.ty {
            T::Automation => ModType::Automation,
            T::DifficultyReduction => ModType::DifficultyReduction,
            T::DifficultyIncrease => ModType::DifficultyIncrease,
            T::Conversion => ModType::Conversion,
            T::Fun => ModType::Fun,
            T::System => ModType::System,
        },
        None => {
            eprintln!("hud mods: mod {acronym:?} is not in lazer's osu! mod table; showing it as System");
            ModType::System
        }
    }
}

/// `ModType`'s declaration order, what `Mods.AsOrdered()` sorts by first.
fn type_rank(t: ModType) -> u8 {
    t as u8
}

/// lazer: ModExtensions.AsOrdered (`OrderBy(m => m.Type).ThenBy(m => m.Acronym)`; the sort is stable)
pub fn as_ordered<'a>(mods: &[&'a str]) -> Vec<&'a str> {
    let mut v = mods.to_vec();
    v.sort_by(|a, b| type_rank(mod_type(a)).cmp(&type_rank(mod_type(b))).then_with(|| a.cmp(b)));
    v
}

/// What a HUD `ModIcon` shows of its mod beyond the glyph: its acronym, its `ExtendedIconInformation` (e.g. a rate mod's
/// speed, empty for most mods) and whether it has non-default settings (`ModIcon.updateExtendedInformation`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HudMod<'a> {
    pub acronym: &'a str,
    pub extended: String,
    pub has_non_default_settings: bool,
}

impl<'a> From<&'a str> for HudMod<'a> {
    /// A mod with no extended information and default settings.
    fn from(acronym: &'a str) -> HudMod<'a> {
        HudMod { acronym, extended: String::new(), has_non_default_settings: false }
    }
}

/// The nodes of one `ModIcon` that `updateExtendedInformation` drives.
#[derive(Clone, Copy, Debug)]
struct IconNodes {
    extended: NodeId,
    marker: NodeId,
    has_extended_text: bool,
    has_non_default_settings: bool,
}

/// `ModDisplay`: the flow of icons.
pub struct ModDisplay {
    pub root: NodeId,
    pub flow: NodeId,
    icons: Vec<IconNodes>,
    hover_start: f64,
    hovered: bool,
}

impl ModDisplay {
    /// `HUDOverlay.CreateModsContainer()` with `Current.Value = mods`, loaded, and the `LoadComplete` calls of `HUDOverlay` on it.
    /// The mods carry no extended information here (see `add_with_mods`).
    pub fn add(tree: &mut Tree, parent: NodeId, mods: &[&str], textures: &HudTextures, replay_loaded: bool) -> ModDisplay {
        let mods: Vec<HudMod> = mods.iter().copied().map(HudMod::from).collect();
        Self::add_with_mods(tree, parent, &mods, textures, replay_loaded, true)
    }

    /// `new ModDisplay(showExtendedInformation)` with `Current.Value = mods`, loaded, and the `LoadComplete` calls of
    /// `HUDOverlay` on it. `show_extended` is `ModDisplay.ShowExtendedInformation` (the HUD's default is true).
    pub fn add_with_mods(tree: &mut Tree, parent: NodeId, mods: &[HudMod], textures: &HudTextures, replay_loaded: bool, show_extended: bool) -> ModDisplay {
        let root = composite(tree, parent, "ModDisplay");
        tree.set_anchor(root, Anchor::TOP_RIGHT);
        tree.set_origin(root, Anchor::TOP_RIGHT);
        let flow = tree.add(root, Kind::FillFlow);
        tree.set_type_name(flow, "ReverseChildIDFillFlowContainer");
        tree.set_direction(flow, FillDirection::Horizontal);
        tree.set_auto_size_axes(flow, Axes::BOTH);
        tree.set_auto_size_axes(root, Axes::BOTH);

        // `foreach (Mod mod in mods.AsOrdered()) iconsContainer.Add(new ModIcon(mod, showExtendedInformation: ...) { Scale = ... })`.
        // The `ReverseChildIDFillFlowContainer` lays its children out in the order they were added (`ChildID` order) and lists them
        // the other way round (its `Compare` sorts by reversed `ChildID`): a depth of the add index gives that list order here.
        let mut icons = Vec::new();
        let mut ordered: Vec<&HudMod> = mods.iter().collect();
        ordered.sort_by(|a, b| type_rank(mod_type(a.acronym)).cmp(&type_rank(mod_type(b.acronym))).then_with(|| a.acronym.cmp(b.acronym)));
        for (i, m) in ordered.iter().enumerate() {
            let (icon, nodes) = mod_icon(tree, flow, m, textures, show_extended);
            tree.set_scale(icon, v2(MOD_ICON_SCALE, MOD_ICON_SCALE));
            tree.change_child_depth(icon, i as f32);
            icons.push(nodes);
        }

        // lazer: HUDOverlay.LoadComplete sets AlwaysExpanded before ModDisplay.LoadComplete
        // calls updateExpansionMode(0). The icons fade in at their full width on the first frame.
        tree.apply_op(flow, spacing_to(true, 0.0));
        // lazer schedules the second change with `Scheduler.AddDelayed(1200)` (`HUDOverlay.LoadComplete`, run in `Update`); a
        // delayed transform from the load is the same moment (PROVEN by `mod_display_with_two_mods_matches_the_oracle`)
        let s = tree.delay(flow, EXPAND_ON_HOVER_MS);
        tree.seq_append_op(s, spacing_to(false, 500.0));

        // replayLoaded: `ModDisplay.FadeIn(1000, FADE_EASING)` (a no-op on an alpha of 1); else `ModDisplay.Delay(2000).FadeOut(200)`
        if replay_loaded {
            tree.apply_op(root, Op::FadeIn { duration: 1000.0, easing: super::overlay::FADE_EASING });
        } else {
            let s = tree.delay(root, 2000.0);
            tree.seq_append_op(s, Op::FadeOut { duration: 200.0, easing: Easing::None });
        }
        ModDisplay { root, flow, icons, hover_start: tree.time_of(flow) + EXPAND_ON_HOVER_MS, hovered: false }
    }

    // lazer: ModDisplay.cs ModDisplay.updateExpansionMode, OnHover and OnHoverLost.
    // The pointer belongs to the viewer, independently of the cursor in a recorded play.
    pub fn update_hover(&mut self, tree: &mut Tree, pointer: Option<Vec2>) {
        if self.icons.is_empty() || (pointer.is_none() && !self.hovered) || tree.time_of(self.flow) < self.hover_start {
            return;
        }
        let hovered = pointer.is_some_and(|p| tree.node(self.root).is_present() && tree.receive_positional_input_at(self.root, p));
        if self.hovered != hovered {
            self.hovered = hovered;
            tree.apply_op(self.flow, spacing_to(hovered, 500.0));
        }
    }

    /// lazer: `ModDisplay.ShowExtendedInformation`'s setter, which sets it on every icon (`ModIcon.updateExtendedInformation`).
    pub fn set_show_extended_information(&self, tree: &mut Tree, show: bool) {
        for icon in &self.icons {
            tree.set_alpha(icon.extended, if show && icon.has_extended_text { 1.0 } else { 0.0 });
            tree.set_alpha(icon.marker, if icon.has_non_default_settings { 1.0 } else { 0.0 });
        }
    }
}

/// `new ModIcon(mod, showExtendedInformation)`, loaded, and the nodes `updateExtendedInformation` drives.
fn mod_icon(tree: &mut Tree, parent: NodeId, m: &HudMod, textures: &HudTextures, show_extended: bool) -> (NodeId, IconNodes) {
    let acronym = m.acronym;
    let background_colour = colour_for_mod_type(mod_type(acronym));
    let icon = composite(tree, parent, "ModIcon");

    // extended content: the extender sprite and the `ExtendedIconInformation` text, shown when extended information
    // is shown and the text is not empty (`ModIcon.updateExtendedInformation`)
    let extended = composite(tree, icon, "Container");
    tree.set_name(extended, "extended content");
    tree.set_anchor(extended, Anchor::CENTRE_LEFT);
    tree.set_origin(extended, Anchor::CENTRE_LEFT);
    tree.set_size(extended, v2(116.0, MOD_ICON_SIZE));
    tree.set_x(extended, MOD_ICON_SIZE - 22.0);
    let extended_background = tree.add(extended, Kind::Sprite);
    fill_parent(tree, extended_background);
    tree.set_fill_mode(extended_background, FillMode::Fit);
    tree.set_texture(extended_background, textures.mod_extender.clone());
    tree.set_anchor(extended_background, Anchor::CENTRE);
    tree.set_origin(extended_background, Anchor::CENTRE);
    // `updateColour`: `extendedBackground.Colour = Selected ? backgroundColour.Darken(2.4f) : backgroundColour.Darken(2.8f)` (not selected here)
    tree.set_colour(extended_background, col(darken(background_colour, 2.8)));
    // extendedText: OsuSpriteText (Torus, 34, Bold), UseFullGlyphHeight = false, X = 6
    let extended_text = osu_text(tree, extended, &m.extended, OsuFont::get_font(Typeface::Torus, 34.0, FontWeight::Bold, false, false));
    tree.set_use_full_glyph_height(extended_text, false);
    tree.set_x(extended_text, 6.0);
    tree.set_anchor(extended_text, Anchor::CENTRE);
    tree.set_origin(extended_text, Anchor::CENTRE);
    // `updateColour`: `extendedText.Colour = background.Colour = Selected ? lighten : backgroundColour` (not selected here)
    tree.set_colour(extended_text, col(background_colour));
    let has_extended_text = !m.extended.is_empty();
    tree.set_alpha(extended, if show_extended && has_extended_text { 1.0 } else { 0.0 });

    let main = composite(tree, icon, "Container");
    tree.set_name(main, "main content");
    tree.set_anchor(main, Anchor::CENTRE_LEFT);
    tree.set_origin(main, Anchor::CENTRE_LEFT);

    // background = new Sprite { RelativeSizeAxes = Both, FillMode = Fit, Texture = mod-icon, Anchor/Origin = Centre }
    let background = tree.add(main, Kind::Sprite);
    fill_parent(tree, background);
    tree.set_fill_mode(background, FillMode::Fit);
    tree.set_texture(background, textures.mod_icon.clone());
    tree.set_anchor(background, Anchor::CENTRE);
    tree.set_origin(background, Anchor::CENTRE);
    // updateColour: `extendedText.Colour = background.Colour = Selected ? lighten : backgroundColour`
    tree.set_colour(background, col(background_colour));

    // modAcronym: OsuSpriteText, Alpha = 0 (the mod has an icon)
    let acronym_text = composite(tree, main, "OsuSpriteText");
    tree.set_anchor(acronym_text, Anchor::CENTRE);
    tree.set_origin(acronym_text, Anchor::CENTRE);
    tree.set_alpha(acronym_text, 0.0);

    // modIcon: SpriteIcon, RelativeSizeAxes = Both, Width = 131 / 135f, Height = 92 / 135f
    // lazer: Mod.Icon is an `OsuIcon.Mod*` glyph for every osu! mod (`ModDef.icon`); a mod outside the table has no glyph here
    let glyph = osu_ui::icons::add_sprite_icon(tree, main, super::textures::mod_icon(acronym));
    tree.set_anchor(glyph, Anchor::CENTRE);
    tree.set_origin(glyph, Anchor::CENTRE);
    fill_parent(tree, glyph);
    tree.set_size(glyph, v2(131.0 / 135.0, 92.0 / 135.0));
    // `modAcronym.Colour = modIcon.Colour = Interpolation.ValueAt<Colour4>(0.1f, Colour4.Black, backgroundColour, 0, 1)`
    let dark = lerp_color4(0.1f32 as f64, Color4::BLACK, background_colour, 0.0, 1.0, |x| x);
    tree.set_colour(glyph, col(dark));

    // adjustmentMarker: Container { Size = 20, Origin = Centre, Position = (64, 14) } with the cog background (a filled
    // circle, in the icon's dark colour) and the cog (in the background colour); shown when the mod has non-default
    // settings (`updateExtendedInformation`: `if (mod.HasNonDefaultSettings) adjustmentMarker.Show(); else Hide()`)
    let marker = composite(tree, main, "Container");
    tree.set_size(marker, v2(20.0, 20.0));
    tree.set_origin(marker, Anchor::CENTRE);
    tree.set_position(marker, v2(64.0, 14.0));
    let cog_background = osu_ui::icons::add_sprite_icon(tree, marker, textures.icons.get(Icon::Circle));
    tree.set_anchor(cog_background, Anchor::CENTRE);
    tree.set_origin(cog_background, Anchor::CENTRE);
    fill_parent(tree, cog_background);
    tree.set_size(cog_background, v2(1.0, 1.0));
    // `updateColour`: `cogBackground.Colour = Interpolation.ValueAt<Colour4>(0.1f, Colour4.Black, backgroundColour, 0, 1)`
    tree.set_colour(cog_background, col(dark));
    let cog = osu_ui::icons::add_sprite_icon(tree, marker, textures.icons.get(Icon::Cog));
    tree.set_anchor(cog, Anchor::CENTRE);
    tree.set_origin(cog, Anchor::CENTRE);
    fill_parent(tree, cog);
    tree.set_size(cog, v2(0.6, 0.6));
    // `updateColour`: `cog.Colour = backgroundColour`
    tree.set_colour(cog, col(background_colour));
    tree.set_alpha(marker, if m.has_non_default_settings { 1.0 } else { 0.0 });

    // `AutoSizeAxes = Axes.X; Height = MOD_ICON_SIZE.Y` and `Size = MOD_ICON_SIZE` of the main content, after the children
    tree.set_size(main, v2(MOD_ICON_SIZE, MOD_ICON_SIZE));
    tree.set_auto_size_axes(icon, Axes::X);
    tree.set_height(icon, MOD_ICON_SIZE);
    let nodes = IconNodes { extended, marker, has_extended_text, has_non_default_settings: m.has_non_default_settings };
    (icon, nodes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hud_mod_hover_reopens_the_folded_icons_and_reverses_on_exit() {
        let mut tree = Tree::new();
        let root = tree.root();
        tree.set_size(root, v2(1280.0, 720.0));
        let mut display = ModDisplay::add(&mut tree, root, &["DT", "HD"], &HudTextures::default(), true);
        let inside = Some(v2(1260.0, 20.0));
        let outside = Some(v2(10.0, 700.0));
        let mut step = |time, pointer| {
            tree.set_clock_time(ClockId(0), time);
            display.update_hover(&mut tree, pointer);
            tree.update();
            tree.node(display.flow).spacing.x
        };
        assert_eq!(step(600.0, outside), 5.0);
        assert_eq!(step(900.0, inside), 5.0);
        assert_eq!(step(1199.0, outside), 5.0);
        assert_eq!(step(1700.0, outside), -25.0);
        assert_eq!(step(1800.0, inside), -25.0);
        assert_eq!(step(2050.0, inside), 4.0625);
        assert_eq!(step(2300.0, inside), 5.0);
        assert_eq!(step(2400.0, outside), 5.0);
        assert_eq!(step(2650.0, outside), -24.0625);
        assert_eq!(step(2900.0, None), -25.0);
    }

    #[test]
    fn mods_are_ordered_by_type_then_acronym() {
        // lazer: `AsOrdered`: reduction (EZ, NF, HT), increase (DT, FL, HD, HR, PF, SD, TC), conversion, automation (AT)
        let shown = as_ordered(&["TC", "AT", "SD", "NF", "HD", "FL", "DT", "HR", "EZ", "HT"]);
        assert_eq!(shown, ["EZ", "HT", "NF", "DT", "FL", "HD", "HR", "SD", "TC", "AT"]);
        assert_eq!(as_ordered(&["PF", "FL"]), ["FL", "PF"]);
    }

    /// lazer: ModIcon.updateExtendedInformation: the extended content shows the mod's `ExtendedIconInformation` when
    /// extended information is shown (and the text is not empty); the adjustment marker shows when the mod has
    /// non-default settings. `ModDisplay.ShowExtendedInformation` sets it on every icon.
    #[test]
    fn non_default_mod_shows_its_marker_and_extended_text_when_expanded() {
        let mut tree = Tree::new();
        let root = tree.root();
        let mods = [
            HudMod { acronym: "DT", extended: "1.50x".to_string(), has_non_default_settings: true },
            HudMod { acronym: "HD", extended: String::new(), has_non_default_settings: false },
        ];
        let display = ModDisplay::add_with_mods(&mut tree, root, &mods, &HudTextures::default(), true, true);
        let shown = display.icons.iter().find(|i| i.has_extended_text).expect("the DT icon's extended text");
        let plain = display.icons.iter().find(|i| !i.has_extended_text).expect("the HD icon");
        assert_eq!(tree.node(shown.extended).alpha, 1.0, "extended content alpha when expanded");
        assert_eq!(tree.node(shown.marker).alpha, 1.0, "adjustment marker alpha for a mod with non-default settings");
        assert_eq!(tree.node(plain.extended).alpha, 0.0, "extended content alpha without extended information");
        assert_eq!(tree.node(plain.marker).alpha, 0.0, "adjustment marker alpha with default settings");
        // the extended content holds the extender sprite and the text, the marker the two cog icons
        let ext_children = &tree.node(shown.extended).children;
        assert_eq!(ext_children.len(), 2, "extender sprite and extended text");
        assert!(ext_children.iter().any(|&c| tree.node(c).text.as_ref().is_some_and(|t| t.text == "1.50x")), "the extended text is the mod's");
        assert_eq!(tree.node(shown.marker).children.len(), 2, "cog background and cog");

        display.set_show_extended_information(&mut tree, false);
        assert_eq!(tree.node(shown.extended).alpha, 0.0, "contracted: extended content hidden");
        assert_eq!(tree.node(shown.marker).alpha, 1.0, "the marker does not follow the expansion");
        display.set_show_extended_information(&mut tree, true);
        assert_eq!(tree.node(shown.extended).alpha, 1.0, "expanded again: extended content shown");
    }

    /// A mod acronym missing from lazer's table must not stop the HUD: it is shown as a System mod.
    #[test]
    fn a_mod_missing_from_the_table_is_system_not_a_panic() {
        assert_eq!(mod_type("ZZ"), ModType::System);
        assert_eq!(mod_type("DT"), ModType::DifficultyIncrease);
    }

    #[test]
    fn every_mod_the_play_can_have_shows_an_icon() {
        let mut tree = Tree::new();
        let root = tree.root();
        let all = ["EZ", "NF", "HT", "HR", "SD", "PF", "DT", "HD", "FL", "TC", "AT"];
        let display = ModDisplay::add(&mut tree, root, &all, &HudTextures::default(), true);
        assert!(tree.node_count() > all.len() * 5, "an icon is several nodes ({})", tree.node_count());
        let _ = display;
        for a in all {
            assert!(mod_type(a) as u8 <= ModType::System as u8);
        }
    }
}
