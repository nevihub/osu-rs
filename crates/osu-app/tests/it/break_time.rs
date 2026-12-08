//! `Player.IsBreakTime` in the app: lazer's `BreakTracker` timing (a break ends `BREAK_FADE_DURATION` = 325 ms before the map says;
//! before `first - max(2000, preempt)` it is break time) on `spinner_heavy.osu` (breaks 81632-96968 and 176912-186249).

use osu_app::playfield::Playfield;
use osu_core::{load_playable, Mods};
use std::path::Path;

fn playfield() -> Playfield {
    let bytes = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/maps/spinner_heavy.osu")).expect("reference map");
    Playfield::new(load_playable(&bytes, &Mods::none()).expect("map"))
}

#[test]
fn a_break_ends_325_ms_before_the_map_says() {
    let mut pf = playfield();
    assert!(!pf.is_break_time(81_631.0));
    assert!(pf.is_break_time(81_632.0));
    assert!(pf.is_break_time(96_643.0));
    // the old 140 ms rule still had these in the break (96968 - 140 = 96828)
    assert!(!pf.is_break_time(96_700.0));
    assert!(!pf.is_break_time(96_800.0));
    assert!(!pf.is_break_time(96_900.0));
    // a seek back into it and on to the second break
    assert!(pf.is_break_time(90_000.0));
    assert!(!pf.is_break_time(150_000.0));
    assert!(pf.is_break_time(180_000.0));
    assert!(!pf.is_break_time(186_000.0));
}

#[test]
fn before_the_gameplay_start_it_is_break_time() {
    let mut pf = playfield();
    let first = pf.map.objects[0].clone();
    let start = first.start_time - 2000.0_f64.max(first.time_preempt);
    assert_eq!(pf.gameplay_start_ms(), start);
    assert!(pf.is_break_time(start - 1.0));
    assert!(!pf.is_break_time(start));
    assert!(pf.is_break_time(-500.0));
}

#[test]
fn the_score_completing_is_break_time() {
    let mut pf = playfield();
    let end = pf.end_ms();
    assert!(!pf.is_break_time(end - 1.0));
    assert!(pf.is_break_time(end));
}

/// `Player.IsBreakTime` against lazer's `BreakTracker` (oracle `breaks`: lazer's decoder, `BreakPeriod.HasEffect`, `BreakOverlay.BREAK_FADE_DURATION`,
/// `PeriodTracker.IsInAny` and `DrawableOsuRuleset.GameplayStartTime` on ten reference maps, `reference/golden/<map>.breaks.json`, two identical
/// runs): the gameplay start, the break periods lazer keeps (the ones with an effect, each ending 325 ms early) and the answer at each probe time (every
/// period's edges at +-1, +-0.5 and 0 ms, the gameplay start's edges, and a sweep every 250 ms over the map). The score having completed (the third
/// term of `updateBreakTime`) needs a play, so the probes stop at the map's end.
#[test]
fn break_time_matches_lazer_on_every_probe() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/golden");
    let files: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.file_name().unwrap().to_string_lossy().ends_with(".breaks.json")).collect();
    if files.is_empty() {
        skipped!("no reference/golden/*.breaks.json (lazer-oracle breaks)");
        return;
    }
    let (mut probes, mut in_break, mut periods) = (0, 0, 0);
    for f in &files {
        let name = f.file_name().unwrap().to_string_lossy().replace(".breaks.json", "");
        let dump: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
        let bytes = std::fs::read(dir.join(format!("../maps/{name}.osu"))).unwrap_or_else(|e| panic!("map {name}: {e}"));
        let mut pf = Playfield::new(load_playable(&bytes, &Mods::none()).expect("map"));
        assert_eq!(pf.gameplay_start_ms(), dump["gameplay_start_time"].as_f64().unwrap(), "{name}: gameplay start");
        // the periods lazer keeps: breaks with an effect (650 ms or more), each ending 325 ms early
        let want: Vec<(f64, f64)> = dump["tracker_periods"].as_array().unwrap().iter().map(|p| (p["start"].as_f64().unwrap(), p["end"].as_f64().unwrap())).collect();
        let ours: Vec<(f64, f64)> = pf.map.breaks.iter().filter(|b| b.end_time - b.start_time >= 650.0).map(|b| (b.start_time, b.end_time - 325.0)).collect();
        assert_eq!(ours, want, "{name}: break periods");
        periods += want.len();
        let end = pf.end_ms();
        for p in dump["probes"].as_array().unwrap() {
            let t = p["time"].as_f64().unwrap();
            if t >= end {
                continue;
            }
            assert_eq!(pf.is_break_time(t), p["is_break_time"].as_bool().unwrap(), "{name}: is_break_time({t})");
            probes += 1;
            in_break += usize::from(p["in_break"].as_bool().unwrap());
        }
    }
    println!("{} maps, {periods} break periods, {probes} probes ({in_break} inside a break)", files.len());
    assert!(periods >= 10 && in_break >= 100, "the goldens hold too few breaks to prove anything: {periods} periods, {in_break} probes in a break");
}
