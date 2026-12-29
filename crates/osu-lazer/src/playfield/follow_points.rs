//! `FollowPointRenderer`, `FollowPointConnection` and the Argon follow point on `osu-ui`: the chevrons that run from one hit
//! object to the next.
//!
//! lazer: osu.Game.Rulesets.Osu/Objects/Drawables/Connections/FollowPointRenderer.cs, FollowPointLifetimeEntry.cs,
//! FollowPointConnection.cs, FollowPoint.cs; osu.Game/Rulesets/Objects/Pooling/PooledDrawableWithLifetimeContainer.cs (an entry gets
//! its drawable when it becomes alive and loses it when it is dead); osu-framework LifetimeEntryManager.cs (alive means
//! `LifetimeStart <= time < LifetimeEnd`; entries that become alive in one update do so in `(LifetimeStart, order added)` order);
//! osu.Game.Rulesets.Osu/Skinning/Argon/ArgonFollowPoint.cs.
//!
//! Unfinished, each with `todo!` where it matters: editing a hit object's start time or position (`onStartTimeChanged`,
//! `PositionBindable`), the pools (a dead connection's node is freed, and the next one is built new: nothing drawn differs).
//!
//! shortcut: the entries are all in the manager's "new" list at the first update in lazer, which processes them in the order they
//! were added instead of by lifetime start; a map whose first connection has started before the first update would show a different
//! order of births in that one frame. Upgrade when a fixture starts that late.

use crate::argon::colour::color4_bytes;
use crate::argon::pieces::{add_circular_container, gradient_vertical, update_circulars};
use crate::legacy::animation::TextureAnimation;
use crate::legacy::Frames;
use osu_core::{HitObject, HitObjectKind, PREEMPT_MIN};
use osu_ui::{v2, Anchor, Axes, BlendingParameters, Color4, ColourInfo, Easing, EdgeEffect, EdgeEffectType, Kind, NodeId, Op, Texture, Tree, Vec2};
use std::sync::Arc;

/// lazer: FollowPointConnection.SPACING
const SPACING: i32 = 32;
/// lazer: FollowPointConnection.PREEMPT
const PREEMPT: f64 = 800.0;

/// lazer: FollowPointLifetimeEntry
#[derive(Clone, Copy)]
struct Entry {
    life_start: f64,
    life_end: f64,
}

/// Only live connections need drawable and animation state.
struct Connection {
    entry: usize,
    root: NodeId,
    /// the `CircularContainer`s of the connection's points (the Triangles skin's follow point) and the time the connection was built at
    circulars: Vec<NodeId>,
    born_time: f64,
    /// the animated points of a file skin's multi-frame `followpoint` (`SkinnableTextureAnimation`)
    anims: Vec<TextureAnimation>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Future,
    Current,
    Past,
}

pub struct FollowPointRenderer {
    root: NodeId,
    chevron: Texture,
    /// the Triangles skin's follow point (`FollowPoint`'s default `CircularContainer` with a box) instead of the Argon one
    triangles: bool,
    /// the file skin's follow point (`GetAnimation("followpoint", ...)`)
    legacy: Option<Frames>,
    entries: Vec<Entry>,
    /// the entries not yet alive, by `(LifetimeStart, order added)` (`LifetimeEntryManager.futureEntries`)
    future: Arc<Vec<usize>>,
    /// index of the first entry in `future` not yet processed
    future_next: usize,
    /// the alive entries in the order they became alive (`LifetimeEntryManager.activeEntries`)
    active: Vec<Connection>,
    last_time: f64,
}

/// Lifetime bounds and birth order depend only on the hit objects. Reuse them
/// across restarts while keeping the live drawables local to each playfield.
pub(super) struct FollowPointPrep {
    lifetimes: Vec<Entry>,
    future: Arc<Vec<usize>>,
}

impl FollowPointPrep {
    pub(super) fn prepare(objects: &[HitObject]) -> Self {
        let lifetimes: Vec<_> = objects.iter().enumerate().map(|(i, start)| {
            let (life_start, life_end) = refresh_lifetimes(start, objects.get(i + 1));
            Entry { life_start, life_end }
        }).collect();
        let mut future: Vec<_> = (0..lifetimes.len()).collect();
        future.sort_by(|&a, &b| lifetimes[a].life_start.total_cmp(&lifetimes[b].life_start).then(a.cmp(&b)));
        Self { lifetimes, future: Arc::new(future) }
    }
}

impl FollowPointRenderer {
    /// `OsuPlayfield.FollowPoints` after `load` and `OnHitObjectAdded` for every object of the map.
    ///
    /// `root` is the `FollowPointRenderer` node; its first children are the two pools (`connectionPool`, `pointPool`).
    pub fn new(tree: &mut Tree, root: NodeId, objects: &[HitObject], chevron: Texture, triangles: bool, legacy: Option<Frames>) -> FollowPointRenderer {
        let prep = FollowPointPrep::prepare(objects);
        FollowPointRenderer::with_prep(tree, root, chevron, triangles, legacy, &prep)
    }

    /// [`FollowPointRenderer::new`] over a map whose lifetimes and birth order were already prepared (`MapPrep`).
    pub(super) fn with_prep(tree: &mut Tree, root: NodeId, chevron: Texture, triangles: bool, legacy: Option<Frames>, prep: &FollowPointPrep) -> FollowPointRenderer {
        // load: InternalChildren = { connectionPool = new DrawablePool<FollowPointConnection>, pointPool = new DrawablePool<FollowPoint> }
        for _ in 0..2 {
            let pool = tree.add(root, Kind::Container);
            tree.set_type_name(pool, "DrawablePool");
        }
        let entries = prep.lifetimes.clone();
        FollowPointRenderer { root, chevron, triangles, legacy, entries, future: Arc::clone(&prep.future), future_next: 0, active: Vec::new(), last_time: f64::MIN }
    }

    /// `CheckChildrenLife` at `time` (`Time.Current` of the playfield's clock): entries that have become alive get a connection
    /// (`GetDrawable` + `AddInternal`), entries that are dead lose it (`RemoveInternal`).
    pub fn update(&mut self, tree: &mut Tree, objects: &[HitObject], time: f64) {
        if time < self.last_time {
            self.rewind(tree);
        }
        self.last_time = time;
        // lazer: FollowPointConnection.scheduleRefresh sets LifetimeEnd after
        // LifetimeEntryManager.Update. A new connection cannot expire until the next pass.
        let mut existing = self.active.len();
        // newly alive entries as time increases
        while let Some(&i) = self.future.get(self.future_next) {
            let state = get_state(&self.entries[i], time);
            if state == State::Future {
                break;
            }
            self.future_next += 1;
            if state == State::Current {
                let conn = self.build_connection(tree, objects, i, time);
                self.active.push(conn);
            }
        }
        // newly dead entries
        let mut k = 0;
        while k < existing {
            if get_state(&self.entries[self.active[k].entry], time) == State::Past {
                tree.remove(self.active.remove(k).root);
                existing -= 1;
            } else {
                k += 1;
            }
        }
        for conn in &mut self.active {
            for a in &mut conn.anims {
                a.update(tree, time);
            }
        }
    }

    /// The clock went backwards (a beatmap offset change, a seek). lazer's `LifetimeEntryManager.checkEntry` moves entries back
    /// between the past, current and future sets, and the pooled connection of a rewound entry is fetched again when it is alive;
    /// here every connection is dropped and the sets are rebuilt from the lifetimes, so the next forward pass births exactly the
    /// entries that are alive at the new time.
    // lazer: LifetimeEntryManager.cs checkEntry (rewind), PooledDrawableWithLifetimeContainer
    fn rewind(&mut self, tree: &mut Tree) {
        for conn in self.active.drain(..) {
            tree.remove(conn.root);
        }
        // Only exclude() can change a start time. It removes those entries from
        // the schedule. Restore the full, sorted schedule once after an exclusion.
        if self.future.len() != self.entries.len() {
            let future = Arc::make_mut(&mut self.future);
            future.clear();
            future.extend(0..self.entries.len());
            let entries = &self.entries;
            future.sort_by(|&a, &b| entries[a].life_start.total_cmp(&entries[b].life_start).then(a.cmp(&b)));
        }
        self.future_next = 0;
    }

    /// lazer: FollowPointConnection.scheduleRefresh, run in the connection's first update (the scheduler runs before the children's
    /// update of the same frame, so the points exist, with their transforms, when this frame's transforms are applied).
    fn build_connection(&mut self, tree: &mut Tree, objects: &[HitObject], entry: usize, born_time: f64) -> Connection {
        let root = tree.add(self.root, Kind::Container);
        tree.set_type_name(root, "FollowPointConnection");
        let mut conn = Connection { entry, root, born_time, circulars: Vec::new(), anims: Vec::new() };
        let Some(end) = objects.get(entry + 1) else {
            // The last entry has no destination and keeps its original lifetime.
            return conn;
        };
        let start = &objects[entry];

        let start_time = start.end_time;
        let start_position = start.stacked_end_position();
        let end_position = end.stacked_position();
        let dx = end_position.x - start_position.x;
        let dy = end_position.y - start_position.y;
        let distance = length(dx, dy) as i32;
        let rotation = ((dy as f64).atan2(dx as f64) * (180.0 / std::f64::consts::PI)) as f32;

        let mut final_transform_end_time = start_time;
        let mut d = (SPACING as f64 * 1.5) as i32;
        while d < distance - SPACING {
            let fraction = d as f32 / distance as f32;
            let point_start = (start_position.x + (fraction - 0.1f32) * dx, start_position.y + (fraction - 0.1f32) * dy);
            let point_end = (start_position.x + fraction * dx, start_position.y + fraction * dy);
            let (fade_in_time, fade_out_time) = get_fade_times(start, end, d as f32 / distance as f32);

            let (fp, circular, anim) = self.add_point(tree, root, fade_in_time);
            conn.circulars.extend(circular);
            conn.anims.extend(anim);
            tree.clear_transforms(fp, None);
            tree.set_position(fp, v2(point_start.0, point_start.1));
            tree.set_rotation(fp, rotation);
            tree.set_alpha(fp, 0.0);
            let s0 = 1.5f32 * end.scale;
            tree.set_scale(fp, v2(s0, s0));

            // fp.BeginAbsoluteSequence(fadeInTime)
            let seq = tree.begin_absolute_sequence(fp, fade_in_time, true);
            // stable uses `HitObjectManager.TimeFadeIn` for this, which is a constant equal to 400.
            const DURATION: f64 = 400.0;
            tree.apply_op(fp, Op::FadeIn { duration: DURATION, easing: Easing::None });
            tree.apply_op(fp, Op::ScaleTo { scale: v2(end.scale, end.scale), duration: DURATION, easing: Easing::Out });
            tree.apply_op(fp, Op::MoveTo { position: v2(point_end.0, point_end.1), duration: DURATION, easing: Easing::Out });
            let s = tree.delay(fp, fade_out_time - fade_in_time);
            tree.seq_append_op(s, Op::FadeOut { duration: DURATION, easing: Easing::None });
            tree.seq_append_op(s, Op::Expire { calculate_lifetime_start: false });
            final_transform_end_time = tree.node(fp).lifetime_end;
            tree.end_absolute_sequence(seq);

            d += SPACING;
        }
        self.entries[entry].life_end = final_transform_end_time;
        conn
    }

    /// `CircularContainer.Update` of the Triangles skin's follow points, for the draw tree generation of the pass at `time` (a
    /// connection built in this pass is not visited yet, see `Playfield::finish_frame`).
    pub fn update_circulars(&self, tree: &mut Tree, time: f64) {
        for conn in &self.active {
            if conn.born_time != time {
                update_circulars(tree, &conn.circulars);
            }
        }
    }

    /// `FollowPoint` (a `PoolableDrawable` with `Origin = Centre`) holding a `SkinnableDrawable` with the skin's follow point. Also
    /// returns the `CircularContainer` of the Triangles skin's. `animation_start` is `FollowPoint.AnimationStartTime`.
    fn add_point(&self, tree: &mut Tree, parent: NodeId, animation_start: f64) -> (NodeId, Option<NodeId>, Option<TextureAnimation>) {
        let fp = tree.add(parent, Kind::Container);
        tree.set_type_name(fp, "FollowPoint");
        tree.set_remove_when_not_alive(fp, false);
        tree.set_origin(fp, Anchor::CENTRE);
        let skin = tree.add(fp, Kind::Container);
        tree.set_type_name(skin, "SkinnableDrawable");
        tree.set_relative_size_axes(skin, Axes::BOTH);
        if let Some(frames) = &self.legacy {
            // lazer: LegacySkinExtensions.GetAnimation: one frame is a plain `Sprite`, more are a `SkinnableTextureAnimation`
            if let [frame] = frames.frames.as_slice() {
                let sprite = tree.add(skin, Kind::Sprite);
                tree.set_anchor(sprite, Anchor::CENTRE);
                tree.set_origin(sprite, Anchor::CENTRE);
                tree.set_texture(sprite, Some(frame.clone()));
                tree.set_size(sprite, v2(frame.display_width(), frame.display_height()));
                return (fp, None, None);
            }
            // lazer: FollowPointConnection.scheduleRefresh `fp.AnimationStartTime.Value = fadeInTime`: `FollowPoint` is the animation's
            // `IAnimationTimeReference`, so a point taken from the pool restarts too (`SkinnableTextureAnimation.updatePlaybackPosition`).
            let anim = TextureAnimation::add(tree, skin, &frames.frames, frames.frame_length_ms, animation_start);
            tree.set_anchor(anim.root, Anchor::CENTRE);
            tree.set_origin(anim.root, Anchor::CENTRE);
            return (fp, None, Some(anim));
        }
        if self.triangles {
            // the default of `SkinnableDrawable(FollowPoint, _ => new CircularContainer { Masking, AutoSizeAxes = Both, EdgeEffect = Glow
            // (white 0.2, radius 4), Child = new Box { Size = 8, Additive, Origin/Anchor = Centre, Alpha = 0.5 } })`
            let mut circulars = Vec::new();
            let c = add_circular_container(tree, skin, &mut circulars);
            let b = tree.add(c, Kind::Box);
            tree.set_size(b, v2(8.0, 8.0));
            tree.set_blending(b, BlendingParameters::ADDITIVE);
            tree.set_origin(b, Anchor::CENTRE);
            tree.set_anchor(b, Anchor::CENTRE);
            tree.set_alpha(b, 0.5);
            tree.set_auto_size_axes(c, Axes::BOTH);
            tree.set_edge_effect(c, EdgeEffect { kind: EdgeEffectType::Glow, radius: 4.0, roundness: 0.0, offset: Vec2::ZERO, colour: Color4::new(1.0, 1.0, 1.0, 0.2), hollow: false });
            // SkinnableDrawable: the drawable is centred in its container
            tree.set_anchor(c, Anchor::CENTRE);
            tree.set_origin(c, Anchor::CENTRE);
            return (fp, Some(c), None);
        }
        // ArgonFollowPoint
        let argon = tree.add(skin, Kind::Container);
        tree.set_type_name(argon, "ArgonFollowPoint");
        tree.set_anchor(argon, Anchor::CENTRE);
        tree.set_origin(argon, Anchor::CENTRE);
        tree.set_blending(argon, BlendingParameters::ADDITIVE);
        tree.set_colour(argon, gradient_vertical(color4_bytes(0xFC, 0x61, 0x8F, 255), color4_bytes(0xBB, 0x1A, 0x41, 255)));
        tree.set_auto_size_axes(argon, Axes::BOTH);
        for (i, gray) in [Some(0.2f32), None].into_iter().enumerate() {
            let icon = tree.add(argon, Kind::Sprite);
            tree.set_type_name(icon, "SpriteIcon");
            tree.set_sprite_icon(icon, true);
            tree.set_texture(icon, Some(self.chevron.clone()));
            tree.set_size(icon, v2(8.0, 8.0));
            if let Some(g) = gray {
                tree.set_colour(icon, ColourInfo::from_color4(Color4::new(g, g, g, 1.0)));
            }
            if i == 1 {
                tree.set_x(icon, 4.0);
            }
        }
        (fp, None, None)
    }

    /// Marks entries whose destination (or sole) object is excluded (skipped/judged before a seek) so they are never created.
    pub fn exclude(&mut self, excluded: &[bool]) {
        if excluded.is_empty() {
            return;
        }
        let count = self.entries.len();
        for (i, e) in self.entries.iter_mut().enumerate() {
            let destination = (i + 1).min(count - 1);
            if excluded.get(destination).copied().unwrap_or(false) {
                e.life_start = f64::INFINITY;
                e.life_end = f64::INFINITY;
            }
        }
        Arc::make_mut(&mut self.future).retain(|&i| self.entries[i].life_start.is_finite());
        self.future_next = 0;
    }
}

/// lazer: FollowPointLifetimeEntry.refreshLifetimes
fn refresh_lifetimes(start: &HitObject, end: Option<&HitObject>) -> (f64, f64) {
    let Some(end) = end else { return (start.start_time, start.start_time) };
    if end.new_combo || matches!(start.kind, HitObjectKind::Spinner(_)) || matches!(end.kind, HitObjectKind::Spinner(_)) {
        return (start.start_time, start.start_time);
    }
    let sp = start.stacked_end_position();
    let ep = end.stacked_position();
    let len = length(ep.x - sp.x, ep.y - sp.y);
    // The lifetime start will match the fade-in time of the first follow point.
    let fraction = ((SPACING as f64 * 1.5) as i32) as f32 / len;
    let (fade_in_time, _) = get_fade_times(start, end, fraction);
    (fade_in_time, f64::MAX) // life_end will be set by the connection.
}

/// lazer: FollowPointConnection.GetFadeTimes: `(fadeInTime, fadeOutTime)`
fn get_fade_times(start: &HitObject, end: &HitObject, fraction: f32) -> (f64, f64) {
    let start_time = start.end_time;
    let duration = end.start_time - start_time;
    // Preempt time can go below 800ms. Normally, this is achieved via the DT mod [...] (see: OsuHitObject).
    let preempt = PREEMPT * f64::min(1.0, start.time_preempt / PREEMPT_MIN);
    let fade_out_time = start_time + fraction as f64 * duration;
    (fade_out_time - preempt, fade_out_time)
}

/// osuTK `Vector2.Length`
fn length(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

/// lazer: LifetimeEntryManager.getState with `startTime == endTime == time`
fn get_state(e: &Entry, time: f64) -> State {
    if time < e.life_start {
        State::Future
    } else if time >= e.life_end {
        State::Past
    } else {
        State::Current
    }
}

#[test]
fn a_short_connection_can_expire_during_its_first_update() {
    // Like the empty FollowPointConnection on linear at 6720 ms. The fraction for
    // the first point exceeds one, so the connection first appears after its end.
    let bytes = b"osu file format v14\n[HitObjects]\n256,192,1000,1,0\n261,192,1100,1,0\n";
    let map = osu_core::load_playable(bytes, &osu_core::Mods::none()).unwrap();
    let mut tree = Tree::new();
    let root = tree.root();
    let chevron = Texture::from_rgba("test-point", "test", vec![255; 4], 1, 1, 1.0).unwrap();
    let mut renderer = FollowPointRenderer::new(&mut tree, root, &map.objects, chevron, false, None);
    let time = renderer.entries[0].life_start;
    assert!(time.is_finite() && time > 1000.0);
    renderer.update(&mut tree, &map.objects, time);
    assert_eq!(renderer.entries[0].life_end, 1000.0);
    assert_eq!(renderer.active.len(), 1);
    assert_eq!(renderer.active[0].entry, 0);
    renderer.update(&mut tree, &map.objects, time);
    assert!(renderer.active.is_empty());
}

#[test]
fn excluding_connections_after_a_seek_keeps_the_prepared_order_intact() {
    let bytes = b"osu file format v14\n[HitObjects]\n256,192,1000,1,0\n300,192,2000,1,0\n350,192,3000,1,0\n400,192,4000,1,0\n450,192,5000,1,0\n";
    let map = osu_core::load_playable(bytes, &osu_core::Mods::none()).unwrap();
    let mut tree = Tree::new();
    let root = tree.root();
    let chevron = Texture::from_rgba("test-point", "test", vec![255; 4], 1, 1, 1.0).unwrap();
    let prep = FollowPointPrep::prepare(&map.objects);
    let mut renderer = FollowPointRenderer::with_prep(&mut tree, root, chevron.clone(), false, None, &prep);
    assert!(Arc::ptr_eq(&renderer.future, &prep.future));
    renderer.exclude(&[false, false, false, true, true]);
    assert_eq!(renderer.future.len(), 2);
    assert_eq!(prep.future.len(), 5);
    let mut order: Vec<_> = (0..renderer.entries.len()).collect();
    order.sort_by(|&a, &b| renderer.entries[a].life_start.total_cmp(&renderer.entries[b].life_start).then(a.cmp(&b)));
    for _ in 0..2 {
        renderer.rewind(&mut tree);
        assert_eq!(*renderer.future, order);
        assert_eq!(renderer.future_next, 0);
    }
    let restarted = FollowPointRenderer::with_prep(&mut tree, root, chevron, false, None, &prep);
    assert!(Arc::ptr_eq(&restarted.future, &prep.future));
    assert!(restarted.entries.iter().all(|entry| entry.life_start.is_finite()));
}
