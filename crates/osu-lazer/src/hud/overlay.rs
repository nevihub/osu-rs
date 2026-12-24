//! `HUDOverlay` and the default skin layouts.
//!
//! lazer: osu.Game/Screens/Play/HUDOverlay.cs HUDOverlay
//! lazer: osu.Game/Skinning/ArgonSkin.cs ArgonSkin.GetDrawableComponent, osu.Game/Skinning/TrianglesSkin.cs
//! TrianglesSkin.GetDrawableComponent (`GlobalSkinnableContainers.MainHUDComponents`, with and without a ruleset),
//! osu.Game/Skinning/SkinnableContainer.cs, osu.Game/Skinning/DefaultSkinComponentsContainer.cs
//!
//! Not modelled: `ShouldBeConsideredForInput` (no input here yet), the `ToggleInGameInterface` key (Shift+Tab; the host's Tab is
//! osu-rs's scoreboard), `ScheduleAfterChildren` of the `DefaultSkinComponentsContainer` (the layout is applied in the first
//! `post_update`, which is the same moment, one frame in). The `HUDVisibilityMode` setting and the hold-for-HUD key are
//! [`Hud::set_visibility`]'s inputs, fed by the host each frame.

use super::breaks::BreakOverlay;
use super::counter_text::CounterStores;
use super::counters::*;
use super::default_progress::DefaultSongProgress;
use super::failing::FailingLayer;
use super::feed::*;
use super::health::{HealthDisplay, MAIN_PATH_RADIUS};
use super::hit_error::BarHitErrorMeter;
use super::hold::HoldForMenuButton;
use super::keys::KeyCounterDisplay;
use super::leaderboard::GameplayLeaderboard;
use super::legacy::counters::{LegacyAccuracyCounter, LegacyComboCounter, LegacyScoreCounter};
use super::legacy::health::LegacyHealthDisplay;
use super::legacy::hit_error::LegacyBarHitErrorMeter;
use super::legacy::keys::LegacyKeyCounterDisplay;
use super::legacy::progress::LegacySongProgress;
use super::legacy::skin::{LegacyHudSkin, STABLE_MAGIC_SCALE_FACTOR};
use super::mods::ModDisplay;
use super::progress::SongProgress;
use super::skip::SkipOverlay;
use super::spectators::SpectatorList;
use super::textures::HudTextures;
use super::triangles::*;
use super::util::*;
use osu_ui::*;

/// Which skin's default layout the HUD takes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HudSkin {
    Argon,
    Triangles,
    /// A file (legacy) skin: `LegacySkin`'s layout and the osu! ruleset's `OsuLegacySkinTransformer` (`HudConfig::legacy` has its pictures).
    Legacy,
}

/// `HUDOverlay.FADE_DURATION` and `FADE_EASING`.
pub const FADE_DURATION: f64 = 300.0;
pub const FADE_EASING: Easing = Easing::OutQuint;

/// `HUDVisibilityMode` (`OsuSetting.HUDVisibilityMode`, default `Always`): whether the HUD's hide targets show during a play.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HudVisibilityMode {
    Never,
    HideDuringGameplay,
    Always,
}

/// What the host chooses when it builds a HUD.
pub struct HudConfig {
    pub skin: HudSkin,
    pub setup: HudSetup,
    /// The glyph stores of `ArgonCounterSpriteText` (`fonts::CounterFonts`, added with `Tree::add_font_store`).
    pub counter_stores: CounterStores,
    /// The textures of the key counters, the mod icons and the avatars.
    pub textures: HudTextures,
    /// Beatmap time for the progress, break and skip overlays (`IGameplayClock`).
    pub clock: ClockId,
    /// `PlayfieldSkinLayer`'s place in the HUD's own units (`DrawableRuleset.Playfield.SkinnableComponentScreenSpaceDrawQuad` mapped
    /// into the HUD): position and size. The playfield decides it; the host passes it on.
    pub playfield_skin_layer: (Vec2, Vec2),
    /// The pictures and glyph stores of a file skin; required by `HudSkin::Legacy`, ignored by the others.
    pub legacy: Option<LegacyHudSkin>,
}

/// The components of `ArgonSkin`'s `MainHUDComponents` (without a ruleset).
struct ArgonParts {
    wedges: [NodeId; 2],
    health_line: NodeId,
    score: ScoreCounter,
    accuracy: AccuracyCounter,
    pp: PerformancePointsCounter,
    combo: ComboCounter,
    health: HealthDisplay,
    song_progress: SongProgress,
    key_counter: KeyCounterDisplay,
}

/// The components of `TrianglesSkin`'s `MainHUDComponents` (without a ruleset).
struct TrianglesParts {
    combo: DefaultComboCounter,
    score: DefaultScoreCounter,
    accuracy: DefaultAccuracyCounter,
    health: DefaultHealthDisplay,
    song_progress: DefaultSongProgress,
    key_counter: DefaultKeyCounterDisplay,
    pp: TrianglesPerformancePointsCounter,
}

/// The components of `LegacySkin`'s `MainHUDComponents` (without a ruleset) and of the osu! ruleset's `OsuLegacySkinTransformer` (with it).
struct LegacyParts {
    score: LegacyScoreCounter,
    accuracy: LegacyAccuracyCounter,
    song_progress: LegacySongProgress,
    health: LegacyHealthDisplay,
    combo: LegacyComboCounter,
    key_counter: LegacyKeyCounterDisplay,
    hit_error: LegacyBarHitErrorMeter,
}

enum Parts {
    Argon(Box<ArgonParts>),
    Triangles(Box<TrianglesParts>),
    Legacy(Box<LegacyParts>),
}

pub struct Hud {
    pub root: NodeId,
    pub setup: HudSetup,
    pub skin: HudSkin,
    /// `mainComponents` and `rulesetComponents` (the `HUDComponentsContainer`s) and the layouts' own containers.
    pub main_components: NodeId,
    pub ruleset_components: NodeId,
    pub main_content: NodeId,
    pub ruleset_content: NodeId,
    pub playfield_layer: NodeId,
    pub top_right: NodeId,
    pub bottom_right: NodeId,
    pub top_left: NodeId,
    parts: Parts,
    leaderboard: NodeId,
    pub gameplay_leaderboard: GameplayLeaderboard,
    /// `Player`'s `BreakOverlay` and `SkipIntroOverlay`, siblings of the HUD in `parent`.
    pub break_overlay: BreakOverlay,
    pub skip: Option<SkipOverlay>,
    parent: NodeId,
    skip_built: bool,
    cursor: Vec2,
    clock: ClockId,
    pub mod_display: ModDisplay,
    pub hold: HoldForMenuButton,
    spectators: SpectatorList,
    /// osu-rs practice extra: the watched replay's UR/MEAN counters (Argon and Triangles skins only;
    /// the legacy skin keeps the stable look's plain readout line in the app).
    hit_error_readout: Option<HitErrorReadout>,
    hit_errors: Vec<BarHitErrorMeter>,
    uprights: Uprights,
    circulars: Vec<NodeId>,
    failing: FailingLayer,
    layout_applied: bool,
    last_time: Option<f64>,
    /// `ScoreProcessor.Combo` of the last frame.
    last_combo: Option<i32>,
    animation_time: f64,
    animation_clock: Option<ClockId>,
    playback_rate: f64,
    show_hud: bool,
    /// `OsuSetting.ScoreDisplayMode` is `ScoringMode.Classic` (the score counters and the gameplay leaderboard show `HudState::classic_score`).
    classic_score: bool,
    /// The components of each `SkinnableContainer` (`Components`), for `HUDOverlay.Update`.
    main_list: Vec<NodeId>,
    ruleset_list: Vec<NodeId>,
}

impl Hud {
    /// `new HUDOverlay(drawableRuleset, mods, configuration)` and its children, loaded, in `parent`.
    pub fn new(tree: &mut Tree, parent: NodeId, cfg: HudConfig) -> Hud {
        super::textures::install_icons(&cfg.textures.icons);
        let root = composite(tree, parent, "HUDOverlay");
        tree.set_clock(root, Some(cfg.clock));
        tree.set_anchor(root, Anchor::CENTRE);
        tree.set_origin(root, Anchor::CENTRE);
        fill_parent(tree, root);

        // Container { Alpha = ShowFailingOverlay ? 1 : 0, Child = FailingLayer }
        let failing_holder = composite(tree, root, "Container");
        fill_parent(tree, failing_holder);
        let failing = FailingLayer::add(tree, failing_holder);

        // judgementCountController, clicksPerSecondController, InputCountController: components without a look
        let jcc = composite(tree, root, "JudgementCountController");
        let _ = jcc;
        let cps = composite(tree, root, "ClicksPerSecondController");
        fill_parent(tree, cps);
        let icc = composite(tree, root, "InputCountController");
        // replayLoaded: InputCountController.Margin = new MarginPadding(10) { Bottom = 30 }
        tree.set_margin(icc, MarginPadding { top: 10.0, left: 10.0, right: 10.0, bottom: if cfg.setup.replay_loaded { 30.0 } else { 10.0 } });

        // mainComponents = new HUDComponentsContainer { AlwaysPresent = true }: RelativeSizeAxes = Both
        let main_components = composite(tree, root, "HUDComponentsContainer");
        fill_parent(tree, main_components);
        tree.set_always_present(main_components, true);
        let ruleset_components = composite(tree, root, "HUDComponentsContainer");
        fill_parent(tree, ruleset_components);
        tree.set_always_present(ruleset_components, true);
        let playfield_layer = composite(tree, root, "SkinnableContainer");
        tree.set_always_present(playfield_layer, true);
        // the layer's skin component (no components in the default skins): a `Container` filling it
        let playfield_content = composite(tree, playfield_layer, "Container");
        fill_parent(tree, playfield_content);
        let top_right = tree.add(root, Kind::FillFlow);
        let bottom_right = tree.add(root, Kind::FillFlow);
        let top_left = tree.add(root, Kind::FillFlow);

        // TopRightElements, BottomRightElements, TopLeftElements
        tree.set_anchor(top_right, Anchor::TOP_RIGHT);
        tree.set_origin(top_right, Anchor::TOP_RIGHT);
        tree.set_always_present(top_right, true);
        tree.set_margin(top_right, MarginPadding::all(10.0));
        tree.set_spacing(top_right, v2(10.0, 10.0));
        tree.set_auto_size_axes(top_right, Axes::BOTH);
        tree.set_direction(top_right, FillDirection::Vertical);
        tree.set_anchor(bottom_right, Anchor::BOTTOM_RIGHT);
        tree.set_origin(bottom_right, Anchor::BOTTOM_RIGHT);
        tree.set_margin(bottom_right, MarginPadding::all(10.0));
        tree.set_spacing(bottom_right, v2(10.0, 10.0));
        tree.set_auto_size_axes(bottom_right, Axes::BOTH);
        // lazer: HUDOverlay.cs BottomRightElements (`LayoutDuration = FADE_DURATION / 2`, `LayoutEasing = FADE_EASING`): a child
        // joining or resizing slides the others to their new layout positions over 150 ms instead of snapping
        tree.set_layout_duration(bottom_right, (FADE_DURATION / 2.0) as f32);
        tree.set_layout_easing(bottom_right, FADE_EASING);
        tree.set_direction(bottom_right, FillDirection::Vertical);
        tree.set_auto_size_axes(top_left, Axes::BOTH);
        tree.set_direction(top_left, FillDirection::Vertical);
        tree.set_padding(top_left, MarginPadding::all(44.0));
        tree.set_spacing(top_left, v2(5.0, 5.0));

        // lazer: HUDOverlay.cs HUDOverlay.LoadComplete binds the mod fade to replayLoaded alone.
        let mod_display = ModDisplay::add_with_mods(tree, top_right, &cfg.setup.hud_mods, &cfg.textures, cfg.setup.replay_loaded, true);
        // lazer: KeyCounterDisplay.cs KeyCounterDisplay.UpdateVisibility
        let show_keys = cfg.setup.replay_loaded || cfg.setup.key_overlay;

        // the skin's containers: SkinnableContainer.Reload wraps the skin's `DefaultSkinComponentsContainer`
        let main_content = composite(tree, main_components, "DefaultSkinComponentsContainer");
        fill_parent(tree, main_content);
        let ruleset_content = composite(tree, ruleset_components, "DefaultSkinComponentsContainer");
        fill_parent(tree, ruleset_content);
        let mut uprights = Uprights::default();
        let mut circulars = Vec::new();
        // BottomRightElements: `HoldToQuit = CreateHoldForMenuButton()`
        let hold = HoldForMenuButton::add(tree, bottom_right, &mut circulars);
        // the ruleset container's first child is the leaderboard in the Argon and Triangles skins (in the legacy layout it is the fourth);
        // the Argon skin's combo counter follows it
        let mut gameplay_leaderboard = (cfg.skin != HudSkin::Legacy).then(|| GameplayLeaderboard::add(tree, ruleset_content, &cfg.setup, &cfg.textures));

        let (parts, main_list, spectators, hit_errors) = match cfg.skin {
            HudSkin::Argon => {
                // ArgonSkin.GetDrawableComponent, MainHUDComponents without a ruleset
                let wedge0 = argon_wedge_piece(tree, main_content, v2(380.0, 72.0), Vec2::ZERO);
                let wedge1 = argon_wedge_piece(tree, main_content, v2(380.0, 72.0), v2(4.0, 5.0));
                let score = ScoreCounter::add(tree, main_content, cfg.counter_stores);
                let health = HealthDisplay::add(tree, main_content);
                let health_line = box_element(tree, main_content);
                let accuracy = AccuracyCounter::add(tree, main_content, cfg.counter_stores);
                let pp = PerformancePointsCounter::add(tree, main_content, cfg.counter_stores);
                tree.set_scale(pp.root, v2(0.8, 0.8));
                let song_progress = SongProgress::add(tree, main_content, &mut uprights, &cfg.setup);
                let key_counter = KeyCounterDisplay::add(tree, main_content, &mut uprights, &mut circulars, show_keys);
                let list = vec![wedge0, wedge1, score.root, health.root, health_line, accuracy.root, pp.root, song_progress.root, key_counter.root];
                // `with a ruleset` follows below; the combo counter is part of it
                let combo = ComboCounter::add(tree, ruleset_content, cfg.counter_stores);
                tree.set_scale(combo.root, v2(1.3, 1.3));
                tree.set_anchor(combo.root, Anchor::BOTTOM_LEFT);
                tree.set_origin(combo.root, Anchor::BOTTOM_LEFT);
                let spectators = SpectatorList::add(tree, ruleset_content);
                let hit_error_a = BarHitErrorMeter::add(tree, ruleset_content, &mut uprights, &mut circulars, &cfg.setup);
                let hit_error_b = BarHitErrorMeter::add(tree, ruleset_content, &mut uprights, &mut circulars, &cfg.setup);
                let parts = ArgonParts { wedges: [wedge0, wedge1], health_line, score, accuracy, pp, combo, health, song_progress, key_counter };
                (Parts::Argon(Box::new(parts)), list, spectators, vec![hit_error_a, hit_error_b])
            }
            HudSkin::Triangles => {
                // TrianglesSkin.GetDrawableComponent, MainHUDComponents without a ruleset
                let combo = DefaultComboCounter::add(tree, main_content);
                let score = DefaultScoreCounter::add(tree, main_content);
                let accuracy = DefaultAccuracyCounter::add(tree, main_content);
                let health = DefaultHealthDisplay::add(tree, main_content);
                let song_progress = DefaultSongProgress::add(tree, main_content, &mut uprights, &cfg.setup);
                let key_counter = DefaultKeyCounterDisplay::add(tree, main_content, &cfg.textures, show_keys);
                let pp = TrianglesPerformancePointsCounter::add(tree, main_content);
                let list = vec![combo.root, score.root, accuracy.root, health.root, song_progress.root, key_counter.root, pp.root];
                // ... with a ruleset
                let spectators = SpectatorList::add(tree, ruleset_content);
                let hit_error_a = BarHitErrorMeter::add(tree, ruleset_content, &mut uprights, &mut circulars, &cfg.setup);
                let hit_error_b = BarHitErrorMeter::add(tree, ruleset_content, &mut uprights, &mut circulars, &cfg.setup);
                (Parts::Triangles(Box::new(TrianglesParts { combo, score, accuracy, health, song_progress, key_counter, pp })), list, spectators, vec![hit_error_a, hit_error_b])
            }
            HudSkin::Legacy => {
                let skin = cfg.legacy.as_ref().expect("HudSkin::Legacy needs HudConfig::legacy (the skin's pictures)");
                // LegacySkin.GetDrawableComponent, MainHUDComponents without a ruleset
                let score = LegacyScoreCounter::add(tree, main_content, &skin.score_font);
                let accuracy = LegacyAccuracyCounter::add(tree, main_content, &skin.score_font);
                let song_progress = LegacySongProgress::add(tree, main_content, &mut circulars, &cfg.setup);
                // to match stable, health bars are in front of everything else
                let health = LegacyHealthDisplay::add(tree, main_content, &skin.health);
                let list = vec![score.root, accuracy.root, song_progress.root, health.root];
                // OsuLegacySkinTransformer.GetDrawableComponent, MainHUDComponents with the osu! ruleset
                let combo = LegacyComboCounter::add(tree, ruleset_content, &skin.combo_font);
                let key_counter = LegacyKeyCounterDisplay::add(tree, ruleset_content, &mut uprights, skin, show_keys);
                let spectators = SpectatorList::add(tree, ruleset_content);
                let leaderboard = GameplayLeaderboard::add(tree, ruleset_content, &cfg.setup, &cfg.textures);
                gameplay_leaderboard = Some(leaderboard);
                let hit_error = LegacyBarHitErrorMeter::add(tree, ruleset_content, &cfg.setup);
                let parts = LegacyParts { score, accuracy, song_progress, health, combo, key_counter, hit_error };
                (Parts::Legacy(Box::new(parts)), list, spectators, Vec::new())
            }
        };
        let gameplay_leaderboard = gameplay_leaderboard.expect("the gameplay leaderboard of every skin");
        let leaderboard = gameplay_leaderboard.root;
        let mut ruleset_list = vec![leaderboard];
        match &parts {
            Parts::Argon(a) => ruleset_list.push(a.combo.root),
            Parts::Triangles(_) => {}
            // the order of the layout's components
            Parts::Legacy(l) => ruleset_list = vec![l.combo.root, l.key_counter.root, spectators.root, leaderboard, l.hit_error.root],
        }
        if !matches!(parts, Parts::Legacy(_)) {
            ruleset_list.push(spectators.root);
            ruleset_list.extend(hit_errors.iter().map(|m| m.root));
        }

        // osu-rs practice extra: UR/MEAN counters above the key counter (bottom right, beside the
        // playfield), hidden until the host hands values over; positioned in `post_update`.
        let hit_error_readout = (cfg.skin != HudSkin::Legacy).then(|| {
            let ro = HitErrorReadout::add(tree, main_content, cfg.counter_stores);
            tree.set_anchor(ro.root, Anchor::BOTTOM_RIGHT);
            tree.set_origin(ro.root, Anchor::BOTTOM_RIGHT);
            tree.set_alpha(ro.root, 0.0);
            ro
        });

        let (pos, size) = cfg.playfield_skin_layer;
        tree.set_position(playfield_layer, pos);
        tree.set_size(playfield_layer, size);

        // Player: `BreakOverlay` follows the HUD in the container; the skip overlay is built in the first frame (it reads the clock's time)
        let break_overlay = BreakOverlay::add(tree, parent, &cfg.setup, cfg.clock, &mut circulars);

        Hud {
            root,
            setup: cfg.setup,
            skin: cfg.skin,
            main_components,
            ruleset_components,
            main_content,
            ruleset_content,
            playfield_layer,
            top_right,
            bottom_right,
            top_left,
            parts,
            leaderboard,
            gameplay_leaderboard,
            break_overlay,
            skip: None,
            parent,
            skip_built: false,
            classic_score: false,
            cursor: Vec2::ZERO,
            clock: cfg.clock,
            mod_display,
            hold,
            spectators,
            hit_error_readout,
            hit_errors,
            uprights,
            circulars,
            failing,
            layout_applied: false,
            last_time: None,
            last_combo: None,
            animation_time: 0.0,
            animation_clock: None,
            playback_rate: 1.0,
            show_hud: true,
            main_list,
            ruleset_list,
        }
    }

    /// lazer: Player.createOverlayComponents and GameplayClockContainer.Content.
    /// A recorded map timeline needs its rate to recover the host's elapsed time.
    pub fn set_playback_rate(&mut self, rate: f64) {
        if rate.is_finite() && rate > 0.0 {
            self.playback_rate = rate;
        }
    }

    /// Bind the host's clock before applying visibility and leaderboard transforms. A live tree
    /// can reuse this clock when a seek rebuilds the HUD. Break and skip are siblings of the HUD.
    // lazer: Player.cs Player.createOverlayComponents and GameplayClockContainer.cs GameplayClockContainer.Content
    pub fn set_animation_clock(&mut self, tree: &mut Tree, clock: ClockId) {
        if self.animation_clock != Some(clock) {
            tree.set_clock(self.root, Some(clock));
            self.animation_clock = Some(clock);
        }
    }

    /// Applies the frame's values (before `Tree::update`).
    pub fn pre_update(&mut self, tree: &mut Tree, frame: &HudFrame) {
        self.pre_update_at(tree, frame, None);
    }

    fn pre_update_at(&mut self, tree: &mut Tree, frame: &HudFrame, host_ms: Option<f64>) {
        let now = frame.time;
        let s = &frame.state;
        // lazer: a rolling counter's `TransformTo(DisplayedCount, ...)` starts at the counter's `Clock.CurrentTime` (`TransformStartTime`): the
        // host frame's time, though the judgement that changed the value was applied in a FrameStabilityContainer sub-step
        // at the replay frame's time. PROVEN: with the judge run at the oracle's 4 ms host step the score text agrees with the oracle's at
        // each of 58 frames (every 8 ms from 5992 to 6448 ms, `hud_check --golden`); the earlier misfit was the feed's 16 ms judge steps.
        let elapsed = self.last_time.map_or(0.0, |t| now - t);
        // lazer: Player.cs Player.createOverlayComponents. HUDOverlay inherits the host clock, unlike
        // BreakOverlay. Stalls, pauses and corrections of the music clock must not stretch a running roll.
        // Offline fixtures have only a map clock, so integrate their rate-adjusted deltas.
        let host = if let Some(t) = host_ms {
            t
        } else if self.last_time.is_none() || elapsed < 0.0 || (self.playback_rate == 1.0 && self.last_time == Some(self.animation_time)) {
            now
        } else {
            self.animation_time + elapsed / self.playback_rate
        };
        let host_elapsed = self.last_time.map_or(0.0, |_| host - self.animation_time);
        self.animation_time = host;
        if let Some(clock) = self.animation_clock {
            tree.set_clock_time(clock, host);
        } else if host_ms.is_some() || self.playback_rate != 1.0 {
            let clock = tree.add_clock(host);
            self.set_animation_clock(tree, clock);
        }
        let animation = HudFrame { time: host, ..*frame };
        self.cursor = frame.cursor;
        if !self.skip_built {
            // Player: `CreateSkipOverlay(DrawableRuleset.GameplayStartTime)`, `GameplayStartTime` = first object's start - 2000
            self.skip_built = true;
            let start_time = if self.setup.objects.is_empty() { 0.0 } else { self.setup.first_hit_time - 2000.0 };
            // `displayTime = gameplayClock.CurrentTime` at `LoadComplete`: the clock stands at its start when the player loads (PROVEN: the oracle's
            // remaining-time bar follows displayTime 0, not the HUD's first frame at -4 ms)
            self.skip = SkipOverlay::add(tree, self.parent, start_time, self.setup.clock_start_time, now, self.clock, &mut self.circulars);
        }
        self.break_overlay.pre_update(tree, now, elapsed, s.accuracy, s.miss_count);
        if let Some(skip) = &mut self.skip {
            skip.pre_update(tree, now, elapsed, frame.cursor);
        }
        // lazer: GameplayScoreCounter.updateDisplayScore: `scoreProcessor.GetDisplayScore(scoreDisplayMode.Value)`
        let shown_score = if self.classic_score { s.classic_score } else { s.total_score };
        // lazer: `Combo.BindValueChanged` runs once per judgement, so a miss and a hit in one frame (a hit that note lock lets through
        // misses the notes before it) both animate: the break, then the first count.
        for combo in combo_changes(self.last_combo.replace(s.combo), s.combo, frame.judgements) {
            match &mut self.parts {
                Parts::Argon(a) => a.combo.update(tree, host, host, combo),
                Parts::Triangles(t) => t.combo.update(tree, host, host, combo),
                Parts::Legacy(l) => l.combo.update(tree, host, combo),
            }
        }
        match &mut self.parts {
            Parts::Argon(a) => {
                a.score.update(tree, host, host, shown_score);
                a.accuracy.update(tree, host, host, s.accuracy);
                a.pp.update(tree, host, s.performance_points);
                a.health.update(tree, &animation);
                a.key_counter.update(tree, &s.keys);
            }
            Parts::Triangles(t) => {
                t.score.update(tree, host, host, shown_score);
                t.accuracy.update(tree, host, host, s.accuracy);
                t.health.update(tree, &animation);
                t.key_counter.update(tree, &s.keys);
                t.pp.update(tree, host, s.performance_points);
            }
            Parts::Legacy(l) => {
                l.score.update(tree, host, host, shown_score);
                l.accuracy.update(tree, host, host, s.accuracy);
                l.health.update(tree, &animation);
                l.key_counter.update(tree, &s.keys);
                l.hit_error.update(tree, now, frame.judgements);
            }
        }
        // lazer: SoloGameplayLeaderboardProvider builds the tracked score with ComboDisplayMode.Highest, so its
        // Combo binds to ScoreProcessor.HighestCombo, not the current combo the counters show.
        // lazer: osu.Game/Screens/Play/Leaderboards/GameplayLeaderboardScore.cs GameplayLeaderboardScore
        self.gameplay_leaderboard.update(tree, shown_score, s.accuracy, s.max_combo);
        for m in &mut self.hit_errors {
            m.update(tree, host, frame.judgements);
        }
        self.last_time = Some(now);
        match &mut self.parts {
            Parts::Argon(a) => a.song_progress.update(tree, now, host_elapsed),
            Parts::Triangles(t) => t.song_progress.update(tree, now, host_elapsed),
            Parts::Legacy(l) => l.song_progress.update(tree, now),
        }
        self.failing.update(tree, s.health, host_elapsed);
    }

    /// Gives the emit walk the uniform blocks of the nodes drawn by lazer's own shaders (the Argon health bar). After `Tree::update`.
    pub fn set_shaders(&self, tree: &Tree, shaders: &mut QuadShaders) {
        if let Parts::Argon(a) = &self.parts {
            a.health.set_shaders(tree, shaders);
        }
    }

    /// After the frame's layout update: the parts of `Update` and `UpdateAfterChildren` that read the layout.
    /// Intermediate stages run layout-only updates (`update_layout`); masking runs once at the end, as
    /// `GameHost.UpdateFrame` does (`Root.UpdateSubTreeMasking()` after `Root.UpdateSubTree()`).
    pub fn post_update(&mut self, tree: &mut Tree) {
        if !self.layout_applied {
            self.layout_applied = true;
            // framework: reading a drawable's size (`DrawSize`, `ScreenSpaceDrawQuad` in `applyDefaults`) settles its
            // children's size dependencies even when the subtree is not present, so the counters have their sizes here
            // even on a frame the whole player is hidden (the entry fade's first frames, alpha 0 at the root): without
            // this the legacy layout placed the accuracy counter on the score counter's row for the whole play.
            tree.settle_auto_size(self.main_content);
            tree.settle_auto_size(self.ruleset_content);
            match self.skin {
                HudSkin::Argon => self.apply_argon_layout(tree),
                HudSkin::Triangles => self.apply_triangles_layout(tree),
                HudSkin::Legacy => self.apply_legacy_layout(tree),
            }
            tree.update_layout();
        }
        let sp_changed = match &mut self.parts {
            Parts::Argon(a) => a.song_progress.post_update(tree),
            Parts::Triangles(t) => t.song_progress.post_update(tree),
            Parts::Legacy(_) => false,
        };
        if sp_changed {
            tree.update_layout();
        }
        if self.gameplay_leaderboard.post_update(tree) {
            tree.update_layout();
        }
        if self.uprights.update(tree) {
            tree.update_layout();
        }
        if let Parts::Argon(a) = &self.parts {
            // BoxElement.Update: `CornerRadius = CornerRadius.Value * Math.Min(DrawWidth, DrawHeight)` (0.5, set by the Argon layout)
            let d = tree.draw_size(a.health_line);
            tree.set_corner_radius(a.health_line, 0.5 * d.x.min(d.y));
        }
        let mut mid_changed = self.break_overlay.post_update(tree, self.cursor);
        if let Some(skip) = &mut self.skip {
            mid_changed |= skip.post_update(tree);
        }
        if mid_changed {
            tree.update_layout();
        } else if !tree.is_refreshed() {
            tree.refresh();
        }
        update_circulars(tree, &self.circulars);
        let now = self.animation_time;
        for m in &mut self.hit_errors {
            m.post_update(tree, now);
        }
        if let Parts::Legacy(l) = &mut self.parts {
            l.hit_error.post_update(tree, now);
        }
        let mut health_resized = false;
        if let Parts::Argon(a) = &mut self.parts {
            health_resized = a.health.post_update(tree);
        }
        // osu-rs practice extra: the UR/MEAN counters sit right-aligned above the key counter
        // (bottom right, clear of the accuracy/pp top right and of the playfield), following it
        // wherever the skin's layout puts that counter.
        if let Some(ro) = &self.hit_error_readout {
            let key_root = match &self.parts {
                Parts::Argon(a) => a.key_counter.root,
                Parts::Triangles(t) => t.key_counter.root,
                Parts::Legacy(_) => unreachable!("the legacy skin has no readout counters"),
            };
            let q = tree.screen_space_draw_quad(key_root).aabb_float();
            let parent = tree.draw_size(self.main_content);
            let br = tree.to_local_space(self.main_content, q.bottom_right());
            let tl = tree.to_local_space(self.main_content, q.top_left());
            tree.set_position(ro.root, v2(br.x - parent.x, tl.y - parent.y - 10.0));
        }
        self.update_positions(tree);
        if health_resized {
            tree.update_layout();
        } else if !tree.is_refreshed() {
            tree.refresh();
        }
        // framework: GameHost.UpdateFrame masks once after all children have updated.
        tree.update_masking();
    }

    /// One whole frame for a host that owns the tree.
    pub fn frame(&mut self, tree: &mut Tree, frame: &HudFrame) {
        self.frame_with_host_time(tree, frame, None);
    }

    /// A live frame carries the monotonic update timestamp sampled alongside the gameplay clock.
    /// Offline renders use `None` to advance deterministically from the supplied map timeline.
    pub fn frame_with_host_time(&mut self, tree: &mut Tree, frame: &HudFrame, host_ms: Option<f64>) {
        self.pre_update_at(tree, frame, host_ms);
        tree.update_layout();
        self.post_update(tree);
    }

    /// `DefaultSkinComponentsContainer.applyDefaults` of the two containers (`ArgonSkin.GetDrawableComponent`).
    fn apply_argon_layout(&mut self, tree: &mut Tree) {
        let Parts::Argon(a) = &mut self.parts else { unreachable!("the Argon layout of a Triangles HUD") };
        // --- main components
        const COMPONENTS_X_OFFSET: f32 = 50.0;
        a.health.apply_layout(tree, 300.0, 30.0, v2(COMPONENTS_X_OFFSET, 20.0));
        tree.set_anchor(a.health_line, Anchor::TOP_LEFT);
        tree.set_origin(a.health_line, Anchor::CENTRE_LEFT);
        let health_y = tree.node(a.health.root).position.y;
        tree.set_y(a.health_line, health_y + MAIN_PATH_RADIUS);
        tree.set_size(a.health_line, v2(45.0, 3.0));
        for w in a.wedges {
            let p = tree.node(w).position;
            tree.set_position(w, p + v2(-50.0, 15.0));
        }
        tree.set_origin(a.score.root, Anchor::TOP_RIGHT);
        let last_wedge_y = tree.node(a.wedges[1]).position.y;
        tree.set_position(a.score.root, v2(COMPONENTS_X_OFFSET + 200.0, last_wedge_y + 30.0));
        // +4 to vertically align the accuracy counter with the score counter.
        tree.set_position(a.accuracy.root, v2(-20.0, 20.0));
        tree.set_anchor(a.accuracy.root, Anchor::TOP_RIGHT);
        tree.set_origin(a.accuracy.root, Anchor::TOP_RIGHT);
        let acc = tree.node(a.accuracy.root).position;
        let acc_h = tree.draw_size(a.accuracy.root).y;
        tree.set_position(a.pp.root, v2(acc.x, acc.y + acc_h + 10.0));
        tree.set_anchor(a.pp.root, Anchor::TOP_RIGHT);
        tree.set_origin(a.pp.root, Anchor::TOP_RIGHT);
        const PADDING: f32 = 10.0;
        const SONG_PROGRESS_OFFSET_HEIGHT: f32 = 36.0 + PADDING;
        const HIT_ERROR_OFFSET_WIDTH: f32 = 26.0;
        tree.set_position(a.song_progress.root, v2(0.0, -PADDING));
        tree.set_scale(a.song_progress.root, v2(0.9, 1.0));
        tree.set_anchor(a.key_counter.root, Anchor::BOTTOM_RIGHT);
        tree.set_origin(a.key_counter.root, Anchor::BOTTOM_RIGHT);
        tree.set_position(a.key_counter.root, v2(-(HIT_ERROR_OFFSET_WIDTH + PADDING), -(PADDING * 2.0 + SONG_PROGRESS_OFFSET_HEIGHT)));

        // --- ruleset components
        tree.set_position(self.leaderboard, v2(36.0, 115.0));
        let mut pos = v2(36.0, -66.0);
        tree.set_position(a.combo.root, pos);
        pos = pos - v2(0.0, tree.draw_size(a.combo.root).y * 1.4 + 20.0);
        tree.set_anchor(self.spectators.root, Anchor::BOTTOM_LEFT);
        tree.set_origin(self.spectators.root, Anchor::BOTTOM_LEFT);
        tree.set_position(self.spectators.root, pos);
        tree.set_anchor(self.hit_errors[0].root, Anchor::CENTRE_LEFT);
        tree.set_origin(self.hit_errors[0].root, Anchor::CENTRE_LEFT);
        tree.set_anchor(self.hit_errors[1].root, Anchor::CENTRE_RIGHT);
        tree.set_scale(self.hit_errors[1].root, v2(-1.0, 1.0));
        tree.set_origin(self.hit_errors[1].root, Anchor::CENTRE_LEFT);
    }

    /// `TrianglesSkin.GetDrawableComponent` (`MainHUDComponents`): the `DefaultSkinComponentsContainer` callbacks of both containers.
    fn apply_triangles_layout(&mut self, tree: &mut Tree) {
        let Parts::Triangles(t) = &mut self.parts else { unreachable!("the Triangles layout of an Argon HUD") };
        // elements default to beneath the health bar
        const SCORE_VERTICAL_OFFSET: f32 = 30.0;
        const HORIZONTAL_PADDING: f32 = 20.0;
        const SCREEN_EDGE_PADDING: f32 = 10.0;
        // Hard to find this at runtime, so taken from the most expanded state during replay.
        const SONG_PROGRESS_OFFSET_HEIGHT: f32 = 73.0;

        // --- main components
        tree.set_anchor(t.score.root, Anchor::TOP_CENTRE);
        tree.set_origin(t.score.root, Anchor::TOP_CENTRE);
        tree.set_position(t.score.root, v2(0.0, SCORE_VERTICAL_OFFSET));
        let score_size = tree.screen_space_draw_quad(t.score.root);
        let score_size = v2(score_size.width(), score_size.height());
        let score_y = tree.node(t.score.root).position.y;
        let d = screen_delta_to_parent_space(tree, t.pp.root, score_size);
        tree.set_y(t.pp.root, score_y + d.y - 4.0);
        tree.set_origin(t.pp.root, Anchor::TOP_CENTRE);
        tree.set_anchor(t.pp.root, Anchor::TOP_CENTRE);
        let d = screen_delta_to_parent_space(tree, t.accuracy.root, score_size);
        tree.set_position(t.accuracy.root, v2(-d.x / 2.0 - HORIZONTAL_PADDING, SCORE_VERTICAL_OFFSET + 5.0));
        tree.set_origin(t.accuracy.root, Anchor::TOP_RIGHT);
        tree.set_anchor(t.accuracy.root, Anchor::TOP_CENTRE);
        let d = screen_delta_to_parent_space(tree, t.accuracy.root, score_size);
        tree.set_position(t.combo.root, v2(d.x / 2.0 + HORIZONTAL_PADDING, SCORE_VERTICAL_OFFSET + 5.0));
        tree.set_anchor(t.combo.root, Anchor::TOP_CENTRE);
        tree.set_anchor(t.key_counter.root, Anchor::BOTTOM_RIGHT);
        tree.set_origin(t.key_counter.root, Anchor::BOTTOM_RIGHT);
        tree.set_position(t.key_counter.root, v2(-SCREEN_EDGE_PADDING, -(SONG_PROGRESS_OFFSET_HEIGHT + SCREEN_EDGE_PADDING)));

        // --- ruleset components
        tree.set_position(self.leaderboard, v2(40.0, 60.0));
        self.spectators.set_header_style(tree, Typeface::Venera, hex("ddffff"));
        tree.set_anchor(self.spectators.root, Anchor::BOTTOM_LEFT);
        tree.set_origin(self.spectators.root, Anchor::BOTTOM_LEFT);
        tree.set_position(self.spectators.root, v2(SCREEN_EDGE_PADDING, -(SONG_PROGRESS_OFFSET_HEIGHT + SCREEN_EDGE_PADDING)));
        tree.set_anchor(self.hit_errors[0].root, Anchor::CENTRE_LEFT);
        tree.set_origin(self.hit_errors[0].root, Anchor::CENTRE_LEFT);
        tree.set_anchor(self.hit_errors[1].root, Anchor::CENTRE_RIGHT);
        tree.set_scale(self.hit_errors[1].root, v2(-1.0, 1.0));
        tree.set_origin(self.hit_errors[1].root, Anchor::CENTRE_LEFT);
    }

    /// `LegacySkin.GetDrawableComponent` (`MainHUDComponents` without a ruleset) and `OsuLegacySkinTransformer.GetDrawableComponent` (with it):
    /// the `DefaultSkinComponentsContainer` callbacks of both containers.
    fn apply_legacy_layout(&mut self, tree: &mut Tree) {
        let Parts::Legacy(l) = &mut self.parts else { unreachable!("the legacy layout of another skin's HUD") };
        // --- main components (LegacySkin)
        let score_br = tree.screen_space_draw_quad(l.score.root).aabb_float().bottom_right();
        let y = tree.to_local_space(self.main_content, score_br).y;
        tree.set_y(l.accuracy.root, y);
        tree.set_anchor(l.song_progress.root, Anchor::TOP_RIGHT);
        tree.set_origin(l.song_progress.root, Anchor::CENTRE_RIGHT);
        let acc = tree.screen_space_draw_quad(l.accuracy.root).aabb_float();
        let acc_size = v2(acc.w, acc.h);
        let d = screen_delta_to_parent_space(tree, l.accuracy.root, acc_size);
        tree.set_x(l.song_progress.root, -d.x - 18.0);
        let top = tree.to_local_space(self.main_content, acc.top_left()).y;
        tree.set_y(l.song_progress.root, top + d.y / 2.0);

        // --- ruleset components (OsuLegacySkinTransformer)
        // set the anchor to top right so that it won't squash to the return button to the top
        tree.set_anchor(l.key_counter.root, Anchor::CENTRE_RIGHT);
        tree.set_origin(l.key_counter.root, Anchor::TOP_RIGHT);
        tree.set_position(l.key_counter.root, v2(0.0, -40.0) * STABLE_MAGIC_SCALE_FACTOR);
        tree.set_anchor(l.combo.root, Anchor::BOTTOM_LEFT);
        tree.set_origin(l.combo.root, Anchor::BOTTOM_LEFT);
        tree.set_scale(l.combo.root, v2(1.28, 1.28));
        let mut pos = v2(10.0, -(tree.draw_size(l.combo.root).y * 1.56 + 20.0) * 1.28);
        tree.set_anchor(self.spectators.root, Anchor::BOTTOM_LEFT);
        tree.set_origin(self.spectators.root, Anchor::BOTTOM_LEFT);
        tree.set_position(self.spectators.root, pos);
        // maximum height of the spectator list is around ~172 units
        pos = pos + v2(0.0, -185.0);
        tree.set_anchor(self.leaderboard, Anchor::BOTTOM_LEFT);
        tree.set_origin(self.leaderboard, Anchor::BOTTOM_LEFT);
        tree.set_position(self.leaderboard, pos);
        tree.set_anchor(l.hit_error.root, Anchor::BOTTOM_CENTRE);
        tree.set_origin(l.hit_error.root, Anchor::BOTTOM_CENTRE);
    }

    /// `HUDOverlay.Update`: the corner flows get out of the way of the skin's components.
    fn update_positions(&mut self, tree: &mut Tree) {
        let mut lowest_right: Option<f32> = None;
        let mut lowest_left: Option<f32> = None;
        let mut highest_bottom: Option<f32> = None;
        for list in [&self.main_list, &self.ruleset_list] {
            for &c in list.iter() {
                let n = tree.node(c);
                let (anchor, rel) = (n.anchor, n.relative_size_axes);
                if anchor.has(Anchor::Y0) {
                    // health bars are excluded for the sake of hacky legacy skins which extend the health bar to take up the full screen area
                    if matches!(&self.parts, Parts::Legacy(l) if l.health.root == c) {
                        continue;
                    }
                    let bottom = tree.screen_space_draw_quad(c).aabb_float().bottom_right().y;
                    let relative_x = rel == Axes::X;
                    if anchor.has(Anchor::TOP_RIGHT.0) || relative_x {
                        lowest_right = Some(lowest_right.map_or(bottom, |v| v.max(bottom)));
                    }
                    if anchor.has(Anchor::TOP_LEFT.0) || relative_x {
                        lowest_left = Some(lowest_left.map_or(bottom, |v| v.max(bottom)));
                    }
                } else if anchor.has(Anchor::BOTTOM_RIGHT.0) || (anchor.has(Anchor::Y2) && rel == Axes::X) {
                    let top = tree.screen_space_draw_quad(c).aabb_float().top_left().y;
                    highest_bottom = Some(highest_bottom.map_or(top, |v| v.min(top)));
                }
            }
        }
        let draw_height = tree.draw_size(self.root).y;
        let h = |t: &Tree, n: NodeId| t.draw_size(n).y;
        let tr = h(tree, self.top_right);
        let y = match lowest_right {
            Some(v) if draw_height - tr > 0.0 => tree.to_local_space(self.root, v2(0.0, v)).y.clamp(0.0, draw_height - tr),
            _ => 0.0,
        };
        tree.set_y(self.top_right, y);
        let tl = h(tree, self.top_left);
        let y = match lowest_left {
            Some(v) if draw_height - tl > 0.0 => tree.to_local_space(self.root, v2(0.0, v)).y.clamp(0.0, draw_height - tl),
            _ => 0.0,
        };
        tree.set_y(self.top_left, y);
        let br = h(tree, self.bottom_right);
        let y = match highest_bottom {
            Some(v) if draw_height - br > 0.0 => -(draw_height - tree.to_local_space(self.root, v2(0.0, v)).y).clamp(0.0, draw_height - br),
            _ => 0.0,
        };
        tree.set_y(self.bottom_right, y);
    }

    /// `OsuSetting.FadePlayfieldWhenHealthLow` (the red edges of low health), checked every frame.
    pub fn set_fade_playfield(&mut self, tree: &mut Tree, on: bool) {
        self.failing.set_enabled(tree, on);
    }

    /// `OsuSetting.ScoreDisplayMode` changed (or is set at load): lazer's `GameplayScoreCounter` scoreDisplayMode handler sets
    /// `RequiredDisplayDigits` to 6 for `Standardised` and 8 for `Classic` and shows the matching display score.
    // lazer: GameplayScoreCounter.load
    pub fn set_score_display_classic(&mut self, tree: &mut Tree, classic: bool) {
        self.classic_score = classic;
        let count = if classic { 8 } else { 6 };
        match &mut self.parts {
            Parts::Argon(a) => a.score.set_required_digits(tree, count),
            Parts::Triangles(t) => t.score.set_required_digits(tree, count),
            Parts::Legacy(l) => l.score.set_required_digits(tree, count),
        }
    }

    /// osu-rs practice extra: shows (or hides, with `None`) the watched replay's UR/MEAN counters
    /// above the key counter. `values` is `(global unstable rate, mean hit error ms)` up to now,
    /// either `None` before the first hit (shown as 0.0). No counters exist on the legacy skin:
    /// the app draws its stable-look line there instead.
    pub fn set_hit_error_readout(&mut self, tree: &mut Tree, values: Option<(Option<f64>, Option<f64>)>) {
        let ro = match self.hit_error_readout.as_mut() {
            Some(ro) => ro,
            None => return,
        };
        match values {
            Some((ur, mean)) => {
                ro.set(tree, ur, mean);
                tree.set_alpha(ro.root, 1.0);
            }
            None => tree.set_alpha(ro.root, 0.0),
        }
    }

    /// osu-rs practice tool: puts the watched replay's timeline marks on the song progress bar
    /// (Argon and default skins; the legacy pie has no bar, so nothing there). The host calls it
    /// with the marks it analysed when it loaded the replay, and again when the setting
    /// toggles; a live play gets none.
    pub fn set_replay_timeline(&mut self, tree: &mut Tree, data: &crate::replay_timeline::ReplayTimelineData) {
        match &mut self.parts {
            Parts::Argon(a) => a.song_progress.set_timeline(tree, data),
            Parts::Triangles(t) => t.song_progress.set_timeline(tree, data),
            Parts::Legacy(_) => {}
        }
    }

    /// osu-rs practice tool: takes the timeline marks off the song progress bar (the setting
    /// turned off while this HUD is on screen).
    pub fn clear_replay_timeline(&mut self, tree: &mut Tree) {
        match &mut self.parts {
            Parts::Argon(a) => a.song_progress.clear_timeline(tree),
            Parts::Triangles(t) => t.song_progress.clear_timeline(tree),
            Parts::Legacy(_) => {}
        }
    }

    /// The seek time for a click at window pixel `p` on the replay timeline marks, if drawn.
    pub fn replay_timeline_seek_time(&self, tree: &Tree, p: Vec2) -> Option<f64> {
        match &self.parts {
            Parts::Argon(a) => a.song_progress.seek_time_at(tree, p),
            Parts::Triangles(t) => t.song_progress.seek_time_at(tree, p),
            Parts::Legacy(_) => None,
        }
    }

    /// What the Argon score counter shows now: its text and the length of its wireframe (`None` in the other skins). For the settings checks.
    pub fn argon_score_text(&self, tree: &Tree) -> Option<(String, usize)> {
        match &self.parts {
            Parts::Argon(a) => Some((tree.node(a.score.text.text).text.as_ref().map(|t| t.text.clone()).unwrap_or_default(), a.score.text.wireframe_len())),
            _ => None,
        }
    }

    // lazer: HUDOverlay.cs HUDOverlay.load / LoadComplete
    pub fn update_entry_fade(&self, tree: &mut Tree, elapsed_ms: f64) {
        let alpha = Easing::OutQuint.apply((elapsed_ms / FADE_DURATION).clamp(0.0, 1.0)) as f32;
        for node in [self.main_components, self.ruleset_components, self.top_right, self.top_left] {
            tree.set_alpha(node, alpha);
        }
    }

    /// `ShowHud.Value`
    pub fn show_hud(&self) -> bool {
        self.show_hud
    }

    /// `HUDOverlay.updateVisibility` (bound to `holdingForHUD`, `IsPlaying`, the mode setting and `replayLoaded` in lazer): while
    /// Control is held (`HoldForHUD`) the HUD shows; otherwise `Never` hides it, `Always` shows it, and `HideDuringGameplay` shows
    /// it in a replay or whenever the play is not actively running (a break, a pause, a fail). A change fades the hide targets
    /// (`mainComponents`, `rulesetComponents`, `TopRightElements`, `TopLeftElements`) over `FADE_DURATION` with `FADE_EASING` on
    /// the HUD's clock; the hold-for-menu button (`BottomRightElements`) is never hidden.
    // lazer: osu.Game/Screens/Play/HUDOverlay.cs HUDOverlay.updateVisibility / LoadComplete
    pub fn set_visibility(&mut self, tree: &mut Tree, mode: HudVisibilityMode, playing: bool, holding_for_hud: bool) {
        let show = if holding_for_hud {
            true
        } else {
            match mode {
                HudVisibilityMode::Never => false,
                // always show during replay as we want the seek bar to be visible
                HudVisibilityMode::HideDuringGameplay => self.setup.replay_loaded || !playing,
                HudVisibilityMode::Always => true,
            }
        };
        if self.show_hud != show {
            self.show_hud = show;
            for node in [self.main_components, self.ruleset_components, self.top_right, self.top_left] {
                tree.apply_op(node, Op::FadeTo { alpha: if show { 1.0 } else { 0.0 }, duration: FADE_DURATION, easing: FADE_EASING });
            }
        }
    }

    /// Disposes detached pooled drawables owned by HUD components. Call before removing the HUD's host node if `tree` lives on.
    pub fn dispose_pools(&mut self, tree: &mut Tree) {
        for m in &mut self.hit_errors {
            m.dispose_pools(tree);
        }
        if let Parts::Legacy(l) = &mut self.parts {
            l.hit_error.dispose_pools(tree);
        }
    }
}

/// `DrawableExtensions.ScreenSpaceDeltaToParentSpace`: `Parent.ToLocalSpace(Parent.ToScreenSpace(Vector2.Zero) + delta)`.
// lazer: osu.Game/Extensions/DrawableExtensions.cs ScreenSpaceDeltaToParentSpace
fn screen_delta_to_parent_space(tree: &Tree, n: NodeId, delta: Vec2) -> Vec2 {
    let parent = tree.node(n).parent.expect("the node has a parent");
    tree.to_local_space(parent, delta) - tree.to_local_space(parent, Vec2::ZERO)
}

/// lazer: ArgonWedgePiece (masking, corner radius 10, shear 0.8, a vertical gradient box of `AccentColour` #66CCFF from 0 to 0.25 alpha).
fn argon_wedge_piece(tree: &mut Tree, parent: NodeId, size: Vec2, position: Vec2) -> NodeId {
    let w = composite(tree, parent, "ArgonWedgePiece");
    tree.set_corner_radius(w, 10.0);
    tree.set_masking(w, true);
    tree.set_shear(w, v2(0.8, 0.0));
    let b = box_node(tree, w);
    fill_parent(tree, b);
    let accent = hex("66ccff");
    let g = ColourInfo::gradient_vertical(SrgbColour(with_alpha(accent, 0.0)), SrgbColour(with_alpha(accent, 0.25)));
    tree.set_colour(b, g);
    tree.set_size(w, size);
    tree.set_position(w, position);
    w
}

/// lazer: BoxElement (a masked composite with a white box; `CornerRadius` is a fraction of the smaller side, written in `Update`).
fn box_element(tree: &mut Tree, parent: NodeId) -> NodeId {
    let e = composite(tree, parent, "BoxElement");
    // the box is built (with its relative axes) before the element has a size
    let b = box_node(tree, e);
    tree.set_colour(b, col(Color4::WHITE));
    fill_parent(tree, b);
    tree.set_size(e, v2(400.0, 80.0));
    tree.set_masking(e, true);
    e
}

/// The values the combo takes in a frame: after each of its judgements, then `now`. Only `now` when the judgements do not lead there from
/// `last` (a HUD's first frame, a combo the host set).
// lazer: ScoreProcessor.cs ScoreProcessor.ApplyResultInternal (`IncreasesCombo`: `Combo.Value++`, `BreaksCombo`: `Combo.Value = 0`)
fn combo_changes(last: Option<i32>, now: i32, judgements: &[HudJudgement]) -> impl Iterator<Item = i32> + '_ {
    let step = |combo: i32, j: &HudJudgement| {
        if j.result.increases_combo() {
            combo + 1
        } else if j.result.breaks_combo() {
            0
        } else {
            combo
        }
    };
    let start = last.filter(|&last| judgements.iter().fold(last, step) == now);
    let steps = if start.is_some() { judgements } else { &[] };
    steps
        .iter()
        .scan(start.unwrap_or(now), move |combo, j| {
            *combo = step(*combo, j);
            Some(*combo)
        })
        .chain(std::iter::once(now))
}

#[cfg(test)]
mod transition_tests {
    use super::*;
    use osu_judge::{HitResult, JudgementScore};

    fn judged(result: HitResult) -> HudJudgement {
        HudJudgement { result, time_offset: 0.0, applied_at: 0.0, has_hit_window: true, health_change: 0.0, object_end_time: 0.0, score: JudgementScore::default() }
    }

    #[test]
    fn every_judgement_of_a_frame_changes_the_combo() {
        use HitResult::{Great, IgnoreHit, Miss};
        let changes = |last, now, results: &[HitResult]| {
            let judgements: Vec<_> = results.iter().map(|&r| judged(r)).collect();
            combo_changes(last, now, &judgements).collect::<Vec<_>>()
        };
        assert_eq!(changes(Some(50), 1, &[Miss, Great]), [0, 1, 1]);
        assert_eq!(changes(Some(50), 0, &[Great, Miss]), [51, 0, 0]);
        assert_eq!(changes(Some(50), 52, &[Great, IgnoreHit, Great]), [51, 51, 52, 52]);
        assert_eq!(changes(Some(50), 50, &[]), [50]);
        assert_eq!(changes(None, 7, &[Great]), [7]);
        assert_eq!(changes(Some(3), 7, &[Great]), [7], "judgements that do not lead to the combo are not replayed");
    }

    /// lazer: ArgonComboCounter.load: a miss flashes the number red, also when a hit follows in the same frame.
    #[test]
    fn a_miss_and_a_hit_in_one_frame_still_flash_the_combo() {
        for (results, flashes) in [(&[HitResult::Miss, HitResult::Great][..], true), (&[HitResult::Great][..], false)] {
            let mut tree = Tree::new();
            let root = tree.root();
            tree.set_size(root, v2(1366.0, 768.0));
            let clock = tree.add_clock(0.0);
            let text = tree.add_font_store(osu_render::FontStore::new(100.0));
            let wireframes = tree.add_font_store(osu_render::FontStore::new(100.0));
            let mut hud = Hud::new(&mut tree, root, HudConfig {
                skin: HudSkin::Argon, setup: HudSetup::default(),
                counter_stores: CounterStores { text, wireframes }, textures: HudTextures::default(),
                clock, playfield_skin_layer: (Vec2::ZERO, v2(1366.0, 768.0)), legacy: None,
            });
            let judgements: Vec<_> = results.iter().map(|&r| judged(r)).collect();
            let combo = if flashes { 1 } else { 51 };
            for (time, combo, judgements) in [(0.0, 50, &[][..]), (16.0, combo, &judgements[..]), (32.0, combo, &[][..])] {
                tree.set_clock_time(clock, time);
                let state = HudState { combo, ..Default::default() };
                hud.frame_with_host_time(&mut tree, &HudFrame { time, state, cursor: Vec2::ZERO, judgements }, Some(time));
            }
            let Parts::Argon(parts) = &hud.parts else { unreachable!() };
            let colour = tree.node(parts.combo.text.root).colour.tl.0;
            assert_eq!(colour.g < 0.9, flashes, "{results:?}: {colour:?}");
        }
    }

    #[test]
    fn gameplay_leaderboard_respects_configuration_and_player_visibility() {
        let mut tree = Tree::new();
        let root = tree.root();
        let mut board = GameplayLeaderboard::add(&mut tree, root, &HudSetup::default(), &HudTextures::default());

        for (index, (configured, show, always, expected)) in [
            (true, true, false, 1.0),
            (false, true, false, 0.0),
            (false, true, true, 1.0),
            (true, false, true, 0.0),
            (true, true, false, 1.0),
        ].into_iter().enumerate() {
            board.set_visibility(&mut tree, configured, show, always);
            tree.set_clock_time(ClockId(0), (index + 1) as f64 * 100.0);
            tree.update();
            assert_eq!(tree.node(board.flow).alpha, expected);
        }
    }

    #[test]
    fn rolling_counters_follow_elapsed_time_across_rate_changes() {
        let mut tree = Tree::new();
        let root = tree.root();
        tree.set_size(root, v2(1366.0, 768.0));
        let clock = tree.add_clock(0.0);
        let text = tree.add_font_store(osu_render::FontStore::new(100.0));
        let wireframes = tree.add_font_store(osu_render::FontStore::new(100.0));
        let mut hud = Hud::new(&mut tree, root, HudConfig {
            skin: HudSkin::Argon, setup: HudSetup::default(),
            counter_stores: CounterStores { text, wireframes }, textures: HudTextures::default(),
            clock, playfield_skin_layer: (Vec2::ZERO, v2(1366.0, 768.0)), legacy: None,
        });
        for (time, rate, expected) in [(0.0, 1.5, 0.0), (150.0, 1.5, 100.0), (225.0, 0.75, 200.0), (250.0, 1.0, 225.0)] {
            hud.set_playback_rate(rate);
            tree.set_clock_time(clock, time);
            hud.frame(&mut tree, &HudFrame { time, state: Default::default(), cursor: Vec2::ZERO, judgements: &[] });
            assert_eq!(hud.animation_time, expected);
            assert_eq!(tree.time_of(hud.main_components), expected);
            assert_eq!(tree.time_of(hud.break_overlay.root), time);
        }

        // A live score counter advances on the update clock even if the map stops or is corrected.
        // Argon takes 250 ms with Easing.Out, so its halfway value is 75% of the target.
        hud.set_playback_rate(1.5);
        for (host, time, expected) in [(1000.0, 400.0, "0"), (1125.0, 400.0, "750"), (1250.0, 405.0, "1000")] {
            tree.set_clock_time(clock, time);
            let state = HudState { total_score: 1000, ..Default::default() };
            hud.frame_with_host_time(&mut tree, &HudFrame { time, state, cursor: Vec2::ZERO, judgements: &[] }, Some(host));
            assert_eq!(hud.argon_score_text(&tree).unwrap().0, expected);
            assert_eq!(tree.time_of(hud.main_components), host);
            assert_eq!(tree.time_of(hud.break_overlay.root), time);
        }
    }

    #[test]
    fn key_overlay_shows_keys_without_pinning_the_mod_icons() {
        for (replay_loaded, key_overlay) in [(false, true), (true, false), (false, false)] {
            let mut tree = Tree::new();
            let root = tree.root();
            tree.set_size(root, v2(1366.0, 768.0));
            let clock = tree.add_clock(0.0);
            let text = tree.add_font_store(osu_render::FontStore::new(100.0));
            let wireframes = tree.add_font_store(osu_render::FontStore::new(100.0));
            let setup = HudSetup { key_overlay, replay_loaded, hud_mods: vec!["DT".into(), "HD".into()], ..HudSetup::default() };
            let mut hud = Hud::new(&mut tree, root, HudConfig {
                skin: HudSkin::Triangles, setup, counter_stores: CounterStores { text, wireframes },
                textures: HudTextures::default(), clock, playfield_skin_layer: (Vec2::ZERO, v2(1366.0, 768.0)), legacy: None,
            });
            hud.set_playback_rate(1.5);
            for (host, alpha) in [(0.0, 1.0), (2000.0, 1.0), (2100.0, 0.5), (2200.0, 0.0)] {
                let time = host * 1.5;
                tree.set_clock_time(clock, time);
                hud.frame_with_host_time(&mut tree, &HudFrame { time, state: Default::default(), cursor: Vec2::ZERO, judgements: &[] }, Some(host));
                assert_eq!(tree.node(hud.mod_display.root).alpha, if replay_loaded { 1.0 } else { alpha });
            }
            let Parts::Triangles(t) = &hud.parts else { unreachable!() };
            let keys = tree.node(t.key_counter.root).children[0];
            assert_eq!(tree.node(keys).alpha, if replay_loaded || key_overlay { 1.0 } else { 0.0 });
        }
    }

    #[test]
    fn hud_fades_its_targets_over_300_ms() {
        let mut tree = Tree::new();
        let root = tree.root();
        tree.set_size(root, v2(1366.0, 768.0));
        let clock = tree.add_clock(0.0);
        let text = tree.add_font_store(osu_render::FontStore::new(100.0));
        let wireframes = tree.add_font_store(osu_render::FontStore::new(100.0));
        let hud = Hud::new(&mut tree, root, HudConfig {
            skin: HudSkin::Argon, setup: HudSetup::default(),
            counter_stores: CounterStores { text, wireframes }, textures: HudTextures::default(),
            clock, playfield_skin_layer: (Vec2::ZERO, v2(1366.0, 768.0)), legacy: None,
        });
        for (time, alpha) in [(0.0, 0.0), (150.0, 0.96875), (300.0, 1.0)] {
            hud.update_entry_fade(&mut tree, time);
            for node in [hud.main_components, hud.ruleset_components, hud.top_right, hud.top_left] {
                assert_eq!(tree.node(node).alpha, alpha);
            }
            assert_eq!(tree.node(hud.bottom_right).alpha, 1.0);
        }
    }

    /// lazer: `HUDOverlay.updateVisibility`: `Never` hides, `Always` shows, `HideDuringGameplay` hides only in active play (a
    /// replay always shows), and holding Control for the HUD shows it in every mode. The hold-for-menu button never hides.
    #[test]
    fn hud_visibility_modes_follow_update_visibility() {
        let mut tree = Tree::new();
        let root = tree.root();
        tree.set_size(root, v2(1366.0, 768.0));
        let clock = tree.add_clock(0.0);
        let text = tree.add_font_store(osu_render::FontStore::new(100.0));
        let wireframes = tree.add_font_store(osu_render::FontStore::new(100.0));
        let mut hud = Hud::new(&mut tree, root, HudConfig {
            skin: HudSkin::Argon, setup: HudSetup::default(),
            counter_stores: CounterStores { text, wireframes }, textures: HudTextures::default(),
            clock, playfield_skin_layer: (Vec2::ZERO, v2(1366.0, 768.0)), legacy: None,
        });
        let targets = [hud.main_components, hud.ruleset_components, hud.top_right, hud.top_left];
        let mut t = 0.0;
        for (mode, playing, holding, want_show) in [
            (HudVisibilityMode::Always, true, false, true),
            (HudVisibilityMode::HideDuringGameplay, true, false, false),
            (HudVisibilityMode::HideDuringGameplay, true, true, true),
            (HudVisibilityMode::HideDuringGameplay, true, false, false),
            (HudVisibilityMode::HideDuringGameplay, false, false, true),
            (HudVisibilityMode::Never, false, false, false),
            (HudVisibilityMode::Never, true, true, true),
        ] {
            hud.set_visibility(&mut tree, mode, playing, holding);
            tree.set_clock_time(clock, t);
            tree.update();
            t += 400.0;
            tree.set_clock_time(clock, t);
            tree.update();
            assert_eq!(hud.show_hud(), want_show, "{mode:?} playing={playing} holding={holding}");
            for node in targets {
                assert_eq!(tree.node(node).alpha, if want_show { 1.0 } else { 0.0 }, "{mode:?} playing={playing} holding={holding}");
            }
            assert_eq!(tree.node(hud.bottom_right).alpha, 1.0, "the hold-to-quit button stays");
        }
    }

    /// osu-rs practice extra: the UR/MEAN counters show the figures handed over (the mean's sign
    /// on its label, since the segmented glyphs have no sign), and hide with `None`.
    #[test]
    fn hit_error_readout_shows_ur_and_signed_mean() {
        let mut tree = Tree::new();
        let root = tree.root();
        tree.set_size(root, v2(1366.0, 768.0));
        let clock = tree.add_clock(0.0);
        let text = tree.add_font_store(osu_render::FontStore::new(100.0));
        let wireframes = tree.add_font_store(osu_render::FontStore::new(100.0));
        let mut hud = Hud::new(&mut tree, root, HudConfig {
            skin: HudSkin::Argon, setup: HudSetup::default(),
            counter_stores: CounterStores { text, wireframes }, textures: HudTextures::default(),
            clock, playfield_skin_layer: (Vec2::ZERO, v2(1366.0, 768.0)), legacy: None,
        });
        let txt = |tree: &Tree, n: NodeId| tree.node(n).text.as_ref().map(|t| t.text.clone()).unwrap_or_default();
        hud.set_hit_error_readout(&mut tree, Some((Some(328.9), Some(-1.1))));
        tree.update();
        let ro = hud.hit_error_readout.as_ref().expect("the Argon HUD has the counters");
        assert_eq!(txt(&tree, ro.ur.text), "328.9");
        assert_eq!(txt(&tree, ro.mean.text), "1.1", "the digits are the mean's magnitude");
        assert_eq!(txt(&tree, ro.mean.label), "EARLY", "early hits carry the sign on the label");
        assert_eq!(tree.node(ro.root).alpha, 1.0);
        hud.set_hit_error_readout(&mut tree, Some((Some(85.4), Some(2.1))));
        let ro = hud.hit_error_readout.as_ref().unwrap();
        assert_eq!(txt(&tree, ro.mean.label), "LATE", "late hits flip the label's sign");
        hud.set_hit_error_readout(&mut tree, None);
        let ro = hud.hit_error_readout.as_ref().unwrap();
        assert_eq!(tree.node(ro.root).alpha, 0.0, "no figures: the counters hide");
    }

    /// lazer: `HUDOverlay.cs BottomRightElements` (`LayoutDuration = FADE_DURATION / 2` = 150, `LayoutEasing = FADE_EASING` =
    /// `OutQuint`): when a child joins the flow above the hold-for-menu button, the button slides to its new layout position
    /// over 150 ms (halfway at 75 ms: `-70 * OutQuint(0.5) = -67.8125`; the position is negative because the flow's origin is
    /// its bottom) instead of snapping. STRONG (no HUD oracle file samples this slide; the values are
    /// `HUDOverlay.cs:161-162` read in the source).
    #[test]
    fn bottom_right_elements_slide_over_150_ms_when_a_child_joins_the_flow() {
        let mut tree = Tree::new();
        let root = tree.root();
        tree.set_size(root, v2(1366.0, 768.0));
        let clock = tree.add_clock(0.0);
        let text = tree.add_font_store(osu_render::FontStore::new(100.0));
        let wireframes = tree.add_font_store(osu_render::FontStore::new(100.0));
        let hud = Hud::new(&mut tree, root, HudConfig {
            skin: HudSkin::Argon, setup: HudSetup::default(),
            counter_stores: CounterStores { text, wireframes }, textures: HudTextures::default(),
            clock, playfield_skin_layer: (Vec2::ZERO, v2(1366.0, 768.0)), legacy: None,
        });
        tree.set_clock_time(clock, 1000.0);
        tree.update();
        let before = tree.node(hud.hold.root).position.y;
        assert_eq!(before, 0.0, "the only child of the flow sits at its start");
        // a 60-high piece joins above the button (the flow's spacing is 10, so the button's layout position becomes 70);
        // like the button it anchors bottom-right, as a vertical flow's children share their relative anchor position
        let extra = tree.add(hud.bottom_right, Kind::Box);
        tree.set_anchor(extra, Anchor::BOTTOM_RIGHT);
        tree.set_origin(extra, Anchor::BOTTOM_RIGHT);
        tree.set_size(extra, v2(60.0, 60.0));
        tree.set_layout_position(extra, -1.0);
        tree.set_clock_time(clock, 1000.0);
        tree.update();
        tree.set_clock_time(clock, 1075.0);
        tree.update();
        let halfway = tree.node(hud.hold.root).position.y;
        assert!((halfway + 67.8125).abs() < 0.01, "halfway through the 150 ms OutQuint slide, got {halfway}");
        tree.set_clock_time(clock, 1150.0);
        tree.update();
        assert_eq!(tree.node(hud.hold.root).position.y, -70.0, "settled at its new layout position");
    }
}
