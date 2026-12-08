//! The beatmap attributes the mod select's footer shows (`OsuRuleset.GetBeatmapAttributesForDisplay`) and `BeatmapAttributeTooltip`, the
//! tooltip of each `VerticalAttributeDisplay`.
//!
//! lazer: osu.Game.Rulesets.Osu/OsuRuleset.cs GetBeatmapAttributesForDisplay, GetAdjustedDisplayDifficulty
//! lazer: osu.Game/Rulesets/Ruleset.cs GetAdjustedDisplayDifficulty (the direct effect of `IApplicableToDifficulty` mods)
//! lazer: osu.Game/Overlays/Mods/BeatmapAttributeTooltip.cs, VerticalAttributeDisplay.cs (GetCustomTooltip, SetAttribute)
//! lazer: osu.Game.Rulesets.Osu/Mods/OsuModEasy.cs, OsuModHardRock.cs, OsuModDifficultyAdjust.cs, osu.Game/Rulesets/Mods/ModEasy.cs,
//! ModHardRock.cs (ApplyToDifficulty)
//!
//! The rate is `ModUtils.CalculateRateWithMods` (`model::rate_of`, over every `IApplicableToRate` mod).
//!
//! shortcut: the text of the numbers uses Rust's rounding of the binary value where .NET rounds the shortest decimal (a difference only when a value sits on an exact tie).

use super::footer::MapInfo;
use super::model::*;
use crate::colour::from_hex;
use crate::song_select::ui::*;
use crate::text::{add_osu_text_flow, osu_text_flow_add_text};
use osu_core::{
    calculate_scale_from_circle_size, difficulty_range_int, difficulty_range_of, inverse_difficulty_range, HitWindows, CLEAR_RPM_RANGE, COMPLETE_RPM_RANGE, OBJECT_RADIUS,
    PREEMPT_RANGE,
};
use osu_ui::tooltip::{CreateTooltip, TooltipContent, TooltipProvider};
use osu_ui::*;
use std::any::Any;
use std::rc::Rc;

/// `RulesetBeatmapAttribute.AdditionalMetric`
#[derive(Clone, Debug, PartialEq)]
pub struct AdditionalMetric {
    pub name: String,
    pub value: String,
    pub colour: Option<Color4>,
}

/// `RulesetBeatmapAttribute`
#[derive(Clone, Debug, PartialEq)]
pub struct BeatmapAttribute {
    pub acronym: &'static str,
    pub original: f64,
    pub adjusted: f64,
    pub description: Option<&'static str>,
    pub metrics: Vec<AdditionalMetric>,
}

/// A difficulty as lazer holds it: `float` values.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Diff {
    cs: f32,
    ar: f32,
    od: f32,
    hp: f32,
}

/// `Ruleset.GetAdjustedDisplayDifficulty`: the mods' `ApplyToDifficulty`, in the order of the list.
fn mod_adjusted(map: &MapInfo, mods: &[Mod]) -> Diff {
    let mut d = Diff { cs: map.cs, ar: map.ar, od: map.od, hp: map.hp };
    for m in mods {
        match m.def.acronym {
            // lazer: ModEasy.ApplyToDifficulty (`ADJUST_RATIO` 0.5f), OsuModEasy: OD
            "EZ" => {
                d.cs *= 0.5;
                d.ar *= 0.5;
                d.hp *= 0.5;
                d.od *= 0.5;
            }
            // lazer: ModHardRock.ApplyToDifficulty, OsuModHardRock: OD, CS (1.3f), AR
            "HR" => {
                d.hp = (d.hp * 1.4).min(10.0);
                d.od = (d.od * 1.4).min(10.0);
                d.cs = (d.cs * 1.3).min(10.0);
                d.ar = (d.ar * 1.4).min(10.0);
            }
            // lazer: ModDifficultyAdjust.ApplySettings, OsuModDifficultyAdjust.ApplySettings
            "DA" => {
                for (prop, v) in [("DrainRate", &mut d.hp), ("OverallDifficulty", &mut d.od), ("CircleSize", &mut d.cs), ("ApproachRate", &mut d.ar)] {
                    if let Some(SettingValue::Difficulty(Some(x))) = m.setting(prop) {
                        *v = x;
                    }
                }
            }
            _ => {}
        }
    }
    d
}

/// `OsuRuleset.GetAdjustedDisplayDifficulty`: the mods' effect, then the "perceived" effect of the rate on AR and OD.
fn effective(mod_adjusted: Diff, rate: f64) -> Diff {
    let mut d = mod_adjusted;
    let preempt = difficulty_range_of(d.ar as f64, PREEMPT_RANGE) / rate;
    d.ar = inverse_difficulty_range(preempt, PREEMPT_RANGE.min, PREEMPT_RANGE.mid, PREEMPT_RANGE.max) as f32;
    let great = difficulty_range_of(d.od as f64, HitWindows::GREAT_RANGE) / rate;
    d.od = inverse_difficulty_range(great, HitWindows::GREAT_RANGE.min, HitWindows::GREAT_RANGE.mid, HitWindows::GREAT_RANGE.max) as f32;
    d
}

/// `ToLocalisableString("0.#")` and `0.##`: up to `decimals` digits, trailing zeros dropped.
fn format_up_to(v: f64, decimals: usize) -> String {
    let s = format!("{v:.decimals$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    if s == "-0" { "0".to_string() } else { s }
}

/// `{value:#,0.##}` and `{value:N0}` of a whole number: digits in groups of three.
fn group_thousands(n: i64) -> String {
    let digits = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 { format!("-{out}") } else { out }
}

/// `{value:N0}`: rounded half away from zero, with the group separator.
fn format_n0(v: f64) -> String {
    group_thousands(v.round() as i64)
}

/// `count.ToLocalisableString("0.0#")`
pub fn format_attribute(v: f64) -> String {
    let s = format_up_to(v, 2);
    if s.contains('.') { s } else { format!("{s}.0") }
}

/// lazer: `OsuRuleset.GetBeatmapAttributesForDisplay` (CS, AR, OD, HP).
pub fn beatmap_attributes(map: &MapInfo, mods: &[Mod]) -> [BeatmapAttribute; 4] {
    let rate = rate_of(mods).unwrap_or(1.0);
    let mod_adjusted = mod_adjusted(map, mods);
    let eff = effective(mod_adjusted, rate);
    let metric = |name: &str, value: String, colour: Option<Color4>| AdditionalMetric { name: name.to_string(), value, colour };

    let radius = OBJECT_RADIUS * calculate_scale_from_circle_size(eff.cs, true);
    let cs = BeatmapAttribute {
        acronym: "CS",
        original: map.cs as f64,
        adjusted: eff.cs as f64,
        description: Some("Affects the size of hit circles and sliders."),
        metrics: vec![metric("Hit circle radius", format_up_to(radius as f64, 1), None)],
    };

    let ar = BeatmapAttribute {
        acronym: "AR",
        original: map.ar as f64,
        adjusted: eff.ar as f64,
        description: Some("Affects how early objects appear on screen relative to their hit time."),
        metrics: vec![metric("Approach time", format!("{} ms", group_thousands(difficulty_range_int(eff.ar as f64, PREEMPT_RANGE) as i64)), None)],
    };

    // the floor-and-round of `OsuHitWindows` happens before the rate is taken into account; spinners ignore the rate
    let windows = HitWindows::for_overall_difficulty(mod_adjusted.od as f64);
    let od_value = mod_adjusted.od as f64;
    let mut metrics: Vec<AdditionalMetric> = [("GREAT", windows.great, "66ccff"), ("OK", windows.ok, "88b300"), ("MEH", windows.meh, "ffcc22"), ("MISS", windows.miss, "ed1121")]
        .into_iter()
        .map(|(name, window, colour)| metric(&format!("{name} hit window"), format!("\u{b1}{} ms", format_up_to(window / rate, 2)), Some(from_hex(colour))))
        .collect();
    metrics.push(metric("RPM required to clear spinners", format!("{} RPM", format_n0(difficulty_range_of(od_value, CLEAR_RPM_RANGE))), None));
    metrics.push(metric("RPM required to get full spinner bonus", format!("{} RPM", format_n0(difficulty_range_of(od_value, COMPLETE_RPM_RANGE))), None));
    let od = BeatmapAttribute {
        acronym: "OD",
        original: map.od as f64,
        adjusted: eff.od as f64,
        description: Some("Affects timing requirements for hit circles and spin speed requirements for spinners."),
        metrics,
    };

    let hp = BeatmapAttribute {
        acronym: "HP",
        original: map.hp as f64,
        adjusted: eff.hp as f64,
        description: Some("Affects the harshness of health drain and the health penalties for missing."),
        metrics: Vec::new(),
    };
    [cs, ar, od, hp]
}

/// `SongSelectStrings.ThisValueIsBeingAdjustedByMods`
pub fn adjusted_by_mods_text(a: &BeatmapAttribute) -> Option<String> {
    // `Precision.AlmostEquals(double, double)`: within `DOUBLE_EPSILON` (1e-7)
    if (a.original - a.adjusted).abs() <= 1e-7 {
        return None;
    }
    Some(format!("This value is being adjusted by mods ({} \u{2192} {}).", format_attribute(a.original as f32 as f64), format_attribute(a.adjusted as f32 as f64)))
}

/// `VerticalAttributeDisplay.TooltipContent`: `IHasCustomTooltip<RulesetBeatmapAttribute?>`. The owner calls the returned handle's `set`
/// with the attribute whenever it changes; a new `Rc` is a new object (lazer compares references).
#[derive(Clone)]
pub struct AttributeTooltipSource(Rc<std::cell::RefCell<Rc<dyn Any>>>);

impl Default for AttributeTooltipSource {
    fn default() -> Self {
        Self::new()
    }
}

impl AttributeTooltipSource {
    pub fn new() -> AttributeTooltipSource {
        AttributeTooltipSource(Rc::new(std::cell::RefCell::new(Rc::new(None::<BeatmapAttribute>) as Rc<dyn Any>)))
    }

    /// `TooltipContent = attribute` (equal values keep the same object, as the owner keeps the same reference).
    pub fn set(&self, attribute: Option<BeatmapAttribute>) {
        let same = self.0.borrow().downcast_ref::<Option<BeatmapAttribute>>().is_some_and(|a| *a == attribute);
        if !same {
            *self.0.borrow_mut() = Rc::new(attribute);
        }
    }

    /// `GetCustomTooltip() => new BeatmapAttributeTooltip()` (no colour provider: the footer's displays have none to give).
    pub fn provider(&self) -> TooltipProvider {
        let source = self.0.clone();
        let create: CreateTooltip = Rc::new(|tree, parent| Box::new(BeatmapAttributeTooltip::build(tree, parent)));
        TooltipProvider::new(move || Some(TooltipContent::Custom { kind: "BeatmapAttributeTooltip", data: source.borrow().clone(), create: create.clone() }))
    }
}

/// lazer: BeatmapAttributeTooltip
pub struct BeatmapAttributeTooltip {
    root: NodeId,
    visible: bool,
    content: NodeId,
    flow: NodeId,
    description: TextFlow,
    /// the grid of metrics and the "adjusted by mods" text, made again whenever the attribute changes
    rebuilt: Vec<NodeId>,
    attribute: Option<Option<BeatmapAttribute>>,
}

impl BeatmapAttributeTooltip {
    fn build(tree: &mut Tree, parent: NodeId) -> BeatmapAttributeTooltip {
        let root = named(tree, parent, "BeatmapAttributeTooltip");
        tree.set_auto_size_axes(root, Axes::BOTH);
        tree.set_masking(root, true);
        tree.set_corner_radius(root, 5.0);
        let content = tree.add(root, Kind::Container);
        tree.set_auto_size_axes(content, Axes::BOTH);
        let bg = fill_box(tree, content);
        // `colourProvider?.Background4 ?? colours.Gray3`
        tree.set_colour(bg, col(from_hex("333333")));
        let flow = tree.add(content, Kind::FillFlow);
        tree.set_auto_size_axes(flow, Axes::BOTH);
        tree.set_padding(flow, MarginPadding { top: 10.0, bottom: 10.0, left: 15.0, right: 15.0 });
        tree.set_direction(flow, FillDirection::Vertical);
        tree.set_spacing(flow, v2(10.0, 10.0));
        let description = add_osu_text_flow(tree, flow);
        tree.set_text_flow_auto_size_axes(description, Axes::BOTH);
        tree.set_maximum_size(description.inner, v2(380.0, 0.0));
        // starts hidden: a `VisibilityContainer` that was not shown yet
        tree.set_alpha(root, 0.0);
        let mut t = BeatmapAttributeTooltip { root, visible: false, content, flow, description, rebuilt: Vec::new(), attribute: None };
        t.update_display(tree, None);
        t
    }

    /// lazer: BeatmapAttributeTooltip.updateDisplay
    fn update_display(&mut self, tree: &mut Tree, attribute: Option<&BeatmapAttribute>) {
        for n in self.rebuilt.drain(..) {
            tree.remove(n);
        }
        tree.text_flow_clear(self.description);
        let mut should_show = false;
        // `metricsGrid` and `adjustedByModsText` are always there (a grid with the cells of the metrics; the text with an alpha); made again here
        // because the tree has no way to empty a grid, in the same place of the flow
        let grid = tree.add(self.flow, Kind::Grid);
        tree.set_auto_size_axes(grid, Axes::BOTH);
        let rows = vec![Dimension::AUTO_SIZE; attribute.map_or(0, |a| a.metrics.len())];
        tree.set_grid_dimensions(grid, &rows, &[Dimension::AUTO_SIZE, Dimension::new(GridSizeMode::Distributed, 0.0, 10.0, f32::MAX), Dimension::AUTO_SIZE]);
        let adjusted = tree.add(self.flow, Kind::Text);
        init_sprite(tree, adjusted, "", font(Typeface::Torus, 14.0, FontWeight::Bold));
        self.rebuilt.push(grid);
        self.rebuilt.push(adjusted);
        if let Some(a) = attribute {
            if let Some(d) = a.description {
                osu_text_flow_add_text(tree, self.description, d, &style_body(), None);
                should_show = true;
            }
            for (i, m) in a.metrics.iter().enumerate() {
                let name = tree.add_grid_cell(grid, i, 0, Kind::Text);
                init_sprite(tree, name, &m.name, font(Typeface::Torus, 14.0, FontWeight::SemiBold));
                // `metric.Colour ?? colourProvider?.Content2 ?? Colour4.White`
                let c = m.colour.unwrap_or(Color4::WHITE);
                tree.set_colour(name, col(c));
                tree.set_anchor(name, Anchor::CENTRE_LEFT);
                tree.set_origin(name, Anchor::CENTRE_LEFT);
                // `Empty()`
                let empty = tree.add_grid_cell(grid, i, 1, Kind::Container);
                tree.set_type_name(empty, "EmptyDrawable");
                let value = tree.add_grid_cell(grid, i, 2, Kind::Text);
                init_sprite(tree, value, &m.value, style_caption1());
                // `Interpolation.ValueAt(0.85f, Content1 ?? White, metric.Colour ?? Content1 ?? White, 0, 1)`
                let white = Color4::WHITE;
                let target = m.colour.unwrap_or(white);
                // framework: Interpolation.ValueAt<Colour4> mixes the linear colours (the oracle's dump: 0.5497 for the mix of white and 66ccff's red)
                let (w, t) = (white.to_linear(), target.to_linear());
                let mix = |a: f32, b: f32| a + (b - a) * 0.85;
                let mixed = Color4::new(mix(w.r, t.r), mix(w.g, t.g), mix(w.b, t.b), mix(w.a, t.a)).to_srgb();
                tree.set_colour(value, col(mixed));
                tree.set_anchor(value, Anchor::CENTRE_RIGHT);
                tree.set_origin(value, Anchor::CENTRE_RIGHT);
            }
            tree.set_alpha(grid, if a.metrics.is_empty() { 0.0 } else { 1.0 });
            should_show |= !a.metrics.is_empty();
            if let Some(text) = adjusted_by_mods_text(a) {
                tree.set_text(adjusted, &text);
                should_show = true;
            } else {
                tree.set_alpha(adjusted, 0.0);
            }
        }
        // content.Show() / content.Hide()
        tree.set_alpha(self.content, if should_show { 1.0 } else { 0.0 });
    }
}

fn init_sprite(tree: &mut Tree, t: NodeId, s: &str, f: FontUsage) {
    crate::text::init_osu_sprite_text(tree, t);
    tree.set_font(t, f);
    tree.set_text(t, s);
}

impl Tooltip for BeatmapAttributeTooltip {
    fn node(&self) -> NodeId {
        self.root
    }

    /// lazer: BeatmapAttributeTooltip.SetContent: the same object changes nothing.
    fn set_content(&mut self, tree: &mut Tree, content: &Rc<dyn Any>) {
        let Some(a) = content.downcast_ref::<Option<BeatmapAttribute>>() else { return };
        if self.attribute.as_ref() == Some(a) {
            return;
        }
        self.attribute = Some(a.clone());
        self.update_display(tree, a.as_ref());
    }

    /// `PopIn() => this.FadeIn(200, Easing.OutQuint)`
    fn show(&mut self, tree: &mut Tree) {
        if !self.visible {
            self.visible = true;
            tree.apply_op(self.root, Op::FadeIn { duration: 200.0, easing: Easing::OutQuint });
        }
    }

    /// `PopOut() => this.FadeOut(200, Easing.OutQuint)`
    fn hide(&mut self, tree: &mut Tree) {
        if self.visible {
            self.visible = false;
            tree.apply_op(self.root, Op::FadeOut { duration: 200.0, easing: Easing::OutQuint });
        }
    }

    fn move_to(&mut self, tree: &mut Tree, pos: Vec2, _elapsed: f64) {
        tree.set_position(self.root, pos);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: MapInfo = MapInfo { stars: 0.0, bpm: 0.0, cs: 4.0, ar: 9.0, od: 8.0, hp: 6.0 };

    fn m(a: &str) -> Mod {
        Mod::new(ModDef::find(a).unwrap())
    }

    fn metric<'a>(a: &'a BeatmapAttribute, name: &str) -> &'a str {
        &a.metrics.iter().find(|x| x.name == name).unwrap_or_else(|| panic!("no metric {name}")).value
    }

    /// PROVEN by the formulas of `OsuRuleset.GetBeatmapAttributesForDisplay` worked by hand: no mods, CS 4 AR 9 OD 8 HP 6.
    #[test]
    fn nomod_numbers() {
        let [cs, ar, od, hp] = beatmap_attributes(&MAP, &[]);
        // CS 4: scale (1 - 0.7 * -0.2) / 2 = 0.57, radius 64 * 0.57 * 1.00041 = 36.4967...
        assert_eq!(metric(&cs, "Hit circle radius"), "36.5");
        // AR 9: preempt 600
        assert_eq!(metric(&ar, "Approach time"), "600 ms");
        // OD 8: great floor(50 - 30 * 0.6 = 32) - 0.5, ok floor(76) - 0.5, meh floor(120) - 0.5
        assert_eq!(metric(&od, "GREAT hit window"), "\u{b1}31.5 ms");
        assert_eq!(metric(&od, "OK hit window"), "\u{b1}75.5 ms");
        assert_eq!(metric(&od, "MEH hit window"), "\u{b1}119.5 ms");
        assert_eq!(metric(&od, "MISS hit window"), "\u{b1}400 ms");
        // clear 150 + 75 * 0.6 = 195, full bonus 380 + 50 * 0.6 = 410
        assert_eq!(metric(&od, "RPM required to clear spinners"), "195 RPM");
        assert_eq!(metric(&od, "RPM required to get full spinner bonus"), "410 RPM");
        assert!(hp.metrics.is_empty());
        for a in [&cs, &ar, &od, &hp] {
            assert!(adjusted_by_mods_text(a).is_none(), "{}", a.acronym);
        }
        assert_eq!(od.metrics.iter().map(|x| x.name.as_str()).collect::<Vec<_>>()[..4], ["GREAT hit window", "OK hit window", "MEH hit window", "MISS hit window"]);
    }

    /// Hard Rock: CS 4 * 1.3 = 5.2, AR 9 * 1.4 caps at 10, OD 8 * 1.4 caps at 10, HP 6 * 1.4 = 8.4.
    #[test]
    fn hard_rock_adjusts_and_says_so() {
        let a = beatmap_attributes(&MAP, &[m("HR")]);
        assert_eq!(adjusted_by_mods_text(&a[0]).as_deref(), Some("This value is being adjusted by mods (4.0 \u{2192} 5.2)."));
        assert_eq!(adjusted_by_mods_text(&a[1]).as_deref(), Some("This value is being adjusted by mods (9.0 \u{2192} 10.0)."));
        assert_eq!(metric(&a[1], "Approach time"), "450 ms");
        assert_eq!(metric(&a[2], "GREAT hit window"), "\u{b1}19.5 ms");
        assert_eq!(adjusted_by_mods_text(&a[3]).as_deref(), Some("This value is being adjusted by mods (6.0 \u{2192} 8.4)."));
    }

    /// Double Time: the windows are divided by the rate after the floor, the spinner RPMs are not, the perceived AR and OD follow the rate.
    #[test]
    fn double_time_divides_windows_by_the_rate() {
        let a = beatmap_attributes(&MAP, &[m("DT")]);
        // great 31.5 / 1.5 = 21, ok 75.5 / 1.5 = 50.33.., meh 119.5 / 1.5 = 79.67, miss 400 / 1.5 = 266.67
        assert_eq!(metric(&a[2], "GREAT hit window"), "\u{b1}21 ms");
        assert_eq!(metric(&a[2], "OK hit window"), "\u{b1}50.33 ms");
        assert_eq!(metric(&a[2], "MEH hit window"), "\u{b1}79.67 ms");
        assert_eq!(metric(&a[2], "MISS hit window"), "\u{b1}266.67 ms");
        assert_eq!(metric(&a[2], "RPM required to clear spinners"), "195 RPM");
        // AR 9 -> preempt 600 / 1.5 = 400 -> AR 10.333; OD 8 -> great 32 / 1.5 = 21.33 -> OD 9.7778
        assert!((a[1].adjusted - 10.333333).abs() < 1e-4, "{}", a[1].adjusted);
        assert!((a[2].adjusted - 9.777778).abs() < 1e-5, "{}", a[2].adjusted);
        // 10.33 AR: preempt 400 ms
        assert_eq!(metric(&a[1], "Approach time"), "400 ms");
    }

    /// The tooltip builds, shows a changed attribute's metrics and "adjusted by mods" line, and hides itself for an attribute with nothing to say.
    #[test]
    fn tooltip_content_follows_the_attribute() {
        let mut tree = Tree::new();
        let root = tree.root();
        let mut t = BeatmapAttributeTooltip::build(&mut tree, root);
        let od = beatmap_attributes(&MAP, &[m("HR")])[2].clone();
        let content: Rc<dyn Any> = Rc::new(Some(od));
        t.set_content(&mut tree, &content);
        // description flow, the grid of 6 metrics, the adjusted line
        assert_eq!(tree.node(t.flow).children.len(), 3);
        assert_eq!(tree.node(t.content).alpha, 1.0);
        let none: Rc<dyn Any> = Rc::new(None::<BeatmapAttribute>);
        t.set_content(&mut tree, &none);
        // the grid and the adjusted line are always there (the oracle's tree); only the content is hidden
        assert_eq!(tree.node(t.flow).children.len(), 3);
        assert_eq!(tree.node(t.content).alpha, 0.0);
    }

    #[test]
    fn number_formats() {
        assert_eq!(group_thousands(1200), "1,200");
        assert_eq!(group_thousands(450), "450");
        assert_eq!(group_thousands(1234567), "1,234,567");
        assert_eq!(format_up_to(36.496, 1), "36.5");
        assert_eq!(format_up_to(21.0, 2), "21");
        assert_eq!(format_attribute(8.0), "8.0");
        assert_eq!(format_attribute(8.4), "8.4");
        assert_eq!(format_attribute(7.666), "7.67");
        assert_eq!(format_n0(194.5), "195");
    }
}
