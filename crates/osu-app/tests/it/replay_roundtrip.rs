//! A play's input, saved as a `.osr` and played back, gives the judgements of the play.
//!
//! A golden replay's passes drive `PlayMode` as a live play would (`PlayMode` keeps the input as replay frames). Those frames are written the
//! way the score saver writes them (`replays::osr_of`), read back, and judged by lazer's frame-stability replay judge (`run_replay`, the judge
//! the replay player uses): its hit events are the live play's, with the little difference lazer's own 60 Hz recording makes (a result that
//! changes at most for one object in two hundred, and no offset more than one recorded frame apart).

use osu_app::input::{InputFrame, Judging};
use osu_app::play::PlayMode;
use osu_core::{load_playable, Mods};
use osu_judge::golden::{parse_frames, parse_judge};
use osu_judge::{hit_events, run_replay};
use osu_replay::{early_version_offset, Osr};
use std::sync::Arc;
use crate::common::{read_json, root};

fn input_of(f: &osu_judge::ReplayFrame) -> InputFrame {
    InputFrame { cursor: [f.x, f.y], mouse_seen: true, z: f.left, x: f.right, mouse_left: false, mouse_right: false }
}

fn record(md5: &str, mods: &[&str], rate: f64) -> osu_app::scores::ScoreRecord {
    osu_app::scores::ScoreRecord {
        md5: md5.into(),
        set_id: None,
        title: "t".into(),
        difficulty: "d".into(),
        date_ms: 1_796_364_000_000,
        score: 0,
        accuracy: 1.0,
        max_combo: 0,
        great: 0,
        ok: 0,
        meh: 0,
        miss: 0,
        tick_hit: 0,
        tick_miss: 0,
        tail_hit: 0,
        tail_miss: 0,
        max_basic: 0,
        max_tick: 0,
        max_tail: 0,
        mods: mods.iter().map(|m| m.to_string()).collect(),
        mod_specs: Vec::new(),
        rate,
        offset_fixed_ms: 0.0,
        offset_beatmap_ms: 0.0,
        offset_extra_ms: 0.0,
        passed: true,
        rank: "A".into(),
        unstable_rate: None,
        hit_errors: Vec::new(),
        hit_results: Vec::new(),
        spinner: Default::default(),
    }
}

fn check(map_name: &str, mods: &str, profile: &str) {
    let golden = root().join("reference/golden");
    let judge = parse_judge(&read_json(&golden.join(format!("{map_name}.{mods}.{profile}.judge.json")))).unwrap();
    let frames = parse_frames(&read_json(&golden.join(format!("{map_name}.{mods}.{profile}.frames.json")))).unwrap().frames;
    let bytes = std::fs::read(root().join("reference/maps").join(format!("{map_name}.osu"))).unwrap();
    let map = Arc::new(load_playable(&bytes, &Mods::from_codes(&judge.mods).unwrap()).unwrap());
    let name = format!("{map_name}.{mods}.{profile}");

    // the live play
    let mut play = PlayMode::new(Arc::clone(&map));
    // a host that polls the mouse every millisecond: the replay's cursor (linear between its frames) and its buttons (held from the last frame)
    let (first, last) = (frames[0].time.ceil() as i64, frames.last().unwrap().time.floor() as i64);
    let mut k = 0;
    for t in first..=last {
        let t = t as f64;
        while k + 1 < frames.len() && frames[k + 1].time <= t {
            k += 1;
        }
        let (a, b) = (frames[k], frames[(k + 1).min(frames.len() - 1)]);
        let u = if b.time > a.time { ((t - a.time) / (b.time - a.time)).clamp(0.0, 1.0) as f32 } else { 0.0 };
        let sample = osu_judge::ReplayFrame { time: t, x: a.x + (b.x - a.x) * u, y: a.y + (b.y - a.y) * u, left: a.left, right: a.right };
        play.frame(t, &input_of(&sample));
    }
    let live = play.snapshot().expect("a summary").hit_events;
    let recorded = play.recorded_frames().expect("a live play records its input");
    assert!(!recorded.is_empty() && recorded.len() > 1, "{name}: {} frames", recorded.len());

    // the file
    let rec = record(&"b".repeat(32), if mods == "NM" { &[] } else { &["EZ"] }, 1.0);
    let osr = osu_app::replays::osr_of(&rec, &recorded, map.format_version);
    let osr = Osr::decode(&osr.encode().unwrap()).unwrap();
    let again = osr.frames(early_version_offset(map.format_version));
    assert_eq!(again.len(), recorded.len(), "{name}: frame count after the file");

    // played back
    let outcome = run_replay(Arc::clone(&map), &again);
    let replayed = hit_events(&map, &outcome.judgements);
    assert_eq!(replayed.len(), live.len(), "{name}: hit event count");
    // lazer records 60 frames a second, so a replay is not the live play to the last digit (a pass of the replay lands on a frame, a live
    // pass on a host frame): the results are the play's and every offset is within one recorded frame
    let (mut other_result, mut worst) = (0, 0.0f64);
    for (i, (r, l)) in replayed.iter().zip(live.iter()).enumerate() {
        if r.result != l.result {
            other_result += 1;
            eprintln!("{name}: hit event {i}: {:?} replayed, {:?} live (offsets {:.1} / {:.1})", r.result, l.result, r.time_offset, l.time_offset);
        }
        if r.result == l.result {
            worst = worst.max((r.time_offset - l.time_offset).abs());
        }
    }
    assert!(worst <= 1000.0 / 60.0 + 1e-6, "{name}: an offset is {worst:.2} ms off");
    assert!(other_result * 200 <= live.len(), "{name}: {other_result} of {} results differ", live.len());
    println!("{name}: {} frames -> {} saved frames -> {} hit events, {other_result} with another result, worst offset {worst:.2} ms", frames.len(), recorded.len(), live.len());
}

#[test]
fn a_saved_replay_judges_as_the_play_did() {
    check("catmull", "NM", "mixed");
    check("repeat_sliders", "EZ", "mixed");
    check("old_v5", "NM", "mixed");
}
