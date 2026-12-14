//! The stable-look practice-tool host (`osu_lazer::stable_tools`): slider dev mode, the replay
//! analysis overlay and the timeline marks draw under the stable look through the same drawables
//! as under the lazer look, and draw nothing while their tool is off. Each tool's shapes here are
//! compared with the ones the lazer look gives for the same input (the same `SliderDev` /
//! `ReplayAnalysisOverlay` / `ReplayTimeline` code), and the emitted Scene grows only while on.

use osu_core::{load_playable, Mods, PlayableBeatmap};
use osu_judge::ReplayFrame;
use osu_lazer::playfield::slider_dev;
use osu_lazer::replay_analysis::{AnalysisBindables, ReplayAnalysisOverlay, DISPLAY_LENGTH_DEFAULT};
use osu_lazer::replay_timeline::{ReplayTimeline, ReplayTimelineData, TimelineKind};
use osu_lazer::stable_tools::{AnalysisMarkers, StableTools};
use osu_render::Scene;
use osu_ui::{v2, Kind, NodeId, Tree};
use std::sync::Arc;

const OFF: AnalysisMarkers = AnalysisMarkers { click_markers: false, frame_markers: false, cursor_path: false, display_length: DISPLAY_LENGTH_DEFAULT };
const ON: AnalysisMarkers = AnalysisMarkers { click_markers: true, frame_markers: true, cursor_path: true, display_length: DISPLAY_LENGTH_DEFAULT };

fn map() -> Arc<PlayableBeatmap> {
    let text = "osu file format v14\n\n[General]\nAudioFilename: a.mp3\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:5\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n100,100,1000,2,0,L|380:100,1,280\n";
    Arc::new(load_playable(text.as_bytes(), &Mods::from_codes("NM").unwrap()).expect("map loads"))
}

fn find(tree: &Tree, id: NodeId, type_name: &str, out: &mut Vec<NodeId>) {
    if tree.node(id).type_name == Some(type_name) {
        out.push(id);
    }
    for c in tree.node(id).children.clone() {
        find(tree, c, type_name, out);
    }
}

fn find_all(tree: &Tree, type_name: &str) -> Vec<NodeId> {
    let mut out = Vec::new();
    find(tree, tree.root(), type_name, &mut out);
    out
}

fn close(a: f32, b: f64) {
    assert!((f64::from(a) - b).abs() < 1e-4, "{a} against {b}");
}

#[test]
fn slider_dev_draws_in_the_stable_host_like_in_the_lazer_look() {
    let m = map();
    let mut host = StableTools::new(1_000_000);
    // Off: no dev shapes, and the emitted Scene is empty.
    host.update_playfield(&m, &[(0, false)], 1250.0, false, OFF);
    assert!(find_all(host.play_tree(), "SliderDevOverlay").is_empty());
    let mut scene = Scene::new();
    host.draw_playfield(&mut scene);
    assert_eq!(scene.len(), 0, "the stable Scene is unchanged while the tool is off");

    // On at 1250 ms: the same pieces the lazer look's slider dev overlay gives (its ring and ball
    // dot sit at the curve position at completion 0.25, the end dot at the judged end 36 ms
    // before the tail, the tick dot on the tick) — `slider_dev::at` / `follow_radius` values.
    host.update_playfield(&m, &[(0, false)], 1250.0, true, OFF);
    let tree = host.play_tree();
    let rings = find_all(tree, "SliderDevRing");
    assert_eq!(rings.len(), 1);
    let ring = tree.node(rings[0]);
    close(ring.position.x, 70.0);
    close(ring.position.y, 0.0);
    let radius = slider_dev::follow_radius(f64::from(m.objects[0].scale) * 64.0, false);
    close(ring.size.x, 2.0 * radius);
    close(ring.size.y, 2.0 * radius);
    let balls = find_all(tree, "SliderDevBall");
    assert_eq!(balls.len(), 1);
    close(tree.node(balls[0]).position.x, 70.0);
    let ends = find_all(tree, "SliderDevEnd");
    assert_eq!(ends.len(), 1);
    close(tree.node(ends[0]).position.x, 269.92);
    let ticks = find_all(tree, "SliderDevTick");
    assert_eq!(ticks.len(), 1);
    close(tree.node(ticks[0]).position.x, 140.0);
    // The overlay's host container sits at the stacked head (100, 100 here: no stacking).
    let overlay = find_all(tree, "SliderDevOverlay")[0];
    let host_at = tree.node(tree.node(overlay).parent.expect("host")).position;
    close(host_at.x, 100.0);
    close(host_at.y, 100.0);
    let mut scene = Scene::new();
    host.draw_playfield(&mut scene);
    assert!(!scene.is_empty(), "the stable Scene carries the dev shapes");

    // Off again: the pieces are removed.
    host.update_playfield(&m, &[(0, false)], 1250.0, false, OFF);
    assert!(find_all(host.play_tree(), "SliderDevOverlay").is_empty());
    let mut scene = Scene::new();
    host.draw_playfield(&mut scene);
    assert_eq!(scene.len(), 0);
}

fn frames() -> Vec<ReplayFrame> {
    (0..20)
        .map(|i| ReplayFrame { time: i as f64 * 100.0, x: 100.0 + i as f32, y: 50.0, left: i % 4 == 1, right: i == 7 })
        .collect()
}

/// The marker positions (alpha > 0) of one type under `root`, in tree order.
fn markers(tree: &Tree, type_name: &str) -> Vec<(f32, f32)> {
    find_all(tree, type_name).iter().filter(|&&n| tree.node(n).alpha > 0.0).map(|&n| (tree.node(n).position.x, tree.node(n).position.y)).collect()
}

#[test]
fn replay_analysis_draws_in_the_stable_host_like_in_the_lazer_look() {
    let m = map();
    // Off (fresh host, every marker switch off): nothing built, the Scene is empty.
    let mut off = StableTools::new(1_000_000);
    off.set_replay_frames(frames());
    off.update_playfield(&m, &[], 1000.0, false, OFF);
    assert!(find_all(off.play_tree(), "ClickMarker").is_empty());
    let mut scene = Scene::new();
    off.draw_playfield(&mut scene);
    assert_eq!(scene.len(), 0, "no analysis shapes while the markers are off");

    // On: the same alive click and frame markers the lazer look's overlay shows at this time.
    let mut tree = Tree::new();
    tree.set_size(tree.root(), v2(512.0, 384.0));
    let bind = AnalysisBindables::new();
    bind.click_markers.set_silent(true);
    bind.frame_markers.set_silent(true);
    bind.cursor_path.set_silent(true);
    let root = tree.root();
    let mut lazer = ReplayAnalysisOverlay::new(&mut tree, root, frames(), bind, 1_000_000);
    lazer.update(&mut tree, 1000.0);
    tree.update();

    let mut host = StableTools::new(1_000_000);
    host.set_replay_frames(frames());
    host.update_playfield(&m, &[], 1000.0, false, ON);
    assert_eq!(markers(host.play_tree(), "ClickMarker"), markers(&tree, "ClickMarker"));
    assert!(!markers(host.play_tree(), "ClickMarker").is_empty());
    assert_eq!(markers(host.play_tree(), "FrameMarker"), markers(&tree, "FrameMarker"));
    assert!(!markers(host.play_tree(), "FrameMarker").is_empty());
    assert_eq!(find_all(host.play_tree(), "CursorPathContainer").len(), 1);
    let mut scene = Scene::new();
    host.draw_playfield(&mut scene);
    assert!(!scene.is_empty(), "the stable Scene carries the analysis shapes");
}

fn timeline_data() -> ReplayTimelineData {
    ReplayTimelineData {
        events: vec![(1000.0, TimelineKind::Miss), (3500.0, TimelineKind::SliderBreak), (6000.0, TimelineKind::Meh), (11000.0, TimelineKind::Ok)],
        graph: vec![(1000.0, 0.25), (6000.0, 1.0), (11000.0, 0.5)],
    }
}

#[test]
fn timeline_draws_in_the_stable_host_like_on_the_lazer_bars() {
    // Off (no data handed over): nothing drawn.
    let mut off = StableTools::new(1_000_000);
    off.update_timeline([700.0, 300.0], [100.0, 200.0, 500.0, 40.0], 1000.0, 11000.0);
    let mut scene = Scene::new();
    off.draw_timeline(&mut scene);
    assert_eq!(scene.len(), 0, "no timeline shapes while the tool has no data");
    assert!(find_all(off.hud_tree(), "ReplayTimeline").is_empty());

    // On over a 500x40 bar at (100, 200): the ticks and graph the lazer bars draw, at the same
    // bar-local places and colours, and a click on a tick seeks to its time.
    let mut tree = Tree::new();
    tree.set_size(tree.root(), v2(700.0, 300.0));
    let bar = tree.add(tree.root(), Kind::Container);
    tree.set_anchor(bar, osu_ui::Anchor::TOP_LEFT);
    tree.set_origin(bar, osu_ui::Anchor::TOP_LEFT);
    tree.set_position(bar, v2(100.0, 200.0));
    tree.set_size(bar, v2(500.0, 40.0));
    let mut lazer = ReplayTimeline::add(&mut tree, bar, &timeline_data(), 1000.0, 11000.0, 0.0, None).expect("marks");
    tree.update();
    lazer.layout(&mut tree);

    let mut host = StableTools::new(1_000_000);
    host.set_timeline(Some(timeline_data()));
    host.update_timeline([700.0, 300.0], [100.0, 200.0, 500.0, 40.0], 1000.0, 11000.0);
    let ticks = |tree: &Tree| -> Vec<(f32, f32, f32, f32, f32, f32)> {
        let root = find_all(tree, "ReplayTimeline")[0];
        tree.node(root)
            .children
            .iter()
            .filter(|&&c| tree.node(c).type_name != Some("ReplayTimelineGraph"))
            .map(|&c| {
                let n = tree.node(c);
                (n.position.x, n.position.y, n.size.x, n.size.y, n.colour.tl.0.r, n.colour.tl.0.g)
            })
            .collect()
    };
    assert_eq!(ticks(host.hud_tree()), ticks(&tree));
    assert_eq!(ticks(host.hud_tree()).len(), 4);
    assert_eq!(find_all(host.hud_tree(), "ReplayTimelineGraph").len(), 1);
    let mut scene = Scene::new();
    host.draw_timeline(&mut scene);
    assert!(!scene.is_empty(), "the stable Scene carries the timeline shapes");
    assert_eq!(host.timeline_seek_time([225.0, 220.0]), Some(3500.0), "on the slider-break tick");
    assert_eq!(host.timeline_seek_time([300.0, 220.0]), Some(5000.0), "on the bar between ticks");

    // Handed no data again: the marks go.
    host.set_timeline(None);
    host.update_timeline([700.0, 300.0], [100.0, 200.0, 500.0, 40.0], 1000.0, 11000.0);
    assert!(find_all(host.hud_tree(), "ReplayTimeline").is_empty());
    let mut scene = Scene::new();
    host.draw_timeline(&mut scene);
    assert_eq!(scene.len(), 0);
}

#[test]
fn hide_cursor_is_instant_and_only_for_a_replay() {
    // lazer: DrawableOsuRuleset binds the hide setting only with a ReplayPlayer, and FadeTo's
    // omitted duration is 0 (instant); the stable cursor's alpha is that same 0 or 1.
    let mut host = StableTools::new(1_000_000);
    assert_eq!(host.cursor_alpha(true), 1.0, "no replay: the setting is not bound");
    host.set_replay_frames(frames());
    assert_eq!(host.cursor_alpha(true), 0.0);
    assert_eq!(host.cursor_alpha(false), 1.0);
}
