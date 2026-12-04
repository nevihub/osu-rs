//! Debug tool: `trace <map.osu> <frames.json> <object index> [from_ms to_ms]`.
//! Prints, for every pass of the replay while the object is alive (or between the given times), the replay input
//! and what the judge knows about the object.

use std::sync::Arc;

use osu_core::{load_playable, HitObjectKind, Mods};
use osu_judge::golden::parse_frames;
use osu_judge::run_replay_observed;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let map_bytes = std::fs::read(&args[0]).unwrap();
    let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&args[1]).unwrap()).unwrap();
    let frames = parse_frames(&doc).unwrap();
    let index: usize = args[2].parse().unwrap();
    let mods = Mods::from_codes(&frames.mods).unwrap();
    let map = Arc::new(load_playable(&map_bytes, &mods).unwrap());
    let o = map.objects[index].clone();
    let (from, to) = if args.len() >= 5 { (args[3].parse().unwrap(), args[4].parse().unwrap()) } else { (o.start_time - 50.0, o.end_time + 50.0) };

    println!("object {index}: start {} end {} pos {:?} radius {}", o.start_time, o.end_time, o.stacked_position(), o.radius());

    if let HitObjectKind::Slider(s) = &o.kind {
        for (k, n) in s.nested.iter().enumerate() {
            println!("  nested {k} {:?} at {}", n.kind, n.start_time);
        }
    }

    let stacked = o.stacked_position();
    run_replay_observed(Arc::clone(&map), &frames.frames, &mut |f, judge| {
        if f.time < from || f.time > to {
            return;
        }

        let mut line = format!("t {:>11.3} cursor ({:>8.3},{:>8.3}) L{} R{}", f.time, f.x, f.y, f.left as u8, f.right as u8);

        match &o.kind {
            HitObjectKind::Slider(s) => {
                let p = s.curve_position_at(((f.time - s.start_time) / s.duration()).clamp(0.0, 1.0));
                let ball = stacked + p;
                let d = ((f.x - ball.x).powi(2) + (f.y - ball.y).powi(2)).sqrt();
                line += &format!(" ball ({:>8.3},{:>8.3}) dist {:>7.3} tracking {:?}", ball.x, ball.y, d, judge.slider_tracking(index));
                let res: Vec<String> = (0..s.nested.len()).map(|k| judge.slider_nested_result(index, k).map_or("-".to_string(), |(r, _)| r.name().to_string())).collect();
                line += &format!(" nested {:?} own {:?}", res, judge.object_result(index).map(|r| r.0));
            }
            HitObjectKind::Spinner(_) => {
                line += &format!(" {:?} own {:?}", judge.spinner_view(index), judge.object_result(index).map(|r| r.0));
            }
            HitObjectKind::Circle => {
                let d = ((f.x - stacked.x).powi(2) + (f.y - stacked.y).powi(2)).sqrt();
                line += &format!(" dist {d:.3} own {:?}", judge.object_result(index).map(|r| (r.0, r.1)));
            }
        }

        println!("{line}");
    });
}
