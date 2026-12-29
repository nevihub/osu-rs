//! Lazer's replay analysis overlay (`ReplayAnalysisOverlay` and its markers), for a watched replay: a marker at every click, a
//! small marker at every recorded frame, and the cursor path as a line. Built on `osu-ui` under the playfield, so the entry
//! positions are playfield (osu! pixels) coordinates, like lazer's `PlayfieldAdjustmentContainer` child.
//!
//! lazer: osu.Game.Rulesets.Osu/UI/ReplayAnalysisOverlay.cs ReplayAnalysisOverlay (initialise, Update),
//! osu.Game.Rulesets.Osu/UI/ReplayAnalysis/AnalysisFrameEntry.cs AnalysisFrameEntry,
//! AnalysisMarker.cs AnalysisMarker.OnApply, ClickMarker.cs ClickMarker.load/OnApply,
//! FrameMarker.cs FrameMarker.load/OnApply, ClickMarkerContainer.cs, FrameMarkerContainer.cs,
//! CursorPathContainer.cs CursorPathContainer (updateVertices, PathRadius 1, Pink2), and
//! osu.Game.Rulesets.Osu/Configuration/OsuRulesetConfigManager.cs OsuRulesetSetting (the Replay* defaults).

use crate::colour::from_hex;
use crate::player_loader::widgets::{Flag, Num};
use crate::song_select::ui::{fill_box, named};
use osu_judge::ReplayFrame;
use osu_ui::*;
use std::rc::Rc;
use std::sync::Arc;

/// `ClickMarker.load`: `Size = new Vector2(16)`
pub const CLICK_MARKER_SIZE: f32 = 16.0;
/// `FrameMarker.OnApply`: `Size = new Vector2(entry.Action.Any() ? 4 : 2.5f)`
pub const FRAME_MARKER_SIZE_PRESSED: f32 = 4.0;
pub const FRAME_MARKER_SIZE: f32 = 2.5;
/// `ClickMarkerContainer`: `new DrawablePool<ClickMarker>(30)`; `FrameMarkerContainer`: `new DrawablePool<FrameMarker>(80)`
/// (the pools lazer pre-creates; osu-ui's slots grow on demand past them).
pub const CLICK_POOL_INITIAL: usize = 30;
pub const FRAME_POOL_INITIAL: usize = 80;
/// `CursorPathContainer`: `PathRadius = 1f`
pub const CURSOR_PATH_RADIUS: f32 = 1.0;
/// `ReplayAnalysisSettings.DisplayLength` and `OsuRulesetSetting.ReplayAnalysisDisplayLength` default 800, range 200..2000, step 200.
pub const DISPLAY_LENGTH_MIN: f64 = 200.0;
pub const DISPLAY_LENGTH_MAX: f64 = 2000.0;
pub const DISPLAY_LENGTH_DEFAULT: f64 = 800.0;
pub const DISPLAY_LENGTH_PRECISION: f64 = 200.0;

/// lazer: OsuColour.Gray5 (`555`), Gray4 (`444`), Pink2 (`eb4791`), Yellow (`ffcc22`)
pub fn gray5() -> Color4 {
    from_hex("555")
}
pub fn gray4() -> Color4 {
    from_hex("444")
}
pub fn pink2() -> Color4 {
    from_hex("eb4791")
}
pub fn yellow() -> Color4 {
    from_hex("ffcc22")
}

/// lazer: AnalysisFrameEntry: `LifetimeStart = time`, `LifetimeEnd = time + displayLength`, the frame's position and actions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnalysisFrameEntry {
    pub time: f64,
    pub display_length: f64,
    pub position: Vec2,
    pub left: bool,
    pub right: bool,
}

impl AnalysisFrameEntry {
    /// lazer: AnalysisFrameEntry (the constructor above)
    pub fn new(time: f64, display_length: f64, position: Vec2, left: bool, right: bool) -> AnalysisFrameEntry {
        AnalysisFrameEntry { time, display_length, position, left, right }
    }

    pub fn lifetime_start(&self) -> f64 {
        self.time
    }

    pub fn lifetime_end(&self) -> f64 {
        self.time + self.display_length
    }

    /// Alive at `now`: `LifetimeStart <= now < LifetimeEnd` (framework `LifetimeEntry`).
    pub fn is_alive(&self, now: f64) -> bool {
        now >= self.lifetime_start() && now < self.lifetime_end()
    }

    pub fn any_action(&self) -> bool {
        self.left || self.right
    }

    fn of_frame(frame: &ReplayFrame, display_length: f64, left: bool, right: bool) -> AnalysisFrameEntry {
        AnalysisFrameEntry::new(frame.time, display_length, v2(frame.x, frame.y), left, right)
    }
}

/// lazer: ReplayAnalysisOverlay.initialise: a click entry on each rising edge of each button (tracked independently), at the
/// frame's position with that one button.
pub fn click_entries(frames: &[ReplayFrame], display_length: f64) -> Vec<AnalysisFrameEntry> {
    let mut out = Vec::new();
    for (i, frame) in frames.iter().enumerate() {
        append_clicks(&mut out, frame, frames[..i].last(), display_length);
    }
    out
}

fn append_clicks(out: &mut Vec<AnalysisFrameEntry>, frame: &ReplayFrame, previous: Option<&ReplayFrame>, length: f64) {
    if frame.left && !previous.is_some_and(|p| p.left) {
        out.push(AnalysisFrameEntry::of_frame(frame, length, true, false));
    }
    if frame.right && !previous.is_some_and(|p| p.right) {
        out.push(AnalysisFrameEntry::of_frame(frame, length, false, true));
    }
}

/// lazer: ReplayAnalysisOverlay.initialise: one entry per replay frame, with the frame's own actions (the frame markers and,
/// without actions, the cursor path).
pub fn frame_entries(frames: &[ReplayFrame], display_length: f64) -> Vec<AnalysisFrameEntry> {
    frames.iter().map(|f| AnalysisFrameEntry::of_frame(f, display_length, f.left, f.right)).collect()
}

/// The five `OsuRulesetSetting.Replay*` bindables the overlay and the settings group share (lazer binds both to the config).
#[derive(Clone)]
pub struct AnalysisBindables {
    pub click_markers: Rc<Flag>,
    pub frame_markers: Rc<Flag>,
    pub cursor_path: Rc<Flag>,
    pub hide_cursor: Rc<Flag>,
    pub display_length: Rc<Num>,
}

impl AnalysisBindables {
    /// Lazer's defaults: every switch off, display length 800 (`OsuRulesetConfigManager.InitialiseDefaults`).
    pub fn new() -> AnalysisBindables {
        AnalysisBindables {
            click_markers: Flag::new(false, false),
            frame_markers: Flag::new(false, false),
            cursor_path: Flag::new(false, false),
            hide_cursor: Flag::new(false, false),
            display_length: Num::new(DISPLAY_LENGTH_DEFAULT, DISPLAY_LENGTH_DEFAULT, DISPLAY_LENGTH_MIN, DISPLAY_LENGTH_MAX, DISPLAY_LENGTH_PRECISION, false),
        }
    }

    /// lazer: ReplayAnalysisOverlay.requireDisplay
    pub fn require_display(&self) -> bool {
        self.click_markers.get() || self.frame_markers.get() || self.cursor_path.get()
    }
}

impl Default for AnalysisBindables {
    fn default() -> Self {
        Self::new()
    }
}

fn col(c: Color4) -> ColourInfo {
    ColourInfo::from_color4(c)
}

/// lazer: ClickMarker.load / FrameMarker.load: one half of a `CircularProgress` (progress 0.5, yellow).
fn progress_arc(tree: &mut Tree, parent: NodeId, size: f32, anchor: Anchor, rotation: f32, inner_radius: f32) -> NodeId {
    let n = tree.add(parent, Kind::CircularProgress);
    tree.set_relative_size_axes(n, Axes::BOTH);
    tree.set_size(n, v2(size, size));
    tree.set_anchor(n, anchor);
    tree.set_origin(n, Anchor::CENTRE_RIGHT);
    tree.set_rotation(n, rotation);
    tree.set_progress(n, 0.5);
    tree.set_inner_radius(n, inner_radius);
    tree.set_colour(n, col(yellow()));
    n
}

/// lazer: `new Circle { Anchor = Centre, Origin = Centre, RelativeSizeAxes = Both, Colour = ... }` (a masked container with a box).
fn circle_node(tree: &mut Tree, parent: NodeId, relative_size: f32, colour: Color4) -> NodeId {
    let c = tree.add(parent, Kind::Container);
    tree.set_type_name(c, "Circle");
    tree.set_anchor(c, Anchor::CENTRE);
    tree.set_origin(c, Anchor::CENTRE);
    tree.set_relative_size_axes(c, Axes::BOTH);
    tree.set_size(c, v2(relative_size, relative_size));
    tree.set_masking(c, true);
    tree.set_colour(c, col(colour));
    let _ = fill_box(tree, c);
    c
}

struct ClickMarkerNodes {
    root: NodeId,
    left_arc: NodeId,
    right_arc: NodeId,
}

struct FrameMarkerNodes {
    root: NodeId,
    main_circle: NodeId,
    left_arc: NodeId,
    right_arc: NodeId,
}

/// lazer: ClickMarker (size 16 at creation, the arcs' alphas set on apply).
fn build_click_marker(tree: &mut Tree, parent: NodeId) -> ClickMarkerNodes {
    let root = named(tree, parent, "ClickMarker");
    tree.set_origin(root, Anchor::CENTRE);
    tree.set_size(root, v2(CLICK_MARKER_SIZE, CLICK_MARKER_SIZE));
    // `new Circle { Size = 0.125, RelativeSizeAxes = Both, Blending = Additive, Colour = Gray5 }`
    let dot = circle_node(tree, root, 0.125, gray5());
    tree.set_blending(dot, BlendingParameters::ADDITIVE);
    tree.set_corner_radius(dot, CLICK_MARKER_SIZE * 0.125 / 2.0);
    // `new CircularContainer { RelativeSizeAxes = Both, Colour = Gray5, Masking = true, BorderThickness = 2.2, BorderColour = White, Child = Box { Black, Alpha 0, AlwaysPresent } }`
    let ring = named(tree, root, "CircularContainer");
    tree.set_anchor(ring, Anchor::CENTRE);
    tree.set_origin(ring, Anchor::CENTRE);
    tree.set_relative_size_axes(ring, Axes::BOTH);
    tree.set_size(ring, v2(1.0, 1.0));
    tree.set_colour(ring, col(gray5()));
    tree.set_masking(ring, true);
    tree.set_corner_radius(ring, CLICK_MARKER_SIZE / 2.0);
    tree.set_border_thickness(ring, 2.2);
    tree.set_border_colour(ring, col(Color4::WHITE));
    let hole = fill_box(tree, ring);
    tree.set_colour(hole, col(Color4::BLACK));
    tree.set_alpha(hole, 0.0);
    tree.set_always_present(hole, true);
    // `leftClickDisplay` (rotated 180, anchored centre-left) and `rightClickDisplay` (anchored centre-right), both through their centre-right origin
    let left_arc = progress_arc(tree, root, 0.95, Anchor::CENTRE_LEFT, 180.0, 0.18);
    let right_arc = progress_arc(tree, root, 0.95, Anchor::CENTRE_RIGHT, 0.0, 0.18);
    ClickMarkerNodes { root, left_arc, right_arc }
}

/// lazer: FrameMarker (the size and colours are set on apply).
fn build_frame_marker(tree: &mut Tree, parent: NodeId) -> FrameMarkerNodes {
    let root = named(tree, parent, "FrameMarker");
    tree.set_origin(root, Anchor::CENTRE);
    let main_circle = circle_node(tree, root, 1.0, pink2());
    let left_arc = progress_arc(tree, root, 0.8, Anchor::CENTRE_LEFT, 180.0, 0.5);
    let right_arc = progress_arc(tree, root, 0.8, Anchor::CENTRE_RIGHT, 0.0, 0.5);
    FrameMarkerNodes { root, main_circle, left_arc, right_arc }
}

/// lazer: ReplayAnalysisOverlay (a `CompositeDrawable` with `RelativeSizeAxes = Both`).
pub struct ReplayAnalysisOverlay {
    pub root: NodeId,
    frames: Arc<[ReplayFrame]>,
    pub bind: AnalysisBindables,
    ordered: bool,
    cursor_path: Option<NodeId>,
    click_container: Option<NodeId>,
    frame_container: Option<NodeId>,
    click_pool_node: Option<NodeId>,
    frame_pool_node: Option<NodeId>,
    clicks: Vec<AnalysisFrameEntry>,
    frame_list: Vec<AnalysisFrameEntry>,
    click_pool: Vec<ClickMarkerNodes>,
    frame_pool: Vec<FrameMarkerNodes>,
    path_cache: Vec<Vec2>,
    path_mesh_id: u64,
}

impl ReplayAnalysisOverlay {
    /// `new ReplayAnalysisOverlay(replay)` under `parent` (the playfield adjustment container in lazer). `mesh_id_base` keeps the
    /// cursor path's renderer mesh ids clear of the slider bodies' (the host's slider id base plus its objects).
    pub fn new(tree: &mut Tree, parent: NodeId, frames: impl Into<Arc<[ReplayFrame]>>, bind: AnalysisBindables, mesh_id_base: u64) -> ReplayAnalysisOverlay {
        let frames = frames.into();
        let ordered = frames.is_sorted_by(|a, b| a.time <= b.time);
        let root = named(tree, parent, "ReplayAnalysisOverlay");
        tree.set_relative_size_axes(root, Axes::BOTH);
        tree.set_size(root, v2(1.0, 1.0));
        ReplayAnalysisOverlay {
            root,
            frames,
            bind,
            ordered,
            cursor_path: None,
            click_container: None,
            frame_container: None,
            click_pool_node: None,
            frame_pool_node: None,
            clicks: Vec::new(),
            frame_list: Vec::new(),
            click_pool: Vec::new(),
            frame_pool: Vec::new(),
            path_cache: Vec::new(),
            path_mesh_id: mesh_id_base,
        }
    }

    /// One frame at gameplay time `now` (ms): lazily build the entries, then show the alive ones (`Update`).
    pub fn update(&mut self, tree: &mut Tree, now: f64) {
        let length = self.bind.display_length.get();
        if self.bind.require_display() && self.cursor_path.is_none() {
            self.initialise(tree);
        }
        let Some((path, clicks_at, frames_at)) = self.containers() else { return };
        tree.set_alpha(path, if self.bind.cursor_path.get() { 1.0 } else { 0.0 });
        tree.set_alpha(clicks_at, if self.bind.click_markers.get() { 1.0 } else { 0.0 });
        tree.set_alpha(frames_at, if self.bind.frame_markers.get() { 1.0 } else { 0.0 });
        // The pool assignment is work only worth doing while something shows.
        if !self.bind.require_display() {
            return;
        }
        self.collect_visible(now, length);
        self.assign_clicks(tree);
        self.assign_frames(tree);
    }

    fn containers(&self) -> Option<(NodeId, NodeId, NodeId)> {
        Some((self.cursor_path?, self.click_container?, self.frame_container?))
    }

    /// lazer: AnalysisFrameEntry.LifetimeEnd is exclusive. Add the length to each
    /// frame time as the framework does, since subtracting it from now can round differently.
    fn collect_visible(&mut self, now: f64, length: f64) {
        self.clicks.clear();
        self.frame_list.clear();
        let range = if self.ordered {
            let start = self.frames.partition_point(|f| f.time + length <= now);
            let end = self.frames.partition_point(|f| f.time <= now);
            start..end
        } else {
            0..self.frames.len()
        };
        for i in range {
            let f = &self.frames[i];
            let entry = AnalysisFrameEntry::of_frame(f, length, f.left, f.right);
            if entry.is_alive(now) {
                // The preceding frame may already be outside the window. Its held
                // buttons still suppress a second marker on the first visible frame.
                append_clicks(&mut self.clicks, f, self.frames[..i].last(), length);
                self.frame_list.push(entry);
            }
        }
    }

    /// lazer: ReplayAnalysisOverlay.initialise builds the containers on first display.
    fn initialise(&mut self, tree: &mut Tree) {
        // `newDrawables = { CursorPath, ClickMarkers, FrameMarkers }` in that order.
        let path = tree.add(self.root, Kind::Path);
        tree.set_type_name(path, "CursorPathContainer");
        tree.set_path_radius(path, CURSOR_PATH_RADIUS);
        // lazer: CursorPathContainer.load: `Colour = colours.Pink2`
        tree.set_colour(path, col(pink2()));
        self.cursor_path = Some(path);
        // Each container holds its pool first (`AddInternal(pool)`); unused pooled markers stay in the pool, as framework's pool keeps them.
        let clicks_at = named(tree, self.root, "ClickMarkerContainer");
        let click_pool_node = named(tree, clicks_at, "DrawablePool");
        tree.set_size(click_pool_node, v2(0.0, 0.0));
        self.click_container = Some(clicks_at);
        self.click_pool_node = Some(click_pool_node);
        let frames_at = named(tree, self.root, "FrameMarkerContainer");
        let frame_pool_node = named(tree, frames_at, "DrawablePool");
        tree.set_size(frame_pool_node, v2(0.0, 0.0));
        self.frame_container = Some(frames_at);
        self.frame_pool_node = Some(frame_pool_node);
        for _ in 0..CLICK_POOL_INITIAL {
            let m = build_click_marker(tree, click_pool_node);
            self.click_pool.push(m);
        }
        for _ in 0..FRAME_POOL_INITIAL {
            let m = build_frame_marker(tree, frame_pool_node);
            self.frame_pool.push(m);
        }
        // Pooled markers start unused (returned to their pool): hidden until an entry takes them.
        for m in &self.click_pool {
            tree.set_alpha(m.root, 0.0);
        }
        for m in &self.frame_pool {
            tree.set_alpha(m.root, 0.0);
        }
    }

    /// lazer: `PooledDrawableWithLifetimeContainer` + `AnalysisMarker.OnApply` for the click markers alive at `now`:
    /// taken markers join the container, returned ones go back to the pool.
    fn assign_clicks(&mut self, tree: &mut Tree) {
        let container = self.click_container.expect("loaded");
        let pool = self.click_pool_node.expect("loaded");
        let mut slot = 0;
        for entry in &self.clicks {
            if slot == self.click_pool.len() {
                let m = build_click_marker(tree, pool);
                tree.set_alpha(m.root, 0.0);
                self.click_pool.push(m);
            }
            let m = &self.click_pool[slot];
            if tree.node(m.root).parent != Some(container) {
                tree.reparent(m.root, container);
            }
            apply_marker(tree, m.root, entry);
            tree.set_alpha(m.left_arc, if entry.left { 1.0 } else { 0.0 });
            tree.set_alpha(m.right_arc, if entry.right { 1.0 } else { 0.0 });
            slot += 1;
        }
        for m in &self.click_pool[slot..] {
            tree.set_alpha(m.root, 0.0);
            if tree.node(m.root).parent == Some(container) {
                tree.reparent(m.root, pool);
            }
        }
    }

    /// As [`ReplayAnalysisOverlay::assign_clicks`], for the frame markers and their circles' colour and size.
    fn assign_frames(&mut self, tree: &mut Tree) {
        let container = self.frame_container.expect("loaded");
        let pool = self.frame_pool_node.expect("loaded");
        let mut slot = 0;
        for entry in &self.frame_list {
            if slot == self.frame_pool.len() {
                let m = build_frame_marker(tree, pool);
                tree.set_alpha(m.root, 0.0);
                self.frame_pool.push(m);
            }
            let m = &self.frame_pool[slot];
            if tree.node(m.root).parent != Some(container) {
                tree.reparent(m.root, container);
            }
            apply_marker(tree, m.root, entry);
            // `Size = Any ? 4 : 2.5`; `mainCircle.Colour = Any ? Gray4 : Pink2` (its corner radius follows, as a Circle's does).
            let size = if entry.any_action() { FRAME_MARKER_SIZE_PRESSED } else { FRAME_MARKER_SIZE };
            tree.set_size(m.root, v2(size, size));
            tree.set_colour(m.main_circle, col(if entry.any_action() { gray4() } else { pink2() }));
            tree.set_corner_radius(m.main_circle, size / 2.0);
            tree.set_alpha(m.left_arc, if entry.left { 1.0 } else { 0.0 });
            tree.set_alpha(m.right_arc, if entry.right { 1.0 } else { 0.0 });
            slot += 1;
        }
        for m in &self.frame_pool[slot..] {
            tree.set_alpha(m.root, 0.0);
            if tree.node(m.root).parent == Some(container) {
                tree.reparent(m.root, pool);
            }
        }
        self.update_path(tree);
    }

    /// lazer: CursorPathContainer.Update + updateVertices: the alive entries' positions in time order.
    /// shortcut: osu-ui's `vertex_bounds` excludes the origin point where framework's includes it, so this node sits at the
    /// vertices' own bounds minimum (its emit subtracts that minimum) instead of at (0,0) with a custom origin; the line still
    /// lands on the same playfield points. SmoothPath's smoothing is the polyline through the dense frame points.
    fn update_path(&mut self, tree: &mut Tree) {
        let Some(path) = self.cursor_path else { return };
        let vertices = self.frame_list.iter().map(|e| e.position);
        if vertices.clone().eq(self.path_cache.iter().copied()) {
            return;
        }
        self.path_cache.clear();
        self.path_cache.extend(vertices);
        tree.set_path_vertices(path, &self.path_cache);
        self.path_mesh_id = self.path_mesh_id.wrapping_add(1).max(1);
        tree.set_path_render(path, Arc::from(self.path_cache.as_slice()), self.path_mesh_id);
        match tree.path(path) {
            Some(state) => {
                let b = state.vertex_bounds();
                tree.set_position(path, v2(b.x, b.y));
                tree.set_size(path, v2(b.w, b.h));
            }
            None => {
                tree.set_position(path, Vec2::ZERO);
                tree.set_size(path, Vec2::ZERO);
            }
        }
    }

    /// The cursor path's current vertices (tests).
    pub fn path_vertices(&self) -> &[Vec2] {
        &self.path_cache
    }

    /// How many click markers `update` last showed (tests).
    pub fn visible_clicks(&self, tree: &Tree) -> usize {
        self.click_pool.iter().filter(|m| tree.node(m.root).alpha > 0.0).count()
    }

    /// How many frame markers `update` last showed (tests).
    pub fn visible_frames(&self, tree: &Tree) -> usize {
        self.frame_pool.iter().filter(|m| tree.node(m.root).alpha > 0.0).count()
    }
}

/// lazer: AnalysisMarker.OnApply: `Position = entry.Position; Depth = -(float)entry.LifetimeEnd` (and the marker shows).
fn apply_marker(tree: &mut Tree, root: NodeId, entry: &AnalysisFrameEntry) {
    tree.set_position(root, entry.position);
    tree.change_child_depth(root, -(entry.lifetime_end() as f32));
    tree.set_alpha(root, 1.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(time: f64, x: f32, y: f32, left: bool, right: bool) -> ReplayFrame {
        ReplayFrame { time, x, y, left, right }
    }

    #[test]
    fn visible_entries_equal_a_full_scan_through_seeks_and_length_changes() {
        let mut frames = vec![
            frame(-1.1, 1.0, 2.0, false, false),
            frame(0.1, 2.0, 2.0, true, false),
            frame(2.1, 3.0, 2.0, true, true),
            frame(2.1, 4.0, 2.0, false, false),
            frame(2.1, 5.0, 2.0, true, true),
            frame(8.1, 6.0, 2.0, true, true),
        ];
        for ordered in [true, false] {
            if !ordered {
                frames.swap(1, 5);
            }
            let mut tree = Tree::new();
            let root = tree.root();
            let mut overlay = ReplayAnalysisOverlay::new(&mut tree, root, frames.clone(), AnalysisBindables::new(), 1);
            assert_eq!(overlay.ordered, ordered);
            for (now, length) in [(2.1, 2.0), (2.1, 4.0), (4.1, 2.0), (8.1, 1.0), (0.1, 0.2), (-5.0, 1.0), (0.3, 0.2)] {
                overlay.collect_visible(now, length);
                let all = frame_entries(&frames, length);
                let clicks = click_entries(&frames, length);
                let alive = |v: Vec<AnalysisFrameEntry>| v.into_iter().filter(|e| e.is_alive(now)).collect::<Vec<_>>();
                assert_eq!(overlay.frame_list, alive(all));
                assert_eq!(overlay.clicks, alive(clicks));
                if ordered && now == 2.1 && length == 2.0 {
                    // Left was pressed on the expired frame. Only right has a rising edge here.
                    assert_eq!(overlay.clicks.len(), 3);
                    assert!(!overlay.clicks[0].left && overlay.clicks[0].right);
                }
            }
        }
    }

    #[test]
    fn clicks_are_the_rising_edges_of_each_button() {
        // lazer: ReplayAnalysisOverlay.initialise's held-trackers
        let frames = [
            frame(0.0, 10.0, 20.0, false, false),
            frame(100.0, 11.0, 20.0, true, false),
            frame(200.0, 12.0, 20.0, true, true),
            frame(300.0, 13.0, 20.0, false, true),
            frame(400.0, 14.0, 20.0, false, false),
            frame(500.0, 15.0, 20.0, true, true),
        ];
        let clicks = click_entries(&frames, DISPLAY_LENGTH_DEFAULT);
        assert_eq!(
            clicks.iter().map(|c| (c.time, c.left, c.right)).collect::<Vec<_>>(),
            vec![(100.0, true, false), (200.0, false, true), (500.0, true, false), (500.0, false, true)]
        );
        // a held button does not re-click; both buttons rising on one frame make one entry each
        assert_eq!(clicks[2].lifetime_end(), 500.0 + DISPLAY_LENGTH_DEFAULT);
    }

    #[test]
    fn entries_live_for_the_display_length() {
        let e = AnalysisFrameEntry::new(1000.0, 800.0, v2(1.0, 2.0), true, false);
        assert!(e.is_alive(1000.0));
        assert!(e.is_alive(1799.0));
        assert!(!e.is_alive(1800.0));
        assert!(!e.is_alive(999.0));
        assert!(e.any_action());
        assert!(!AnalysisFrameEntry::new(0.0, 800.0, Vec2::ZERO, false, false).any_action());
    }

    #[test]
    fn colours_are_lazers() {
        // lazer: OsuColour Gray4/Gray5/Pink2/Yellow as hex (the oracle dump's colour arrays)
        assert_eq!(pink2().r as f64, 0.9215686321258545);
        assert_eq!(yellow().g as f64, 0.800000011920929);
        assert_eq!(gray5().r, 85.0f32 / 255.0);
    }
}
