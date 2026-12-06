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
