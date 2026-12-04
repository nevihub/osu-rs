//! `cargo run -p osu-judge --example judge_replay -- <map.osu> <frames.json> [--mods HR+DT] [--list]`
//!
//! Plays a replay (an `autoplay` or `frames` golden file) through the judge and prints a summary: counts per result,
//! combo, max combo, accuracy, total score, health and the moment health would have run out. `--list` also prints every judgement.

use std::sync::Arc;

use osu_core::{load_playable, Mods};
use osu_judge::golden::parse_frames;
use osu_judge::{run_replay, HitResult};

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();

    let list = args.iter().position(|a| a == "--list").map(|p| args.remove(p)).is_some();
    let mods_arg = args.iter().position(|a| a == "--mods").map(|p| {
        args.remove(p);
        args.remove(p)
    });

    if args.len() != 2 {
        eprintln!("usage: judge_replay <map.osu> <frames.json> [--mods HR+DT] [--list]");
        std::process::exit(2);
    }

    let map_bytes = std::fs::read(&args[0]).unwrap_or_else(|e| panic!("cannot read {}: {e}", args[0]));
    let doc: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&args[1]).unwrap_or_else(|e| panic!("cannot read {}: {e}", args[1]))).unwrap();
    let frames = parse_frames(&doc).unwrap_or_else(|e| panic!("{}: {e}", args[1]));

    let mods_text = mods_arg.unwrap_or_else(|| frames.mods.clone());
    let mods = Mods::from_codes(&mods_text).unwrap_or_else(|e| panic!("mods {mods_text:?}: {e:?}"));
    let map = Arc::new(load_playable(&map_bytes, &mods).unwrap_or_else(|e| panic!("{}: {e:?}", args[0])));

    let started = std::time::Instant::now();
    let outcome = run_replay(map, &frames.frames);
    let took = started.elapsed();

    if list {
        for j in &outcome.judgements {
            println!(
                "object {:>4} {:<12} time {:>12.3} offset {:>9.3} {:?} (max {:?}) score {} combo {} health {:.4}",
                j.index,
                j.nested.map_or("-", |n| n.name()),
                j.time,
                j.time_offset,
                j.result,
                j.max_result,
                j.total_score,
                j.combo,
                j.health
            );
        }
    }

    println!("mods {mods_text}, profile {}, {} frames, {} judgements ({:.1} ms)", frames.profile, frames.frames.len(), outcome.judgements.len(), took.as_secs_f64() * 1000.0);

    for r in HitResult::ALL {
        let n = outcome.score.count(r);
        if n > 0 {
            println!("  {:<14} {n}", r.name());
        }
    }

    println!("combo {}, max combo {}, accuracy {:.6}", outcome.score.combo, outcome.score.max_combo, outcome.score.accuracy());
    println!("total score {} (a perfect play: {}), health {:.4}", outcome.score.total_score(), outcome.score.setup().maximum_total_score, outcome.health);

    match outcome.would_fail {
        Some(f) => println!("health reached the fail condition at {:.0} ms, judgement {}", f.time, f.judgement),
        None => println!("health never reached the fail condition"),
    }

    if !outcome.finished {
        println!("WARNING: some objects were never judged");
    }
}
