//! `ArgonSongProgress`: the seek bar, the difficulty graph and the times.
//!
//! lazer: osu.Game/Screens/Play/HUD/{SongProgress, ArgonSongProgress, ArgonSongProgressBar, ArgonSongProgressGraph, SongProgressBar,
//! SongProgressInfo}.cs, osu.Game/Screens/Play/HUD/SegmentedGraph (graph values only: the graph is a drawable with its own draw node)
//!
//! Not modelled: seeking and the hover resize of the bar (`Interactive`); they need input, which the HUD does not take yet.

use super::feed::HudSetup;
use super::util::*;
use crate::replay_timeline::{ReplayTimeline, ReplayTimelineData};
use osu_ui::*;

const BAR_HEIGHT: f32 = 10.0;
/// `ArgonSongProgressGraph.display_granularity`
const GRAPH_GRANULARITY: usize = 200;

/// `ArgonSongProgressBar.RoundedBar`
struct RoundedBar {
    node: NodeId,
    mask: NodeId,
    fill: NodeId,
    length: f32,
}

impl RoundedBar {
    fn add(tree: &mut Tree, parent: NodeId, name: &str, accent: Option<Color4>) -> RoundedBar {
        let node = composite(tree, parent, "RoundedBar");
        tree.set_name(node, name);
        tree.set_anchor(node, Anchor::BOTTOM_LEFT);
        tree.set_origin(node, Anchor::BOTTOM_LEFT);
        tree.set_masking(node, true);
        // `CornerRadius = 5` (the setter forwards to the mask)
        tree.set_corner_radius(node, 5.0);
        // the children are built (with their relative axes) before their parents get a size, as lazer's initializers do
        let mask = composite(tree, node, "Container");
        tree.set_masking(mask, true);
        let fill = box_node(tree, mask);
        fill_parent(tree, fill);
        tree.set_colour(fill, col(accent.unwrap_or(Color4::WHITE)));
        tree.set_relative_size_axes(mask, Axes::Y);
        tree.set_size(mask, v2(1.0, 1.0));
        tree.set_corner_radius(mask, 5.0);
        fill_parent(tree, node);
        RoundedBar { node, mask, fill, length: 0.0 }
    }

    /// `Length`: `mask.Width = value * DrawWidth`
    fn set_length(&mut self, tree: &mut Tree, v: f32) {
        self.length = v;
        let w = tree.draw_size(self.node).x;
        tree.set_width(self.mask, v * w);
    }
}

// lazer: ArgonSongProgressGraph.Objects, DefaultSongProgressGraph.Objects (both count the objects of 200 slices of the playable time)
pub(crate) fn graph_values(setup: &HudSetup) -> Vec<i32> {
    let mut values = vec![0i32; GRAPH_GRANULARITY];
    if !setup.objects.is_empty() {
        let first_hit = setup.first_hit_time;
        let mut last_hit = setup.last_hit_time;
        if last_hit == 0.0 {
            last_hit = setup.objects.last().map_or(0.0, |o| o.0);
        }
        let interval = (last_hit - first_hit + 1.0) / GRAPH_GRANULARITY as f64;
        for &(start, end) in &setup.objects {
            let start_range = ((start - first_hit) / interval) as i32;
            let end_range = ((end - first_hit) / interval) as i32;
            for i in start_range..=end_range {
                values[i as usize] += 1;
            }
        }
    }
    values
}

/// `SongProgressInfo`: the current time, the percentage and the time left, each in an upright container.
pub struct SongInfo {
    pub node: NodeId,
    time_current: SizePreservingText,
    time_left: SizePreservingText,
    progress_text: SizePreservingText,
    previous_percent: Option<i32>,
    previous_second: Option<i32>,
}

impl SongInfo {
    /// `new SongProgressInfo { ... }` loaded, with `Font` and `TextColour` as the owner's `load` sets them (`ShowProgress` is the
    /// property of the same name).
    pub fn add(tree: &mut Tree, parent: NodeId, uprights: &mut Uprights, font: &FontUsage, colour: Color4, show_progress: bool) -> SongInfo {
        let info = composite(tree, parent, "SongProgressInfo");
        tree.set_name(info, "Info");
        tree.set_relative_size_axes(info, Axes::X);
        tree.set_auto_size_axes(info, Axes::Y);
        let mut texts = Vec::new();
        for (anchor, text_anchor, visible) in [(Anchor::CENTRE_LEFT, Anchor::CENTRE, true), (Anchor::CENTRE, Anchor::CENTRE, show_progress), (Anchor::CENTRE_RIGHT, Anchor::CENTRE_RIGHT, true)] {
            let holder = composite(tree, info, "Container");
            tree.set_anchor(holder, anchor);
            tree.set_origin(holder, anchor);
            tree.set_auto_size_axes(holder, Axes::BOTH);
            tree.set_alpha(holder, if visible { 1.0 } else { 0.0 });
            let up = uprights.add(tree, holder, ScaleMode::Vertical, 0.5);
            tree.set_anchor(up, Anchor::CENTRE);
            tree.set_origin(up, Anchor::CENTRE);
            tree.set_auto_size_axes(up, Axes::BOTH);
            let t = SizePreservingText::add(tree, up);
            tree.set_anchor(t.node, text_anchor);
            tree.set_origin(t.node, text_anchor);
            tree.set_font(t.text, font.clone());
            tree.set_colour(t.node, col(colour));
            texts.push(t);
        }
        let mut it = texts.into_iter();
        let (time_current, progress_text, time_left) = (it.next().unwrap(), it.next().unwrap(), it.next().unwrap());
        SongInfo { node: info, time_current, time_left, progress_text, previous_percent: None, previous_second: None }
    }

    // lazer: SongProgressInfo.Update
    pub fn update(&mut self, tree: &mut Tree, now: f64, start: f64, end: f64) {
        let song_length = end - start;
        let song_current = now - start;
        let current_percent = if song_length == 0.0 { 0 } else { ((song_current / song_length * 100.0) as i32).clamp(0, 100) };
        let current_second = (song_current / 1000.0).floor() as i32;
        if Some(current_percent) != self.previous_percent {
            self.progress_text.set_text_fmt(tree, format_args!("{current_percent}%"));
            self.previous_percent = Some(current_percent);
        }
        if Some(current_second) != self.previous_second && song_current < song_length {
            self.time_current.set_text_fmt(tree, format_args!("{}", TimeText(f64::from(current_second) * 1000.0)));
            self.time_left.set_text_fmt(tree, format_args!("{}", TimeText(end - now)));
            self.previous_second = Some(current_second);
        }
    }

    /// After the layout of the frame: the three `SizePreservingSpriteText.Update`s. Returns whether any size changed.
    pub fn post_update(&mut self, tree: &mut Tree) -> bool {
        let mut changed = false;
        changed |= self.time_current.update(tree);
        changed |= self.progress_text.update(tree);
        changed |= self.time_left.update(tree);
        changed
    }
}

pub struct SongProgress {
    pub root: NodeId,
    content: NodeId,
    info: NodeId,
    graph_container: NodeId,
    pub bar: NodeId,
    pub background: NodeId,
    playfield_bar: RoundedBar,
    audio_bar: RoundedBar,
    /// `ArgonSongProgressGraph` and its `Values` (what the graph draws)
    pub graph: NodeId,
    pub graph_values: Vec<i32>,
    info_texts: SongInfo,
    /// osu-rs practice tool: the watched replay's timeline marks on the bar (none in a live play).
    timeline: Option<ReplayTimeline>,
    // SongProgress / the bar
    first_hit_time: f64,
    last_hit_time: f64,
    clock_start_time: f64,
    bar_progress: f64,
    has_objects: bool,
}

fn main_colour() -> Color4 {
    gray(0.9)
}

impl SongProgress {
    pub fn add(tree: &mut Tree, parent: NodeId, uprights: &mut Uprights, setup: &HudSetup) -> SongProgress {
        let root = composite(tree, parent, "ArgonSongProgress");
        tree.set_relative_size_axes(root, Axes::X);
        tree.set_auto_size_axes(root, Axes::Y);
        tree.set_anchor(root, Anchor::BOTTOM_CENTRE);
        tree.set_origin(root, Anchor::BOTTOM_CENTRE);
        tree.set_masking(root, true);
        tree.set_corner_radius(root, 5.0);

        let content = composite(tree, root, "Container");
        tree.set_relative_size_axes(content, Axes::X);

        // SongProgressInfo: `info.Font` / `info.TextColour` set by ArgonSongProgress.load; the progress text is `ShowProgress = false`
        let font = OsuFont::get_font(Typeface::Torus, 18.0, FontWeight::Bold, false, false);
        let info_texts = SongInfo::add(tree, content, uprights, &font, Color4::WHITE, false);
        let info = info_texts.node;

        // ArgonSongProgressBar
        let bar = composite(tree, content, "ArgonSongProgressBar");
        tree.set_name(bar, "Seek bar");
        tree.set_anchor(bar, Anchor::BOTTOM_LEFT);
        tree.set_origin(bar, Anchor::BOTTOM_LEFT);
        tree.set_corner_radius(bar, 5.0);
        tree.set_masking(bar, true);
        let background = tree.add_with_depth(bar, Kind::Box, f32::MAX);
        fill_parent(tree, background);
        tree.set_alpha(background, 0.0);
        tree.set_colour(background, col(gray(0.2)));
        let audio_bar = RoundedBar::add(tree, bar, "Audio bar", None);
        let playfield_bar = RoundedBar::add(tree, bar, "Playfield bar", Some(main_colour()));
        tree.set_relative_size_axes(bar, Axes::X);
        tree.set_height(bar, BAR_HEIGHT);

        // graphContainer
        let graph_container = composite(tree, content, "Container");
        tree.set_anchor(graph_container, Anchor::BOTTOM_LEFT);
        tree.set_origin(graph_container, Anchor::BOTTOM_LEFT);
        tree.set_masking(graph_container, true);
        tree.set_corner_radius(graph_container, 5.0);
        let graph = composite(tree, graph_container, "ArgonSongProgressGraph");
        tree.set_name(graph, "Difficulty graph");
        fill_parent(tree, graph);
        tree.set_blending(graph, BlendingParameters::ADDITIVE);
        tree.set_relative_size_axes(graph_container, Axes::X);

        // LoadComplete: `background.FadeTo(0.3f, 200, Easing.In)`; `Show()` -> `FadeIn(500, OutQuint)` of the overlay container
        tree.apply_op(background, Op::FadeTo { alpha: 0.3, duration: 200.0, easing: Easing::In });
        tree.set_alpha(root, 0.0);
        tree.apply_op(root, Op::FadeTo { alpha: 1.0, duration: 500.0, easing: Easing::OutQuint });

        let mut sp = SongProgress {
            root,
            content,
            info,
            graph_container,
            bar,
            background,
            playfield_bar,
            audio_bar,
            graph,
            graph_values: Vec::new(),
            info_texts,
            timeline: None,
            first_hit_time: setup.first_hit_time,
            last_hit_time: setup.last_hit_time,
            clock_start_time: setup.clock_start_time,
            bar_progress: 0.0,
            has_objects: !setup.objects.is_empty(),
        };
        sp.graph_values = graph_values(setup);
        // lazer: ArgonSongProgressGraph(): tier_count 5, every tier colour is OsuColour.Gray(0.2f).Opacity(0.1f); `Values` = the graph values
        let tier = SrgbColour(Color4::new(0.2, 0.2, 0.2, 0.1));
        tree.set_segmented_graph(sp.graph, &[tier; 5], &sp.graph_values);
        sp
    }

    /// `SongProgress.Update`, `ArgonSongProgress.Update`, `SongProgressInfo.Update` and `ArgonSongProgressBar.Update` of one frame.
    pub fn update(&mut self, tree: &mut Tree, now: f64, elapsed: f64) {
        // SongProgress.Update
        if self.has_objects {
            let current_time = now.min(self.last_hit_time);
            let is_intro = current_time < self.first_hit_time;
            let progress = if is_intro {
                (current_time - self.clock_start_time) / (self.first_hit_time - self.clock_start_time)
            } else {
                let duration = self.last_hit_time - self.first_hit_time;
                if duration == 0.0 { 0.0 } else { (current_time - self.first_hit_time) / duration }
            };
            // ArgonSongProgress.UpdateProgress
            self.bar_progress = if is_intro { 0.0 } else { progress };
        }
        // ArgonSongProgress.Update
        let bar_h = tree.node(self.bar).size.y;
        let info_h = tree.draw_size(self.info).y;
        tree.set_height(self.content, bar_h + BAR_HEIGHT + info_h);
        tree.set_height(self.graph_container, bar_h);

        let (start, end) = (self.first_hit_time, self.last_hit_time);
        self.info_texts.update(tree, now, start, end);

        // ArgonSongProgressBar.Update
        let start = self.first_hit_time;
        let length = self.last_hit_time - start;
        let audio_time = (now - start).clamp(0.0, length);
        let audio_progress = if length == 0.0 { 1.0 } else { audio_time / length };
        let track_time = length * self.bar_progress;
        let amount = (elapsed / 40.0).clamp(0.0, 1.0);
        let l = lerp(self.playfield_bar.length as f64, self.bar_progress, amount) as f32;
        self.playfield_bar.set_length(tree, l);
        let l = lerp(self.audio_bar.length as f64, audio_progress, amount) as f32;
        self.audio_bar.set_length(tree, l);
        tree.change_child_depth(self.audio_bar.node, if track_time > audio_time { -1.0 } else { 1.0 });
        let time_delta = (audio_time - track_time).abs() as f32;
        const COLOUR_TRANSITION_THRESHOLD: f64 = 20000.0;
        let catch_up = hex("44aadd");
        let c = osu_ui::colour::lerp_color4(time_delta.min(COLOUR_TRANSITION_THRESHOLD as f32) as f64, main_colour(), catch_up, 0.0, COLOUR_TRANSITION_THRESHOLD, |x| Easing::OutQuint.apply(x));
        tree.set_colour(self.audio_bar.fill, col(c));
    }

    /// osu-rs practice tool: puts the watched replay's timeline marks on this bar (the host calls
    /// it with the marks it analysed at the replay's load, and again when the setting toggles;
    /// nothing in a live play). A second call replaces the marks already there.
    pub(crate) fn set_timeline(&mut self, tree: &mut Tree, data: &ReplayTimelineData) {
        self.clear_timeline(tree);
        // the bar's own `firstHitTime..lastHitTime` is the ticks' mapping (see `update`)
        self.timeline = ReplayTimeline::add(tree, self.bar, data, self.first_hit_time, self.last_hit_time, 0.0, None);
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

    /// After the layout of the frame: the three `SizePreservingSpriteText.Update`s. Returns whether any size changed.
    pub fn post_update(&mut self, tree: &mut Tree) -> bool {
        let mut changed = self.info_texts.post_update(tree);
        if let Some(t) = &mut self.timeline {
            changed |= t.layout(tree);
        }
        changed
    }
}

/// lazer: SongProgressInfo.formatTime (`TimeSpan` in milliseconds; `Duration()` is the absolute value)
///
/// `TimeText(ms).to_string()` is the string; the HUD formats it straight into the text node.
pub(crate) struct TimeText(pub f64);

impl std::fmt::Display for TimeText {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // TimeSpan.FromSeconds / FromMilliseconds round to whole milliseconds
        let ms = self.0.round();
        let neg = if ms < 0.0 { "-" } else { "" };
        let total = ms.abs();
        let minutes = (total / 60000.0).floor() as i64;
        let seconds = ((total / 1000.0).floor() as i64) % 60;
        write!(f, "{neg}{minutes}:{seconds:02}")
    }
}

/// lazer: osu-framework Interpolation.Lerp(double, double, double)
pub(crate) fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
