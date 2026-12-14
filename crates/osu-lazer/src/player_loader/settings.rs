//! The player settings groups at the right of the loader: `VisualSettings`, `AudioSettings` (with `BeatmapOffsetControl`) and
//! `InputSettings`, on `SettingsToolboxGroup`.
//!
//! lazer: osu.Game/Overlays/SettingsToolboxGroup.cs, osu.Game/Overlays/Settings/SettingsItem.cs, SettingsCheckbox.cs, SettingsSlider.cs,
//! osu.Game/Screens/Play/PlayerSettings/{PlayerSettingsGroup,VisualSettings,AudioSettings,InputSettings,PlayerSliderBar,PlayerCheckbox,
//! BeatmapOffsetControl}.cs
//!
//! The storyboard toggle is shown (it is lazer's `ShowStoryboard` setting) but storyboards are out of scope for this client: the app
//! ignores `ShowStoryboardChanged`.

use super::events::{LoaderConfig, LoaderSettings, Outbox, PlayerLoaderEvent};
use super::widgets::*;
use crate::hover::{add_hover_sounds, HoverSampleSet};
use crate::results::data::HitEvent;
use crate::results::stat_items::{average_hit_error_item, count_affecting_unstable_rate, median_hit_error, unstable_rate, TimingGraph};
use crate::song_select::ui::*;
use crate::text::{add_osu_text_flow, osu_text_flow_add_text};
use osu_ui::*;
use std::cell::Cell;
use std::rc::Rc;

/// `SettingsToolboxGroup.CONTAINER_WIDTH`
pub const CONTAINER_WIDTH: f32 = 270.0;

/// lazer: SettingsToolboxGroup (and `PlayerSettingsGroup`, which returns true from `OnHover`)
pub struct SettingsGroup {
    pub root: NodeId,
    pub content: NodeId,
    header: NodeId,
    background: NodeId,
    expand: IconButton,
    expanded: bool,
    last_mouse_in_bounds: Option<bool>,
    /// `this.Delay(600).Schedule(updateFadeState)`: the time it runs
    fade_at: Option<f64>,
    loaded: bool,
}

impl SettingsGroup {
    pub fn new(tree: &mut Tree, input: &mut InputManager, env: &Env, parent: NodeId, type_name: &'static str, title: &str) -> SettingsGroup {
        let root = named(tree, parent, type_name);
        tree.set_auto_size_axes(root, Axes::Y);
        tree.set_width(root, CONTAINER_WIDTH);
        tree.set_masking(root, true);
        tree.set_corner_radius(root, 5.0);
        tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        // PlayerSettingsGroup.OnHover: "Importantly, return true to correctly take focus away from PlayerLoader."
        input.set_handler(root, Box::new(|_t, _c, ev| matches!(ev.kind, EventKind::Hover)));
        let background = fill_box(tree, root);
        tree.set_alpha(background, 0.1);
        tree.set_colour(background, ColourInfo::from_color4(env.provider.background4()));
        let outer = tree.add(root, Kind::FillFlow);
        tree.set_direction(outer, FillDirection::Vertical);
        tree.set_relative_size_axes(outer, Axes::X);
        tree.set_width(outer, 1.0);
        tree.set_auto_size_axes(outer, Axes::Y);
        let header = tree.add(outer, Kind::Container);
        tree.set_name(header, "Header");
        tree.set_anchor(header, Anchor::TOP_CENTRE);
        tree.set_origin(header, Anchor::TOP_CENTRE);
        tree.set_relative_size_axes(header, Axes::X);
        tree.set_width(header, 1.0);
        tree.set_height(header, 30.0);
        let head_text = text(tree, header, &title.to_uppercase(), font(Typeface::Torus, 17.0, FontWeight::Bold));
        tree.set_anchor(head_text, Anchor::CENTRE_LEFT);
        tree.set_origin(head_text, Anchor::CENTRE_LEFT);
        tree.set_padding(head_text, MarginPadding { left: 10.0, right: 30.0, ..MarginPadding::default() });
        let expand = IconButton::new(tree, input, env, header, env.glyphs.bars.clone());
        tree.set_origin(expand.root, Anchor::CENTRE);
        tree.set_anchor(expand.root, Anchor::CENTRE_RIGHT);
        tree.set_position(expand.root, v2(-15.0, 0.0));
        tree.set_scale(expand.root, v2(0.75, 0.75));
        // the button is not shown until the pointer is over the group (`updateFadeState`); its children never get an update before
        tree.set_alpha(expand.root, 0.0);
        let content = tree.add(outer, Kind::FillFlow);
        tree.set_name(content, "Content");
        tree.set_anchor(content, Anchor::TOP_CENTRE);
        tree.set_origin(content, Anchor::TOP_CENTRE);
        tree.set_direction(content, FillDirection::Vertical);
        tree.set_relative_size_axes(content, Axes::X);
        tree.set_width(content, 1.0);
        tree.set_auto_size_axes(content, Axes::Y);
        tree.set_padding(content, MarginPadding { left: 10.0, right: 10.0, top: 5.0, bottom: 10.0 });
        tree.set_spacing(content, v2(0.0, 15.0));
        SettingsGroup { root, content, header, background, expand, expanded: true, last_mouse_in_bounds: None, fade_at: None, loaded: false }
    }

    /// `LoadComplete`: `this.Delay(600).Schedule(updateFadeState)`.
    /// and `updateExpandedState(false)` (no animation: `AutoSizeDuration = 0`).
    pub fn load_complete(&mut self, tree: &mut Tree, now: f64, mouse: Vec2, dragged_inside: bool) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        self.update_expanded_state(tree, mouse, dragged_inside, false);
        self.fade_at = Some(now + 600.0);
    }

    /// `Update`. `mouse` is the pointer's screen position; `dragged_inside` whether a control of this group is being dragged.
    pub fn update(&mut self, tree: &mut Tree, now: f64, mouse: Vec2, dragged_inside: bool) {
        if self.expand.clicked.replace(false) {
            self.expanded = !self.expanded;
            self.update_expanded_state(tree, mouse, dragged_inside, true);
        }
        let in_bounds = tree.contains(self.root, mouse);
        if self.last_mouse_in_bounds != Some(in_bounds) {
            self.update_expanded_state(tree, mouse, dragged_inside, true);
            self.update_fade_state(tree, in_bounds);
            self.last_mouse_in_bounds = Some(in_bounds);
        }
        if let Some(at) = self.fade_at
            && now >= at
        {
            self.fade_at = None;
            self.update_fade_state(tree, in_bounds);
        }
    }

    // lazer: osu.Game SettingsToolboxGroup.updateExpandedState
    fn update_expanded_state(&mut self, tree: &mut Tree, mouse: Vec2, dragged_inside: bool, animate: bool) {
        let in_bounds = tree.contains(self.root, mouse);
        tree.clear_transforms(self.content, None);
        if self.expanded || in_bounds || dragged_inside {
            tree.set_auto_size_axes(self.content, Axes::Y);
            tree.set_auto_size_duration(self.content, if animate { 250.0 } else { 0.0 });
            tree.set_auto_size_easing(self.content, Easing::OutQuint);
        } else {
            tree.set_auto_size_axes(self.content, Axes::NONE);
            tree.apply_op(self.content, Op::ResizeHeightTo { height: 0.0, duration: if animate { 250.0 } else { 0.0 }, easing: Easing::OutQuint });
        }
        let c = if self.expanded { Color4::WHITE } else { Color4::new(0.7, 0.7, 0.7, 1.0) };
        tree.apply_op(self.header, Op::FadeColour { colour: ColourInfo::from_color4(c), duration: 200.0, easing: Easing::OutQuint });
    }

    fn update_fade_state(&mut self, tree: &mut Tree, in_bounds: bool) {
        tree.apply_op(self.background, Op::FadeTo { alpha: if in_bounds { 1.0 } else { 0.1 }, duration: 500.0, easing: Easing::OutQuint });
        tree.apply_op(self.expand.root, Op::FadeTo { alpha: if in_bounds { 1.0 } else { 0.0 }, duration: 500.0, easing: Easing::OutQuint });
    }
}

// ---- items ----

/// A `PlayerSliderBar<T>`.
pub struct SliderItem {
    pub shell: ItemShell,
    pub slider: SliderBar,
}

impl SliderItem {
    /// `new PlayerSliderBar<T> { LabelText = label, Current = num, KeyboardStep = step, DisplayAsPercentage = true }`
    #[allow(clippy::too_many_arguments)]
    pub fn new(tree: &mut Tree, input: &mut InputManager, env: &Env, parent: NodeId, type_name: &'static str, slider_type: &'static str, label: &str, num: Rc<Num>, keyboard_step: f32) -> SliderItem {
        // `updateLayout`: the indicator follows the label's height (16 at load)
        let shell = ItemShell::new(tree, input, env, parent, type_name, Bound::Num(num.clone()), 16.0);
        let slider = SliderBar::new(tree, input, env, shell.flow, slider_type, num, keyboard_step);
        item_label(tree, shell.flow, label);
        SliderItem { shell, slider }
    }

    pub fn update(&self, tree: &mut Tree, now: f64) {
        self.slider.update(tree, now);
        self.shell.update(tree);
    }

    pub fn update_after_children(&self, tree: &mut Tree) {
        self.slider.update_after_children(tree);
    }
}

/// A `PlayerCheckbox`.
pub struct CheckItem {
    pub shell: ItemShell,
    pub control: CheckboxControl,
}

impl CheckItem {
    pub fn new(tree: &mut Tree, input: &mut InputManager, env: &Env, parent: NodeId, label: &str, flag: Rc<Flag>) -> CheckItem {
        // no label of its own: `updateLayout` used `Control.DrawHeight`, which was the nub's 15 before the text was laid out
        let shell = ItemShell::new(tree, input, env, parent, "PlayerCheckbox", Bound::Flag(flag.clone()), 15.0);
        let control = CheckboxControl::new(tree, input, env, shell.flow, label, flag);
        CheckItem { shell, control }
    }

    pub fn update(&self, tree: &mut Tree, now: f64) {
        self.control.update(tree, now);
        self.shell.update(tree);
    }
}

// ---- BeatmapOffsetControl ----

/// `BeatmapOffsetControl.computeSuggestedOffset`
pub fn compute_suggested_offset(median: f64, unstable_rate: f64, current_offset: f64) -> f64 {
    // lazer: BeatmapOffsetControl.computeSuggestedOffset
    const UR_ADJUSTMENT_CUTOFF: f64 = 90.0;
    const EXPONENTIAL_FACTOR: f64 = -0.0116;
    let mut offset_adjustment = median;
    if unstable_rate >= UR_ADJUSTMENT_CUTOFF {
        offset_adjustment *= (EXPONENTIAL_FACTOR * (unstable_rate - UR_ADJUSTMENT_CUTOFF)).exp();
    }
    current_offset - offset_adjustment
}

/// The result of the last play of this beatmap (`ScoreInfo.HitEvents` and what the control reads of them).
#[derive(Clone, Debug, PartialEq)]
pub struct ReferenceScore {
    /// `hitEvents.CalculateMedianHitError()` (ms)
    pub median_hit_error: f64,
    /// `hitEvents.CalculateUnstableRate()`
    pub unstable_rate: f64,
    /// `hitEvents.Count(AffectsUnstableRate)`
    pub timed_hit_events: usize,
    /// `ScoreInfo.HitEvents` (the events of objects with hit windows: what the graph and the average hit error read)
    pub hit_events: Vec<HitEvent>,
    /// The score's identity for `lastAppliedScore` (lazer's `ScoreInfo` itself): the app supplies the
    /// play's date (its score id); `0` (from [`ReferenceScore::from_events`]) never dedups.
    pub id: u64,
}

impl ReferenceScore {
    /// `scoreChanged`'s reads of `ScoreInfo.HitEvents`: `None` when there is no median or no unstable rate (the score is then ignored).
    /// The caller has checked the score's beatmap and mods (`score.Mods.Any(m => !m.UserPlayable || m is IHasNoTimedInputs)`).
    pub fn from_events(hit_events: &[HitEvent]) -> Option<ReferenceScore> {
        Self::from_events_with_id(hit_events, 0)
    }

    /// [`ReferenceScore::from_events`] with the score's identity (see [`ReferenceScore::id`]).
    pub fn from_events_with_id(hit_events: &[HitEvent], id: u64) -> Option<ReferenceScore> {
        // lazer: BeatmapOffsetControl.scoreChanged
        let timed: Vec<HitEvent> = hit_events.iter().copied().filter(|e| e.timed).collect();
        let median_hit_error = median_hit_error(&timed)?;
        let unstable_rate = unstable_rate(&timed)?;
        Some(ReferenceScore { median_hit_error, unstable_rate, timed_hit_events: count_affecting_unstable_rate(&timed), hit_events: timed, id })
    }
}

/// lazer: SettingsButton (a `RoundedButton`): `Height = 40`, `Margin.Vertical = -5`, `Padding.Horizontal = SettingsPanel.CONTENT_MARGINS` around the
/// button's content (masked, `CornerRadius 5`, `CornerExponent 2.5`: the background, the triangles, the text, the hover and the flash layer) and its
/// `HoverClickSounds`. Returns the button and its `Enabled`.
fn settings_button(tree: &mut Tree, input: &mut InputManager, env: &Env, parent: NodeId, label: &str) -> (NodeId, Rc<Cell<bool>>) {
    // lazer: SettingsPanel.CONTENT_MARGINS
    const CONTENT_MARGINS: f32 = 20.0;
    let root = named(tree, parent, "SettingsButton");
    tree.set_relative_size_axes(root, Axes::X);
    tree.set_width(root, 1.0);
    tree.set_height(root, 40.0);
    tree.set_margin(root, MarginPadding { top: -5.0, bottom: -5.0, left: 0.0, right: 0.0 });
    tree.set_padding(root, MarginPadding { top: 0.0, bottom: 0.0, left: CONTENT_MARGINS, right: CONTENT_MARGINS });
    let enabled = Rc::new(Cell::new(true));
    // OsuButton.Content
    let content = tree.add(root, Kind::Container);
    tree.set_anchor(content, Anchor::CENTRE);
    tree.set_origin(content, Anchor::CENTRE);
    tree.set_relative_size_axes(content, Axes::BOTH);
    tree.set_width(content, 1.0);
    tree.set_height(content, 1.0);
    tree.set_masking(content, true);
    tree.set_corner_radius(content, 5.0);
    tree.set_corner_exponent(content, 2.5);
    // `RoundedButton`: the background is `OverlayColourProvider.Colour3`, the triangles run from a fifth lighter (top) to it
    let base = env.provider.colour3();
    let bg = fill_box(tree, content);
    tree.set_anchor(bg, Anchor::CENTRE);
    tree.set_origin(bg, Anchor::CENTRE);
    tree.set_colour(bg, ColourInfo::from_color4(base));
    let tri = tree.add(content, Kind::Triangles);
    tree.set_type_name(tri, "TrianglesV2");
    tree.set_relative_size_axes(tri, Axes::BOTH);
    tree.set_width(tri, 1.0);
    tree.set_height(tri, 1.0);
    tree.triangles_mut(tri).thickness = 0.02;
    tree.set_triangles_spawn_ratio(tri, 0.6);
    tree.set_triangles_rng(tri, Box::new(crate::rng::next_single));
    tree.set_colour(tri, gradient_v(lighten(base, 0.2), base));
    let label = text(tree, content, label, font(Typeface::Torus, 16.0, FontWeight::Bold));
    tree.set_anchor(label, Anchor::CENTRE);
    tree.set_origin(label, Anchor::CENTRE);
    // OsuButton: `Hover` (alpha 0, additive) and `flashLayer` (alpha 0, additive, white at 0.5)
    let hover = fill_box(tree, content);
    tree.set_anchor(hover, Anchor::CENTRE);
    tree.set_origin(hover, Anchor::CENTRE);
    tree.set_alpha(hover, 0.0);
    tree.set_blending(hover, BlendingParameters::ADDITIVE);
    let flash = fill_box(tree, content);
    tree.set_alpha(flash, 0.0);
    tree.set_blending(flash, BlendingParameters::ADDITIVE);
    tree.set_colour(flash, ColourInfo::from_color4(Color4::new(1.0, 1.0, 1.0, 0.5)));
    add_hover_sounds(tree, input, root, HoverSampleSet::Button, true, env.playback.clone(), enabled.clone());
    tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    (root, enabled)
}

/// lazer: BeatmapOffsetControl
pub struct OffsetControl {
    pub root: NodeId,
    pub item: SliderItem,
    reference_container: NodeId,
    pub current: Rc<Num>,
    allow_adjust: Rc<Cell<bool>>,
    /// `lastPlayMedian`, `lastPlayUnstableRate`, `lastPlayBeatmapOffset`, and the score's id
    /// (`lastValidScore` as far as the applied-score marking needs it)
    last_play: Option<(f64, f64, f64, u64)>,
    /// `SessionStatics.LastAppliedOffsetScore` as a set of score ids (see `LoaderSettings`): shared
    /// with the loaders this session built before, so an applied score is never applied twice.
    applied_scores: Rc<std::cell::RefCell<std::collections::HashSet<u64>>>,
    calibrate: Option<NodeId>,
    /// the calibrate button's `Enabled` (what its hover sounds read) and the value the fade of its colour last saw
    calibrate_enabled: Option<Rc<Cell<bool>>>,
    calibrate_enabled_last: bool,
    calibrate_clicked: Rc<Cell<bool>>,
    auto_adjust: bool,
    /// `lastPlayGraph`
    graph: Option<TimingGraph>,
    /// `lastValidScore != null`
    has_valid_score: bool,
    /// the value `currentChanged` last saw
    seen_current: f64,
    out: Outbox,
    /// the word nodes of the "adjust the global offset" link
    pub global_offset_link_words: Vec<NodeId>,
}

/// lazer: `BeatmapOffsetControl.GetOffsetExplanatoryText`
pub fn offset_explanatory_text(offset: f64) -> String {
    let text = crate::number_format::to_standard_formatted_string(offset, false, false, 1, false);
    if text == "0" {
        return format!("{text} ms");
    }
    format!("{text} ms {}", if offset > 0.0 { "(hit objects appear earlier)" } else { "(hit objects appear later)" })
}

impl OffsetControl {
    #[allow(clippy::too_many_arguments)]
    pub fn new(tree: &mut Tree, input: &mut InputManager, env: &Env, parent: NodeId, current: Rc<Num>, allow_adjust: bool, auto_adjust: bool, applied_scores: Rc<std::cell::RefCell<std::collections::HashSet<u64>>>, out: Outbox) -> OffsetControl {
        let root = named(tree, parent, "BeatmapOffsetControl");
        tree.set_relative_size_axes(root, Axes::X);
        tree.set_width(root, 1.0);
        tree.set_auto_size_axes(root, Axes::Y);
        let flow = tree.add(root, Kind::FillFlow);
        tree.set_relative_size_axes(flow, Axes::X);
        tree.set_width(flow, 1.0);
        tree.set_auto_size_axes(flow, Axes::Y);
        tree.set_direction(flow, FillDirection::Vertical);
        tree.set_spacing(flow, v2(10.0, 10.0));
        let item = SliderItem::new(tree, input, env, flow, "OffsetSliderBar", "CustomSliderBar", "Audio offset (this beatmap)", current.clone(), 5.0);
        // lazer: `CustomSliderBar.TooltipText => GetOffsetExplanatoryText(Current.Value)`
        item.slider.set_tooltip_format(offset_explanatory_text);
        let reference_container = tree.add(flow, Kind::FillFlow);
        tree.set_spacing(reference_container, v2(10.0, 10.0));
        tree.set_direction(reference_container, FillDirection::Vertical);
        tree.set_relative_size_axes(reference_container, Axes::X);
        tree.set_width(reference_container, 1.0);
        tree.set_auto_size_axes(reference_container, Axes::Y);
        // `Current.Disabled = !allowOffsetAdjust` (the first `Update`)
        current.disabled.set(!allow_adjust);
        OffsetControl { root, item, reference_container, current, allow_adjust: Rc::new(Cell::new(allow_adjust)), last_play: None, applied_scores, calibrate: None, calibrate_enabled: None, calibrate_enabled_last: true, calibrate_clicked: Rc::new(Cell::new(false)), auto_adjust, graph: None, has_valid_score: false, seen_current: 0.0, out, global_offset_link_words: Vec::new() }
    }

    /// `OnPressed(GlobalAction.IncreaseOffset / DecreaseOffset)`: 1 ms a press
    pub fn adjust(&self, delta: f64) -> bool {
        if !self.current.disabled.get() {
            self.current.add(delta);
        }
        true
    }

    /// lazer: BeatmapOffsetControl.scoreChanged, the "Previous play" part: the label, the hit-event timing graph, the average hit error,
    /// the calibrate button, and the "adjust the global offset" link.
    pub fn set_reference_score(&mut self, tree: &mut Tree, input: &mut InputManager, env: &Env, score: Option<ReferenceScore>) {
        let Some(score) = score else { return };
        // lazer: BeatmapOffsetControl.scoreChanged: `if (score.NewValue.Equals(lastAppliedScore.Value)) return;`
        if score.id != 0 && self.applied_scores.borrow().contains(&score.id) {
            return;
        }
        // `lastValidScore != null && !hasEnoughUsableEvents`: keep displaying the old one
        let enough = score.timed_hit_events >= 50;
        if self.has_valid_score && !enough {
            return;
        }
        let mut kids = tree.node(self.reference_container).children.clone();
        for k in kids.drain(..) {
            env.circulars.forget_subtree(tree, k);
            tree.remove(k);
        }
        self.graph = None;
        self.calibrate = None;
        self.global_offset_link_words.clear();
        text(tree, self.reference_container, "Previous play:", style_body());
        if !enough {
            let flow = add_osu_text_flow(tree, self.reference_container);
            tree.set_text_flow_auto_size_axes(flow, Axes::Y);
            tree.set_relative_size_axes(flow.outer, Axes::X);
            tree.set_width(flow.outer, 1.0);
            tree.set_colour(flow.outer, ColourInfo::from_color4(hex_colour("ff6666")));
            osu_text_flow_add_text(tree, flow, "Previous play too short to use for calibration", &style_body(), None);
            return;
        }
        self.has_valid_score = true;
        self.last_play = Some((score.median_hit_error, score.unstable_rate, self.current.get(), score.id));
        // `new HitEventTimingDistributionGraph(hitEvents) { RelativeSizeAxes = X, Height = 50 }`
        let circulars = env.circulars.clone();
        self.graph = TimingGraph::new(tree, Rc::new(move |n| circulars.add(n)), self.reference_container, &score.hit_events, 50.0);
        // `new AverageHitError(hitEvents) { FontSize = OsuFont.Style.Caption1.Size }`
        average_hit_error_item(tree, self.reference_container, &score.hit_events, style_caption1().size);
        // `calibrateFromLastPlayButton = new SettingsButton { Text = CalibrateUsingLastPlay }`
        let (button, enabled) = settings_button(tree, input, env, self.reference_container, "Calibrate using last play");
        self.calibrate = Some(button);
        self.calibrate_enabled = Some(enabled);
        self.calibrate_enabled_last = true;
        self.seen_current = self.current.get();
        // `offsetText = new LinkFlowContainer { RelativeSizeAxes = X, AutoSizeAxes = Y }`
        let flow = tree.add_text_flow(self.reference_container, "LinkFlowContainer");
        tree.set_type_name(flow.inner, "LinkFlow");
        tree.set_relative_size_axes(flow.outer, Axes::X);
        tree.set_width(flow.outer, 1.0);
        tree.set_text_flow_auto_size_axes(flow, Axes::Y);
        if self.auto_adjust && !self.current.disabled.get() {
            let changed = self.apply_suggested();
            // `currentChanged` ran inside `applySuggestedOffset` (the graph follows the new offset), then the button is hidden
            self.current_changed();
            tree.set_alpha(button, 0.0);
            if changed {
                let value = crate::number_format::to_standard_formatted_string(self.current.get(), false, false, 1, false);
                osu_text_flow_add_text(tree, flow, &format!("Beatmap offset was adjusted to {value} ms."), &style_caption1(), None);
                tree.text_flow_new_line(flow, true);
            }
        }
        let caption2 = style_caption2();
        osu_text_flow_add_text(tree, flow, "You can also ", &caption2, None);
        // lazer: BeatmapOffsetControl.cs BeatmapOffsetControl.scoreChanged (`offsetText.AddLink("adjust the global offset", ...)`)
        // lazer: DrawableLinkCompiler.cs DrawableLinkCompiler + OsuHoverContainer.cs OsuHoverContainer
        let words = osu_text_flow_add_text(tree, flow, "adjust the global offset", &caption2, None);
        self.global_offset_link_words = words.clone();
        let idle = env.provider.light2();
        // lazer: OsuColour.Yellow
        let hover = hex_colour("ffcc22");
        for &word in &words {
            tree.set_colour(word, ColourInfo::from_color4(idle));
        }
        let all_words: Rc<[NodeId]> = words.into();
        // lazer: `LinkFlowContainer.AddLink` adds the words, then a `DrawableLinkCompiler` over them (left out of the flow layout)
        let compiler = named(tree, flow.inner, "DrawableLinkCompiler");
        tree.set_relative_size_axes(compiler, Axes::BOTH);
        tree.set_size(compiler, v2(1.0, 1.0));
        tree.set_input(compiler, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        // `DrawableLinkCompiler.ReceivePositionalInputAt`: any of the parts, not the compiler's own quad
        let hit_parts = all_words.clone();
        let hit = tree.register_hit_fn(move |tree, _, pos| hit_parts.iter().any(|&w| tree.receive_positional_input_at(w, pos)));
        tree.set_hit_test(compiler, HitTest::Custom(hit));
        // `OsuHoverContainer`'s children: the hover sounds and the (empty) content
        let sounds = named(tree, compiler, "LinkHoverSounds");
        tree.set_relative_size_axes(sounds, Axes::BOTH);
        tree.set_size(sounds, v2(1.0, 1.0));
        let content = tree.add(compiler, Kind::Container);
        tree.set_relative_size_axes(content, Axes::BOTH);
        tree.set_size(content, v2(1.0, 1.0));
        let hovered = Rc::new(Cell::new(false));
        let last_playback = env.playback.clone();
        let out = self.out.clone();
        input.set_handler(
            compiler,
            Box::new(move |tree, ctx, ev| match &ev.kind {
                EventKind::Hover => {
                    if !hovered.get() {
                        hovered.set(true);
                        // lazer: OsuHoverContainer.fadeIn over the parts (`EffectTargets`)
                        for &w in all_words.iter() {
                            tree.apply_op(w, Op::FadeColour { colour: ColourInfo::from_color4(hover), duration: 500.0, easing: Easing::OutQuint });
                        }
                        // lazer: HoverSounds.OnHover
                        if ev.mouse_buttons.is_empty() {
                            crate::hover::play_hover_sample(ctx, ev.time, &last_playback, HoverSampleSet::Default, true);
                        }
                    }
                    true
                }
                EventKind::HoverLost => {
                    if hovered.get() {
                        hovered.set(false);
                        // lazer: OsuHoverContainer.fadeOut
                        for &w in all_words.iter() {
                            tree.apply_op(w, Op::FadeColour { colour: ColourInfo::from_color4(idle), duration: 500.0, easing: Easing::OutQuint });
                        }
                    }
                    false
                }
                EventKind::Click { button: MouseButton::Left, .. } => {
                    // lazer: HoverClickSounds.OnClick
                    crate::hover::play_click_sample(ctx, HoverSampleSet::Default, true);
                    // lazer: BeatmapOffsetControl.scoreChanged -> settings?.ShowAtControl<AudioOffsetAdjustControl>()
                    out.push(PlayerLoaderEvent::OpenGlobalOffset);
                    true
                }
                _ => false,
            }),
        );
        osu_text_flow_add_text(tree, flow, " based off this play.", &caption2, None);
    }

    /// lazer: BeatmapOffsetControl.currentChanged (the parts that touch the display).
    fn current_changed(&mut self) {
        self.seen_current = self.current.get();
        if let Some((_, _, at, _)) = self.last_play
            && let Some(g) = self.graph.as_mut()
        {
            // negative is applied here because the play graph is considering a hit offset, not track; `adjustmentSinceLastPlay`
            g.update_offset(-(at - self.current.get()));
        }
    }

    /// Registers the click handler of the calibrate button (call right after `set_reference_score`).
    pub fn wire_calibrate(&self, input: &mut InputManager) {
        if let Some(b) = self.calibrate {
            let c = self.calibrate_clicked.clone();
            input.set_handler(
                b,
                Box::new(move |_t, _c, ev| match &ev.kind {
                    EventKind::Click { .. } => {
                        c.set(true);
                        true
                    }
                    _ => false,
                }),
            );
        }
    }

    fn apply_suggested(&self) -> bool {
        let Some((median, ur, at, id)) = self.last_play else { return false };
        let last = self.current.get();
        self.current.set(compute_suggested_offset(median, ur, at));
        // lazer: BeatmapOffsetControl.applySuggestedOffset: `lastAppliedScore.Value = lastValidScore`
        if id != 0 {
            self.applied_scores.borrow_mut().insert(id);
        }
        (self.current.get() - last).abs() > (self.current.precision() / 2.0)
    }

    pub fn update(&mut self, tree: &mut Tree, now: f64) {
        // Update: `Current.Disabled = !allow`
        self.current.disabled.set(!self.allow_adjust.get());
        // `calibrateFromLastPlayButton.Enabled.Value = allow && !Precision.AlmostEquals(suggestedOffset, Current.Value, Current.Precision / 2)`
        if let (Some(button), Some(enabled), Some((median, ur, at, _))) = (self.calibrate, self.calibrate_enabled.clone(), self.last_play) {
            let suggested = compute_suggested_offset(median, ur, at);
            let on = self.allow_adjust.get() && (suggested - self.current.get()).abs() > self.current.precision() / 2.0;
            enabled.set(on);
            if on != self.calibrate_enabled_last {
                self.calibrate_enabled_last = on;
                // lazer: OsuButton `Enabled.BindValueChanged(_ => this.FadeColour(dimColour, 200, Easing.OutQuint))`
                let dim = if on { Color4::new(1.0, 1.0, 1.0, 1.0) } else { Color4::new(0.501_960_8, 0.501_960_8, 0.501_960_8, 1.0) };
                tree.apply_op(button, Op::FadeColour { colour: ColourInfo::from_color4(dim), duration: 200.0, easing: Easing::OutQuint });
            }
        }
        if self.calibrate_clicked.replace(false) && !self.current.disabled.get() && self.calibrate_enabled_last {
            self.apply_suggested();
        }
        if self.current.get() != self.seen_current {
            self.current_changed();
            // "Calibration button may be hidden due to automatic offset adjustment, but it should be visible when the user manually
            // adjusts their offset away from the applied suggestion": `calibrateFromLastPlayButton?.Show()`
            if let Some(b) = self.calibrate {
                tree.set_alpha(b, 1.0);
            }
        }
        if let Some(g) = self.graph.as_mut() {
            g.update(tree);
        }
        self.item.update(tree, now);
    }
}

// ---- the groups ----

/// What the three groups edit: the config values and the handles to the controls.
pub struct Groups {
    pub visual: SettingsGroup,
    pub audio: SettingsGroup,
    pub input: SettingsGroup,
    pub sliders: Vec<SliderItem>,
    pub checks: Vec<CheckItem>,
    pub offset: OffsetControl,
    pub dim: Rc<Num>,
    pub blur: Rc<Num>,
    pub combo_normalisation: Rc<Num>,
    pub hitsound_volume: Rc<Num>,
    pub show_storyboard: Rc<Flag>,
    pub beatmap_skins: Rc<Flag>,
    pub beatmap_colours: Rc<Flag>,
    pub beatmap_hitsounds: Rc<Flag>,
    pub disable_clicks: Rc<Flag>,
}

impl Groups {
    /// The parts lazer adds in a button's own load (see `RevertButton::late_build`); call after the first `Tree::update`.
    pub fn late_build(&self, tree: &mut Tree) {
        for s in &self.sliders {
            s.shell.revert.late_build(tree);
        }
        for c in &self.checks {
            c.shell.revert.late_build(tree);
        }
        self.offset.item.shell.revert.late_build(tree);
    }

    /// `VisualSettings`, `AudioSettings`, `InputSettings` added to `flow` (`PlayerSettings`), their `load` done.
    #[allow(clippy::too_many_arguments)]
    pub fn new(tree: &mut Tree, input: &mut InputManager, env: &Env, flow: NodeId, values: &LoaderSettings, config: &LoaderConfig, out: &Outbox) -> Groups {
        // OsuConfigManager's bindables
        let dim = Num::new(values.dim, 0.7, 0.0, 1.0, 0.01, false);
        let blur = Num::new(values.blur, 0.0, 0.0, 1.0, 0.01, false);
        let combo = Num::new(values.combo_colour_normalisation as f64, 0.2f32 as f64, 0.0, 1.0, 0.01f32 as f64, true);
        let volume = Num::new(values.hitsound_volume, 0.6, 0.0, 1.0, 0.01, false);
        let storyboard = Flag::new(values.show_storyboard, true);
        let skins = Flag::new(values.beatmap_skins, true);
        let colours = Flag::new(values.beatmap_colours, true);
        let hitsounds = Flag::new(values.beatmap_hitsounds, true);
        let clicks = Flag::new(values.disable_clicks, false);
        let offset_num = Num::new(values.offset, 0.0, -50.0, 50.0, 0.1, false);
        {
            let o = out.clone();
            dim.on_change(move |v| o.push(PlayerLoaderEvent::DimChanged(v)));
            let o = out.clone();
            blur.on_change(move |v| o.push(PlayerLoaderEvent::BlurChanged(v)));
            let o = out.clone();
            combo.on_change(move |v| o.push(PlayerLoaderEvent::ComboColourNormalisationChanged(v as f32)));
            let o = out.clone();
            volume.on_change(move |v| o.push(PlayerLoaderEvent::HitsoundVolumeChanged(v)));
            let o = out.clone();
            storyboard.on_change(move |v| o.push(PlayerLoaderEvent::ShowStoryboardChanged(v)));
            let o = out.clone();
            skins.on_change(move |v| o.push(PlayerLoaderEvent::BeatmapSkinsChanged(v)));
            let o = out.clone();
            colours.on_change(move |v| o.push(PlayerLoaderEvent::BeatmapColoursChanged(v)));
            let o = out.clone();
            hitsounds.on_change(move |v| o.push(PlayerLoaderEvent::BeatmapHitsoundsChanged(v)));
            let o = out.clone();
            clicks.on_change(move |v| o.push(PlayerLoaderEvent::DisableClicksChanged(v)));
            let o = out.clone();
            offset_num.on_change(move |v| o.push(PlayerLoaderEvent::OffsetChanged(v)));
        }
        let visual = SettingsGroup::new(tree, input, env, flow, "VisualSettings", "Visual settings");
        let mut sliders = Vec::new();
        let mut checks = Vec::new();
        let vc = visual.content;
        sliders.push(SliderItem::new(tree, input, env, vc, "PlayerSliderBar", "SliderBar", "Background dim", dim.clone(), 0.0));
        // `DisplayAsPercentage = true`
        sliders.last().expect("pushed").slider.set_display_as_percentage(true);
        sliders.push(SliderItem::new(tree, input, env, vc, "PlayerSliderBar", "SliderBar", "Background blur", blur.clone(), 0.0));
        // `DisplayAsPercentage = true`
        sliders.last().expect("pushed").slider.set_display_as_percentage(true);
        checks.push(CheckItem::new(tree, input, env, vc, "Storyboard / video", storyboard.clone()));
        checks.push(CheckItem::new(tree, input, env, vc, "Beatmap skins", skins.clone()));
        checks.push(CheckItem::new(tree, input, env, vc, "Beatmap colours", colours.clone()));
        sliders.push(SliderItem::new(tree, input, env, vc, "PlayerSliderBar", "SliderBar", "Combo colour normalisation", combo.clone(), 0.0));
        // `DisplayAsPercentage = true`
        sliders.last().expect("pushed").slider.set_display_as_percentage(true);
        let audio = SettingsGroup::new(tree, input, env, flow, "AudioSettings", "Audio settings");
        let ac = audio.content;
        checks.push(CheckItem::new(tree, input, env, ac, "Beatmap hitsounds", hitsounds.clone()));
        sliders.push(SliderItem::new(tree, input, env, ac, "PlayerSliderBar", "SliderBar", "Hitsound volume", volume.clone(), 0.01));
        // `DisplayAsPercentage = true`
        sliders.last().expect("pushed").slider.set_display_as_percentage(true);
        let offset = OffsetControl::new(tree, input, env, ac, offset_num, config.allow_offset_adjust, values.auto_adjust_offset, values.applied_offset_scores.clone(), out.clone());
        let inp = SettingsGroup::new(tree, input, env, flow, "InputSettings", "Input settings");
        checks.push(CheckItem::new(tree, input, env, inp.content, "Disable clicks during gameplay", clicks.clone()));
        Groups {
            visual,
            audio,
            input: inp,
            sliders,
            checks,
            offset,
            dim,
            blur,
            combo_normalisation: combo,
            hitsound_volume: volume,
            show_storyboard: storyboard,
            beatmap_skins: skins,
            beatmap_colours: colours,
            beatmap_hitsounds: hitsounds,
            disable_clicks: clicks,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// lazer: `BeatmapOffsetControl.GetOffsetExplanatoryText`
    #[test]
    fn offset_tooltip_text() {
        assert_eq!(offset_explanatory_text(0.0), "0 ms");
        assert_eq!(offset_explanatory_text(12.0), "12 ms (hit objects appear earlier)");
        assert_eq!(offset_explanatory_text(-3.5), "-3.5 ms (hit objects appear later)");
        assert_eq!(offset_explanatory_text(0.04), "0 ms");
    }
}
