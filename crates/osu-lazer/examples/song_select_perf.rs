//! Speed of song select's carousel model on a synthetic 82k-difficulty library (docs/LAZER-PORT.md: search keystroke <= 2 ms, scroll
//! frame p99 <= 2 ms). Headless: the model only (filter, sort, Y positions, selection, display range); drawables are measured by
//! `song_select_frame`.
//!
//! cargo run --release -p osu-lazer --example song_select_perf

use osu_lazer::song_select::carousel::*;
use osu_lazer::song_select::criteria::*;
use osu_lazer::song_select::synthetic::synthetic_library;
use std::time::Instant;

fn pct(v: &mut [f64], p: f64) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    v[((v.len() as f64 - 1.0) * p) as usize]
}

fn main() {
    let sets = synthetic_library(20_500, 4);
    let diffs: usize = sets.iter().map(|s| s.difficulties.len()).sum();
    let t = Instant::now();
    let mut c = Carousel::new(sets);
    println!("index of {} sets / {diffs} difficulties: {:.1} ms", c.sets.len(), t.elapsed().as_secs_f64() * 1e3);
    c.set_geometry(1000.0, 190.0, 60.0);

    let t = Instant::now();
    c.filter(FilterCriteria::new());
    println!("first filter (sort + items): {:.1} ms, {} items", t.elapsed().as_secs_f64() * 1e3, c.items.len());
    c.set_current_beatmap(Some((10_000, 0)));
    c.update(16.0);

    // typing "moonlight dream": every keystroke is a new filter pass (best of 7 runs of the whole sequence, the cache emptied before each)
    let text = "moonlight dream";
    let mut best = vec![f64::MAX; text.len()];
    for _ in 0..7 {
        c.clear_search_cache();
        for n in 1..=text.len() {
            let mut cr = FilterCriteria::new();
            cr.apply_queries(&text[..n]);
            let t = Instant::now();
            c.filter(cr);
            best[n - 1] = best[n - 1].min(t.elapsed().as_secs_f64() * 1e3);
            c.take_events();
        }
    }
    println!("search keystrokes of '{text}' (last: {} beatmaps), ms: {}", c.matched_beatmaps, best.iter().map(|v| format!("{v:.2}")).collect::<Vec<_>>().join(" "));
    println!("  median {:.2} ms, max {:.2} ms", pct(&mut best.clone(), 0.5), pct(&mut best, 1.0));
    println!("single queries, cold term cache (best of 7):");
    for q in ["d", "do", "a", "e", "ra", "mapper12", "stars>3 ar>5 lost", "\"dream\"", "lost [hard]"] {
        let mut e = f64::MAX;
        let mut n = 0;
        for _ in 0..7 {
            c.clear_search_cache();
            let mut cr = FilterCriteria::new();
            cr.apply_queries(q);
            let t = Instant::now();
            c.filter(cr);
            e = e.min(t.elapsed().as_secs_f64() * 1e3);
            n = c.matched_beatmaps;
        }
        println!("  {q:>20}: {e:.2} ms ({n} beatmaps)");
    }
    c.filter(FilterCriteria::new());
    c.set_current_beatmap(Some((10_000, 0)));
    c.update(16.0);

    // scroll frames: wheel steps, then settle; each frame = update + display range
    let mut frame = Vec::new();
    for i in 0..3000 {
        if i % 10 == 0 {
            c.on_scroll(if (i / 300) % 2 == 0 { -1.0 } else { 1.0 });
        }
        let t = Instant::now();
        c.update(1.0);
        if let Some(Some((a, b))) = c.take_display_range() {
            std::hint::black_box((a, b));
        }
        frame.push(t.elapsed().as_secs_f64() * 1e3);
    }
    println!("scroll frame (update + display range, 3000 frames): p50 {:.4} ms, p99 {:.4} ms, max {:.4} ms", pct(&mut frame.clone(), 0.5), pct(&mut frame.clone(), 0.99), pct(&mut frame, 1.0));

    // a selection change (keyboard Down onto a difficulty) re-lays out every item
    let mut sel = Vec::new();
    for i in 0..200 {
        c.on_action(if i % 2 == 0 { Action::ActivateNextSet } else { Action::SelectNext });
        for e in c.take_events() {
            if let Event::RequestSelection(s, d, g) = e {
                let t = Instant::now();
                c.apply_request_selection(s, d, g);
                c.update(1.0);
                sel.push(t.elapsed().as_secs_f64() * 1e3);
            }
        }
    }
    println!("selection change (expand set, relayout {} items): median {:.3} ms, max {:.3} ms ({} samples)", c.items.len(), pct(&mut sel.clone(), 0.5), pct(&mut sel, 1.0), 200);
}
