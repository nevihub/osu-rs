//! `LegacySongProgress`: the little pie that fills over the length of the map.
//!
//! lazer: osu.Game/Skinning/LegacySongProgress.cs LegacySongProgress, osu.Game/Screens/Play/HUD/SongProgress.cs SongProgress
//!
//! Not interactive (lazer's `HandleNonPositionalInput` / `HandlePositionalInput` are false for it).

use crate::hud::feed::HudSetup;
use crate::hud::util::*;
use osu_ui::*;

pub struct LegacySongProgress {
    pub root: NodeId,
    /// The `CircularProgress` pie (the holder's child).
    pub progress: NodeId,
    first_hit_time: f64,
    last_hit_time: f64,
    clock_start_time: f64,
    has_objects: bool,
    /// `UpdateProgress` as last applied: (is intro, progress).
    applied: Option<(bool, f64)>,
}

impl LegacySongProgress {
    // lazer: osu.Game/Skinning/LegacySongProgress.cs LegacySongProgress.load
    pub fn add(tree: &mut Tree, parent: NodeId, circulars: &mut Vec<NodeId>, setup: &HudSetup) -> LegacySongProgress {
        let root = composite(tree, parent, "LegacySongProgress");
        tree.set_auto_size_axes(root, Axes::BOTH);
        let holder = composite(tree, root, "Container");
        // the children are built before the holder has a size (`RelativeSizeAxes = Both, Size = 0.92`)
        let progress = tree.add(holder, Kind::CircularProgress);
        tree.set_relative_size_axes(progress, Axes::BOTH);
        tree.set_anchor(holder, Anchor::CENTRE);
        tree.set_origin(holder, Anchor::CENTRE);
        tree.set_relative_size_axes(holder, Axes::BOTH);
        tree.set_size(holder, v2(0.92, 0.92));

        // new CircularContainer { Size = 33, Masking = true, BorderColour = White, BorderThickness = 2, Child = new Box { relative, AlwaysPresent, Alpha 0 } }
        let ring = composite(tree, root, "CircularContainer");
        let b = box_node(tree, ring);
        fill_parent(tree, b);
        tree.set_always_present(b, true);
        tree.set_alpha(b, 0.0);
        tree.set_size(ring, v2(33.0, 33.0));
        tree.set_masking(ring, true);
        tree.set_border_colour(ring, col(Color4::WHITE));
        tree.set_border_thickness(ring, 2.0);
        circulars.push(ring);

        // new Circle { Anchor/Origin = Centre, Colour = White, Size = 4 }
        let dot = circle(tree, root, circulars);
        tree.set_anchor(dot, Anchor::CENTRE);
        tree.set_origin(dot, Anchor::CENTRE);
        tree.set_colour(dot, col(Color4::WHITE));
        tree.set_size(dot, v2(4.0, 4.0));

        // SongProgress.LoadComplete: `Show()` -> `FadeIn(500, OutQuint)` (an `OverlayContainer` starts hidden)
        tree.set_alpha(root, 0.0);
        tree.apply_op(root, Op::FadeIn { duration: 500.0, easing: Easing::OutQuint });
        LegacySongProgress {
            root,
            progress,
            first_hit_time: setup.first_hit_time,
            last_hit_time: setup.last_hit_time,
            clock_start_time: setup.clock_start_time,
            has_objects: !setup.objects.is_empty(),
            applied: None,
        }
    }

    /// `SongProgress.Update` -> `UpdateProgress`.
    pub fn update(&mut self, tree: &mut Tree, now: f64) {
        if !self.has_objects {
            return;
        }
        let current_time = now.min(self.last_hit_time);
        let is_intro = current_time < self.first_hit_time;
        let progress = if is_intro {
            (current_time - self.clock_start_time) / (self.first_hit_time - self.clock_start_time)
        } else {
            let duration = self.last_hit_time - self.first_hit_time;
            if duration == 0.0 { 0.0 } else { (current_time - self.first_hit_time) / duration }
        };
        if self.applied == Some((is_intro, progress)) {
            return;
        }
        self.applied = Some((is_intro, progress));
        // LegacySongProgress.UpdateProgress
        if is_intro {
            tree.set_scale(self.progress, v2(-1.0, 1.0));
            tree.set_anchor(self.progress, Anchor::TOP_RIGHT);
            tree.set_colour(self.progress, col(Color4::new(199.0 / 255.0, 1.0, 47.0 / 255.0, 153.0 / 255.0)));
            tree.set_progress(self.progress, 1.0 - progress);
        } else {
            tree.set_scale(self.progress, v2(1.0, 1.0));
            tree.set_anchor(self.progress, Anchor::TOP_LEFT);
            tree.set_colour(self.progress, col(Color4::new(1.0, 1.0, 1.0, 153.0 / 255.0)));
            tree.set_progress(self.progress, progress);
        }
    }
}
