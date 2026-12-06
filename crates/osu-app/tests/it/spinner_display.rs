//! The spinner's bonus counter and rpm number follow the judge: the bonus shown is what the judge's own bonus
//! ticks earned, and the rate is the one lazer's `SpinnerSpmCalculator` reads from the judged rotation.

use osu_app::autoplay;
use osu_app::input::{Judging, SpinnerLook};
use osu_app::offscreen::Replay;
use osu_app::play::PlayMode;
use osu_core::{load_playable, HitObjectKind, Mods};
use osu_judge::HitResult;
use std::path::PathBuf;
use std::sync::Arc;

fn map(name: &str, mods: &str) -> Arc<osu_core::PlayableBeatmap> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../reference/maps").join(name);
    let bytes = std::fs::read(&p).unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()));
    Arc::new(load_playable(&bytes, &Mods::from_codes(mods).unwrap()).unwrap())
}

/// The bonus score the judge's bonus ticks of spinner `i` have earned so far, and how many bonus ticks there are.
fn judged_bonus(play: &PlayMode, m: &osu_core::PlayableBeatmap, i: usize) -> (i32, usize) {
    let HitObjectKind::Spinner(sp) = &m.objects[i].kind else { unreachable!() };
    let mut score = 0;
    let mut total = 0;
    for (k, t) in sp.ticks.iter().enumerate() {
        if !t.bonus {
            continue;
        }
        total += 1;
        if let Some((HitResult::LargeBonus, _)) = play.judge().spinner_tick_result(i, k) {
            score += HitResult::LargeBonus.base_score() as i32;
        }
    }
    (score, total)
}

/// Plays lazer's auto player through `PlayMode` and checks, at every frame, the display numbers against the judge.
fn check(name: &str, mods: &str) {
    let m = map(name, mods);
    let spinners: Vec<usize> = (0..m.objects.len()).filter(|&i| m.objects[i].is_spinner()).collect();
    assert!(!spinners.is_empty());
    let mut play = PlayMode::new(Arc::clone(&m));
    let mut replay: Replay = autoplay::replay(&m);
    let end = m.objects.iter().map(|o| o.end_time).fold(0.0, f64::max) + 500.0;
    let mut max_seen = vec![0; m.objects.len()];
    let mut frames = 0;
    let mut spm_mid = Vec::new();
    let mut t = m.objects[spinners[0]].start_time - 1000.0;
    // Feed every pass the replay makes, then look at each frame time (the look is what the painter reads).
    while t <= end {
        while let Some(f) = replay.take_until(t) {
            play.frame(f.time, &Replay::input_of(&f));
        }
        for &i in &spinners {
            let look: SpinnerLook = play.spinner(i).expect("a spinner look");
            let (judged, _) = judged_bonus(&play, &m, i);
            let shown = look.bonus.map_or(0, |b| b.score);
            assert_eq!(shown, judged, "{name} spinner {i} at {t}: the counter shows the judge's bonus ticks");
            if let Some(b) = look.bonus {
                assert!(b.time_ms >= m.objects[i].start_time && b.time_ms <= m.objects[i].end_time + 20.0, "{name}: bonus time {}", b.time_ms);
            }
            max_seen[i] = max_seen[i].max(shown);
            let o = &m.objects[i];
            if t > o.start_time + 700.0 && t < o.end_time - 100.0 {
                spm_mid.push(look.spm);
            }
        }
        frames += 1;
        t += 1000.0 / 60.0;
    }
    assert!(frames > 100);
    // Some spinner of the map went past the bonus spin count and showed it, and a maxed one says so.
    assert!(spinners.iter().any(|&i| max_seen[i] > 0), "{name}: no bonus was shown at all");
    for &i in &spinners {
        let (judged, total) = judged_bonus(&play, &m, i);
        let look = play.spinner(i).unwrap();
        let HitObjectKind::Spinner(sp) = &m.objects[i].kind else { unreachable!() };
        let max_score = 50 * sp.maximum_bonus_spins;
        assert_eq!(judged, max_seen[i]);
        assert!(total as i32 <= sp.maximum_bonus_spins, "bonus ticks {total} vs maximum bonus spins");
        if let Some(b) = look.bonus {
            assert_eq!(b.max, b.score == max_score, "{name} spinner {i}");
        }
        println!("{name} spinner {i}: bonus ticks {total}, shown {judged}, maximum {max_score}, completed {}", look.completed_spins);
    }
    // lazer's auto player spins 0.05 rad/ms: 0.05 / tau * 60000 = 477.5 spins a minute (times the rate).
    let rate: f64 = if mods == "DT" { 1.5 } else { 1.0 };
    let want = 0.05 / std::f64::consts::TAU * 60_000.0 * rate;
    assert!(!spm_mid.is_empty());
    let lo = spm_mid.iter().cloned().fold(f64::MAX, f64::min);
    let hi = spm_mid.iter().cloned().fold(0.0, f64::max);
    println!("{name} {mods}: {frames} frames, rate mid-spin {lo:.1}..{hi:.1} (auto player: {want:.1})");
    assert!(lo > want * 0.85 && hi < want * 1.15, "{name}: rate {lo}..{hi} vs {want}");
}

#[test]
fn bonus_counter_follows_the_judges_bonus_ticks_spinner_heavy() {
    check("spinner_heavy.osu", "NM");
}

#[test]
fn bonus_counter_follows_the_judges_bonus_ticks_snd_spin() {
    check("snd_spin.osu", "NM");
}
