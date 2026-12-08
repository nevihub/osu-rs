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

pub struct TextureAnimation {
    pub root: NodeId,
    sprite: NodeId,
    frames: Vec<Texture>,
    frame_length: f64,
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
        let mut a = TextureAnimation { root, sprite, frames: frames.to_vec(), frame_length, start, looping: true, shown: usize::MAX };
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

    /// `ballAnimation.ClearFrames()` and the frames again with a new length (`onHitObjectApplied`).
    pub fn set_frame_length(&mut self, frame_length: f64) {
        self.frame_length = frame_length;
    }

    /// `AnimationClockComposite.Update` and `Animation.Update`: the frame for `now`.
    pub fn update(&mut self, tree: &mut Tree, now: f64) {
        let duration = self.frame_length * self.frames.len() as f64;
        let mut position = now - self.start;
        if self.looping && position > 0.0 && duration > 0.0 {
            position %= duration;
        }
        let position = position.clamp(0.0, duration);
        // `PlaybackPosition >= frame.DisplayEndTime` moves on to the next frame: a position on a boundary shows the next one, which the
        // division would put below it by the rounding of `frame_length` (1000 / 60) (PROVEN: oracle linear.osu at 6272 ms, position 750 ms)
        let index = if self.frame_length > 0.0 { (((position + 1e-7) / self.frame_length) as usize).min(self.frames.len() - 1) } else { 0 };
        if index != self.shown {
            self.show(tree, index);
        }
    }
}
