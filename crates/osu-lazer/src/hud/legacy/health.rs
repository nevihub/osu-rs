//! `LegacyHealthDisplay`: the `scorebar` of a legacy skin (a background, a fill that grows with the health and a marker at its tip).
//!
//! lazer: osu.Game/Skinning/LegacyHealthDisplay.cs LegacyHealthDisplay (+ its fills and markers), osu.Game/Screens/Play/HUD/HealthDisplay.cs
//! HealthDisplay, osu.Game/Utils/LegacyUtils.cs InterpolateNonLinear

use super::skin::{HealthPics, Pic, STABLE_MAGIC_SCALE_FACTOR};
use crate::hud::feed::HudFrame;
use crate::hud::util::*;
use crate::legacy::animation::FrameSchedule;
use osu_judge::HitResult;
use osu_ui::*;

const EPIC_CUTOFF: f64 = 0.5;
const INCREASE_DELAY: f64 = 150.0;

/// A `Sprite` with the picture's texture (a composite of tiles when the picture was too big for one texture).
pub fn add_pic(tree: &mut Tree, parent: NodeId, pic: Option<&Pic>) -> NodeId {
    let Some(pic) = pic else {
        // `new Sprite { Texture = null }`
        return tree.add(parent, Kind::Sprite);
    };
    if let Some(t) = pic.single() {
        let s = tree.add(parent, Kind::Sprite);
        tree.set_texture(s, Some(t.clone()));
        return s;
    }
    let s = composite(tree, parent, "Sprite");
    tree.set_size(s, v2(pic.display_width(), pic.display_height()));
    let mut x = 0u32;
    for (tex, w, rect) in &pic.tiles {
        let c = tree.add(s, Kind::Sprite);
        tree.set_texture(c, Some(tex.clone()));
        tree.set_texture_rectangle(c, *rect);
        tree.set_size(c, v2(*w as f32 / pic.scale, pic.display_height()));
        tree.set_x(c, x as f32 / pic.scale);
        x += w;
    }
    s
}

/// `LegacyUtils.InterpolateNonLinear(time, start, end, startTime, endTime)` with `Easing.None`.
fn interpolate_non_linear(time: f64, start: Color4, end: Color4, start_time: f64, end_time: f64) -> Color4 {
    if start == end {
        return start;
    }
    let current = time - start_time;
    let duration = end_time - start_time;
    if duration == 0.0 || current == 0.0 {
        return start;
    }
    let t = ((current / duration) as f32).clamp(0.0, 1.0);
    Color4::new(start.r + t * (end.r - start.r), start.g + t * (end.g - start.g), start.b + t * (end.b - start.b), start.a + t * (end.a - start.a))
}

/// `LegacyHealthDisplay.getFillColour`
// lazer: osu.Game/Skinning/LegacyHealthDisplay.cs LegacyHealthDisplay.getFillColour
fn fill_colour(hp: f64) -> Color4 {
    if hp < 0.2 {
        return interpolate_non_linear(0.2 - hp, Color4::BLACK, Color4::new(1.0, 0.0, 0.0, 1.0), 0.0, 0.2);
    }
    if hp < EPIC_CUTOFF {
        return interpolate_non_linear(0.5 - hp, Color4::WHITE, Color4::BLACK, 0.0, 0.5);
    }
    Color4::WHITE
}

/// `Interpolation.ValueAt(double, float, float, double, double, Easing)`
fn value_at_f32(time: f64, v1: f32, v2: f32, start: f64, end: f64, easing: Easing) -> f32 {
    if v1 == v2 {
        return v1;
    }
    let current = time - start;
    let duration = end - start;
    if current == 0.0 {
        return v1;
    }
    if duration == 0.0 {
        return v2;
    }
    let t = easing.apply(current / duration);
    (f64::from(v1) + t * (f64::from(v2) - f64::from(v1))) as f32
}

/// What `HealthDisplay` does with the processor's health and judgements.
// lazer: osu.Game/Screens/Play/HUD/HealthDisplay.cs
struct HealthBase {
    loaded: bool,
    last_time: f64,
    pub current: f64,
    last_value: f64,
    initial_health: f64,
    initial_next: Option<f64>,
    current_tween: ScalarTween,
    /// `Scheduler.AddOnce(Flash)` from an initial-animation step: runs on the next frame's scheduler pass.
    flash_queued: bool,
}

struct BaseFrame {
    /// `Scheduler.AddOnce(Flash)` ran this frame.
    flash: bool,
    /// `HealthChanged(increase)` ran this frame.
    changed: Option<bool>,
    elapsed: f64,
}

impl HealthBase {
    fn new() -> HealthBase {
        HealthBase { loaded: false, last_time: 0.0, current: 0.0, last_value: 0.0, initial_health: 0.0, initial_next: None, current_tween: ScalarTween::default(), flash_queued: false }
    }

    fn update(&mut self, frame: &HudFrame) -> BaseFrame {
        let now = frame.time;
        let health = frame.state.health;
        if !self.loaded {
            // HealthDisplay.LoadComplete
            self.loaded = true;
            self.last_time = now;
            self.initial_health = health;
            if self.current < health {
                self.initial_next = Some(now + INCREASE_DELAY);
            } else {
                self.current = health;
            }
        }
        let elapsed = now - self.last_time;
        self.last_time = now;
        // UpdateSubTree: the `Current` transform, then the scheduler, then `Update()`
        if let Some(v) = self.current_tween.value(now) {
            self.current = v;
        }
        // The initial step's `Scheduler.AddOnce(Flash)` from the previous frame runs in this frame's scheduler pass
        // (see health.rs); a judgement's runs this frame
        let mut flash = std::mem::take(&mut self.flash_queued);

        // HealthDisplay.onNewJudgement
        for j in frame.judgements {
            if j.result.is_hit() && j.result != HitResult::IgnoreHit {
                flash = true;
            }
        }
        // lazer: HealthDisplay.startInitialAnimation
        if let Some(t) = self.initial_next
            && t <= now
        {
            let mut next = t + INCREASE_DELAY;
            if next < now {
                next = now + INCREASE_DELAY;
            }
            self.initial_next = Some(next);
            let new_value = (self.current + 0.05f32 as f64).min(health);
            self.current_tween.start_deferred(now, self.current, new_value, INCREASE_DELAY, Easing::None);
            self.flash_queued = true;
            if new_value >= health {
                self.finish_initial_animation();
            }
        }
        // HealthDisplay.Update
        if self.initial_next.is_none() || health != self.initial_health {
            self.current = health;
            if self.initial_next.is_some() {
                self.finish_initial_animation();
            }
        }
        let mut changed = None;
        if (self.last_value - self.current).abs() > f64::from(0.001f32) {
            changed = Some(self.current > self.last_value);
            self.last_value = self.current;
        }
        BaseFrame { flash, changed, elapsed }
    }

    fn finish_initial_animation(&mut self) {
        if self.initial_next.is_none() {
            return;
        }
        self.initial_next = None;
        if let Some(v) = self.current_tween.finish() {
            self.current = v;
        }
    }
}

/// `LegacyMarker` (old and new style).
struct Marker {
    root: NodeId,
    main: NodeId,
    explode: NodeId,
    new_style: bool,
    normal: Option<Pic>,
    danger: Option<Pic>,
    super_danger: Option<Pic>,
}

impl Marker {
    // lazer: LegacyHealthDisplay.LegacyMarker.Bulge
    fn bulge(&self, tree: &mut Tree) {
        let s = tree.apply_op(self.main, Op::ScaleTo { scale: v2(1.2, 1.2), duration: 0.0, easing: Easing::None });
        let s = tree.seq_then(s, 0.0);
        tree.seq_append_op(s, Op::ScaleTo { scale: v2(0.8, 0.8), duration: 150.0, easing: Easing::None });
    }

    // lazer: LegacyHealthDisplay.LegacyMarker.Flash
    fn flash(&self, tree: &mut Tree, is_epic: bool) {
        self.bulge(tree);
        let tex = tree.node(self.main).sprite.as_ref().and_then(|s| s.texture.clone());
        tree.set_texture(self.explode, tex);
        tree.set_blending(self.explode, if is_epic { BlendingParameters::ADDITIVE } else { BlendingParameters::INHERIT });
        let s = tree.apply_op(self.explode, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 0.0, easing: Easing::None });
        let s = tree.seq_then(s, 0.0);
        let to = if is_epic { 2.0 } else { 1.6 };
        tree.seq_append_op(s, Op::ScaleTo { scale: v2(to, to), duration: 120.0, easing: Easing::Out });
        // FadeOutFromOne(120, Out)
        tree.apply_op(self.explode, Op::FadeOutFromOne { duration: 120.0, easing: Easing::Out });
    }

    /// `LegacyOldStyleMarker.Update` / `LegacyNewStyleMarker.Update`
    fn update(&self, tree: &mut Tree, current: f64) {
        if self.new_style {
            tree.set_colour(self.main, col(fill_colour(current)));
            tree.set_blending(self.main, if current < EPIC_CUTOFF { BlendingParameters::INHERIT } else { BlendingParameters::ADDITIVE });
        } else {
            let pic = if current < f64::from(0.2f32) {
                &self.super_danger
            } else if current < EPIC_CUTOFF {
                &self.danger
            } else {
                &self.normal
            };
            // lazer: LegacyHealthDisplay.cs LegacyOldStyleMarker.Update: assigned even when the skin has no such picture
            tree.set_texture(self.main, pic.as_ref().and_then(|p| p.single()).cloned());
        }
    }
}

pub struct LegacyHealthDisplay {
    pub root: NodeId,
    fill: NodeId,
    fill_sprite: NodeId,
    marker: Marker,
    base: HealthBase,
    max_fill_width: f32,
    new_style: bool,
    /// An animated fill: its frames and their schedule (`SkinnableTextureAnimation` with `startAtCurrentTime: false`).
    frames: Vec<Pic>,
    schedule: FrameSchedule,
    animated: bool,
    shown_frame: usize,
}

impl LegacyHealthDisplay {
    // lazer: osu.Game/Skinning/LegacyHealthDisplay.cs LegacyHealthDisplay.load
    pub fn add(tree: &mut Tree, parent: NodeId, pics: &HealthPics) -> LegacyHealthDisplay {
        let root = composite(tree, parent, "LegacyHealthDisplay");
        tree.set_auto_size_axes(root, Axes::BOTH);
        // background implementation is the same for both versions
        add_pic(tree, root, pics.bg.as_ref());
        let new_style = pics.new_style;

        // LegacyFill: `Size` is the first frame's display size; masked; `Position` per style
        let first = pics.fill_frames.first();
        let fill = composite(tree, root, if new_style { "LegacyNewStyleFill" } else { "LegacyOldStyleFill" });
        let fill_sprite = add_pic(tree, fill, first);
        let size = first.map_or(Vec2::ZERO, |p| v2(p.display_width(), p.display_height()));
        tree.set_size(fill, size);
        tree.set_masking(fill, true);
        let pos = if new_style { v2(7.5, 7.8) } else { v2(3.0, 10.0) };
        tree.set_position(fill, pos * STABLE_MAGIC_SCALE_FACTOR);

        // marker
        let marker_root = composite(tree, root, if new_style { "LegacyNewStyleMarker" } else { "LegacyOldStyleMarker" });
        tree.set_origin(marker_root, Anchor::CENTRE);
        let normal = if new_style { pics.marker.clone() } else { pics.ki.clone() };
        let main = add_pic(tree, marker_root, normal.as_ref());
        tree.set_origin(main, Anchor::CENTRE);
        let explode = add_pic(tree, marker_root, normal.as_ref());
        tree.set_origin(explode, Anchor::CENTRE);
        tree.set_alpha(explode, 0.0);
        tree.set_blending(explode, BlendingParameters::ADDITIVE);
        let marker = Marker { root: marker_root, main, explode, new_style, normal, danger: pics.ki_danger.clone(), super_danger: pics.ki_danger2.clone() };

        // `maxFillWidth = fill.Width; fill.Width = 0`
        let max_fill_width = size.x;
        tree.set_width(fill, 0.0);
        LegacyHealthDisplay {
            root,
            fill,
            fill_sprite,
            marker,
            base: HealthBase::new(),
            max_fill_width,
            new_style,
            frames: pics.fill_frames.clone(),
            schedule: FrameSchedule::new(pics.fill_frame_length_ms, pics.fill_frames.len()),
            animated: pics.fill_animated && pics.fill_frames.len() > 1 && pics.fill_frames.iter().all(|f| f.single().is_some()),
            shown_frame: 0,
        }
    }

    /// `HealthDisplay` + `LegacyHealthDisplay.Update` for one frame (before `Tree::update`).
    pub fn update(&mut self, tree: &mut Tree, frame: &HudFrame) {
        let base = self.base.update(frame);
        // Scheduler.AddOnce(Flash)
        if base.flash {
            self.marker.flash(tree, self.base.current >= EPIC_CUTOFF);
        }
        // HealthChanged
        if base.changed == Some(true) {
            self.marker.bulge(tree);
        }
        let current = self.base.current;
        // LegacyHealthDisplay.Update
        let width = tree.node(self.fill).size.x;
        let w = value_at_f32(base.elapsed.clamp(0.0, 200.0), width, current as f32 * self.max_fill_width, 0.0, 200.0, Easing::OutQuint);
        tree.set_width(self.fill, w);
        let fill_pos = tree.node(self.fill).position;
        let fill_h = tree.node(self.fill).size.y;
        tree.set_position(self.marker.root, fill_pos + v2(w, if self.new_style { fill_h / 2.0 } else { 0.0 }));
        // the children's own updates
        if self.new_style {
            tree.set_colour(self.fill, col(fill_colour(current)));
        }
        self.marker.update(tree, current);
        if self.animated {
            // `SkinnableTextureAnimation(startAtCurrentTime: false)`: the position is the HUD clock's time
            // (`AnimationClockComposite.LoadComplete` moves `manualClock` to the clock time), wrapped by the
            // accumulated duration and advancing on `PlaybackPosition >= DisplayEndTime`.
            let position = self.schedule.playback_position(frame.time, true);
            let i = self.schedule.frame_index(position, self.shown_frame);
            if i != self.shown_frame {
                self.shown_frame = i;
                tree.set_texture(self.fill_sprite, self.frames[i].single().cloned());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hud::feed::HudState;
    use crate::hud::legacy::SkinImage;

    fn fill_width(tree: &Tree, display: &LegacyHealthDisplay) -> u32 {
        tree.node(display.fill_sprite).sprite.as_ref().and_then(|s| s.texture.as_ref()).map(|t| t.width()).unwrap_or(0)
    }

    #[test]
    fn animated_fill_frames_follow_the_hud_clock_and_accumulated_boundaries() {
        let length = 1000.0 / 60.0;
        let widths = [4u32, 5, 6, 7, 8, 9, 10];
        let fill_frames = widths
            .iter()
            .map(|&w| {
                Pic::from_image(SkinImage { name: format!("scorebar-colour-{w}"), width: w, height: 1, scale: 1.0, rgba: vec![255; (w * 4) as usize].into() }, "health-test")
                    .expect("picture")
            })
            .collect();
        let pics = HealthPics { bg: None, new_style: false, fill_frames, fill_frame_length_ms: length, fill_animated: true, marker: None, ki: None, ki_danger: None, ki_danger2: None };
        let mut tree = Tree::new();
        let root = tree.root();
        let mut display = LegacyHealthDisplay::add(&mut tree, root, &pics);
        let mut shown_width = |tree: &mut Tree, time: f64| {
            display.update(tree, &HudFrame { time, state: HudState::default(), cursor: Vec2::ZERO, judgements: &[] });
            fill_width(tree, &display)
        };
        let mut end = 0.0;
        let mut ends = Vec::new();
        for _ in 0..7 {
            end += length;
            ends.push(end);
        }
        // `startAtCurrentTime: false`: the frame follows the HUD clock's time, not the time since the first update.
        assert_eq!(shown_width(&mut tree, 50.1), widths[3]);
        // Six frames accumulate to 100.00000000000001 ms, so 100 ms is still frame 5 (division would give 6).
        assert_eq!(shown_width(&mut tree, 100.0), widths[5]);
        // At the accumulated end itself the next frame starts; just before a boundary the previous frame stays.
        assert_eq!(shown_width(&mut tree, ends[5]), widths[6]);
        assert_eq!(shown_width(&mut tree, ends[0] - 1e-9), widths[0]);
        assert_eq!(shown_width(&mut tree, ends[0]), widths[1]);
        // Looping wraps at the accumulated duration, not at a multiple of the frame length.
        assert_eq!(shown_width(&mut tree, ends[6]), widths[0]);
    }

    #[test]
    fn a_missing_low_health_picture_clears_the_old_marker() {
        let pic = |name: &str| Pic::from_image(SkinImage { name: name.into(), width: 4, height: 4, scale: 1.0, rgba: vec![255; 64].into() }, "health-test");
        let mut pics = HealthPics { bg: None, new_style: false, fill_frames: Vec::new(), fill_frame_length_ms: 1000.0 / 60.0, fill_animated: false, marker: None, ki: pic("ki"), ki_danger: pic("kidanger"), ki_danger2: None };
        let mut tree = Tree::new();
        let root = tree.root();
        let shown = |tree: &Tree, d: &LegacyHealthDisplay| tree.node(d.marker.main).sprite.as_ref().unwrap().texture.as_ref().map(|t| t.width());
        let d = LegacyHealthDisplay::add(&mut tree, root, &pics);
        for (health, want) in [(1.0, Some(4)), (0.4, Some(4)), (0.1, None), (1.0, Some(4))] {
            d.marker.update(&mut tree, health);
            assert_eq!(shown(&tree, &d), want, "health {health}");
        }
        pics.ki_danger = None;
        let d = LegacyHealthDisplay::add(&mut tree, root, &pics);
        d.marker.update(&mut tree, 0.4);
        assert_eq!(shown(&tree, &d), None);
    }
}
