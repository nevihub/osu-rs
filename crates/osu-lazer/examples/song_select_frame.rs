//! Speed of song select's carousel with its real drawables (panels, scroll bar) on the synthetic 82k-difficulty library
//! (docs/LAZER-PORT.md: scroll frame p99 <= 2 ms, search keystroke <= 2 ms). One frame is the view's update plus the tree's update
//! (what the app runs per frame, without drawing).
//!
//! cargo run --release -p osu-lazer --example song_select_frame

use osu_lazer::song_select::criteria::FilterCriteria;
use osu_lazer::song_select::slice::{SliceConfig, SongSelectSlice};
use osu_lazer::song_select::synthetic::synthetic_library;
use std::path::PathBuf;
use std::time::Instant;

fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p) as usize]
}

fn main() {
    let sets = synthetic_library(20_500, 4);
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: Vec::new(), assets: PathBuf::from(".assets/lazer"), sets, select: Some((10_000, 0)), script: serde_json::Value::Null };
    let t0 = Instant::now();
    let mut s = SongSelectSlice::new(cfg);
    println!("load (index, first filter, tree): {:.0} ms", t0.elapsed().as_secs_f64() * 1e3);

    let mut t = 0.0;
    let frame = |s: &mut SongSelectSlice, t: &mut f64| -> f64 {
        *t += 16.0;
        let a = Instant::now();
        s.step(*t);
        a.elapsed().as_secs_f64() * 1e3
    };
    // settle: the selection scrolls into view
    for _ in 0..200 {
        frame(&mut s, &mut t);
    }
    println!("panels alive after settling: {}", s.screen.view.panel_count());

    // wheel scrolling: a notch every third frame, 600 frames
    let mut times = Vec::new();
    for i in 0..600 {
        if i % 3 == 0 {
            s.screen.model.on_scroll(-1.0);
        }
        times.push(frame(&mut s, &mut t));
    }
    println!("scroll frame ({} frames, {} panels): p50 {:.3} ms, p99 {:.3} ms, max {:.3} ms", times.len(), s.screen.view.panel_count(), pct(&mut times.clone(), 0.5), pct(&mut times.clone(), 0.99), times.iter().cloned().fold(0.0, f64::max));

    // typing "moonlight dream": the filter pass and the frame that shows its result
    let text = "moonlight dream";
    let mut keys = vec![f64::MAX; text.len()];
    for _ in 0..5 {
        s.screen.model.clear_search_cache();
        let mut cr = FilterCriteria::new();
        cr.apply_queries("");
        s.screen.model.filter(cr);
        for _ in 0..30 {
            frame(&mut s, &mut t);
        }
        for n in 1..=text.len() {
            let mut cr = FilterCriteria::new();
            cr.apply_queries(&text[..n]);
            let a = Instant::now();
            s.screen.model.filter(cr);
            let fr = frame(&mut s, &mut t);
            let ms = a.elapsed().as_secs_f64() * 1e3;
            if n <= 3 && std::env::var("SPLIT").is_ok() { println!("key {n}: filter+frame {ms:.3} ms, frame {fr:.3} ms"); }
            keys[n - 1] = keys[n - 1].min(ms);
            for _ in 0..20 {
                frame(&mut s, &mut t);
            }
        }
    }
    let mut sorted = keys.clone();
    println!("search keystroke (filter + the frame that shows it, best of 5): median {:.3} ms, worst {:.3} ms; per key {:?}", pct(&mut sorted, 0.5), keys.iter().cloned().fold(0.0, f64::max), keys.iter().map(|k| (k * 1000.0).round() / 1000.0).collect::<Vec<_>>());
}
