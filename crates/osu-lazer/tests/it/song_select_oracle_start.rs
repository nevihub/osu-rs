//! Starting a play from song select against the oracle's `song-select-events` dump
//! (`reference/golden/ui/events/song-select-events.json`, script
//! `tools/lazer-oracle/scripts/song-select-events.json`; two fresh runs identical, trees and
//! trace): the script's Enter key pushes `PlayerLoader` from `SoloSongSelect` in the press
//! frame, for the beatmap the trace last named. Ours is driven through `SongSelectHost` (the
//! app's host): with that beatmap selected, Enter emits `ScreenEvent::Play` for it within one
//! 4 ms host step (the binding reaches the model in the next update), with no
//! selection-debounce wait (`screen.rs`: Enter performs the debounced selection at once).

use crate::common::root;
use osu_lazer::song_select::host::{HostEvent, HostKey, SongSelectHost};
use osu_lazer::song_select::screen::ScreenEvent;
use serde_json::Value;

use super::song_select_drag::check;

#[test]
fn enter_starts_the_selected_beatmap_immediately_like_the_oracle() {
    let golden_path = root().join("reference/golden/ui/events/song-select-events.json");
    let assets = root().join(".assets/lazer");
    if !golden_path.exists() || !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!("{} or .assets/lazer is missing", golden_path.display());
        return;
    }
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(&golden_path).expect("golden")).expect("golden json");
    let trace = golden["trace"].as_array().expect("trace");
    let enter_t = golden["script"].as_array().expect("script").iter().find(|e| e["type"] == "key" && e["key"] == "Enter").expect("script Enter")["t"].as_f64().expect("enter t");
    let push = trace.iter().find(|e| e["kind"] == "screen" && e["change"] == "push").expect("oracle push");
    assert_eq!(push["screen"], "PlayerLoader");
    assert_eq!(push["from"], "SoloSongSelect");
    let push_t = push["t"].as_f64().expect("push t");
    assert_eq!(push_t, enter_t, "lazer pushes the loader in the Enter frame itself");
    let beatmap_text = trace.iter().rfind(|e| e["kind"] == "state" && e["name"] == "beatmap" && e["t"].as_f64().expect("t") < push_t).expect("beatmap state")["value"].as_str().expect("beatmap text").to_string();

    let sets = check::oracle_sets();
    let (want_s, want_d) = sets
        .iter()
        .enumerate()
        .find_map(|(s, set)| set.difficulties.iter().position(|d| format!("{} - {} [{}]", set.artist, set.title, d.name) == beatmap_text).map(|d| (s as u32, d as u16)))
        .unwrap_or_else(|| panic!("{beatmap_text:?} is not one of the oracle sets"));

    let mut h = SongSelectHost::new(osu_lazer::results::slice::load_results_fonts(&assets), &assets, [1366.0, 768.0], sets);
    h.screen.model.set_current_beatmap(Some((want_s, want_d)));
    h.screen.set_global_beatmap(&mut h.tree, Some((want_s, want_d)));
    let mut t = 0.0;
    let mut played_at: Option<(f64, u32, u16)> = None;
    let run_no_play = |h: &mut SongSelectHost, t: &mut f64, until: f64| {
        while *t < until {
            for e in h.frame(*t) {
                if let HostEvent::Screen(ScreenEvent::Play(s, d, _)) = e {
                    panic!("played early: {s},{d} at {t}");
                }
            }
            *t += 4.0;
        }
    };
    run_no_play(&mut h, &mut t, 1500.0);
    // prime: the script's earlier keys and click have already selected and expanded this
    // difficulty; in the grouped carousel the first Enter only selects it (`song_select_sort_group.rs`)
    h.key(HostKey::Enter, true);
    let prime_until = t + 240.0;
    while t < prime_until {
        let _ = h.frame(t);
        t += 4.0;
    }
    h.key(HostKey::Enter, false);
    run_no_play(&mut h, &mut t, enter_t);
    h.key(HostKey::Enter, true);
    // the binding reaches the model in the next update (`host.rs`: what the handlers took last
    // frame reaches the model now), so Play lands within one 4 ms step of the press frame in
    // which lazer pushes the loader
    while played_at.is_none() && t < enter_t + 100.0 {
        for e in h.frame(t) {
            if let HostEvent::Screen(ScreenEvent::Play(s, d, _)) = e {
                played_at = Some((t, s, d));
            }
        }
        t += 4.0;
    }
    h.key(HostKey::Enter, false);
    let (at, s, d) = played_at.expect("Enter plays");
    assert_eq!((s, d), (want_s, want_d), "the beatmap the oracle's trace named");
    assert!(at >= push_t && at - push_t <= 4.0, "ours plays at {at}, lazer pushes at {push_t}: within one host step, no debounce wait");
}
