//! `ModDisplay` of the HUD's top-right corner and its `ModIcon`s.
//!
//! lazer: osu.Game/Screens/Play/HUD/ModDisplay.cs ModDisplay, osu.Game/Rulesets/UI/ModIcon.cs ModIcon, osu.Game/Screens/Play/HUDOverlay.cs
//! HUDOverlay.LoadComplete (the replay-loaded fade and the expansion mode), osu.Game/Graphics/OsuColour.cs OsuColour.ForModType
//!
//! Shortcuts: the glyph inside the icon (`SpriteIcon` of `OsuIcon.Mod*`) and the acronym text of a mod without an icon are not drawn, the
//! `extended content` (a mod's `ExtendedIconInformation`, e.g. the speed of a rate mod) and the settings marker are not built (both start
//! hidden for the mods listed here that have no extended information, so they are not in the dump); hover expansion is not modelled
//! (`ExpansionMode.ExpandOnHover` stays contracted). Upgrade when the glyph stores exist and the host feeds pointer input.

use super::textures::HudTextures;
use super::util::*;
use osu_ui::colour::lerp_color4;
use osu_ui::*;

/// `ModDisplay.MOD_ICON_SCALE`
pub const MOD_ICON_SCALE: f32 = 0.6;
/// `ModIcon.MOD_ICON_SIZE`
const MOD_ICON_SIZE: f32 = 80.0;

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

/// `Mod.Type` of the osu!standard mods by acronym.
// lazer: osu.Game/Rulesets/Mods/Mod*.cs, osu.Game.Rulesets.Osu/Mods/OsuMod*.cs `Type`
pub fn mod_type(acronym: &str) -> ModType {
    match acronym {
        "AT" | "CN" | "RX" | "AP" | "SO" => ModType::Automation,
        "EZ" | "NF" | "HT" | "DC" => ModType::DifficultyReduction,
        "HR" | "SD" | "PF" | "DT" | "NC" | "HD" | "FL" | "BL" | "ST" | "TC" | "AC" => ModType::DifficultyIncrease,
        "TP" | "DA" | "CL" | "RD" | "MR" | "AL" | "SG" | "DF" | "GR" | "AD" | "BR" => ModType::Conversion,
        "NM" | "SV2" | "TD" => ModType::System,
        "BM" | "BU" | "DP" | "FR" | "MG" | "RP" | "SI" | "TR" | "WG" | "MU" | "NS" | "AS" => ModType::Fun,
        other => todo!("Mod.Type of the mod {other:?}"),
    }
}

/// `Mod.Icon` (an `OsuIcon.Mod*` glyph) of the osu!standard mods the HUD can show by acronym.
// lazer: osu.Game/Rulesets/Mods/Mod*.cs, osu.Game.Rulesets.Osu/Mods/OsuMod*.cs `Icon`
fn mod_glyph(acronym: &str) -> Icon {
    match acronym {
        "AT" => Icon::ModAutoplay,
        "EZ" => Icon::ModEasy,
        "NF" => Icon::ModNoFail,
        "HT" => Icon::ModHalfTime,
        "HR" => Icon::ModHardRock,
        "SD" => Icon::ModSuddenDeath,
        "PF" => Icon::ModPerfect,
        "DT" => Icon::ModDoubleTime,
        "HD" => Icon::ModHidden,
        "FL" => Icon::ModFlashlight,
        "TC" => Icon::ModTraceable,
        other => todo!("Mod.Icon of the mod {other:?}"),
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

/// `ModDisplay`: the flow of icons.
pub struct ModDisplay {
    pub root: NodeId,
    pub flow: NodeId,
}

impl ModDisplay {
    /// `HUDOverlay.CreateModsContainer()` with `Current.Value = mods`, loaded, and the `LoadComplete` calls of `HUDOverlay` on it.
    pub fn add(tree: &mut Tree, parent: NodeId, mods: &[&str], textures: &HudTextures, replay_loaded: bool) -> ModDisplay {
        let root = composite(tree, parent, "ModDisplay");
        tree.set_anchor(root, Anchor::TOP_RIGHT);
        tree.set_origin(root, Anchor::TOP_RIGHT);
        let flow = tree.add(root, Kind::FillFlow);
        tree.set_type_name(flow, "ReverseChildIDFillFlowContainer");
        tree.set_direction(flow, FillDirection::Horizontal);
        tree.set_auto_size_axes(flow, Axes::BOTH);
        tree.set_auto_size_axes(root, Axes::BOTH);

        // `foreach (Mod mod in mods.AsOrdered()) iconsContainer.Add(new ModIcon(mod) { Scale = new Vector2(MOD_ICON_SCALE) })`. The
        // `ReverseChildIDFillFlowContainer` lays its children out last-added first, so they are added in reverse here.
        for acronym in as_ordered(mods).iter().rev() {
            let icon = mod_icon(tree, flow, acronym, textures);
            tree.set_scale(icon, v2(MOD_ICON_SCALE, MOD_ICON_SCALE));
        }

        // ModDisplay.LoadComplete: `updateExpansionMode(0)` with the default ExpandOnHover (not hovered): contract(0)
        tree.apply_op(flow, Op::SpacingTo { spacing: v2(-25.0, -25.0), duration: 0.0, easing: Easing::OutQuint });
        // HUDOverlay.LoadComplete: `ModDisplay.ExpansionMode = AlwaysExpanded` (expand(500)), then 1200 ms later `ExpandOnHover` (contract(500))
        tree.apply_op(flow, Op::SpacingTo { spacing: v2(5.0, -10.0), duration: 500.0, easing: Easing::OutQuint });
        // shortcut: lazer schedules the second change with `Scheduler.AddDelayed(1200)` (run in `Update`); a delayed transform is the
        // same moment to the frame
        let s = tree.delay(flow, 1200.0);
        tree.seq_append_op(s, Op::SpacingTo { spacing: v2(-25.0, -25.0), duration: 500.0, easing: Easing::OutQuint });

        // replayLoaded: `ModDisplay.FadeIn(1000, FADE_EASING)` (a no-op on an alpha of 1); else `ModDisplay.Delay(2000).FadeOut(200)`
        if replay_loaded {
            tree.apply_op(root, Op::FadeIn { duration: 1000.0, easing: super::overlay::FADE_EASING });
        } else {
            let s = tree.delay(root, 2000.0);
            tree.seq_append_op(s, Op::FadeOut { duration: 200.0, easing: Easing::None });
        }
        ModDisplay { root, flow }
    }
}

/// `new ModIcon(mod)`, loaded.
fn mod_icon(tree: &mut Tree, parent: NodeId, acronym: &str, textures: &HudTextures) -> NodeId {
    let background_colour = colour_for_mod_type(mod_type(acronym));
    let icon = composite(tree, parent, "ModIcon");

    // extended content (hidden without `ExtendedIconInformation`)
    let extended = composite(tree, icon, "Container");
    tree.set_name(extended, "extended content");
    tree.set_anchor(extended, Anchor::CENTRE_LEFT);
    tree.set_origin(extended, Anchor::CENTRE_LEFT);
    tree.set_size(extended, v2(116.0, MOD_ICON_SIZE));
    tree.set_x(extended, MOD_ICON_SIZE - 22.0);
    tree.set_alpha(extended, 0.0);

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
    // shortcut: a mod without an `OsuIcon` glyph (the acronym text shows instead in lazer) stops the program (`mod_glyph`); upgrade with
    // a table of the other mods' icons when the HUD can show them
    let glyph = osu_ui::icons::add_sprite_icon(tree, main, super::textures::icon(mod_glyph(acronym)));
    tree.set_anchor(glyph, Anchor::CENTRE);
    tree.set_origin(glyph, Anchor::CENTRE);
    fill_parent(tree, glyph);
    tree.set_size(glyph, v2(131.0 / 135.0, 92.0 / 135.0));
    // `modAcronym.Colour = modIcon.Colour = Interpolation.ValueAt<Colour4>(0.1f, Colour4.Black, backgroundColour, 0, 1)`
    let dark = lerp_color4(0.1f32 as f64, Color4::BLACK, background_colour, 0.0, 1.0, |x| x);
    tree.set_colour(glyph, col(dark));

    // adjustmentMarker: Container { Size = 20, Origin = Centre, Position = (64, 14) }, hidden without non-default settings
    let marker = composite(tree, main, "Container");
    tree.set_size(marker, v2(20.0, 20.0));
    tree.set_origin(marker, Anchor::CENTRE);
    tree.set_position(marker, v2(64.0, 14.0));
    tree.set_alpha(marker, 0.0);

    // `AutoSizeAxes = Axes.X; Height = MOD_ICON_SIZE.Y` and `Size = MOD_ICON_SIZE` of the main content, after the children
    tree.set_size(main, v2(MOD_ICON_SIZE, MOD_ICON_SIZE));
    tree.set_auto_size_axes(icon, Axes::X);
    tree.set_height(icon, MOD_ICON_SIZE);
    icon
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mods_are_ordered_by_type_then_acronym() {
        // lazer: `AsOrdered`: reduction (EZ, NF, HT), increase (DT, FL, HD, HR, PF, SD, TC), conversion, automation (AT)
        let shown = as_ordered(&["TC", "AT", "SD", "NF", "HD", "FL", "DT", "HR", "EZ", "HT"]);
        assert_eq!(shown, ["EZ", "HT", "NF", "DT", "FL", "HD", "HR", "SD", "TC", "AT"]);
        assert_eq!(as_ordered(&["PF", "FL"]), ["FL", "PF"]);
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
            let _ = mod_glyph(a);
        }
    }
}
