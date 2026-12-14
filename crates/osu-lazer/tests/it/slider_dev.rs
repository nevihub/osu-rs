//! Slider dev mode (osu-rs practice tool), hand-worked values.
//!
//! The map: beat length 500 ms, SliderMultiplier 1.4, so a slider's velocity is 100 * 1.4 / 500 = 0.28 px/ms
//! and ticks are every 0.28 * 500 / 1 = 140 px. CircleSize 5: scale (1 - 0.7 * 0) / 2 * 1.00041 = 0.500205,
//! radius 64 * 0.500205 = 32.01312 px, expanded follow radius 32.01312 * 2.4 = 76.831488 px.

use osu_core::{load_playable, HitObjectKind, Mods, NestedKind, PlayableBeatmap};
use osu_lazer::playfield::slider_dev;

const CS5_RADIUS: f64 = 32.01312;
const CS5_EXPANDED: f64 = 76.831488;

fn map(line: &str) -> PlayableBeatmap {
    let text = format!("osu file format v14\n\n[General]\nAudioFilename: a.mp3\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:5\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n{line}\n");
    load_playable(text.as_bytes(), &Mods::from_codes("NM").unwrap()).expect("map loads")
}

fn slider(line: &str) -> (PlayableBeatmap, osu_core::Slider) {
    let m = map(line);
    let HitObjectKind::Slider(s) = &m.objects[0].kind else { panic!("slider") };
    let s = s.clone();
    (m, s)
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-4, "{a} against {b}");
}

#[test]
fn follow_radius_before_and_while_tracking() {
    let (m, s) = slider("100,100,1000,2,0,L|380:100,1,280");
    close(m.objects[0].radius(), CS5_RADIUS);
    close(slider_dev::at(&s, m.objects[0].radius(), false, 1250.0).follow_radius, CS5_RADIUS);
    close(slider_dev::at(&s, m.objects[0].radius(), true, 1250.0).follow_radius, CS5_EXPANDED);
    close(slider_dev::follow_radius(CS5_RADIUS, false), CS5_RADIUS);
    close(slider_dev::follow_radius(CS5_RADIUS, true), CS5_EXPANDED);
}

#[test]
fn ball_position_on_a_linear_slider() {
    let (_m, s) = slider("100,100,1000,2,0,L|380:100,1,280");
    // 280 px at 0.28 px/ms: 1000 ms, from 1000 to 2000.
    close(s.duration(), 1000.0);
    let at = |t: f64| slider_dev::at(&s, CS5_RADIUS, false, t).ball;
    assert_eq!((at(900.0).x, at(900.0).y), (0.0, 0.0));
    assert_eq!((at(1250.0).x, at(1250.0).y), (70.0, 0.0));
    assert_eq!((at(1500.0).x, at(1500.0).y), (140.0, 0.0));
    assert_eq!((at(2100.0).x, at(2100.0).y), (280.0, 0.0));
}

#[test]
fn judged_end_on_a_long_slider_is_36_ms_before_the_end() {
    let (_m, s) = slider("100,100,1000,2,0,L|380:100,1,280");
    let at = slider_dev::at(&s, CS5_RADIUS, false, 1000.0);
    close(at.judged_end_time, 1964.0);
    close(at.judged_end.x as f64, 269.92);
    close(at.judged_end.y as f64, 0.0);
}

#[test]
fn judged_end_on_a_shorter_than_72_ms_slider_is_still_36_ms_before_the_end() {
    // 14 px at 0.28 px/ms: 50 ms, from 3000 to 3050. The judge takes the tail from end - 36 = 3014
    // (no midpoint clamp), 14 ms in: 14 * 0.28 = 3.92 px along.
    let (_m, s) = slider("100,200,3000,2,0,L|114:200,1,14");
    close(s.duration(), 50.0);
    let at = slider_dev::at(&s, CS5_RADIUS, false, 3000.0);
    close(at.judged_end_time, 3014.0);
    close(at.judged_end.x as f64, 3.92);
    close(at.judged_end.y as f64, 0.0);
}

#[test]
fn tick_and_repeat_positions() {
    let (_m, s) = slider("100,100,1000,2,0,L|380:100,1,280");
    let ticks: Vec<(f64, f32, f32)> = s.nested.iter().filter(|n| n.kind == NestedKind::Tick).map(|n| (n.start_time, n.position.x, n.position.y)).collect();
    assert_eq!(ticks.len(), 1);
    close(ticks[0].0, 1500.0);
    assert_eq!((ticks[0].1, ticks[0].2), (240.0, 100.0));

    // Two spans: tick, repeat at the far end, tick on the way back, tail at the head end.
    let (_m, s) = slider("100,100,5000,2,0,L|380:100,2,280");
    close(s.duration(), 2000.0);
    let seen: Vec<(NestedKind, f64, f32, f32)> = s.nested.iter().map(|n| (n.kind, n.start_time, n.position.x, n.position.y)).collect();
    let want = [
        (NestedKind::Head, 5000.0, 100.0, 100.0),
        (NestedKind::Tick, 5500.0, 240.0, 100.0),
        (NestedKind::Repeat, 6000.0, 380.0, 100.0),
        (NestedKind::Tick, 6500.0, 240.0, 100.0),
        (NestedKind::Tail, 7000.0, 100.0, 100.0),
    ];
    assert_eq!(seen.len(), want.len());
    for (got, w) in seen.iter().zip(want) {
        assert_eq!(got.0, w.0);
        close(got.1, w.1);
        assert_eq!((got.2, got.3), (w.2, w.3));
    }
    // The judged end is on the final (reversed) span, 36 ms before the tail: 6964 ms, 10.08 px from the head.
    let at = slider_dev::at(&s, CS5_RADIUS, false, 5000.0);
    close(at.judged_end_time, 6964.0);
    close(at.judged_end.x as f64, 10.08);
    close(at.judged_end.y as f64, 0.0);
}

fn find(tree: &osu_ui::Tree, id: osu_ui::NodeId, type_name: &str, out: &mut Vec<osu_ui::NodeId>) {
    if tree.node(id).type_name == Some(type_name) {
        out.push(id);
    }
    for c in tree.node(id).children.clone() {
        find(tree, c, type_name, out);
    }
}

fn capture(dev: bool) -> osu_lazer::playfield::capture::Capture {
    use osu_lazer::playfield::capture::Capture;
    let text = "osu file format v14\n\n[General]\nAudioFilename: a.mp3\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:5\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n100,100,1000,2,0,L|380:100,1,280\n";
    let mut cap = Capture::from_parts("slider_dev", text.as_bytes(), Vec::new(), 1920, 1080, osu_lazer::argon::SkinKind::Argon, "");
    if dev {
        cap.playfield.set_slider_dev(&mut cap.tree, true);
    }
    cap
}

#[test]
fn dev_pieces_exist_only_when_on_and_sit_at_the_headless_positions() {
    if !osu_lazer::playfield::capture::assets().join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!("the lazer assets are missing");
        return;
    }
    let mut off = capture(false);
    off.advance_to(1250.0);
    let mut found = Vec::new();
    find(&off.tree, off.tree.root(), "SliderDevOverlay", &mut found);
    assert!(found.is_empty(), "no dev overlay while the setting is off");

    let mut on = capture(true);
    on.advance_to(1250.0);
    let mut rings = Vec::new();
    find(&on.tree, on.tree.root(), "SliderDevRing", &mut rings);
    assert_eq!(rings.len(), 1, "one ring for the one visible slider at 1250 ms");
    let ring = on.tree.node(rings[0]);
    // Not tracking (no input): the plain radius, diameter 2 * 32.01312. The capture's pass at the
    // requested 1250 ms is at 1252.0000863 ms, so the ball is (252.0000863 / 1000 * 280, 0) relative.
    close(f64::from(ring.size.x), 2.0 * CS5_RADIUS);
    close(f64::from(ring.size.y), 2.0 * CS5_RADIUS);
    close(f64::from(ring.position.x), 70.5600242);
    close(f64::from(ring.position.y), 0.0);

    let mut balls = Vec::new();
    find(&on.tree, on.tree.root(), "SliderDevBall", &mut balls);
    assert_eq!(balls.len(), 1);
    close(f64::from(on.tree.node(balls[0]).position.x), 70.5600242);
    close(f64::from(on.tree.node(balls[0]).position.y), 0.0);

    let mut ends = Vec::new();
    find(&on.tree, on.tree.root(), "SliderDevEnd", &mut ends);
    assert_eq!(ends.len(), 1);
    let e = on.tree.node(ends[0]).position;
    close(f64::from(e.x), 269.92);
    close(f64::from(e.y), 0.0);

    let mut ticks = Vec::new();
    find(&on.tree, on.tree.root(), "SliderDevTick", &mut ticks);
    assert_eq!(ticks.len(), 1);
    assert_eq!((on.tree.node(ticks[0]).position.x, on.tree.node(ticks[0]).position.y), (140.0, 0.0));

    // Turning it off removes the pieces from the live slider.
    on.playfield.set_slider_dev(&mut on.tree, false);
    let mut rings = Vec::new();
    find(&on.tree, on.tree.root(), "SliderDevRing", &mut rings);
    assert!(rings.is_empty(), "no ring after turning the setting off");
}
