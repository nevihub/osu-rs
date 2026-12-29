//! The practice tools hosted for the stable look, drawn by the same drawables as under the lazer
//! look (no second copy). Presentation=Stable draws through the app's Scene painter, which has
//! no playfield tree, so this hosts the tools in two trees and emits them into that Scene:
//! playfield pixels (512x384, in playfield space) and window pixels over the stable bar.

use crate::playfield::slider_dev::{follow_radius, SliderDev};
use crate::replay_analysis::{AnalysisBindables, ReplayAnalysisOverlay};
use crate::replay_timeline::{ReplayTimeline, ReplayTimelineData};
use osu_core::{HitObjectKind, NestedKind, PlayableBeatmap};
use osu_judge::ReplayFrame;
use osu_render::Scene;
use osu_ui::*;

/// The replay analysis switches for one frame (the app's `Replay*` settings, read by its host).
#[derive(Clone, Copy, PartialEq)]
pub struct AnalysisMarkers {
    pub click_markers: bool, pub frame_markers: bool, pub cursor_path: bool, pub display_length: f64,
}

/// The stable-look host of the three practice tools (see the module doc).
pub struct StableTools {
    play: Tree, play_emitter: Emitter, play_parent: NodeId, mesh_id_base: u64,
    devs: Vec<(usize, NodeId, SliderDev)>, analysis: Option<ReplayAnalysisOverlay>,
    hud: Tree, hud_emitter: Emitter, timeline: Option<ReplayTimeline>, timeline_bar: NodeId,
    timeline_data: Option<ReplayTimelineData>, timeline_key: Option<([f32; 2], [f32; 4])>, timeline_dirty: bool,
}

impl StableTools {
    /// An empty host; `mesh_id_base` is kept clear of the play's slider mesh ids.
    pub fn new(mesh_id_base: u64) -> StableTools {
        let mut play = Tree::new();
        play.set_size(play.root(), v2(512.0, 384.0));
        let play_parent = play.add(play.root(), Kind::Container);
        play.set_relative_size_axes(play_parent, Axes::BOTH);
        let mut hud = Tree::new();
        let timeline_bar = hud.add(hud.root(), Kind::Container);
        hud.set_anchor(timeline_bar, Anchor::TOP_LEFT); hud.set_origin(timeline_bar, Anchor::TOP_LEFT);
        StableTools { play, play_emitter: Emitter::new(), play_parent, mesh_id_base, devs: Vec::new(), analysis: None, hud, hud_emitter: Emitter::new(), timeline: None, timeline_bar, timeline_data: None, timeline_key: None, timeline_dirty: false }
    }

    /// `DrawableOsuRuleset.load` with a `ReplayPlayer`: the analysis overlay of this replay.
    pub fn set_replay_frames(&mut self, frames: impl Into<std::sync::Arc<[ReplayFrame]>>) {
        self.analysis = Some(ReplayAnalysisOverlay::new(&mut self.play, self.play_parent, frames, AnalysisBindables::new(), self.mesh_id_base));
    }

    /// The watched replay's timeline marks (handed over once, as the lazer HUD's are).
    pub fn set_timeline(&mut self, data: Option<ReplayTimelineData>) {
        self.timeline_dirty = self.timeline_data != data; self.timeline_data = data;
    }

    /// lazer: osu.Game.Rulesets.Osu/UI/DrawableOsuRuleset.cs load (with a ReplayPlayer):
    /// `cursorHideEnabled.BindValueChanged(enabled => Playfield.Cursor.FadeTo(enabled.NewValue ? 0 : 1), true)`.
    /// Framework's `FadeTo` there has no duration argument, so its default 0 applies
    /// (`osu.Framework/Graphics/TransformableExtensions.cs FadeTo(newAlpha, duration = 0)`): the
    /// switch is instant, on the whole cursor container (cursor, trail, ripples, particles). The
    /// stable look's cursor and trail multiply their alpha by this (0 or 1, no fade).
    pub fn cursor_alpha(&self, hide_cursor: bool) -> f32 {
        if hide_cursor && self.analysis.is_some() { 0.0 } else { 1.0 }
    }

    /// One playfield frame: `visible` is the painter's live sliders `(index, tracking)`.
    pub fn update_playfield(&mut self, map: &PlayableBeatmap, visible: &[(usize, bool)], t: f64, slider_dev: bool, markers: AnalysisMarkers) {
        if let Some(a) = self.analysis.as_mut() {
            a.bind.click_markers.set_silent(markers.click_markers); a.bind.frame_markers.set_silent(markers.frame_markers);
            a.bind.cursor_path.set_silent(markers.cursor_path); a.bind.display_length.set_silent(markers.display_length);
            a.update(&mut self.play, t);
        }
        if slider_dev {
            let mut k = 0;
            while k < self.devs.len() {
                if visible.iter().any(|&(v, _)| v == self.devs[k].0) {
                    k += 1;
                } else {
                    let (_, host, _) = self.devs.remove(k);
                    self.play.remove(host);
                }
            }
            for &(i, _) in visible {
                if self.devs.iter().any(|(v, _, _)| v == &i) {
                    continue;
                }
                let o = &map.objects[i];
                let HitObjectKind::Slider(s) = &o.kind else { continue };
                let head = s.nested.iter().find(|n| n.kind == NestedKind::Head).expect("a slider has a head").position;
                let at = o.stacked_position();
                let host = self.play.add(self.play_parent, Kind::Container);
                self.play.set_anchor(host, Anchor::TOP_LEFT); self.play.set_origin(host, Anchor::TOP_LEFT); self.play.set_position(host, v2(at.x, at.y));
                let dev = SliderDev::add(&mut self.play, host, s, head, f64::from(o.scale) * f64::from(crate::argon::pieces::OBJECT_RADIUS));
                self.devs.push((i, host, dev));
            }
            for (i, _, dev) in &self.devs {
                let o = &map.objects[*i];
                let HitObjectKind::Slider(s) = &o.kind else { continue };
                let tracking = visible.iter().find(|&&(v, _)| v == *i).is_some_and(|&(_, tr)| tr);
                let completion = ((t - o.start_time) / s.duration()).clamp(0.0, 1.0);
                let radius = follow_radius(f64::from(o.scale) * f64::from(crate::argon::pieces::OBJECT_RADIUS), tracking) as f32; let pos = s.curve_position_at(completion);
                dev.update(&mut self.play, v2(pos.x, pos.y), radius);
            }
        } else {
            for (_, host, _) in self.devs.drain(..) { self.play.remove(host); }
        }
        self.play.update();
        for (_, _, dev) in &self.devs { dev.update_circulars(&mut self.play); }
    }

    /// Emits the playfield tools into `scene` in playfield space (after the painter's objects).
    pub fn draw_playfield(&mut self, scene: &mut Scene) {
        self.play.refresh();
        scene.set_window_space(false);
        self.play_emitter.emit(&self.play, scene, EmitOptions::default());
    }

    /// One frame of the timeline marks over the bar rectangle `bar` (window pixels
    /// `[x, y, width, height]`) of a `window`-sized frame, the bar running `start..end` (the
    /// bar's first and last hit times, the ticks' mapping as in the lazer bars).
    pub fn update_timeline(&mut self, window: [f32; 2], bar: [f32; 4], start: f64, end: f64) {
        let root = self.hud.root();
        if self.hud.node(root).size != v2(window[0], window[1]) { self.hud.set_size(root, v2(window[0], window[1])); }
        if self.timeline_key != Some((window, bar)) || self.timeline_dirty {
            self.timeline_key = Some((window, bar));
            self.timeline_dirty = false;
            self.timeline = None;
            for c in self.hud.node(self.timeline_bar).children.clone() { self.hud.remove(c); }
            self.hud.set_position(self.timeline_bar, v2(bar[0], bar[1]));
            self.hud.set_size(self.timeline_bar, v2(bar[2], bar[3]));
            if let Some(data) = self.timeline_data.as_ref() {
                self.timeline = ReplayTimeline::add(&mut self.hud, self.timeline_bar, data, start, end, 0.0, None);
            }
        }
        self.hud.update();
        if let Some(tl) = self.timeline.as_mut()
            && tl.layout(&mut self.hud)
        {
            self.hud.update();
        }
    }

    /// Emits the timeline marks into `scene` in window space (after the HUD's bar).
    pub fn draw_timeline(&mut self, scene: &mut Scene) {
        if self.timeline.is_none() { return; }
        self.hud.refresh();
        scene.set_window_space(true);
        self.hud_emitter.emit(&self.hud, scene, EmitOptions::default());
        scene.set_window_space(false);
    }

    /// The seek time for a click at window pixel `p` on the timeline marks, if drawn.
    pub fn timeline_seek_time(&self, p: [f32; 2]) -> Option<f64> {
        self.timeline.as_ref().and_then(|t| t.seek_time_at(&self.hud, v2(p[0], p[1])))
    }

    pub fn play_tree(&self) -> &Tree { &self.play }

    pub fn hud_tree(&self) -> &Tree { &self.hud }
}
