use osu_core::{Mods, load_playable};
use osu_judge::{golden::parse_frames, run_replay};
use std::{fs, hint::black_box, path::PathBuf, sync::Arc, time::Instant};

fn main() {
    let mode = std::env::args().nth(1).unwrap();
    let data = PathBuf::from(std::env::args_os().nth(2).unwrap());
    let mut cases = Vec::new();
    for name in [
        "long_hard",
        "stacks",
        "repeat_sliders",
        "spinner_heavy",
        "catmull",
    ] {
        if mode != "check" && (mode == "train") != (name == "long_hard") {
            continue;
        }
        let bytes = fs::read(data.join(format!("maps/{name}.osu"))).unwrap();
        let raw = fs::read(data.join(format!("golden/{name}.NM.autoplay.json"))).unwrap();
        let frames = parse_frames(&serde_json::from_slice(&raw).unwrap()).unwrap();
        let map = Arc::new(load_playable(&bytes, &Mods::none()).unwrap());
        let result = run_replay(map.clone(), &frames.frames);
        assert!(result.finished && !result.judgements.is_empty());
        if mode == "check" {
            println!("{name} {result:?}");
        }
        cases.push((map, frames.frames));
    }
    if mode != "check" {
        let start = Instant::now();
        for _ in 0..4 {
            for (map, frames) in &cases {
                black_box(run_replay(map.clone(), frames));
            }
        }
        println!("{}", start.elapsed().as_secs_f64() * 250.0);
    }
}
