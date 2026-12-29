//! `SkinnableTextureAnimation`: osu-framework's `TextureAnimation` (an `Animation<Texture>` with a looping frame clock) driven by the
//! hit object's `AnimationStartTime`.
//!
//! lazer: osu.Game/Skinning/LegacySkinExtensions.cs (`SkinnableTextureAnimation`, `GetAnimation`),
//! osu-framework: Graphics/Animations/Animation.cs, AnimationClockComposite.cs, CustomisableSizeCompositeDrawable.cs, TextureAnimation.cs.
//!
//! The node is a `CustomisableSizeCompositeDrawable` whose size follows the shown frame's display size, holding a full-size
//! `Container` with the `Sprite` (relative size, centre) that shows the frame. `PlaybackPosition` is `now - AnimationStartTime`
//! (`updatePlaybackPosition`, then advanced by the elapsed time each `Update`), wrapped by the duration (`Loop`).

use osu_ui::{v2, Anchor, Axes, Kind, NodeId, Texture, Tree};

/// `Animation`'s frame timings when every frame has the same `DefaultFrameLength`.
// lazer: osu-framework Graphics/Animations/Animation.cs Animation.AddFrame, Animation.updateFrameIndex;
// Graphics/Animations/AnimationClockComposite.cs PlaybackPosition
#[derive(Debug, Clone)]
pub struct FrameSchedule {
    /// `Animation.Duration`: the frame durations added in `AddFrame` order.
    duration: f64,
    /// Each frame's `DisplayEndTime`: the previous frame's end plus its duration.
    ends: Vec<f64>,
}

impl FrameSchedule {
    pub fn new(frame_length: f64, frame_count: usize) -> FrameSchedule {
        let mut duration = 0.0;
        let mut ends = Vec::with_capacity(frame_count);
        for _ in 0..frame_count {
            duration += frame_length;
            ends.push(duration);
        }
        FrameSchedule { duration, ends }
    }

    /// `AnimationClockComposite.PlaybackPosition`: `current %= Duration` when `Loop`, then `Math.Clamp(current, 0, Duration)`.
    pub(crate) fn playback_position(&self, time: f64, looping: bool) -> f64 {
        let mut current = time;
        if looping {
            current %= self.duration;
        }
        current.clamp(0.0, self.duration)
    }

    /// `Animation.updateFrameIndex`: move backwards while below the current frame's `DisplayStartTime`, or forwards
    /// while `position >= DisplayEndTime`. A position exactly on a `DisplayEndTime` shows the next frame.
    pub(crate) fn frame_index(&self, position: f64, current: usize) -> usize {
        let count = self.ends.len();
        if count == 0 {
            return 0;
        }
        let start = |index: usize| if index == 0 { 0.0 } else { self.ends[index - 1] };
        let mut index = current.min(count - 1);
        match position.partial_cmp(&start(index)) {
            Some(std::cmp::Ordering::Less) => {
                while index > 0 && position < start(index) {
                    index -= 1;
                }
            }
            Some(std::cmp::Ordering::Greater) => {
                while index + 1 < count && position >= self.ends[index] {
                    index += 1;
                }
            }
            _ => {}
        }
        index
    }

    /// The frame index shown at `time` ms after the animation started, from `PlaybackPosition` and `Animation.updateFrameIndex`.
    pub fn frame_at(&self, time: f64, looping: bool) -> usize {
        self.frame_index(self.playback_position(time, looping), 0)
    }
}

pub struct TextureAnimation {
    pub root: NodeId,
    sprite: NodeId,
    frames: Vec<Texture>,
    schedule: FrameSchedule,
    /// `IAnimationTimeReference.AnimationStartTime`
    start: f64,
    /// `Loop` (`GetAnimation(..., looping)`): off, the position stops at the duration and the last frame stays
    looping: bool,
    shown: usize,
}

impl TextureAnimation {
    /// `new SkinnableTextureAnimation { DefaultFrameLength = frame_length }` with `frames` added, under `parent`; `start` is the time reference's
    /// `AnimationStartTime`. The first frame is displayed at once (lazer shows it in the first `Update`).
    pub fn add(tree: &mut Tree, parent: NodeId, frames: &[Texture], frame_length: f64, start: f64) -> TextureAnimation {
        assert!(!frames.is_empty(), "an animation has frames");
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, "SkinnableTextureAnimation");
        let content = tree.add(root, Kind::Container);
        tree.set_relative_size_axes(content, Axes::BOTH);
        let sprite = tree.add(content, Kind::Sprite);
        tree.set_relative_size_axes(sprite, Axes::BOTH);
        tree.set_anchor(sprite, Anchor::CENTRE);
        tree.set_origin(sprite, Anchor::CENTRE);
        let mut a = TextureAnimation {
            root,
            sprite,
            frames: frames.to_vec(),
            schedule: FrameSchedule::new(frame_length, frames.len()),
            start,
            looping: true,
            shown: usize::MAX,
        };
        a.show(tree, 0);
        a
    }

    fn show(&mut self, tree: &mut Tree, index: usize) {
        self.shown = index;
        let t = &self.frames[index];
        // DisplayFrame, then UpdateSizing: `Width`/`Height` = the frame's display size
        tree.set_texture(self.sprite, Some(t.clone()));
        tree.set_size(self.root, v2(t.display_width(), t.display_height()));
    }

    /// `Loop = false` (`GetAnimation(name, animatable, looping: false)`, as a judgement's): the last frame stays once the frames have all been shown.
    pub fn once(mut self) -> TextureAnimation {
        self.looping = false;
        self
    }

    /// `Animation.GotoFrame(0)` (`Seek(0)`): the playback position is 0 at the clock time `now`, and the first frame shows at once.
    pub fn goto_first_frame(&mut self, tree: &mut Tree, now: f64) {
        self.start = now;
        if self.shown != 0 {
            self.show(tree, 0);
        }
    }

    /// `AnimationClockComposite.Update` and `Animation.Update`: the frame for `now`.
    pub fn update(&mut self, tree: &mut Tree, now: f64) {
        let position = self.schedule.playback_position(now - self.start, self.looping);
        let index = self.schedule.frame_index(position, self.shown);
        if index != self.shown {
            self.show(tree, index);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames(count: usize) -> Vec<Texture> {
        (0..count).map(|i| Texture::from_rgba(&format!("frame-{i}"), "animation-test", vec![255; 16], 2, 2, 1.0).expect("texture")).collect()
    }

    #[test]
    fn frame_boundaries_use_the_accumulated_display_end_times() {
        let mut tree = Tree::new();
        let root = tree.root();
        let length = 1000.0 / 60.0;
        let mut animation = TextureAnimation::add(&mut tree, root, &frames(46), length, 0.0);
        // `AddFrame` accumulates DisplayEndTime: the 15th ends at 249.99999999999994 ms, so 250 ms is frame 15;
        // the 45th ends at 749.9999999999997 ms, so 750 ms is frame 45 (PROVEN: oracle linear.osu at 6272 ms,
        // position 750 ms).
        animation.update(&mut tree, 250.0);
        assert_eq!(animation.shown, 15);
        animation.update(&mut tree, 750.0);
        assert_eq!(animation.shown, 45);
        // Lazer compares `PlaybackPosition >= DisplayEndTime` exactly: no early advance before the boundary.
        animation.goto_first_frame(&mut tree, 0.0);
        animation.update(&mut tree, length - 1e-9);
        assert_eq!(animation.shown, 0);
        animation.update(&mut tree, length);
        assert_eq!(animation.shown, 1);
    }

    #[test]
    fn a_position_below_the_accumulated_end_stays_on_the_frame() {
        let mut tree = Tree::new();
        let root = tree.root();
        let length = 1000.0 / 60.0;
        let mut animation = TextureAnimation::add(&mut tree, root, &frames(7), length, 0.0);
        // Six frames accumulate to 100.00000000000001 ms: at 100 ms frame 5 is still shown, where six times
        // the frame length would be exactly 100 ms and show frame 6.
        animation.update(&mut tree, 100.0);
        assert_eq!(animation.shown, 5);
        let sixth_end = {
            let mut end = 0.0;
            for _ in 0..6 {
                end += length;
            }
            end
        };
        assert_eq!(sixth_end, 100.00000000000001);
        animation.update(&mut tree, sixth_end);
        assert_eq!(animation.shown, 6);
    }

    #[test]
    fn looping_wraps_at_the_accumulated_duration() {
        let mut tree = Tree::new();
        let root = tree.root();
        let length = 1000.0 / 60.0;
        let mut animation = TextureAnimation::add(&mut tree, root, &frames(6), length, 0.0);
        let duration = {
            let mut duration = 0.0;
            for _ in 0..6 {
                duration += length;
            }
            duration
        };
        assert_eq!(duration, 100.00000000000001);
        // 100 ms is before the accumulated Duration, so the last frame is still shown.
        animation.update(&mut tree, 100.0);
        assert_eq!(animation.shown, 5);
        // At the accumulated Duration the position wraps to frame 0 and then continues into frame 1.
        animation.update(&mut tree, duration);
        assert_eq!(animation.shown, 0);
        animation.update(&mut tree, duration + length + 1.0);
        assert_eq!(animation.shown, 1);
        // A position before the start clamps to frame 0.
        animation.update(&mut tree, -1000.0);
        assert_eq!(animation.shown, 0);
    }

    #[test]
    fn a_non_looping_animation_stops_on_its_last_frame_and_restarts_at_zero() {
        let mut tree = Tree::new();
        let root = tree.root();
        let mut animation = TextureAnimation::add(&mut tree, root, &frames(3), 10.0, 0.0).once();
        animation.update(&mut tree, 1000.0);
        assert_eq!(animation.shown, 2);
        animation.goto_first_frame(&mut tree, 1000.0);
        assert_eq!(animation.shown, 0);
        animation.update(&mut tree, 1009.0);
        assert_eq!(animation.shown, 0);
        animation.update(&mut tree, 1010.0);
        assert_eq!(animation.shown, 1);
    }
}
