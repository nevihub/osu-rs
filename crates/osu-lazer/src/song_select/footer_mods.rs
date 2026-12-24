//! What `FooterButtonMods` shows: the selected mods as a `ModDisplay` of `ModIcon`s (with their extended information and the settings
//! marker), the score multiplier, the unranked badge and the overflow count.
//!
//! lazer: osu.Game/Screens/Select/FooterButtonMods.cs FooterButtonMods (load, updateDisplay, Update), ModCountText, UnrankedBadge
//! lazer: osu.Game/Screens/Play/HUD/ModDisplay.cs ModDisplay (updateDisplay, contract), osu.Game/Rulesets/UI/ModIcon.cs ModIcon
//! lazer: osu.Game/Rulesets/Mods/ModExtensions.cs AsOrdered, ModRateAdjust.cs / ModDifficultyAdjust.cs / OsuModDifficultyAdjust.cs ExtendedIconInformation
//! lazer: osu.Game/Utils/ModUtils.cs FormatScoreMultiplier
//!
//! Hovering the mod display does not expand it, as in lazer (STRONG): the footer sets `ExpansionMode.AlwaysContracted`, and
//! `ModDisplay.expand` returns early in that mode, so `OnHover` changes nothing.
//!
//! Tooltips (`footer_tooltips.rs`): the mod icons' `ModTooltip`, the overflow text's `ModOverflowTooltip` and the unranked badge's text.

use super::footer::{BUTTON_CORNER_RADIUS, BUTTON_WIDTH};
use super::footer_tooltips::{mod_tooltip_provider, overflow_tooltip_provider, SharedProvider};
use super::screen::SHEAR;
use super::ui::*;
use crate::colour::darken;
use crate::mod_select::footer::MapInfo;
use crate::mod_select::model::{score_multiplier, Difficulty, Mod, ModDef, ModType, SettingValue};
use crate::mod_select::parts::for_mod_type;
use osu_ui::colour::lerp_color4;
use osu_ui::icons::{fa, IconStore};
use osu_ui::*;
use std::any::Any;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

/// lazer: FooterButtonMods.BAR_HEIGHT
pub const BAR_HEIGHT: f32 = 30.0;
/// lazer: FooterButtonMods.mod_display_portion
const MOD_DISPLAY_PORTION: f32 = 0.65;
/// lazer: ModDisplay.MOD_ICON_SCALE
const MOD_ICON_SCALE: f32 = 0.6;
/// lazer: ModIcon.MOD_ICON_SIZE
const MOD_ICON_SIZE: f32 = 80.0;
/// lazer: FooterButtonMods.duration, easing
const DURATION: f64 = 240.0;
const EASING: Easing = Easing::OutQuint;

/// The textures the mod icons draw.
#[derive(Clone, Default)]
pub struct ModIconEnv {
    /// `Icons/BeatmapDetails/mod-icon`
    pub background: Option<Texture>,
    /// `Icons/BeatmapDetails/mod-icon-extender`
    pub extender: Option<Texture>,
    /// `FontAwesome.Solid.Circle`
    pub circle: Option<Texture>,
    /// `FontAwesome.Solid.Cog`
    pub cog: Option<Texture>,
    /// the `OsuIcon` of each mod, by `ModDef::index`
    pub glyphs: Rc<Vec<Option<Texture>>>,
    /// the footer's colour provider, which the icons' tooltips read when they are built (`ModIcon`'s resolved `OverlayColourProvider`)
    pub provider: Option<SharedProvider>,
    /// `Online/avatar-guest` of the `resources/large` store: what a `DrawableAvatar` shows with no online user (the leaderboard rows)
    pub avatar_guest: Option<Texture>,
    /// `Flags/__` of the resource store: the `DrawableFlag` of `CountryCode.Unknown` (every offline user)
    pub flag_unknown: Option<Texture>,
}

impl ModIconEnv {
    /// Reads the resources in `assets` (`.assets/lazer` or the extracted resources); a missing file leaves its texture `None`.
    pub fn load(assets: &Path) -> ModIconEnv {
        let mut textures = TextureStore::new(assets, "resources", 2.0);
        let mut store = IconStore::load(assets).ok();
        ModIconEnv {
            background: textures.get("Icons/BeatmapDetails/mod-icon"),
            extender: textures.get("Icons/BeatmapDetails/mod-icon-extender"),
            circle: store.as_mut().and_then(|s| s.solid('\u{f111}')),
            cog: store.as_mut().and_then(|s| s.solid(fa::COG)),
            glyphs: Rc::new(ModDef::all().iter().map(|d| store.as_mut().and_then(|s| s.osu_icon(d.icon))).collect()),
            provider: None,
            avatar_guest: TextureStore::new(assets, "resources/large", 1.0).get("Online/avatar-guest"),
            flag_unknown: textures.get("Flags/__"),
        }
    }
}

/// lazer: ModType (the declaration order, which `AsOrdered` sorts by; the overlay's columns use another order)
fn type_rank(t: ModType) -> u8 {
    match t {
        ModType::DifficultyReduction => 0,
        ModType::DifficultyIncrease => 1,
        ModType::Conversion => 2,
        ModType::Automation => 3,
        ModType::Fun => 4,
        ModType::System => 5,
    }
}

/// lazer: ModExtensions.AsOrdered (`OrderBy(m => m.Type).ThenBy(m => m.Acronym)`, stable; the acronyms compare as ordinal strings)
pub fn as_ordered(mods: &[Mod]) -> Vec<&Mod> {
    let mut v: Vec<&Mod> = mods.iter().collect();
    v.sort_by(|a, b| type_rank(a.def.ty).cmp(&type_rank(b.def.ty)).then_with(|| a.def.acronym.cmp(b.def.acronym)));
    v
}

fn changed(m: &Mod, property: &str) -> bool {
    m.def.settings.iter().zip(&m.values).any(|(s, v)| s.property == property && *v != s.kind.default_value())
}

/// lazer: Mod.Ranked: most mods are ranked only with their default configuration, the rate mods with their default speed
/// lazer: ModDaycore.cs, ModDoubleTime.cs, ModEasy.cs, ModFlashlight.cs, ModHalfTime.cs, ModHardRock.cs, ModHidden.cs, ModNightcore.cs, ModNoFail.cs,
/// OsuModSpunOut.cs, OsuModTouchDevice.cs `Ranked`
pub fn is_ranked(m: &Mod) -> bool {
    match m.def.acronym {
        "DC" | "EZ" | "FL" | "HR" | "HD" | "NC" | "NF" | "SO" | "TD" => m.uses_default_configuration(),
        "DT" | "HT" => !changed(m, "SpeedChange"),
        _ => m.def.ranked,
    }
}

/// `value.ToStandardFormattedString(1)` of a difficulty value: one decimal at most, none when it is whole.
fn standard_format(v: f32) -> String {
    let r = (v as f64 * 10.0).round() / 10.0;
    if r == r.trunc() {
        format!("{}", r as i64)
    } else {
        format!("{r:.1}")
    }
}

/// lazer: Mod.ExtendedIconInformation (ModRateAdjust, OsuModDifficultyAdjust; every other mod has none)
pub fn extended_information(m: &Mod) -> String {
    match m.def.acronym {
        // lazer: ModRateAdjust.ExtendedIconInformation
        "DT" | "NC" | "HT" | "DC" => {
            if changed(m, "SpeedChange") {
                format!("{:.2}x", m.double("SpeedChange"))
            } else {
                String::new()
            }
        }
        // lazer: OsuModDifficultyAdjust.ExtendedIconInformation (the base class contributes OD and HP)
        "DA" => {
            let props = [("CircleSize", "CS"), ("ApproachRate", "AR"), ("OverallDifficulty", "OD"), ("DrainRate", "HP")];
            let n = props.iter().filter(|(p, _)| changed(m, p)).count();
            if n != 1 {
                return String::new();
            }
            for (p, label) in props {
                if changed(m, p)
                    && let Some(SettingValue::Difficulty(Some(v))) = m.setting(p)
                {
                    return format!("{label}{}", standard_format(v));
                }
            }
            String::new()
        }
        _ => String::new(),
    }
}

/// lazer: ModUtils.FormatScoreMultiplier: values away from 1.00x round away from it, to two decimals
pub fn format_score_multiplier(mut m: f64) -> String {
    // Math.Round(x, 4) rounds half to even; the values here are products of a few two-decimal factors
    let round4 = |x: f64| (x * 10000.0).round_ties_even() / 10000.0;
    m = if m > 1.0 { (round4(m * 100.0)).ceil() / 100.0 } else { (round4(m * 100.0)).floor() / 100.0 };
    format!("{m:.2}x")
}

/// `new ModIcon(mod)` (extended information shown when `show_extended`), loaded.
pub fn add_mod_icon(tree: &mut Tree, parent: NodeId, m: &Mod, env: &ModIconEnv, show_extended: bool) -> NodeId {
    let background_colour = for_mod_type(m.def.ty);
    let icon = named(tree, parent, "ModIcon");
    tree.set_auto_size_axes(icon, Axes::X);
    tree.set_height(icon, MOD_ICON_SIZE);

    let extended_info = extended_information(m);
    let extended = tree.add(icon, Kind::Container);
    tree.set_name(extended, "extended content");
    tree.set_anchor(extended, Anchor::CENTRE_LEFT);
    tree.set_origin(extended, Anchor::CENTRE_LEFT);
    tree.set_size(extended, v2(116.0, MOD_ICON_SIZE));
    tree.set_x(extended, MOD_ICON_SIZE - 22.0);
    let extended_background = tree.add(extended, Kind::Sprite);
    tree.set_relative_size_axes(extended_background, Axes::BOTH);
    tree.set_size(extended_background, v2(1.0, 1.0));
    tree.set_fill_mode(extended_background, FillMode::Fit);
    tree.set_texture(extended_background, env.extender.clone());
    tree.set_anchor(extended_background, Anchor::CENTRE);
    tree.set_origin(extended_background, Anchor::CENTRE);
    tree.set_colour(extended_background, ColourInfo::from_color4(darken(background_colour, 2.8)));
    // OsuFont.Default.With(size: 34, weight: Bold)
    let extended_text = text(tree, extended, &extended_info, font(Typeface::Torus, 34.0, FontWeight::Bold));
    tree.set_use_full_glyph_height(extended_text, false);
    tree.set_x(extended_text, 6.0);
    tree.set_anchor(extended_text, Anchor::CENTRE);
    tree.set_origin(extended_text, Anchor::CENTRE);
    tree.set_colour(extended_text, ColourInfo::from_color4(background_colour));
    tree.set_alpha(extended, if show_extended && !extended_info.is_empty() { 1.0 } else { 0.0 });

    let main = tree.add(icon, Kind::Container);
    tree.set_name(main, "main content");
    tree.set_anchor(main, Anchor::CENTRE_LEFT);
    tree.set_origin(main, Anchor::CENTRE_LEFT);
    tree.set_size(main, v2(MOD_ICON_SIZE, MOD_ICON_SIZE));
    let background = tree.add(main, Kind::Sprite);
    tree.set_relative_size_axes(background, Axes::BOTH);
    tree.set_size(background, v2(1.0, 1.0));
    tree.set_fill_mode(background, FillMode::Fit);
    tree.set_texture(background, env.background.clone());
    tree.set_anchor(background, Anchor::CENTRE);
    tree.set_origin(background, Anchor::CENTRE);
    tree.set_colour(background, ColourInfo::from_color4(background_colour));

    // the icon colour: `Interpolation.ValueAt<Colour4>(0.1f, Colour4.Black, backgroundColour, 0, 1)`
    let dark = lerp_color4(0.1f32 as f64, Color4::BLACK, background_colour, 0.0, 1.0, |x| x);
    // every mod of the table has an `OsuIcon`; without one lazer shows the acronym (alpha 1) and hides the icon
    let acronym = text(tree, main, m.def.acronym, font(Typeface::Venera, 22.0, FontWeight::Black));
    tree.set_use_full_glyph_height(acronym, false);
    tree.set_anchor(acronym, Anchor::CENTRE);
    tree.set_origin(acronym, Anchor::CENTRE);
    tree.set_alpha(acronym, 0.0);
    tree.set_colour(acronym, ColourInfo::from_color4(dark));
    let glyph = osu_ui::icons::add_sprite_icon(tree, main, env.glyphs.get(m.def.index()).cloned().flatten());
    tree.set_anchor(glyph, Anchor::CENTRE);
    tree.set_origin(glyph, Anchor::CENTRE);
    tree.set_relative_size_axes(glyph, Axes::BOTH);
    tree.set_size(glyph, v2(131.0 / 135.0, 92.0 / 135.0));
    tree.set_colour(glyph, ColourInfo::from_color4(dark));

    // adjustmentMarker: shown when the mod has settings that are not at their default
    let marker = tree.add(main, Kind::Container);
    tree.set_size(marker, v2(20.0, 20.0));
    tree.set_origin(marker, Anchor::CENTRE);
    tree.set_position(marker, v2(64.0, 14.0));
    let cog_background = osu_ui::icons::add_sprite_icon(tree, marker, env.circle.clone());
    tree.set_anchor(cog_background, Anchor::CENTRE);
    tree.set_origin(cog_background, Anchor::CENTRE);
    tree.set_relative_size_axes(cog_background, Axes::BOTH);
    tree.set_size(cog_background, v2(1.0, 1.0));
    tree.set_colour(cog_background, ColourInfo::from_color4(dark));
    let cog = osu_ui::icons::add_sprite_icon(tree, marker, env.cog.clone());
    tree.set_anchor(cog, Anchor::CENTRE);
    tree.set_origin(cog, Anchor::CENTRE);
    tree.set_relative_size_axes(cog, Axes::BOTH);
    tree.set_size(cog, v2(0.6, 0.6));
    tree.set_colour(cog, ColourInfo::from_color4(background_colour));
    tree.set_alpha(marker, if m.uses_default_configuration() { 0.0 } else { 1.0 });
    icon
}

/// `ModDisplay`: the flow of icons in the footer and mod tooltips.
pub struct ModDisplay {
    pub root: NodeId,
    pub flow: NodeId,
    env: ModIconEnv,
}

impl ModDisplay {
    /// `new ModDisplay(showExtendedInformation: true)`, loaded and showing `mods`.
    pub fn new(tree: &mut Tree, parent: NodeId, env: ModIconEnv, mods: &[Mod]) -> ModDisplay {
        Self::with_spacing(tree, parent, env, mods, v2(-25.0, -25.0))
    }

    /// lazer: ModDisplay.cs ModDisplay.expand, ExpansionMode.AlwaysExpanded
    pub(crate) fn expanded(tree: &mut Tree, parent: NodeId, env: ModIconEnv) -> ModDisplay {
        Self::with_spacing(tree, parent, env, &[], v2(5.0, -10.0))
    }

    fn with_spacing(tree: &mut Tree, parent: NodeId, env: ModIconEnv, mods: &[Mod], spacing: Vec2) -> ModDisplay {
        let root = named(tree, parent, "ModDisplay");
        tree.set_auto_size_axes(root, Axes::BOTH);
        let flow = tree.add(root, Kind::FillFlow);
        tree.set_type_name(flow, "ReverseChildIDFillFlowContainer");
        tree.set_direction(flow, FillDirection::Horizontal);
        tree.set_auto_size_axes(flow, Axes::BOTH);
        let d = ModDisplay { root, flow, env };
        d.set_mods(tree, mods);
        // ModDisplay.LoadComplete: `updateExpansionMode(0)`
        tree.apply_op(flow, Op::SpacingTo { spacing, duration: 0.0, easing: Easing::OutQuint });
        d
    }

    /// `updateDisplay`: `iconsContainer.Clear()`, then an icon per mod of `mods.AsOrdered()`. The `ReverseChildIDFillFlowContainer` lays its
    /// children out in the order they were added, and lists them the other way round (its `Compare` sorts by reversed `ChildID`): the later
    /// a child was added the earlier it comes in the list, which a depth of its index gives (a higher depth sorts first).
    pub fn set_mods(&self, tree: &mut Tree, mods: &[Mod]) {
        let old = tree.node(self.flow).children.clone();
        for c in old {
            tree.remove(c);
        }
        for (i, m) in as_ordered(mods).into_iter().enumerate() {
            let icon = add_mod_icon(tree, self.flow, m, &self.env, true);
            tree.set_scale(icon, v2(MOD_ICON_SCALE, MOD_ICON_SCALE));
            tree.change_child_depth(icon, i as f32);
            // lazer: ModIcon (`IHasCustomTooltip<Mod>`, `showTooltip` true by default)
            tree.set_tooltip(icon, Some(mod_tooltip_provider(m, self.env.provider.clone())));
        }
    }
}

/// The nodes `FooterButtonMods.load` adds to the button.
pub struct ModsDisplayNodes {
    button: NodeId,
    unranked_badge: NodeId,
    display_bar: NodeId,
    display: ModDisplay,
    multiplier_text: NodeId,
    mod_container: NodeId,
    overflow: NodeId,
    /// the box and the text of `ModCountText`: its `LoadComplete` adds them, which only runs once the bar has been updated (shown)
    overflow_text: Option<NodeId>,
    /// the footer's provider, read when a part is built (not copied at build time: `ScreenFooter.updateColourScheme` changes its hue)
    provider: SharedProvider,
    /// the content of `ModCountText`'s tooltip (`TooltipContent => Mods.Value`): a new list object whenever the mods change
    overflow_mods: Rc<RefCell<Rc<dyn Any>>>,
    /// `ModCountText` is shown (a `VisibilityContainer`, hidden at the start)
    overflow_visible: bool,
    mods: Vec<Mod>,
    map: MapInfo,
    /// the display has not been applied since the last change (it waits for the first layout: the badge's width is read)
    pending: Option<bool>,
}

impl ModsDisplayNodes {
    /// The part of `FooterButtonMods.load` after the base class: the unranked badge and the bar with the multiplier and the mods.
    /// `content` is the button's `Content` (the badge and the bar go in before the sheared content: `Depth = float.MaxValue`).
    pub fn build(tree: &mut Tree, input: &mut InputManager, button: NodeId, content: NodeId, provider: SharedProvider, env: ModIconEnv) -> ModsDisplayNodes {
        let shear = SHEAR;
        // UnrankedBadge
        let badge = named(tree, content, "UnrankedBadge");
        tree.set_margin(badge, MarginPadding { left: BUTTON_WIDTH + 5.0, ..MarginPadding::default() });
        tree.set_y(badge, -5.0);
        tree.set_origin(badge, Anchor::BOTTOM_LEFT);
        tree.set_shear(badge, shear);
        tree.set_corner_radius(badge, BUTTON_CORNER_RADIUS);
        tree.set_auto_size_axes(badge, Axes::X);
        tree.set_height(badge, BAR_HEIGHT);
        tree.set_masking(badge, true);
        tree.set_border_colour(badge, ColourInfo::from_color4(Color4::WHITE));
        tree.set_border_thickness(badge, 2.0);
        let badge_box = fill_box(tree, badge);
        tree.set_colour(badge_box, ColourInfo::from_color4(hex_colour("ebc247")));
        let badge_text = text(tree, badge, "UNRANKED", font(Typeface::Torus, 14.0, FontWeight::Bold));
        tree.set_anchor(badge_text, Anchor::CENTRE);
        tree.set_origin(badge_text, Anchor::CENTRE);
        tree.set_shear(badge_text, v2(-shear.x, 0.0));
        tree.set_margin(badge_text, MarginPadding { left: 15.0, right: 15.0, ..MarginPadding::default() });
        tree.set_use_full_glyph_height(badge_text, false);
        tree.set_colour(badge_text, ColourInfo::from_color4(Color4::BLACK));
        block_input(tree, input, badge);
        // lazer: UnrankedBadge.TooltipText (ModSelectOverlayStrings.UnrankedExplanation)
        tree.set_tooltip_text(badge, "Performance points will not be granted due to active mods.");

        // modDisplayBar
        let bar = named(tree, content, "InputBlockingContainer");
        tree.set_y(bar, -5.0);
        tree.set_origin(bar, Anchor::BOTTOM_LEFT);
        tree.set_shear(bar, shear);
        tree.set_corner_radius(bar, BUTTON_CORNER_RADIUS);
        tree.set_size(bar, v2(BUTTON_WIDTH, BAR_HEIGHT));
        tree.set_masking(bar, true);
        tree.set_edge_effect(bar, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 4.0, roundness: 0.0, offset: v2(0.0, 2.0), colour: black_a(0.25), hollow: false });
        block_input(tree, input, bar);
        let bar_box = fill_box(tree, bar);
        tree.set_colour(bar_box, ColourInfo::from_color4(provider.get().background4()));
        let multiplier_holder = tree.add(bar, Kind::Container);
        tree.set_anchor(multiplier_holder, Anchor::CENTRE_RIGHT);
        tree.set_origin(multiplier_holder, Anchor::CENTRE_RIGHT);
        tree.set_relative_size_axes(multiplier_holder, Axes::BOTH);
        tree.set_width(multiplier_holder, 1.0 - MOD_DISPLAY_PORTION);
        tree.set_height(multiplier_holder, 1.0);
        tree.set_masking(multiplier_holder, true);
        let multiplier_text = text(tree, multiplier_holder, "", font(Typeface::Torus, 14.0, FontWeight::Bold));
        tree.set_anchor(multiplier_text, Anchor::CENTRE);
        tree.set_origin(multiplier_text, Anchor::CENTRE);
        tree.set_shear(multiplier_text, v2(-shear.x, 0.0));
        tree.set_use_full_glyph_height(multiplier_text, false);
        let mod_container = tree.add(bar, Kind::Container);
        tree.set_corner_radius(mod_container, BUTTON_CORNER_RADIUS);
        tree.set_relative_size_axes(mod_container, Axes::BOTH);
        tree.set_width(mod_container, MOD_DISPLAY_PORTION);
        tree.set_height(mod_container, 1.0);
        tree.set_masking(mod_container, true);
        let container_box = fill_box(tree, mod_container);
        tree.set_colour(container_box, ColourInfo::from_color4(provider.get().background3()));
        let display = ModDisplay::new(tree, mod_container, env.clone(), &[]);
        tree.set_anchor(display.root, Anchor::CENTRE);
        tree.set_origin(display.root, Anchor::CENTRE);
        tree.set_shear(display.root, v2(-shear.x, 0.0));
        tree.set_scale(display.root, v2(0.5, 0.5));
        // ModCountText: a `VisibilityContainer`, hidden until `Show()`
        let overflow = named(tree, mod_container, "ModCountText");
        tree.set_relative_size_axes(overflow, Axes::BOTH);
        tree.set_width(overflow, 1.0);
        tree.set_height(overflow, 1.0);
        tree.set_alpha(overflow, 0.0);
        // lazer: ModCountText (`IHasCustomTooltip<IReadOnlyList<Mod>>`)
        let overflow_mods: Rc<RefCell<Rc<dyn Any>>> = Rc::new(RefCell::new(Rc::new(Vec::<Mod>::new())));
        tree.set_tooltip(overflow, Some(overflow_tooltip_provider(overflow_mods.clone(), provider.clone(), env.clone())));
        tree.set_alpha(display.root, 0.0);
        tree.set_alpha(bar, 0.0);
        tree.set_alpha(badge, 0.0);

        // `Depth = float.MaxValue`: behind the button's own content
        tree.change_child_depth(badge, f32::MAX);
        tree.change_child_depth(bar, f32::MAX);
        let map = MapInfo { stars: 0.0, bpm: 0.0, cs: 5.0, ar: 5.0, od: 5.0, hp: 5.0 };
        ModsDisplayNodes {
            button,
            unranked_badge: badge,
            display_bar: bar,
            display,
            multiplier_text,
            mod_container,
            overflow,
            overflow_text: None,
            provider,
            overflow_mods,
            overflow_visible: false,
            mods: Vec::new(),
            map,
            pending: Some(true),
        }
    }

    /// `Mods` or the beatmap changed: `updateDisplay` runs at the next `update`.
    pub fn set_state(&mut self, mods: &[Mod], map: MapInfo, instant: bool) {
        if self.mods != mods {
            *self.overflow_mods.borrow_mut() = Rc::new(mods.to_vec());
        }
        self.mods = mods.to_vec();
        self.map = map;
        self.pending = Some(self.pending.unwrap_or(false) || instant);
    }

    /// `ScreenFooterButton.LoadComplete` has run (its `FinishTransforms(true)`): transforms added now are not cut short.
    pub fn loaded(&self) -> bool {
        self.pending != Some(true)
    }

    /// `FooterButtonMods.Update`, and `updateDisplay` once the layout has given the badge its width.
    pub fn update(&mut self, tree: &mut Tree) {
        if self.pending.is_some() {
            // `unrankedBadge.DrawWidth` of a badge that is not shown (alpha 0, not updated) computes its auto size when it is read
            tree.read_size(self.unranked_badge);
        }
        if let Some(instant) = self.pending
            && tree.draw_size(self.unranked_badge).x > 0.0
        {
            self.pending = None;
            self.update_display(tree);
            if instant {
                // LoadComplete: `FinishTransforms(true)`
                finish_subtree(tree, self.button);
            }
        }
        if self.mods.is_empty() {
            return;
        }
        let shown = tree.draw_size(self.display.root).x * 0.5 > tree.draw_size(self.mod_container).x;
        if shown != self.overflow_visible {
            self.overflow_visible = shown;
            // ModCountText.PopIn / PopOut
            let op = if shown { Op::FadeIn { duration: 300.0, easing: Easing::OutExpo } } else { Op::FadeOut { duration: 300.0, easing: Easing::OutExpo } };
            tree.apply_op(self.overflow, op);
        }
    }

    /// lazer: FooterButtonMods.updateDisplay
    fn update_display(&mut self, tree: &mut Tree) {
        let (bar, badge, display, overflow, button) = (self.display_bar, self.unranked_badge, self.display.root, self.overflow, self.button);
        if self.mods.is_empty() {
            tree.apply_op(bar, Op::MoveToY { y: 20.0, duration: DURATION, easing: EASING });
            tree.apply_op(bar, Op::FadeOut { duration: DURATION, easing: EASING });
            tree.apply_op(display, Op::FadeOut { duration: DURATION, easing: EASING });
            tree.apply_op(overflow, Op::FadeOut { duration: DURATION, easing: EASING });
            self.overflow_visible = false;

            tree.apply_op(badge, Op::MoveToY { y: 20.0, duration: DURATION, easing: EASING });
            tree.apply_op(badge, Op::FadeOut { duration: DURATION, easing: EASING });

            // add delay to let unranked indicator hide first before resizing the button back to its original width.
            let s = tree.delay(button, DURATION);
            tree.seq_append_op(s, Op::ResizeWidthTo { width: BUTTON_WIDTH, duration: DURATION, easing: EASING });
        } else {
            let badge_width = tree.draw_size(badge).x;
            if self.mods.iter().any(|m| !is_ranked(m)) {
                tree.apply_op(badge, Op::MoveToX { x: 0.0, duration: DURATION, easing: EASING });
                tree.apply_op(badge, Op::FadeIn { duration: DURATION, easing: EASING });
                tree.apply_op(button, Op::ResizeWidthTo { width: BUTTON_WIDTH + 5.0 + badge_width, duration: DURATION, easing: EASING });
            } else {
                tree.apply_op(badge, Op::MoveToX { x: -badge_width, duration: DURATION, easing: EASING });
                tree.apply_op(badge, Op::FadeOut { duration: DURATION, easing: EASING });
                tree.apply_op(button, Op::ResizeWidthTo { width: BUTTON_WIDTH, duration: DURATION, easing: EASING });
            }
            tree.apply_op(bar, Op::MoveToY { y: -5.0, duration: DURATION, easing: Easing::OutQuint });
            tree.apply_op(badge, Op::MoveToY { y: -5.0, duration: DURATION, easing: EASING });
            tree.apply_op(bar, Op::FadeIn { duration: DURATION, easing: EASING });
            tree.apply_op(display, Op::FadeIn { duration: DURATION, easing: EASING });
        }
        self.display.set_mods(tree, &self.mods);
        if !self.mods.is_empty() {
            let overflow_text = *self.overflow_text.get_or_insert_with(|| {
                let overflow_box = fill_box(tree, overflow);
                // ModCountText.LoadComplete: `colourProvider.Background3` of the hue the footer has now
                tree.set_colour(overflow_box, ColourInfo::from_color4(self.provider.get().background3()));
                tree.set_alpha(overflow_box, 0.8);
                let t = text(tree, overflow, "", font(Typeface::Torus, 14.0, FontWeight::Bold));
                tree.set_anchor(t, Anchor::CENTRE);
                tree.set_origin(t, Anchor::CENTRE);
                tree.set_shear(t, v2(-SHEAR.x, 0.0));
                t
            });
            tree.set_text(overflow_text, &format!("{} MODS", self.mods.len()));
        }

        let difficulty = Difficulty { circle_size: self.map.cs, drain_rate: self.map.hp, overall_difficulty: self.map.od, approach_rate: self.map.ar };
        let multiplier = score_multiplier(&self.mods, &difficulty);
        tree.set_text(self.multiplier_text, &format_score_multiplier(multiplier));
        let colour = if multiplier > 1.0 {
            hex_colour("ff6666")
        } else if multiplier < 1.0 {
            hex_colour("b2ff66")
        } else {
            Color4::WHITE
        };
        tree.apply_op(self.multiplier_text, Op::FadeColour { colour: ColourInfo::from_color4(colour), duration: DURATION, easing: EASING });
    }
}

/// `InputBlockingContainer`: takes the pointer so that nothing under it sees it.
fn block_input(tree: &mut Tree, input: &mut InputManager, node: NodeId) {
    tree.set_input(node, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    input.set_handler(
        node,
        Box::new(|_tree, _ctx, ev| matches!(ev.kind, EventKind::Hover | EventKind::MouseDown { .. } | EventKind::MouseUp { .. } | EventKind::Click { .. } | EventKind::Scroll { .. })),
    );
}

/// `FinishTransforms(true)`: every transform of the node and its descendants runs to its end.
fn finish_subtree(tree: &mut Tree, node: NodeId) {
    tree.finish_transforms(node, None);
    let children = tree.node(node).children.clone();
    for c in children {
        finish_subtree(tree, c);
    }
}
