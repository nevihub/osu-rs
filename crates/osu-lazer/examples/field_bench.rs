//! Timing harness for the swarm playfield-spike task: plays a dense reference map through the headless `Capture`
//! autoplay on the oracle's 4 ms step clock and times each pass's field update (`set_clock`..`begin_frame` and
//! `finish_frame`, the parts `osu-app`'s `field_update` diagnostic covers), splitting the passes that created hit
//! objects (tree node count grew) from the rest. No GPU or sound.
//!
//! Run: `cargo run --profile fasttest -p osu-lazer --example field_bench -- --map long_hard [--skin legacy --skin-dir <folder>]`
//! `--skin-dir` is a folder under `.assets/stable-skins` (its `skin.ini` name is used, on top of the classic skin).

use osu_lazer::argon::SkinKind;
use osu_lazer::playfield::capture::{root, set_user_skin_dir, Capture};
use std::time::Instant;

fn pct(v: &mut [f64], p: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(|a, b| a.total_cmp(b));
    v[((v.len() as f64 * p) as usize).min(v.len() - 1)]
}

fn report(name: &str, v: &mut [f64]) {
    if v.is_empty() {
        println!("  {name:<28} (no passes)");
        return;
    }
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    let max = v.iter().cloned().fold(0.0, f64::max);
    println!("  {name:<28} n={:<7} mean {:8.1}  p50 {:8.1}  p99 {:8.1}  p99.9 {:8.1}  max {:8.1} us", v.len(), mean, pct(v, 0.50), pct(v, 0.99), pct(v, 0.999), max);
}

fn main() {
    let mut map = "long_hard".to_string();
    let mut skin = SkinKind::Argon;
    let mut skin_dir: Option<String> = None;
    let mut to_ms: Option<f64> = None;
    let mut repeat = 1u32;
    let mut warm = false;
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "--map" => map = args.next().expect("--map <name>"),
            "--skin" => {
                skin = match args.next().expect("--skin argon|legacy").as_str() {
                    "legacy" => SkinKind::Legacy,
                    _ => SkinKind::Argon,
                }
            }
            "--skin-dir" => skin_dir = Some(args.next().expect("--skin-dir <folder>")),
            "--to" => to_ms = Some(args.next().expect("--to <ms>").parse().expect("ms")),
            "--repeat" => repeat = args.next().expect("--repeat <n>").parse().expect("n"),
            "--warm" => warm = true,
            other => panic!("unknown arg {other}"),
        }
    }
    if let Some(d) = &skin_dir {
        set_user_skin_dir(Some(root().join(".assets/stable-skins").join(d)));
    }
    let mut begin_all = Vec::new();
    let mut begin_grow = Vec::new();
    let mut begin_still = Vec::new();
    let mut field_all = Vec::new();
    let mut field_grow = Vec::new();
    let mut field_still = Vec::new();
    let mut growth_nodes = Vec::new();
    let mut begin_burst = Vec::new();
    let mut slowest: Vec<(f64, f64, usize)> = Vec::new(); // (begin us, gameplay time, nodes grown)
    let mut passes = 0u64;
    let mut end_time = 0.0;
    for _rep in 0..repeat {
    let mut cap = Capture::with_skin(&map, 1920, 1080, skin);
    if warm {
        // warm the glyph caches the way a load-time warmup in `Playfield::new` would
        let t = Instant::now();
        if let Some(f) = cap.tree.fonts_mut() {
            for name in ["Torus-Bold", "Torus-SemiBold", "Venera-Bold", "Venera-Black", "Torus-Regular"] {
                for ch in '0'..='9' {
                    let _ = f.get(name, ch);
                }
                for ch in 'a'..='z' {
                    let _ = f.get(name, ch);
                }
                for ch in 'A'..='Z' {
                    let _ = f.get(name, ch);
                }
            }
        }
        println!("warm took {} us", t.elapsed().as_micros());
    }
    end_time = cap.playfield.objects().last().map(|o| o.end_time).unwrap_or(0.0);
    // warmup: skip the first 50 passes of each repeat (font/texture laziness) from the stats
    let mut rep_passes = 0u64;
    loop {
        let t0 = Instant::now();
        let pass = cap.driver.next().expect("ReplayPasses is endless");
        let from = cap.out.len();
        cap.judge.update(pass.time, osu_core::Vec2::new(pass.input.x, pass.input.y), pass.input.left, pass.input.right, &mut cap.out);
        let nodes_before = cap.tree.node_count();
        cap.playfield.set_clock(&mut cap.tree, pass.time);
        let break_time = cap.breaks.update(pass.time, cap.judge.all_judged());
        cap.playfield.set_break_time(break_time);
        cap.playfield.set_input(&mut cap.tree, pass.input.x, pass.input.y, pass.input.left, pass.input.right);
        cap.advance_trail_clock(pass.reference);
        let t1 = Instant::now();
        cap.playfield.begin_frame(&mut cap.tree, &cap.judge, &cap.out[from..]);
        cap.passes += 1;
        let t2 = Instant::now();
        let grown = cap.tree.node_count().saturating_sub(nodes_before);
        // `Capture::pass`: a host frame ends when the pass time reaches its reference (the first pass always ends one)
        if cap.passes == 1 || pass.time == pass.reference {
            cap.playfield.finish_frame(&mut cap.tree);
        }
        let t3 = Instant::now();
        let _ = t0;
        passes += 1;
        rep_passes += 1;
        if rep_passes > 50 {
            let us = |a: Instant, b: Instant| b.duration_since(a).as_secs_f64() * 1e6;
            let (begin, field) = (us(t1, t2), us(t1, t3));
            begin_all.push(begin);
            field_all.push(field);
            slowest.push((begin, pass.time, grown));
            if begin > 500.0 {
                println!("  spike {begin:.1} us at {:.0} ms: nodes_before={nodes_before} grown={grown}", pass.time);
            }
            if grown > 0 {
                begin_grow.push(begin);
                field_grow.push(field);
                growth_nodes.push(grown as f64);
                if grown >= 60 {
                    begin_burst.push(begin);
                }
            } else {
                begin_still.push(begin);
                field_still.push(field);
            }
        }
        if pass.time > end_time + 2000.0 || to_ms.is_some_and(|to| pass.time >= to) {
            break;
        }
    }
    } // repeat
    println!("field_bench map={map} skin={skin:?} passes={passes} end={end_time:.0} ms");
    report("begin_frame all", &mut begin_all);
    report("begin_frame created", &mut begin_grow);
    report("begin_frame still", &mut begin_still);
    report("field (begin+finish) all", &mut field_all);
    report("field created", &mut field_grow);
    report("field still", &mut field_still);
    report("begin_frame burst>=60 nodes", &mut begin_burst);
    slowest.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (us, t, g) in slowest.iter().take(8) {
        println!("  slowest begin {us:8.1} us at {t:.0} ms (grew {g} nodes)");
    }
    if !growth_nodes.is_empty() {
        let mean = growth_nodes.iter().sum::<f64>() / growth_nodes.len() as f64;
        println!("  creation passes: {} ({:.1} nodes each on average)", growth_nodes.len(), mean);
    }
}
