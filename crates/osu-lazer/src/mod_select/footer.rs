//! `ModSelectFooterContent`: the deselect button, the ranking information (ranked label, score multiplier) and the beatmap attributes
//! (star rating, BPM, CS / AR / OD / HP with the mods applied). Also the `ScreenFooter` shell the headless slice puts it in.
//!
//! lazer: osu.Game/Overlays/Mods/ModSelectFooterContent.cs, DeselectAllModsButton.cs, RankingInformationDisplay.cs, BeatmapAttributesDisplay.cs,
//! ModFooterInformationDisplay.cs, VerticalAttributeDisplay.cs, osu.Game/Graphics/UserInterface/ShearedButton.cs,
//! osu.Game/Screens/Footer/ScreenFooter.cs, osu.Game.Rulesets.Osu/OsuRuleset.cs GetBeatmapAttributesForDisplay
//!
//! The score multiplier, BPM and four attribute values are `RollingCounter`s (250 ms, `OutQuad`) that roll to each new value. The star rating is the
//! map's own: lazer's `BeatmapAttributesDisplay` asks `GetBindableDifficulty(BeatmapInfo.Value, ...)` without the mods (STRONG).
//!
//! shortcut: the footer is always laid out horizontally; lazer's `DisplaysStackedVertically` (the attributes beside the
//! buttons, `ModSelectFooterContent.cs` Update) is not modelled, so a narrow window does not stack them vertically.

use super::attributes::{beatmap_attributes, format_attribute, AttributeTooltipSource};
use super::model::*;
use super::overlay::{ModSelectEnv, GREEN};
use super::parts::*;
use crate::colour::{darken, from_hex};
use crate::hud::util::{round_half_even, Rolling};
use crate::hover::{add_hover_sounds, HoverSampleSet};
use crate::song_select::star::{StarRatingDisplay, StarRatingDisplaySize};
use crate::song_select::ui::*;
use osu_ui::*;
use std::cell::Cell;
use std::rc::Rc;

/// The map the attributes are shown for (lazer: `IBeatmapInfo`: difficulty, star rating, BPM).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapInfo {
    pub stars: f64,
    pub bpm: f64,
    pub cs: f32,
    pub ar: f32,
    pub od: f32,
    pub hp: f32,
}

/// lazer: `ModUtils.FormatScoreMultiplier`
pub fn format_multiplier(m: f64) -> String {
    crate::song_select::footer_mods::format_score_multiplier(m)
}

/// `RollingDuration` of the footer's counters.
const ROLLING_DURATION: f64 = 250.0;

struct AttributeDisplay {
    root: NodeId,
    /// `VerticalAttributeDisplay.TooltipContent`
    tooltip: AttributeTooltipSource,
    label: NodeId,
    /// the `EffectCounter` node: `VerticalAttributeDisplay.updateTextColor` colours it (`counter.Colour`), not its text
    counter: NodeId,
    value: NodeId,
    /// `EffectCounter` (`RollingCounter<double>`, `RollingDuration` 250, `OutQuad`)
    rolling: Rolling,
}

pub struct ModFooter {
    pub root: NodeId,
    deselect: NodeId,
    deselect_content: NodeId,
    deselect_bg_layer: NodeId,
    deselect_bg: NodeId,
    deselect_label: NodeId,
    deselect_flash: NodeId,
    deselect_hovered: Rc<Cell<bool>>,
    pub deselect_clicked: Rc<Cell<bool>>,
    deselect_enabled: Option<bool>,
    deselect_hover_shown: bool,
    counter: NodeId,
    multiplier: NodeId,
    multiplier_roll: Rolling,
    ranked_text: NodeId,
    front_background: NodeId,
    flash_layer: NodeId,
    star: StarRatingDisplay,
    bpm: NodeId,
    /// `BPMDisplay` (`RollingCounter<int>`, `RollingDuration` 250, `OutQuad`)
    bpm_rolling: Rolling,
    right_content: NodeId,
    attributes: Vec<AttributeDisplay>,
    ranked: Option<bool>,
    multiplier_end: Option<f64>,
    provider: super::super::song_select::theme::OverlayColourProvider,
}

fn rel(tree: &mut Tree, n: NodeId, axes: Axes) -> NodeId {
    tree.set_relative_size_axes(n, axes);
    if axes.has(Axes::X) {
        tree.set_width(n, 1.0);
    }
    if axes.has(Axes::Y) {
        tree.set_height(n, 1.0);
    }
    n
}

fn at(tree: &mut Tree, n: NodeId, a: Anchor) -> NodeId {
    tree.set_anchor(n, a);
    tree.set_origin(n, a);
    n
}

fn col(c: Color4) -> ColourInfo {
    ColourInfo::from_color4(c)
}

impl ModFooter {
    /// `new ModSelectFooterContent` under `parent` (the footer's overlay-provided content), with `map` and no mods selected.
    pub fn new(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &ModSelectEnv, map: &MapInfo) -> ModFooter {
        let p = GREEN;
        let root = named(tree, parent, "ModSelectFooterContent");
        rel(tree, root, Axes::BOTH);
        // buttonFlow
        let button_flow = tree.add(root, Kind::FillFlow);
        tree.set_relative_size_axes(button_flow, Axes::X);
        tree.set_width(button_flow, 1.0);
        tree.set_auto_size_axes(button_flow, Axes::Y);
        tree.set_direction(button_flow, FillDirection::Horizontal);
        at(tree, button_flow, Anchor::BOTTOM_LEFT);
        tree.set_padding(button_flow, pad(0.0, 20.0, 0.0, 20.0));
        tree.set_spacing(button_flow, v2(10.0, 10.0));
        // DeselectAllModsButton (a ShearedButton, 200 wide): disabled until a mod is selected
        let deselect = named(tree, button_flow, "DeselectAllModsButton");
        tree.set_size(deselect, v2(200.0, 50.0));
        tree.set_shear(deselect, v2(SHEAR, 0.0));
        add_hover_sounds(tree, input, deselect, HoverSampleSet::Default, true, env.parts.playback.clone(), Rc::new(Cell::new(true)));
        let content = tree.add(deselect, Kind::Container);
        rel(tree, content, Axes::BOTH);
        at(tree, content, Anchor::CENTRE);
        tree.set_corner_radius(content, 7.0);
        tree.set_masking(content, true);
        let layer = tree.add(content, Kind::Container);
        rel(tree, layer, Axes::BOTH);
        tree.set_corner_radius(layer, 7.0);
        tree.set_masking(layer, true);
        tree.set_border_thickness(layer, 2.0);
        let bg = fill_box(tree, layer);
        let button_content = tree.add(content, Kind::Container);
        at(tree, button_content, Anchor::CENTRE);
        tree.set_auto_size_axes(button_content, Axes::BOTH);
        tree.set_shear(button_content, v2(-SHEAR, 0.0));
        let label = text(tree, button_content, "Deselect All", font(Typeface::TorusAlternate, 17.0, FontWeight::Regular));
        tree.set_margin(label, MarginPadding { left: 15.0, right: 15.0, ..MarginPadding::ZERO });
        let flash = fill_box(tree, content);
        tree.set_colour(flash, col(white_a(0.9)));
        tree.set_blending(flash, BlendingParameters::ADDITIVE);
        tree.set_alpha(flash, 0.0);
        let hovered = Rc::new(Cell::new(false));
        let clicked = Rc::new(Cell::new(false));
        tree.set_input(deselect, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        {
            let (h, c) = (hovered.clone(), clicked.clone());
            input.set_handler(
                deselect,
                Box::new(move |tree, _ctx, ev| match &ev.kind {
                    EventKind::Hover => {
                        h.set(true);
                        true
                    }
                    EventKind::HoverLost => {
                        h.set(false);
                        false
                    }
                    EventKind::MouseDown { .. } => {
                        tree.apply_op(content, Op::ScaleTo { scale: v2(0.9, 0.9), duration: 2000.0, easing: Easing::OutQuint });
                        true
                    }
                    EventKind::MouseUp { .. } => {
                        tree.apply_op(content, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 1000.0, easing: Easing::OutElastic });
                        false
                    }
                    EventKind::Click { .. } => {
                        c.set(true);
                        true
                    }
                    _ => false,
                }),
            );
        }
        // contentFlow
        let content_flow = tree.add(root, Kind::FillFlow);
        tree.set_auto_size_axes(content_flow, Axes::BOTH);
        tree.set_direction(content_flow, FillDirection::Horizontal);
        at(tree, content_flow, Anchor::BOTTOM_RIGHT);
        tree.set_spacing(content_flow, v2(30.0, 10.0));
        // RankingInformationDisplay
        let (ranking, ranking_parts) = information_display(tree, content_flow, "RankingInformationDisplay", p);
        let ranked_holder = tree.add(ranking_parts.left, Kind::Container);
        tree.set_width(ranked_holder, 50.0);
        tree.set_relative_size_axes(ranked_holder, Axes::Y);
        tree.set_height(ranked_holder, 1.0);
        tree.set_margin(ranked_holder, MarginPadding::all(10.0));
        at(tree, ranked_holder, Anchor::CENTRE);
        let ranked_text = text(tree, ranked_holder, "Ranked", font(Typeface::Torus, 17.0, FontWeight::SemiBold));
        tree.set_type_name(ranked_text, "TextWithTooltip");
        at(tree, ranked_text, Anchor::CENTRE);
        tree.set_shear(ranked_text, v2(-SHEAR, 0.0));
        let mult_holder = tree.add(ranking_parts.right, Kind::Container);
        tree.set_width(mult_holder, 40.0);
        tree.set_relative_size_axes(mult_holder, Axes::Y);
        tree.set_height(mult_holder, 1.0);
        tree.set_margin(mult_holder, MarginPadding::all(10.0));
        at(tree, mult_holder, Anchor::CENTRE);
        let counter = tree.add(mult_holder, Kind::Container);
        tree.set_type_name(counter, "EffectCounter");
        // lazer: RankingInformationDisplay.EffectCounter.TooltipText (ModSelectOverlayStrings.ScoreMultiplier)
        tree.set_tooltip_text(counter, "Score Multiplier");
        tree.set_auto_size_axes(counter, Axes::BOTH);
        at(tree, counter, Anchor::CENTRE);
        tree.set_shear(counter, v2(-SHEAR, 0.0));
        let multiplier = text(tree, counter, "1.00x", font(Typeface::Torus, 17.0, FontWeight::SemiBold));
        at(tree, multiplier, Anchor::CENTRE);
        // the flash layer
        let flash_holder = tree.add(ranking, Kind::Container);
        rel(tree, flash_holder, Axes::BOTH);
        tree.set_shear(flash_holder, v2(SHEAR, 0.0));
        tree.set_corner_radius(flash_holder, 7.0);
        tree.set_masking(flash_holder, true);
        let flash_layer = fill_box(tree, flash_holder);
        tree.set_blending(flash_layer, BlendingParameters::ADDITIVE);
        tree.set_alpha(flash_layer, 0.0);
        // BeatmapAttributesDisplay
        let (attrs, attrs_parts) = information_display(tree, content_flow, "BeatmapAttributesDisplay", p);
        let star = StarRatingDisplay::new(tree, attrs_parts.left, &env.glyphs, &env.parts.circulars, StarRatingDisplaySize::Regular, true);
        at(tree, star.root, Anchor::CENTRE_LEFT);
        tree.set_shear(star.root, v2(-SHEAR, 0.0));
        let bpm_holder = tree.add(attrs_parts.left, Kind::Container);
        tree.set_type_name(bpm_holder, "BPMDisplay");
        at(tree, bpm_holder, Anchor::CENTRE_LEFT);
        tree.set_shear(bpm_holder, v2(-SHEAR, 0.0));
        tree.set_auto_size_axes(bpm_holder, Axes::Y);
        tree.set_width(bpm_holder, 75.0);
        let bpm = text(tree, bpm_holder, "0 BPM", font(Typeface::Torus, 20.0, FontWeight::SemiBold));
        at(tree, bpm, Anchor::CENTRE_RIGHT);
        tree.set_use_full_glyph_height(bpm, false);
        let mut attributes = Vec::new();
        for _ in 0..4 {
            let d = tree.add(attrs_parts.right, Kind::Container);
            tree.set_type_name(d, "VerticalAttributeDisplay");
            tree.set_auto_size_axes(d, Axes::X);
            tree.set_relative_size_axes(d, Axes::Y);
            tree.set_height(d, 1.0);
            at(tree, d, Anchor::CENTRE_LEFT);
            tree.set_shear(d, v2(-SHEAR, 0.0));
            let f = tree.add(d, Kind::FillFlow);
            at(tree, f, Anchor::CENTRE_LEFT);
            tree.set_relative_size_axes(f, Axes::Y);
            tree.set_height(f, 1.0);
            tree.set_width(f, 42.0);
            tree.set_direction(f, FillDirection::Vertical);
            let label = text(tree, f, "", font(Typeface::Torus, 20.0, FontWeight::Bold));
            at(tree, label, Anchor::CENTRE);
            let c = tree.add(f, Kind::Container);
            tree.set_type_name(c, "EffectCounter");
            tree.set_auto_size_axes(c, Axes::BOTH);
            at(tree, c, Anchor::CENTRE);
            let value = text(tree, c, "", font(Typeface::Torus, 18.0, FontWeight::SemiBold));
            let tooltip = AttributeTooltipSource::new();
            tree.set_tooltip(d, Some(tooltip.provider()));
            attributes.push(AttributeDisplay { root: d, tooltip, label, counter: c, value, rolling: Rolling::new(0.0, false) });
        }
        let mut footer = ModFooter {
            root,
            deselect,
            deselect_content: content,
            deselect_bg_layer: layer,
            deselect_bg: bg,
            deselect_label: button_content,
            deselect_flash: flash,
            deselect_hovered: hovered,
            deselect_clicked: clicked,
            deselect_enabled: None,
            deselect_hover_shown: false,
            counter,
            multiplier,
            multiplier_roll: Rolling::new(1.0, false),
            ranked_text,
            front_background: ranking_parts.front,
            flash_layer,
            star,
            bpm,
            bpm_rolling: Rolling::new(0.0, true),
            right_content: attrs_parts.right,
            attributes,
            ranked: None,
            multiplier_end: None,
            provider: p,
        };
        footer.set_deselect_enabled(tree, false, true);
        footer.set_ranked(tree, true, true);
        footer.apply_map(tree, map, &[], true, 0.0);
        // a `VisibilityContainer` that starts hidden (`PopOut` finished)
        tree.set_alpha(root, 0.0);
        tree.set_y(root, -20.0);
        let _ = (attrs, footer.deselect, footer.deselect_content);
        footer
    }

    /// `ModSelectFooterContent.PopIn`: `MoveToY(0, 400, OutQuint).FadeIn(400, OutQuint)`.
    pub fn show(&self, tree: &mut Tree, delay: f64) {
        tree.clear_transforms(self.root, None);
        tree.set_alpha(self.root, 0.0);
        tree.set_y(self.root, -20.0);
        let s = tree.delay(self.root, delay);
        tree.seq_append_op(s, Op::MoveToY { y: 0.0, duration: 400.0, easing: Easing::OutQuint });
        tree.seq_append_op(s, Op::FadeTo { alpha: 1.0, duration: 400.0, easing: Easing::OutQuint });
    }

    /// `ModSelectFooterContent.PopOut`: `MoveToY(-20, 200, OutQuint).FadeOut(200, OutQuint)`.
    pub fn hide(&self, tree: &mut Tree) {
        tree.clear_transforms(self.root, None);
        tree.apply_op(self.root, Op::MoveToY { y: -20.0, duration: 200.0, easing: Easing::OutQuint });
        tree.apply_op(self.root, Op::FadeTo { alpha: 0.0, duration: 200.0, easing: Easing::OutQuint });
    }

    /// `Enabled.Value` of the button: `updateState` (colours of `ShearedButton`)
    fn set_deselect_enabled(&mut self, tree: &mut Tree, enabled: bool, first: bool) {
        let hovered = self.deselect_hovered.get();
        if self.deselect_enabled == Some(enabled) && self.deselect_hover_shown == hovered && !first {
            return;
        }
        self.deselect_enabled = Some(enabled);
        self.deselect_hover_shown = hovered;
        let p = self.provider;
        let (mut dark, mut light) = (p.background3(), p.background1());
        if !enabled {
            dark = darken(dark, 1.0);
            light = darken(light, 1.0);
        } else if hovered {
            dark = lighten(dark, 0.2);
            light = lighten(light, 0.2);
        }
        let text_col = if enabled { p.content1() } else { Color4::new(p.content1().r, p.content1().g, p.content1().b, 0.6) };
        let d = if first { 0.0 } else { 150.0 };
        let colour = |tree: &mut Tree, n: NodeId, c: ColourInfo| {
            if d == 0.0 {
                tree.set_colour(n, c);
            } else {
                tree.apply_op(n, Op::FadeColour { colour: c, duration: d, easing: Easing::OutQuint });
            }
        };
        colour(tree, self.deselect_bg, col(dark));
        colour(tree, self.deselect_label, col(text_col));
        tree.set_border_colour(self.deselect_bg_layer, ColourInfo::gradient_vertical(SrgbColour(dark), SrgbColour(light)));
        let _ = self.deselect_flash;
    }

    fn flash(&self, tree: &mut Tree) {
        // flashLayer.FadeOutFromOne().FadeTo(0.15, 60, OutQuint).Then().FadeOut(500, OutQuint)
        tree.apply_op(self.flash_layer, Op::FadeOutFromOne { duration: 0.0, easing: Easing::None });
        let flash = tree.apply_op(self.flash_layer, Op::FadeTo { alpha: 0.15, duration: 60.0, easing: Easing::OutQuint });
        tree.seq_then(flash, 0.0);
        tree.seq_append_op(flash, Op::FadeOut { duration: 500.0, easing: Easing::OutQuint });
    }

    fn set_ranked(&mut self, tree: &mut Tree, ranked: bool, first: bool) {
        if self.ranked == Some(ranked) {
            return;
        }
        self.ranked = Some(ranked);
        let p = self.provider;
        let (label, text_col, front) = if ranked { ("Ranked", Color4::WHITE, p.background3()) } else { ("Unranked", p.background5(), from_hex("ffb366")) };
        tree.set_text(self.ranked_text, label);
        // lazer: RankingInformationDisplay `rankedText.TooltipText` (ModSelectOverlayStrings.RankedExplanation / UnrankedExplanation)
        tree.set_tooltip_text(self.ranked_text, if ranked { "Performance points can be granted for the active mods." } else { "Performance points will not be granted due to active mods." });
        if first {
            tree.set_colour(self.ranked_text, col(text_col));
            tree.set_colour(self.front_background, col(front));
        } else {
            self.flash(tree);
            tree.apply_op(self.ranked_text, Op::FadeColour { colour: col(text_col), duration: 200.0, easing: Easing::OutQuint });
            tree.apply_op(self.front_background, Op::FadeColour { colour: col(front), duration: 200.0, easing: Easing::OutQuint });
        }
    }

    fn apply_map(&mut self, tree: &mut Tree, map: &MapInfo, mods: &[Mod], first: bool, now: f64) {
        // a bindable only fires when its value changes
        if first || self.star.current() != map.stars {
            self.star.set_current(tree, map.stars, now);
        }
        if first {
            self.star.update(tree, now);
        }
        let rate = rate_of(mods).unwrap_or(1.0);
        // lazer: FormatUtils.RoundBPM(bpm, rate) = (int)Math.Round(bpm * rate)
        self.bpm_rolling.set_current(now, now, round_half_even(map.bpm * rate), ROLLING_DURATION, Easing::OutQuad);
        if first {
            self.bpm_rolling.finish();
        }
        tree.set_text(self.bpm, &format!("{} BPM", self.bpm_rolling.displayed(now) as i64));
        let attrs = beatmap_attributes(map, mods);
        for (d, a) in self.attributes.iter_mut().zip(attrs) {
            tree.set_text(d.label, a.acronym);
            d.rolling.set_current(now, now, a.adjusted, ROLLING_DURATION, Easing::OutQuad);
            if first {
                d.rolling.finish();
            }
            tree.set_text(d.value, &format_attribute(d.rolling.displayed(now)));
            // VerticalAttributeDisplay.updateTextColor
            let c = if (a.adjusted - a.original).abs() < 0.01 {
                Color4::WHITE
            } else if a.adjusted < a.original {
                for_mod_type(ModType::DifficultyReduction)
            } else {
                for_mod_type(ModType::DifficultyIncrease)
            };
            tree.set_colour(d.label, col(c));
            tree.set_colour(d.counter, col(c));
            let _ = d.root;
            d.tooltip.set(Some(a));
        }
    }

    /// `starDifficulty.BindValueChanged`: the cache's answer for the selected mods reaches the star rating display.
    pub fn set_stars(&mut self, tree: &mut Tree, stars: f64, now: f64) {
        self.star.set_current(tree, stars, now);
    }

    /// `ModSelectFooterContent.updateInformation` and the button's enabled state, for the current `mods` and `map`.
    pub fn set_state(&mut self, tree: &mut Tree, map: &MapInfo, mods: &[Mod], now: f64) {
        let multiplier = score_multiplier(mods, &Difficulty { circle_size: map.cs, approach_rate: map.ar, overall_difficulty: map.od, drain_rate: map.hp });
        // lazer: RankingInformationDisplay.cs RankingInformationDisplay.LoadComplete, EffectCounter
        let old = self.multiplier_roll.current;
        if old != multiplier {
            self.multiplier_roll.set_current(now, now, multiplier, ROLLING_DURATION, Easing::OutQuad);
            self.multiplier_end = Some(now + ROLLING_DURATION);
            let c = if multiplier > 1.0 {
                for_mod_type(ModType::DifficultyIncrease)
            } else if multiplier < 1.0 {
                for_mod_type(ModType::DifficultyReduction)
            } else {
                Color4::WHITE
            };
            tree.apply_op(self.counter, Op::FadeColour { colour: col(c), duration: 200.0, easing: Easing::OutQuint });
            self.flash(tree);
            let y = tree.node(self.counter).position.y;
            let y = if multiplier > old { (y - 4.0).max(-8.0) } else { (y + 4.0).min(8.0) };
            let bounce = tree.apply_op(self.counter, Op::MoveToY { y, duration: 0.0, easing: Easing::None });
            tree.seq_then(bounce, 0.0);
            tree.seq_append_op(bounce, Op::MoveToY { y: 0.0, duration: 400.0, easing: Easing::OutQuint });
        }
        self.set_ranked(tree, mods.iter().all(crate::song_select::footer_mods::is_ranked), false);
        self.apply_map(tree, map, mods, false, now);
        self.set_deselect_enabled(tree, mods.iter().any(|m| m.def.ty != ModType::System), false);
    }

    /// Per frame: the star rating tween and the button's hover colours.
    pub fn update(&mut self, tree: &mut Tree, now: f64) {
        self.star.update(tree, now);
        // the rolling counters: `DisplayedCount` follows `Current`; the text is rewritten while it moves
        if let Some(end) = self.multiplier_end {
            tree.set_text(self.multiplier, &format_multiplier(self.multiplier_roll.displayed(now)));
            if now >= end {
                self.multiplier_end = None;
            }
        }
        tree.set_text(self.bpm, &format!("{} BPM", self.bpm_rolling.displayed(now) as i64));
        for d in &mut self.attributes {
            tree.set_text(d.value, &format_attribute(d.rolling.displayed(now)));
        }
        if let Some(en) = self.deselect_enabled {
            self.set_deselect_enabled(tree, en, false);
        }
        let _ = self.right_content;
    }

    /// Clicks of the deselect button since the last call (only when it is enabled).
    pub fn take_deselect(&mut self) -> bool {
        let c = self.deselect_clicked.replace(false);
        c && self.deselect_enabled == Some(true)
    }
}

struct InfoParts {
    left: NodeId,
    right: NodeId,
    front: NodeId,
}

/// `ModFooterInformationDisplay`: the sheared container with the main background, the inner (front) background and the left and right content.
fn information_display(tree: &mut Tree, parent: NodeId, name: &'static str, p: super::super::song_select::theme::OverlayColourProvider) -> (NodeId, InfoParts) {
    let root = named(tree, parent, name);
    tree.set_auto_size_axes(root, Axes::BOTH);
    at(tree, root, Anchor::BOTTOM_RIGHT);
    let content = tree.add(root, Kind::Container);
    tree.set_auto_size_axes(content, Axes::X);
    tree.set_height(content, 50.0);
    tree.set_shear(content, v2(SHEAR, 0.0));
    tree.set_corner_radius(content, 7.0);
    tree.set_border_thickness(content, 2.0);
    tree.set_masking(content, true);
    tree.set_border_colour(content, ColourInfo::gradient_vertical(SrgbColour(p.background4()), SrgbColour(p.background1())));
    let main = fill_box(tree, content);
    tree.set_colour(main, col(p.background4()));
    let flow = tree.add(content, Kind::FillFlow);
    at(tree, flow, Anchor::BOTTOM_LEFT);
    tree.set_auto_size_axes(flow, Axes::X);
    tree.set_relative_size_axes(flow, Axes::Y);
    tree.set_height(flow, 1.0);
    tree.set_direction(flow, FillDirection::Horizontal);
    let inner = tree.add(flow, Kind::Container);
    tree.set_auto_size_axes(inner, Axes::X);
    tree.set_relative_size_axes(inner, Axes::Y);
    tree.set_height(inner, 1.0);
    tree.set_border_thickness(inner, 2.0);
    tree.set_corner_radius(inner, 7.0);
    tree.set_masking(inner, true);
    tree.set_border_colour(inner, ColourInfo::gradient_vertical(SrgbColour(p.background3()), SrgbColour(p.background1())));
    let front = fill_box(tree, inner);
    tree.set_colour(front, col(p.background3()));
    let left = tree.add(inner, Kind::FillFlow);
    at(tree, left, Anchor::CENTRE);
    tree.set_relative_size_axes(left, Axes::Y);
    tree.set_height(left, 1.0);
    tree.set_auto_size_axes(left, Axes::X);
    tree.set_margin(left, MarginPadding { left: 15.0, right: 15.0, ..MarginPadding::ZERO });
    tree.set_spacing(left, v2(10.0, 10.0));
    let right = tree.add(flow, Kind::FillFlow);
    at(tree, right, Anchor::CENTRE_LEFT);
    tree.set_auto_size_axes(right, Axes::X);
    tree.set_relative_size_axes(right, Axes::Y);
    tree.set_height(right, 1.0);
    tree.set_direction(right, FillDirection::Horizontal);
    (root, InfoParts { left, right, front })
}
