//! `DefaultSongProgress`: the Triangles (and legacy) skin's seek bar, square graph and times.
//!
//! lazer: osu.Game/Screens/Play/HUD/{SongProgress, DefaultSongProgress, DefaultSongProgressBar, DefaultSongProgressGraph, SongProgressBar,
//! SongProgressInfo}.cs, osu.Game/Screens/Play/SquareGraph.cs
//!
//! Not modelled: seeking (`OnSeek`) and the hover of the bar; they need input, which the HUD does not take yet.

use super::feed::HudSetup;
use super::progress::{SongInfo, graph_values, lerp};
use super::util::*;
use crate::replay_timeline::{ReplayTimeline, ReplayTimelineData};
use osu_ui::*;

const BOTTOM_BAR_HEIGHT: f32 = 5.0;
/// `SquareGraph.Column.WIDTH * 6`
const COLUMN_WIDTH: f32 = 6.0;
const GRAPH_HEIGHT: f32 = COLUMN_WIDTH * 6.0;
const HANDLE_HEIGHT: f32 = 18.0;
const HANDLE_SIZE: Vec2 = v2(10.0, HANDLE_HEIGHT);
const TRANSITION_DURATION: f64 = 200.0;
const CUBE_SIZE: f32 = 4.0;
const CUBE_PADDING: f32 = 2.0;
/// `SquareGraph.Update` schedules `RecreateGraph` 500 ms after the layout last changed, and the columns arrive after that.
// shortcut: the columns of the graph appear 1052 ms after the HUD's first frame (PROVEN at 1920x1080 on linear.osu: the fade-in
// starts at gameplay time 1048 for a first frame at -4); the real delay is a 500 ms schedule restarted by each layout change plus
// an asynchronous load, which this port has no model for. Upgrade when a second map or size disagrees.
const GRAPH_CREATE_DELAY: f64 = 1052.0;

fn blue_lighter() -> Color4 {
    hex("ddffff")
}

fn empty_colour() -> Color4 {
    with_alpha(Color4::WHITE, 20.0 / 255.0)
}

fn dimmed_colour() -> Color4 {
    with_alpha(Color4::WHITE, 140.0 / 255.0)
}

struct Column {
    node: NodeId,
    rows: [NodeId; 6],
    /// `Filled` as lazer stores it (the `float`)
    filled: f32,
    lit: bool,
}

pub struct DefaultSongProgress {
    pub root: NodeId,
    content: NodeId,
    info: SongInfo,
    graph: NodeId,
    bar: NodeId,
    fill: NodeId,
    handle_base: NodeId,
    handle_container: NodeId,
    buffered: Option<NodeId>,
    columns: Vec<Column>,
    graph_values: Vec<i32>,
    /// `SquareGraph.Progress`
    progress: i32,
    /// osu-rs practice tool: the watched replay's timeline marks (none in a live play).
    timeline: Option<ReplayTimeline>,
    first_frame: Option<f64>,
    first_hit_time: f64,
    last_hit_time: f64,
    clock_start_time: f64,
    has_objects: bool,
}

impl DefaultSongProgress {
    pub fn add(tree: &mut Tree, parent: NodeId, uprights: &mut Uprights, setup: &HudSetup) -> DefaultSongProgress {
        let root = composite(tree, parent, "DefaultSongProgress");
        let content = composite(tree, root, "Container");
        // info
        let font = OsuFont::numeric();
        let info = SongInfo::add(tree, content, uprights, &font, blue_lighter(), true);
        tree.set_anchor(info.node, Anchor::BOTTOM_LEFT);
        tree.set_origin(info.node, Anchor::BOTTOM_LEFT);
        // graph
        let graph = composite(tree, content, "DefaultSongProgressGraph");
        tree.set_anchor(graph, Anchor::BOTTOM_LEFT);
        tree.set_origin(graph, Anchor::BOTTOM_LEFT);
        tree.set_relative_size_axes(graph, Axes::X);
        tree.set_height(graph, GRAPH_HEIGHT);
        tree.set_margin(graph, MarginPadding { bottom: BOTTOM_BAR_HEIGHT, ..MarginPadding::ZERO });
        // DefaultSongProgressBar
        let bar = composite(tree, content, "DefaultSongProgressBar");
        tree.set_anchor(bar, Anchor::BOTTOM_LEFT);
        tree.set_origin(bar, Anchor::BOTTOM_LEFT);
        // `Depth = 1` puts the background first
        let background = tree.add_with_depth(bar, Kind::Box, 1.0);
        tree.set_name(background, "Background");
        tree.set_anchor(background, Anchor::BOTTOM_LEFT);
        tree.set_origin(background, Anchor::BOTTOM_LEFT);
        tree.set_relative_size_axes(background, Axes::X);
        tree.set_height(background, BOTTOM_BAR_HEIGHT);
        tree.set_colour(background, col(Color4::BLACK));
        tree.set_alpha(background, 0.5);
        let fill = box_node(tree, bar);
        tree.set_name(fill, "Fill");
        tree.set_anchor(fill, Anchor::BOTTOM_LEFT);
        tree.set_origin(fill, Anchor::BOTTOM_LEFT);
        tree.set_height(fill, BOTTOM_BAR_HEIGHT);
        tree.set_colour(fill, col(blue_lighter()));
        let handle_base = composite(tree, bar, "Container");
        tree.set_name(handle_base, "HandleBar container");
        tree.set_origin(handle_base, Anchor::BOTTOM_LEFT);
        tree.set_anchor(handle_base, Anchor::BOTTOM_LEFT);
        let handle_bar_box = box_node(tree, handle_base);
        tree.set_name(handle_bar_box, "HandleBar box");
        fill_parent(tree, handle_bar_box);
        let handle_container = composite(tree, handle_base, "Container");
        tree.set_name(handle_container, "Handle container");
        tree.set_origin(handle_container, Anchor::BOTTOM_CENTRE);
        tree.set_anchor(handle_container, Anchor::TOP_CENTRE);
        let handle_box = box_node(tree, handle_container);
        tree.set_name(handle_box, "Handle box");
        fill_parent(tree, handle_box);
        tree.set_colour(handle_box, col(Color4::WHITE));
        tree.set_size(handle_container, HANDLE_SIZE);
        tree.set_corner_radius(handle_container, 5.0);
        tree.set_masking(handle_container, true);
        tree.set_width(handle_base, 2.0);
        tree.set_alpha(handle_base, 0.0);
        tree.set_colour(handle_base, col(Color4::WHITE));
        tree.set_position(handle_base, v2(2.0, 0.0));
        tree.set_relative_size_axes(bar, Axes::X);
        tree.set_height(bar, BOTTOM_BAR_HEIGHT + GRAPH_HEIGHT + HANDLE_SIZE.y);
        tree.set_relative_size_axes(info.node, Axes::X);
        tree.set_relative_size_axes(content, Axes::X);
        // DefaultSongProgress: `RelativeSizeAxes = X; AutoSizeAxes = Y; Anchor = Origin = BottomRight`
        tree.set_relative_size_axes(root, Axes::X);
        tree.set_auto_size_axes(root, Axes::Y);
        tree.set_anchor(root, Anchor::BOTTOM_RIGHT);
        tree.set_origin(root, Anchor::BOTTOM_RIGHT);

        // LoadComplete: `Interactive` is bound to `HasReplayLoaded`: `bar.Interactive = true` fades the handle in; `ShowGraph`:
        // `bar.ResizeHeightTo(..)`, `graph.FadeTo(1, ..)` (no change); `ShowTime`: `info.FadeTo(1, ..)`; `updateInfoMargin`
        let interactive = setup.replay_loaded;
        if interactive {
            tree.apply_op(handle_base, Op::FadeTo { alpha: 1.0, duration: TRANSITION_DURATION, easing: Easing::None });
        }
        let final_margin = BOTTOM_BAR_HEIGHT + if interactive { HANDLE_SIZE.y } else { 0.0 } + GRAPH_HEIGHT;
        tree.apply_op(info.node, Op::MarginTo { margin: MarginPadding { bottom: final_margin, ..MarginPadding::ZERO }, duration: TRANSITION_DURATION, easing: Easing::In });
        // SongProgress.LoadComplete: `Show()` -> `FadeIn(500, OutQuint)` (the container starts hidden, `OverlayContainer`)
        tree.set_alpha(root, 0.0);
        tree.apply_op(root, Op::FadeIn { duration: 500.0, easing: Easing::OutQuint });

        DefaultSongProgress {
            root,
            content,
            info,
            graph,
            bar,
            fill,
            handle_base,
            handle_container,
            buffered: None,
            columns: Vec::new(),
            graph_values: graph_values(setup),
            progress: 0,
            timeline: None,
            first_frame: None,
            first_hit_time: setup.first_hit_time,
            last_hit_time: setup.last_hit_time,
            clock_start_time: setup.clock_start_time,
            has_objects: !setup.objects.is_empty(),
        }
    }

    /// `SongProgress.Update`, `DefaultSongProgress.Update`, `SongProgressInfo.Update` and `DefaultSongProgressBar.Update`.
    pub fn update(&mut self, tree: &mut Tree, now: f64, elapsed: f64) {
        let first = *self.first_frame.get_or_insert(now);
        if self.buffered.is_none() && now - first >= GRAPH_CREATE_DELAY - 1e-6 {
            self.recreate_graph(tree);
        }
        // SongProgress.Update -> UpdateProgress
        if self.has_objects {
            let current_time = now.min(self.last_hit_time);
            let is_intro = current_time < self.first_hit_time;
            let progress = if is_intro {
                (current_time - self.clock_start_time) / (self.first_hit_time - self.clock_start_time)
            } else {
                let duration = self.last_hit_time - self.first_hit_time;
                if duration == 0.0 { 0.0 } else { (current_time - self.first_hit_time) / duration }
            };
            let p = if is_intro { 0 } else { (self.columns.len() as f64 * progress) as i32 };
            self.set_progress(tree, p);
        }
        // DefaultSongProgress.Update
        let info_h = tree.draw_size(self.info.node).y;
        let new_height = BOTTOM_BAR_HEIGHT + GRAPH_HEIGHT + HANDLE_SIZE.y + info_h - tree.node(self.graph).position.y;
        let height = tree.draw_size(self.root).y;
        if (height - new_height).abs() > 5.0 {
            tree.set_height(self.content, new_height);
        }
        self.info.update(tree, now, self.first_hit_time, self.last_hit_time);

        // DefaultSongProgressBar.Update
        let bar_h = tree.node(self.bar).size.y;
        let handle_h = tree.node(self.handle_container).size.y;
        tree.set_height(self.handle_base, bar_h - handle_h);
        let length = self.last_hit_time - self.first_hit_time;
        let audio_time = (now - self.first_hit_time).clamp(0.0, length);
        let audio_progress = if length == 0.0 { 1.0 } else { audio_time / length };
        let draw_width = f64::from(tree.draw_size(self.bar).x);
        let x = f64::from(tree.node(self.handle_base).position.x);
        let new_x = lerp(x, audio_progress * draw_width, (elapsed / 40.0).clamp(0.0, 1.0)) as f32;
        tree.set_width(self.fill, new_x);
        tree.set_x(self.handle_base, new_x);
    }

    /// osu-rs practice tool: puts the watched replay's timeline marks on this bar (the host calls
    /// it with the marks it analysed at the replay's load, and again when the setting toggles;
    /// nothing in a live play). The graph fills the strip under the square graph, the ticks sit
    /// on the strip itself. A second call replaces the marks already there.
    pub(crate) fn set_timeline(&mut self, tree: &mut Tree, data: &ReplayTimelineData) {
        self.clear_timeline(tree);
        self.timeline = ReplayTimeline::add(tree, self.bar, data, self.first_hit_time, self.last_hit_time, BOTTOM_BAR_HEIGHT, Some(GRAPH_HEIGHT + BOTTOM_BAR_HEIGHT));
    }

    /// osu-rs practice tool: takes the timeline marks off this bar (the setting turned off).
    pub(crate) fn clear_timeline(&mut self, tree: &mut Tree) {
        if let Some(t) = self.timeline.take() {
            tree.remove(t.root());
        }
    }

    /// The seek time for a click at window pixel `p` on the timeline marks, if one is drawn.
    pub(crate) fn seek_time_at(&self, tree: &Tree, p: Vec2) -> Option<f64> {
        self.timeline.as_ref().and_then(|t| t.seek_time_at(tree, p))
    }

    /// After the layout of the frame. Returns whether any size changed.
    pub fn post_update(&mut self, tree: &mut Tree) -> bool {
        let mut changed = self.info.post_update(tree);
        if let Some(t) = &mut self.timeline {
            changed |= t.layout(tree);
        }
        changed
    }

    // lazer: SquareGraph.RecreateGraph and the load callback (recalculateValues, redrawFilled, redrawProgress)
    fn recreate_graph(&mut self, tree: &mut Tree) {
        let width = tree.draw_size(self.graph).x;
        let height = tree.draw_size(self.graph).y;
        let buffered = composite(tree, self.graph, "BufferedContainer");
        // lazer: SquareGraph.RecreateGraph: new BufferedContainer<Column>(cachedFrameBuffer: true)
        tree.set_buffered(buffered, Some(Buffered { cached: true, ..Buffered::default() }));
        fill_parent(tree, buffered);
        let calculated = calculate_values(&self.graph_values, (width / COLUMN_WIDTH).ceil() as usize);
        let cube_count = (height / COLUMN_WIDTH) as usize;
        let lit_colour = blue_lighter();
        let mut x = 0.0f32;
        while x < width {
            let node = composite(tree, buffered, "Column");
            tree.set_anchor(node, Anchor::BOTTOM_LEFT);
            tree.set_origin(node, Anchor::BOTTOM_LEFT);
            tree.set_position(node, v2(x, 0.0));
            tree.set_size(node, v2(COLUMN_WIDTH, height));
            let mut rows = [NodeId(0); 6];
            for (r, slot) in rows.iter_mut().enumerate().take(cube_count) {
                let b = box_node(tree, node);
                tree.set_size(b, v2(CUBE_SIZE, CUBE_SIZE));
                tree.set_position(b, v2(0.0, r as f32 * COLUMN_WIDTH + CUBE_PADDING));
                *slot = b;
            }
            let idx = self.columns.len();
            let filled = calculated.get(idx).copied().unwrap_or(0.0);
            let mut c = Column { node, rows, filled, lit: false };
            fill_active(tree, &mut c, lit_colour, cube_count);
            self.columns.push(c);
            x += COLUMN_WIDTH;
        }
        self.buffered = Some(buffered);
        tree.apply_op(buffered, Op::FadeInFromZero { duration: 500.0, easing: Easing::OutQuint });
        // redrawProgress with the stored progress
        let p = self.progress;
        self.progress = -1;
        self.set_progress(tree, p);
    }

    // lazer: SquareGraph.Progress / redrawProgress
    fn set_progress(&mut self, tree: &mut Tree, value: i32) {
        if value == self.progress {
            return;
        }
        self.progress = value;
        let cube_count = self.columns.first().map_or(0, |_| 6);
        for (i, c) in self.columns.iter_mut().enumerate() {
            let lit = (i as i32) <= value;
            if lit != c.lit {
                c.lit = lit;
                fill_active(tree, c, blue_lighter(), cube_count);
            }
        }
    }
}

// lazer: SquareGraph.recalculateValues
fn calculate_values(values: &[i32], column_count: usize) -> Vec<f32> {
    let mut out = Vec::new();
    let max = values.iter().copied().max().unwrap_or(0);
    if max == 0 || column_count == 0 {
        return out;
    }
    let step = values.len() as f32 / column_count as f32;
    let mut i = 0.0f32;
    while i < values.len() as f32 {
        out.push(values[i as usize] as f32 / max as f32);
        i += step;
    }
    out
}

// lazer: SquareGraph.Column.fillActive (the rows list is reversed: row 0 is the bottom one)
fn fill_active(tree: &mut Tree, c: &mut Column, lit_colour: Color4, cube_count: usize) {
    let colour = if c.lit { lit_colour } else { dimmed_colour() };
    let count_filled = (c.filled * cube_count as f32).clamp(0.0, cube_count as f32) as usize;
    for i in 0..cube_count {
        let row = c.rows[cube_count - 1 - i];
        tree.set_colour(row, col(if i < count_filled { colour } else { empty_colour() }));
    }
    let _ = c.node;
}
