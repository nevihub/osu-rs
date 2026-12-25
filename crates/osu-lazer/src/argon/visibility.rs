//! The mods that change what a hit object shows: Hidden and Traceable. Each drawable calls the matching `apply_*` at the end of its
//! `UpdateState` (lazer's `ApplyCustomUpdateState`, which `ModWithVisibilityAdjustment.ApplyToDrawableHitObject` subscribes to).
//!
//! lazer: osu.Game.Rulesets.Osu/Mods/OsuModHidden.cs (`applyHiddenState`, `getFadeOutParameters`), OsuModTraceable.cs
//! (`applyTraceableState`), osu.Game/Rulesets/Mods/ModWithVisibilityAdjustment.cs. The shorter fade-in of Hidden (`ApplyToBeatmap`) is made
//! by `osu-core` when it builds the map (`Mods::hidden`).

use super::fx::{colour, fade_colour, fade_out, scale_to};
use osu_ui::{Color4, Easing, NodeId, Tree, Vec2};

/// lazer: OsuModTargetPractice.undim_duration
const TARGET_PRACTICE_UNDIM_DURATION: f64 = 96.0;

/// lazer: OsuModHidden.FADE_OUT_DURATION_MULTIPLIER
pub const FADE_OUT_DURATION_MULTIPLIER: f64 = 0.3;
/// lazer: DrawableSliderTick.ANIM_DURATION
const TICK_ANIM_DURATION: f64 = 150.0;

/// The settings of the two mods.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VisibilityMods {
    /// Hidden (HD)
    pub hidden: bool,
    /// lazer: OsuModHidden.OnlyFadeApproachCircles
    pub only_fade_approach_circles: bool,
    /// Traceable (TC)
    pub traceable: bool,
    /// lazer: OsuSetting.IncreaseFirstObjectVisibility (default `true`)
    pub increase_first_object_visibility: bool,
    /// Target Practice (TP): its circles grow from half size, grey, and undim before the beat (`OsuModTargetPractice.ApplyNormalVisibilityState`)
    pub target_practice: bool,
}

impl VisibilityMods {
    pub fn active(&self) -> bool {
        self.hidden || self.traceable
    }
}

/// The mods as one hit object sees them.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ObjectVisibility {
    pub mods: VisibilityMods,
    /// The object is, or is nested in, the first adjustable object (`ApplyIncreasedVisibilityState`).
    pub increased: bool,
    /// The Classic mod's `FadeHitCircleEarly` is on and Hidden's own fading is not (lazer: `OsuModClassic.applyEarlyFading` is applied to hit
    /// circles and slider heads when `FadeHitCircleEarly.Value && !usingHiddenFading`).
    pub classic_early_fade: bool,
    /// Target Practice: the beat length of the timing point at the object's start (`controlPointInfo.TimingPointAt(startTime).BeatLength`).
    pub beat_length: f64,
}

/// The head circle's numbers, which the tail and the repeats of a slider use for their fade (`getFadeOutParameters`).
#[derive(Clone, Copy, Debug)]
pub struct HeadFade {
    pub start_time: f64,
    pub time_preempt: f64,
    pub time_fade_in: f64,
}

impl HeadFade {
    /// `(fadeStartTime, fadeDuration)` of a non-slider, non-tick, non-spinner object
    fn params(&self) -> (f64, f64) {
        (self.start_time - self.time_preempt + self.time_fade_in, self.time_preempt * FADE_OUT_DURATION_MULTIPLIER)
    }
}

/// `using (node.BeginAbsoluteSequence(t)) { ... }` with the sequence rooted at `scope`.
fn absolute(tree: &mut Tree, scope: NodeId, t: f64, f: impl FnOnce(&mut Tree)) {
    let seq = tree.begin_absolute_sequence(scope, t, true);
    f(tree);
    tree.end_absolute_sequence(seq);
}

impl ObjectVisibility {
    /// The Classic mod's early fade of a hit circle or slider head (`ApplyCustomUpdateState`): a circle that is not hit fades out between
    /// its Ok window and its Meh window (the late miss), rather than after the miss.
    ///
    /// lazer: OsuModClassic.applyEarlyFading. `ok_window` and `meh_window` are `HitWindows.WindowFor(Ok)` and `WindowFor(Meh)`.
    // shortcut: runs after the Hidden and Traceable callbacks; lazer runs the mods' callbacks in the order of the mod list. They fade the same
    // node, so with Traceable or Hidden-only-approach-circles and Classic the transforms could be added in another order; upgrade when a compare shows it.
    pub fn apply_classic_early_fade(&self, tree: &mut Tree, root: NodeId, state_is_hit: bool, start_time: f64, ok_window: f64, meh_window: f64) {
        if !self.classic_early_fade || state_is_hit {
            return;
        }
        let late_miss_fade_time = meh_window - ok_window;
        // dho.BeginAbsoluteSequence(StateUpdateTime): dho.Delay(okWindow).FadeOut(lateMissFadeTime)
        absolute(tree, root, start_time + ok_window, |t| {
            fade_out(t, root, late_miss_fade_time, Easing::None);
        });
    }

    /// A hit circle or a slider head (`DrawableHitCircle`).
    #[allow(clippy::too_many_arguments)]
    pub fn apply_circle(&self, tree: &mut Tree, root: NodeId, circle_piece: NodeId, approach_circle: NodeId, start_time: f64, time_preempt: f64, time_fade_in: f64) {
        if self.mods.hidden {
            let start = start_time - time_preempt;
            if !self.increased {
                // circle.ApproachCircle.Hide()
                absolute(tree, root, start, |t| {
                    fade_out(t, approach_circle, 0.0, Easing::None);
                });
            }
            if !self.mods.only_fade_approach_circles {
                let target = if self.increased { circle_piece } else { root };
                absolute(tree, root, start + time_fade_in, |t| {
                    fade_out(t, target, time_preempt * FADE_OUT_DURATION_MULTIPLIER, Easing::None);
                });
            }
        }
        if self.mods.target_practice && !self.increased {
            // lazer: OsuModTargetPractice.ApplyNormalVisibilityState (`ApplyIncreasedVisibilityState` does nothing)
            absolute(tree, root, start_time - time_preempt, |t| {
                // initial state: circle.ScaleTo(0.5f).FadeColour(OsuColour.Gray(0.5f))
                scale_to(t, root, Vec2::splat(0.5), 0.0, Easing::None);
                fade_colour(t, root, colour(Color4::new(0.5, 0.5, 0.5, 1.0)), 0.0, Easing::None);
                // scale to final size
                scale_to(t, root, Vec2::splat(1.0), time_preempt, Easing::None);
                // Remove approach circles: circle.ApproachCircle.Hide()
                fade_out(t, approach_circle, 0.0, Easing::None);
            });
            absolute(tree, root, start_time - self.beat_length - TARGET_PRACTICE_UNDIM_DURATION, |t| {
                fade_colour(t, root, colour(Color4::WHITE), TARGET_PRACTICE_UNDIM_DURATION, Easing::None);
            });
        }
        if self.mods.traceable && !self.increased {
            // we only want to see the approach circle
            absolute(tree, root, start_time - time_preempt, |t| {
                fade_out(t, circle_piece, 0.0, Easing::None);
            });
        }
    }

    #[allow(clippy::too_many_arguments)]
    /// A slider's body (`DrawableSlider`); the Traceable body colours are the slider's own business (`traceable_body`).
    pub fn apply_slider(&self, tree: &mut Tree, root: NodeId, body: NodeId, start_time: f64, time_preempt: f64, time_fade_in: f64, end_time: f64) {
        if self.mods.hidden && !self.mods.only_fade_approach_circles {
            let fade_start = start_time - time_preempt + time_fade_in;
            absolute(tree, root, fade_start, |t| {
                fade_out(t, body, end_time - fade_start, Easing::Out);
            });
        }
    }

    /// Whether a slider's body is drawn as an outline only.
    pub fn traceable_body(&self) -> bool {
        self.mods.traceable && !self.increased
    }

    /// `DrawableSliderTail`
    pub fn apply_tail(&self, tree: &mut Tree, root: NodeId, head: HeadFade, start_time: f64, time_preempt: f64) {
        if self.mods.hidden && !self.mods.only_fade_approach_circles {
            let (start, duration) = head.params();
            absolute(tree, root, start, |t| {
                fade_out(t, root, duration, Easing::None);
            });
        }
        if self.mods.traceable && !self.increased {
            absolute(tree, root, start_time - time_preempt, |t| {
                fade_out(t, root, 0.0, Easing::None);
            });
        }
    }

    /// `DrawableSliderRepeat`
    #[allow(clippy::too_many_arguments)]
    pub fn apply_repeat(&self, tree: &mut Tree, root: NodeId, circle_piece: NodeId, head: HeadFade, start_time: f64, time_preempt: f64, hit_state_update_time: f64) {
        if self.mods.hidden && !self.mods.only_fade_approach_circles {
            let (start, duration) = head.params();
            // only apply to circle piece - reverse arrow is not affected by hidden.
            absolute(tree, root, start, |t| {
                fade_out(t, circle_piece, duration, Easing::None);
            });
            absolute(tree, root, hit_state_update_time, |t| {
                fade_out(t, root, 0.0, Easing::None);
            });
        }
        if self.mods.traceable && !self.increased {
            // show only the repeat arrow
            absolute(tree, root, start_time - time_preempt, |t| {
                fade_out(t, circle_piece, 0.0, Easing::None);
            });
        }
    }

    /// `DrawableSliderTick`
    pub fn apply_tick(&self, tree: &mut Tree, root: NodeId, start_time: f64, time_preempt: f64) {
        if self.mods.hidden && !self.mods.only_fade_approach_circles {
            let duration = (time_preempt - TICK_ANIM_DURATION).min(1000.0);
            absolute(tree, root, start_time - duration, |t| {
                fade_out(t, root, duration, Easing::None);
            });
        }
    }

    /// `DrawableSpinner`: it stays until its end, then fades. `approach_circle`: the one of a file skin's spinner (`IHasApproachCircle`),
    /// hidden even when only approach circles fade; a spinner is never the object with increased visibility.
    // lazer: OsuModHidden.cs OsuModHidden.applyHiddenState, hideSpinnerApproachCircle
    pub fn apply_spinner(&self, tree: &mut Tree, root: NodeId, approach_circle: Option<NodeId>, start_time: f64, end_time: f64, time_preempt: f64) {
        if self.mods.hidden && let Some(a) = approach_circle {
            absolute(tree, root, start_time - time_preempt, |t| {
                fade_out(t, a, 0.0, Easing::None);
            });
        }
        // todo (lazer): hide background
        if self.mods.hidden && !self.mods.only_fade_approach_circles {
            absolute(tree, root, end_time, |t| {
                fade_out(t, root, time_preempt * FADE_OUT_DURATION_MULTIPLIER, Easing::None);
            });
        }
    }
}
