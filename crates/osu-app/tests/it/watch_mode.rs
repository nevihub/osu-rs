//! Watch mode shows an all-perfect play: the numbers the HUD reads must add up on real maps.

use osu_app::input::{HitErrorMark, Judging, WatchMode};
use osu_app::playfield::Playfield;
use osu_app::skin::Judgement;
use osu_core::{load_playable, HitObjectKind, Mods};
use std::path::PathBuf;

fn map(name: &str) -> osu_core::PlayableBeatmap {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reference/maps").join(name);
    let bytes = std::fs::read(&p).unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()));
    load_playable(&bytes, &Mods::from_codes("NM").unwrap()).unwrap()
}

#[test]
fn all_perfect_run_ends_at_a_full_score() {
    for name in ["long_hard.osu", "repeat_sliders.osu", "spinner_heavy.osu"] {
        let m = map(name);
        let judge = WatchMode::new(&m);
        let end = m.objects.iter().map(|o| o.end_time).fold(0.0, f64::max);
        let s = judge.stats(end + 1.0);
        let expect: u32 = m
            .objects
            .iter()
            .map(|o| match &o.kind {
                HitObjectKind::Slider(sl) => sl.nested.len() as u32,
                _ => 1,
            })
            .sum();
        assert_eq!(s.combo, expect, "{name}: every circle, head, tick, repeat, tail and spinner counts");
        assert_eq!(s.accuracy, 1.0);
        let before = judge.stats(m.objects[0].start_time - 1.0);
        assert_eq!(before.combo, 0);
    }
}

#[test]
fn every_object_has_a_great_result_at_its_main_hit() {
    let m = map("long_hard.osu");
    let judge = WatchMode::new(&m);
    for (i, o) in m.objects.iter().enumerate() {
        let r = judge.result(i).expect("a result");
        assert_eq!(r.kind, Judgement::Great);
        // A slider's result is its head's; a spinner's comes at its end.
        let expect = if o.is_spinner() { o.end_time } else { o.start_time };
        assert_eq!(r.time_ms, expect);
    }
    assert!(judge.result(m.objects.len()).is_none());
}

#[test]
fn hit_errors_list_the_hits_of_the_window_oldest_first() {
    let m = map("long_hard.osu");
    let judge = WatchMode::new(&m);
    let t = m.objects[20].start_time + 5.0;
    let mut out: Vec<HitErrorMark> = Vec::new();
    judge.hit_errors(t, 2000.0, &mut out);
    assert!(!out.is_empty());
    assert!(out.windows(2).all(|w| w[0].time_ms <= w[1].time_ms));
    assert!(out.iter().all(|h| h.time_ms <= t && h.time_ms >= t - 2000.0 && h.error_ms == 0.0));
}

#[test]
fn playfield_exposes_the_map_bounds_for_the_hud() {
    let pf = Playfield::new(map("long_hard.osu"));
    assert!(pf.first_hit_ms() > 0.0 && pf.end_ms() > pf.first_hit_ms());
    let w = pf.hit_windows().expect("circles have hit windows");
    assert!(w.great < w.ok && w.ok < w.meh);
}
